use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use infra_auth::{ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{enforce_org_feature, map_sqlx_err, AuditLogger, OrganizationContext, OutboxWriter};
use mod_calculation::{evaluate_environment_reading, EnvironmentAlertEvaluation};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{AppError, OrganizationId, UserId};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct EnvironmentListQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct EnvironmentMetricDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub default_unit: String,
    pub category: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateReadingRequest {
    pub enclosure_id: Uuid,
    pub batch_id: Option<Uuid>,
    pub metric_id: Uuid,
    pub metric_value: Decimal,
    pub unit: String,
    pub measured_at: DateTime<Utc>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct IotIngestRequest {
    pub enclosure_id: Option<Uuid>,
    pub batch_id: Option<Uuid>,
    pub metric_code: String,
    pub metric_value: Decimal,
    pub unit: String,
    pub measured_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct EnvironmentReadingDto {
    pub id: Uuid,
    pub unit_id: Uuid,
    pub batch_id: Option<Uuid>,
    pub metric_id: Uuid,
    pub metric_value: Decimal,
    pub unit: String,
    pub measured_at: DateTime<Utc>,
    pub source: String,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
    #[sqlx(skip)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evaluation: Option<EnvironmentAlertEvaluation>,
}

async fn evaluate_and_emit_env_alert(
    conn: &mut sqlx::PgConnection,
    org_id: OrganizationId,
    unit_id: Uuid,
    direct_batch_id: Option<Uuid>,
    metric_code: &str,
    reading: &EnvironmentReadingDto,
) -> Result<Option<EnvironmentAlertEvaluation>, AppError> {
    let active_batches: Vec<(Uuid, String, Option<i32>, serde_json::Value)> = sqlx::query_as(
        r#"
        SELECT b.id, b.batch_code, spp.version, spp.parameters
        FROM batch_unit_assignments bua
        JOIN production_batches b
          ON b.organization_id = bua.organization_id
         AND b.id = bua.batch_id
         AND b.status IN ('active', 'harvesting')
        JOIN species_production_profiles spp
          ON spp.id = b.production_profile_id
         AND spp.organization_id = b.organization_id
        WHERE bua.organization_id = $1
          AND bua.unit_id = $2
          AND bua.released_at IS NULL
          AND ($3::uuid IS NULL OR b.id = $3)
        ORDER BY b.created_at DESC
        "#,
    )
    .bind(org_id.0)
    .bind(unit_id)
    .bind(direct_batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut first_eval: Option<EnvironmentAlertEvaluation> = None;
    let now = Utc::now();

    for (batch_id, batch_code, profile_version, parameters) in active_batches {
        if let Some(eval) = evaluate_environment_reading(
            metric_code,
            reading.metric_value,
            &parameters,
            profile_version,
            now,
        ) {
            if eval.value.is_breach || eval.value.near_boundary {
                let event_type = if eval.value.is_breach {
                    "alert.environment_out_of_range"
                } else {
                    "alert.environment_warning"
                };
                let dedup = format!(
                    "env:{}:{}:{}:{}",
                    eval.value.severity.as_str(),
                    reading.id,
                    batch_id,
                    metric_code
                );
                OutboxWriter::append_dedup(
                    conn,
                    org_id,
                    "environment_readings",
                    reading.id,
                    event_type,
                    serde_json::json!({
                        "reading_id": reading.id,
                        "unit_id": reading.unit_id,
                        "batch_id": batch_id,
                        "batch_code": batch_code,
                        "metric_code": metric_code,
                        "measured_value": reading.metric_value,
                        "unit": reading.unit,
                        "measured_at": reading.measured_at,
                        "min_bound": eval.value.min_bound,
                        "max_bound": eval.value.max_bound,
                        "breach_direction": eval.value.breach_direction,
                        "near_boundary": eval.value.near_boundary,
                        "message": eval.value.message,
                        "severity": eval.value.severity.as_str(),
                        "parameter_version": eval.parameter_version,
                    }),
                    &dedup,
                )
                .await?;
            }
            if first_eval.is_none() {
                first_eval = Some(eval.value);
            }
        }
    }

    Ok(first_eval)
}

#[utoipa::path(
    get,
    path = "/api/v1/environment/metrics",
    responses((status = 200, body = [EnvironmentMetricDto])),
    tag = "Environment"
)]
pub async fn list_metrics<S: AppBackendState>(
    State(state): State<S>,
    _auth: AuthPrincipal,
) -> Result<Json<Vec<EnvironmentMetricDto>>, ApiError> {
    let rows: Vec<EnvironmentMetricDto> = sqlx::query_as(
        "SELECT id, code, name, default_unit, category FROM environment_metrics ORDER BY category, code",
    )
    .fetch_all(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    get,
    path = "/api/v1/enclosures/{id}/environment",
    params(("id" = Uuid, Path, description = "Enclosure ID")),
    responses((status = 200, body = [EnvironmentReadingDto])),
    tag = "Environment"
)]
pub async fn list_enclosure_readings<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(enclosure_id): Path<Uuid>,
    Query(query): Query<EnvironmentListQuery>,
) -> Result<Json<Vec<EnvironmentReadingDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<EnvironmentReadingDto> = sqlx::query_as(
        r#"
        SELECT id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes,
               created_at, created_by, updated_at, updated_by
        FROM environment_readings
        WHERE organization_id = $1 AND unit_id = $2
        ORDER BY measured_at DESC
        LIMIT $3
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(enclosure_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/environment",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = [EnvironmentReadingDto])),
    tag = "Environment"
)]
pub async fn list_batch_readings<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Query(query): Query<EnvironmentListQuery>,
) -> Result<Json<Vec<EnvironmentReadingDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let batch_exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM production_batches WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if batch_exists.is_none() {
        return Err(ApiError(AppError::NotFound("batch not found".into())));
    }

    let rows: Vec<EnvironmentReadingDto> = sqlx::query_as(
        r#"
        SELECT er.id, er.unit_id, er.batch_id, er.metric_id, er.metric_value, er.unit, er.measured_at,
               er.source, er.notes, er.created_at, er.created_by, er.updated_at, er.updated_by
        FROM environment_readings er
        WHERE er.organization_id = $1
          AND (
              er.batch_id = $2
              OR EXISTS (
                  SELECT 1
                  FROM batch_unit_assignments bua
                  WHERE bua.organization_id = er.organization_id
                    AND bua.batch_id = $2
                    AND bua.unit_id = er.unit_id
                    AND er.measured_at >= bua.assigned_at
                    AND (bua.released_at IS NULL OR er.measured_at <= bua.released_at)
              )
          )
        ORDER BY er.measured_at DESC
        LIMIT $3
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/environment/readings",
    request_body = CreateReadingRequest,
    responses((status = 201, body = EnvironmentReadingDto)),
    tag = "Environment"
)]
pub async fn record_manual_reading<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateReadingRequest>,
) -> Result<(axum::http::StatusCode, Json<EnvironmentReadingDto>), ApiError> {
    auth.require(Permission::EnvironmentWrite)
        .map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let metric_code: String =
        sqlx::query_scalar("SELECT code FROM environment_metrics WHERE id = $1")
            .bind(req.metric_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut row: EnvironmentReadingDto = sqlx::query_as(
        r#"
        INSERT INTO environment_readings (
            organization_id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, 'manual', $8, $9)
        RETURNING id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.enclosure_id)
    .bind(req.batch_id)
    .bind(req.metric_id)
    .bind(req.metric_value)
    .bind(req.unit.trim())
    .bind(req.measured_at)
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "environment_readings",
        row.id,
        "environment_readings.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    row.evaluation = evaluate_and_emit_env_alert(
        &mut tx,
        auth.organization_id,
        row.unit_id,
        row.batch_id,
        &metric_code,
        &row,
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "environment_reading.recorded",
        "environment_readings",
        Some(row.id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    post,
    path = "/api/v1/environment/iot-ingest",
    request_body = IotIngestRequest,
    responses((status = 201, body = EnvironmentReadingDto)),
    tag = "Environment"
)]
pub async fn ingest_iot_reading<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<IotIngestRequest>,
) -> Result<(axum::http::StatusCode, Json<EnvironmentReadingDto>), ApiError> {
    auth.require(Permission::EnvironmentWrite)
        .map_err(ApiError)?;
    let enclosure_id = req.enclosure_id.ok_or_else(|| {
        ApiError(AppError::Validation(
            "enclosure_id is required on user-authenticated iot-ingest".into(),
        ))
    })?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    enforce_org_feature(&mut tx, auth.organization_id, "iot")
        .await
        .map_err(ApiError)?;

    let clean_code = req.metric_code.trim().to_uppercase();
    let metric_id: Uuid = sqlx::query_scalar("SELECT id FROM environment_metrics WHERE code = $1")
        .bind(&clean_code)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut row: EnvironmentReadingDto = sqlx::query_as(
        r#"
        INSERT INTO environment_readings (
            organization_id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, 'iot_sensor', $8)
        RETURNING id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(enclosure_id)
    .bind(req.batch_id)
    .bind(metric_id)
    .bind(req.metric_value)
    .bind(req.unit.trim())
    .bind(req.measured_at)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "environment_readings",
        row.id,
        "environment_readings.iot_ingested",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    row.evaluation = evaluate_and_emit_env_alert(
        &mut tx,
        auth.organization_id,
        row.unit_id,
        row.batch_id,
        &clean_code,
        &row,
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "environment_reading.iot_ingested",
        "environment_readings",
        Some(row.id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[derive(sqlx::FromRow)]
struct ResolvedIotDeviceRow {
    device_id: Uuid,
    organization_id: Uuid,
    user_id: Uuid,
    unit_id: Option<Uuid>,
    revoked_at: Option<DateTime<Utc>>,
}

/// Device-authenticated IoT V2 webhook ingest using `X-Device-Key` header (no user JWT required).
#[utoipa::path(
    post,
    path = "/api/v1/iot/ingest",
    request_body = IotIngestRequest,
    responses(
        (status = 201, body = EnvironmentReadingDto),
        (status = 401, body = ErrorEnvelope),
        (status = 403, body = ErrorEnvelope)
    ),
    tag = "IoT Devices"
)]
pub async fn ingest_iot_device_reading<S: AppBackendState>(
    State(state): State<S>,
    headers: HeaderMap,
    Json(req): Json<IotIngestRequest>,
) -> Result<(axum::http::StatusCode, Json<EnvironmentReadingDto>), ApiError> {
    let raw_key = headers
        .get("X-Device-Key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ApiError(AppError::Unauthorized("missing X-Device-Key header".into())))?;

    let mut hasher = Sha256::new();
    hasher.update(raw_key.as_bytes());
    let key_hash = hex::encode(hasher.finalize());

    let resolved_opt: Option<ResolvedIotDeviceRow> = sqlx::query_as(
        "SELECT device_id, organization_id, user_id, unit_id, revoked_at FROM resolve_iot_device_by_key_hash($1)",
    )
    .bind(&key_hash)
    .fetch_optional(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(device) = resolved_opt else {
        return Err(ApiError(AppError::Unauthorized(
            "invalid IoT device API key".into(),
        )));
    };
    if device.revoked_at.is_some() {
        return Err(ApiError(AppError::Forbidden(
            "IoT device has been revoked".into(),
        )));
    }

    let enclosure_id = req.enclosure_id.or(device.unit_id).ok_or_else(|| {
        ApiError(AppError::Validation(
            "enclosure_id is required when IoT device is not bound to a fixed unit_id".into(),
        ))
    })?;

    let org = OrganizationId(device.organization_id);
    let actor = UserId(device.user_id);
    let ctx = OrganizationContext::new(org, actor);
    let mut tx = ctx.begin_tx(state.pool()).await.map_err(ApiError)?;

    enforce_org_feature(&mut tx, org, "iot")
        .await
        .map_err(ApiError)?;

    sqlx::query(
        "UPDATE devices SET last_seen_at = now(), updated_by = $3 WHERE organization_id = $1 AND id = $2",
    )
    .bind(org.0)
    .bind(device.device_id)
    .bind(actor.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let clean_code = req.metric_code.trim().to_uppercase();
    let metric_id: Uuid = sqlx::query_scalar("SELECT id FROM environment_metrics WHERE code = $1")
        .bind(&clean_code)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut row: EnvironmentReadingDto = sqlx::query_as(
        r#"
        INSERT INTO environment_readings (
            organization_id, unit_id, batch_id, device_id, metric_id, metric_value, unit, measured_at, source, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'iot_sensor', $9)
        RETURNING id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(org.0)
    .bind(enclosure_id)
    .bind(req.batch_id)
    .bind(device.device_id)
    .bind(metric_id)
    .bind(req.metric_value)
    .bind(req.unit.trim())
    .bind(req.measured_at)
    .bind(actor.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        org,
        "environment_readings",
        row.id,
        "environment_readings.iot_device_ingested",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    row.evaluation =
        evaluate_and_emit_env_alert(&mut tx, org, row.unit_id, row.batch_id, &clean_code, &row)
            .await
            .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        org,
        Some(actor),
        "environment_reading.iot_device_ingested",
        "environment_readings",
        Some(row.id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

pub mod sync_applier;
pub use sync_applier::apply_sync;

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route("/api/v1/environment/metrics", get(list_metrics::<S>))
        .route(
            "/api/v1/enclosures/{id}/environment",
            get(list_enclosure_readings::<S>),
        )
        .route(
            "/api/v1/batches/{id}/environment",
            get(list_batch_readings::<S>),
        )
        .route(
            "/api/v1/environment/readings",
            post(record_manual_reading::<S>),
        )
        .route(
            "/api/v1/environment/iot-ingest",
            post(ingest_iot_reading::<S>),
        )
        .route("/api/v1/iot/ingest", post(ingest_iot_device_reading::<S>))
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_metrics,
        list_enclosure_readings,
        list_batch_readings,
        record_manual_reading,
        ingest_iot_reading,
        ingest_iot_device_reading
    ),
    components(schemas(
        EnvironmentMetricDto,
        CreateReadingRequest,
        IotIngestRequest,
        EnvironmentReadingDto,
        mod_calculation::EnvironmentAlertEvaluation,
        mod_calculation::AlertSeverity
    ))
)]
pub struct EnvironmentApi;
