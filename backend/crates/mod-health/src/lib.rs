use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, patch};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, Utc};
use infra_auth::{require_idempotency_key, ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{map_sqlx_err, AuditLogger, OutboxWriter};
use mod_calculation::{
    evaluate_mortality_spike, extract_profile_decimal, AlertSeverity, MortalitySpikeEvaluation,
    MortalitySpikeInput,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use shared_kernel::AppError;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

pub(crate) async fn ensure_batch_writable_for_health(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    batch_id: Uuid,
) -> Result<(), AppError> {
    let status_opt: Option<String> = sqlx::query_scalar(
        "SELECT status FROM production_batches WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(status) = status_opt else {
        return Err(AppError::NotFound("batch not found".into()));
    };
    if matches!(status.as_str(), "completed" | "cancelled") {
        return Err(AppError::Validation(format!(
            "batch has terminal status '{status}'; health and mortality writes are not allowed"
        )));
    }
    Ok(())
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateVaccinationScheduleRequest {
    pub vaccine_name: String,
    pub target_disease: Option<String>,
    pub route: String,
    pub scheduled_date: NaiveDate,
    pub dosage: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateVaccinationStatusRequest {
    pub status: String,
    pub completed_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct VaccinationScheduleDto {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub vaccine_name: String,
    pub target_disease: Option<String>,
    pub route: String,
    pub scheduled_date: NaiveDate,
    pub dosage: Option<String>,
    pub status: String,
    pub completed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateHealthRecordRequest {
    pub observed_at: DateTime<Utc>,
    pub category: String,
    pub description: String,
    pub treatment_product: Option<String>,
    pub dosage: Option<String>,
    pub withdrawal_days: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct HealthRecordDto {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub observed_at: DateTime<Utc>,
    pub category: String,
    pub description: String,
    pub treatment_product: Option<String>,
    pub dosage: Option<String>,
    pub withdrawal_days: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct HealthListQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct MortalityRecordDto {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub stock_movement_id: Option<Uuid>,
    pub quantity: i32,
    pub occurred_at: DateTime<Utc>,
    pub suspected_cause: Option<String>,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RecordMortalityRequest {
    pub quantity: i32,
    pub occurred_at: DateTime<Utc>,
    pub suspected_cause: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub tag_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MortalityResponse {
    pub id: Uuid,
    pub stock_movement_id: Uuid,
    pub remaining_population: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spike_alert: Option<MortalitySpikeEvaluation>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateBiosecurityLogRequest {
    pub enclosure_id: Option<Uuid>,
    pub activity_type: String,
    pub performed_at: DateTime<Utc>,
    pub agent_used: Option<String>,
    pub concentration: Option<String>,
    pub actor_name: Option<String>,
    pub passed: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct BiosecurityLogQuery {
    pub enclosure_id: Option<Uuid>,
    pub activity_type: Option<String>,
    pub passed: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct BiosecurityLogDto {
    pub id: Uuid,
    pub farm_id: Uuid,
    pub unit_id: Option<Uuid>,
    pub activity_type: String,
    pub performed_at: DateTime<Utc>,
    pub agent_used: Option<String>,
    pub concentration: Option<String>,
    pub actor_name: Option<String>,
    pub passed: bool,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/vaccinations",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = [VaccinationScheduleDto])),
    tag = "Health & Biosecurity"
)]
pub async fn list_vaccinations<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
) -> Result<Json<Vec<VaccinationScheduleDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<VaccinationScheduleDto> = sqlx::query_as(
        r#"
        SELECT id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage,
               status, completed_at, created_at, created_by, updated_at, updated_by
        FROM vaccination_schedules
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY scheduled_date ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/batches/{id}/vaccinations",
    params(("id" = Uuid, Path, description = "Batch ID")),
    request_body = CreateVaccinationScheduleRequest,
    responses((status = 201, body = VaccinationScheduleDto)),
    tag = "Health & Biosecurity"
)]
pub async fn schedule_vaccination<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Json(req): Json<CreateVaccinationScheduleRequest>,
) -> Result<(axum::http::StatusCode, Json<VaccinationScheduleDto>), ApiError> {
    auth.require(Permission::HealthWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    ensure_batch_writable_for_health(&mut tx, auth.organization_id.0, batch_id)
        .await
        .map_err(ApiError)?;
    let row: VaccinationScheduleDto = sqlx::query_as(
        r#"
        INSERT INTO vaccination_schedules (
            organization_id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage,
                  status, completed_at, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(req.vaccine_name.trim())
    .bind(&req.target_disease)
    .bind(&req.route)
    .bind(req.scheduled_date)
    .bind(&req.dosage)
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "vaccination_schedules",
        row.id,
        "vaccination_schedules.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "vaccination.scheduled",
        "vaccination_schedules",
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
    patch,
    path = "/api/v1/vaccinations/{id}",
    params(("id" = Uuid, Path, description = "Vaccination Schedule ID")),
    request_body = UpdateVaccinationStatusRequest,
    responses((status = 200, body = VaccinationScheduleDto)),
    tag = "Health & Biosecurity"
)]
pub async fn update_vaccination_status<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateVaccinationStatusRequest>,
) -> Result<Json<VaccinationScheduleDto>, ApiError> {
    auth.require(Permission::HealthWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before: VaccinationScheduleDto = sqlx::query_as(
        r#"
        SELECT id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage,
               status, completed_at, created_at, created_by, updated_at, updated_by
        FROM vaccination_schedules WHERE organization_id = $1 AND id = $2 FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after: VaccinationScheduleDto = sqlx::query_as(
        r#"
        UPDATE vaccination_schedules
        SET status = $3,
            completed_at = COALESCE($4, completed_at),
            notes = COALESCE($5, notes),
            version = version + 1,
            updated_by = $6
        WHERE organization_id = $1 AND id = $2
        RETURNING id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage,
                  status, completed_at, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .bind(&req.status)
    .bind(req.completed_at)
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after_val = serde_json::to_value(&after).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "vaccination_schedules",
        id,
        "vaccination_schedules.updated",
        after_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "vaccination.updated",
        "vaccination_schedules",
        Some(id),
        Some(serde_json::to_value(&before).unwrap_or_default()),
        Some(after_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(after))
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/health-records",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = [HealthRecordDto])),
    tag = "Health & Biosecurity"
)]
pub async fn list_health_records<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Query(query): Query<HealthListQuery>,
) -> Result<Json<Vec<HealthRecordDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<HealthRecordDto> = sqlx::query_as(
        r#"
        SELECT id, batch_id, observed_at, category, description, treatment_product, dosage, withdrawal_days,
               created_at, created_by, updated_at, updated_by
        FROM health_records
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY observed_at DESC, created_at DESC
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
    path = "/api/v1/batches/{id}/health-records",
    params(("id" = Uuid, Path, description = "Batch ID")),
    request_body = CreateHealthRecordRequest,
    responses((status = 201, body = HealthRecordDto)),
    tag = "Health & Biosecurity"
)]
pub async fn record_health_event<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Json(req): Json<CreateHealthRecordRequest>,
) -> Result<(axum::http::StatusCode, Json<HealthRecordDto>), ApiError> {
    auth.require(Permission::HealthWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    ensure_batch_writable_for_health(&mut tx, auth.organization_id.0, batch_id)
        .await
        .map_err(ApiError)?;
    let row: HealthRecordDto = sqlx::query_as(
        r#"
        INSERT INTO health_records (
            organization_id, batch_id, observed_at, category, description, treatment_product, dosage, withdrawal_days, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, batch_id, observed_at, category, description, treatment_product, dosage, withdrawal_days,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(req.observed_at)
    .bind(&req.category)
    .bind(&req.description)
    .bind(&req.treatment_product)
    .bind(&req.dosage)
    .bind(req.withdrawal_days)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "health_records",
        row.id,
        "health_records.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "health_record.created",
        "health_records",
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
    get,
    path = "/api/v1/batches/{id}/mortalities",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = [MortalityRecordDto])),
    tag = "Health & Biosecurity"
)]
pub async fn list_mortalities<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Query(query): Query<HealthListQuery>,
) -> Result<Json<Vec<MortalityRecordDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<MortalityRecordDto> = sqlx::query_as(
        r#"
        SELECT id, batch_id, stock_movement_id, quantity, occurred_at, suspected_cause, notes,
               version, created_at, created_by, updated_at, updated_by
        FROM mortality_records
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY occurred_at DESC, created_at DESC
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
    path = "/api/v1/batches/{id}/mortalities",
    params(("id" = Uuid, Path, description = "Batch ID")),
    request_body = RecordMortalityRequest,
    responses((status = 201, body = MortalityResponse)),
    tag = "Health & Biosecurity"
)]
pub async fn record_mortality<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Path(batch_id): Path<Uuid>,
    Json(req): Json<RecordMortalityRequest>,
) -> Result<(axum::http::StatusCode, Json<MortalityResponse>), ApiError> {
    auth.require(Permission::HealthWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    if req.quantity <= 0 {
        return Err(ApiError(AppError::Validation(
            "mortality quantity must be > 0".into(),
        )));
    }
    if let Some(ref tags) = req.tag_ids {
        if tags.len() != req.quantity as usize {
            return Err(ApiError(AppError::Validation(
                "when tag_ids are provided, tag_ids length must match mortality quantity".into(),
            )));
        }
    }
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    ensure_batch_writable_for_health(&mut tx, auth.organization_id.0, batch_id)
        .await
        .map_err(ApiError)?;

    let current_pop: i32 = sqlx::query_scalar(
        "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let remaining = current_pop - req.quantity;
    if remaining < 0 {
        return Err(ApiError(AppError::InsufficientBalance(format!(
            "mortality {} exceeds available population {}",
            req.quantity, current_pop
        ))));
    }

    let movement_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO stock_movements (
            organization_id, batch_id, movement_type, quantity_delta, occurred_at, reason, idempotency_key, created_by
        )
        VALUES ($1, $2, 'mortality', $3, $4, $5, $6, $7)
        RETURNING id
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(-req.quantity)
    .bind(req.occurred_at)
    .bind(&req.suspected_cause)
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        "UPDATE population_balances SET quantity = $3, version = version + 1, updated_by = $4 WHERE organization_id = $1 AND batch_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(remaining)
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if let Some(ref tags) = req.tag_ids {
        let updated = sqlx::query(
            r#"
            UPDATE individual_tags
            SET status = 'deceased', version = version + 1, updated_by = $4
            WHERE organization_id = $1 AND batch_id = $2 AND status = 'active' AND id = ANY($3)
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(batch_id)
        .bind(tags)
        .bind(auth.user_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
        if updated.rows_affected() != tags.len() as u64 {
            return Err(ApiError(AppError::Validation(
                "one or more tag_ids were not found as active tags in this batch".into(),
            )));
        }
    }

    let (mortality_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO mortality_records (
            organization_id, batch_id, stock_movement_id, quantity, occurred_at, suspected_cause, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(movement_id)
    .bind(req.quantity)
    .bind(req.occurred_at)
    .bind(&req.suspected_cause)
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::json!({
        "id": mortality_id,
        "batch_id": batch_id,
        "stock_movement_id": movement_id,
        "population": remaining,
        "mortality": req.quantity,
    });
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "mortality_records",
        mortality_id,
        "mortality_records.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    let spike_alert = evaluate_and_emit_mortality_spike(
        &mut tx,
        auth.organization_id,
        batch_id,
        current_pop,
        req.occurred_at,
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "mortality.recorded",
        "mortality_records",
        Some(mortality_id),
        Some(serde_json::json!({ "population": current_pop })),
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(MortalityResponse {
            id: mortality_id,
            stock_movement_id: movement_id,
            remaining_population: remaining,
            spike_alert,
            created_at,
            created_by,
        }),
    ))
}

pub(crate) async fn evaluate_and_emit_mortality_spike(
    conn: &mut sqlx::PgConnection,
    org: shared_kernel::OrganizationId,
    batch_id: Uuid,
    pop_before_event: i32,
    occurred_at: DateTime<Utc>,
) -> Result<Option<MortalitySpikeEvaluation>, AppError> {
    let batch_meta: Option<(String, Option<i32>, Option<serde_json::Value>)> = sqlx::query_as(
        r#"
        SELECT b.batch_code, spp.version, spp.parameters
        FROM production_batches b
        LEFT JOIN species_production_profiles spp
          ON spp.id = b.production_profile_id
         AND spp.organization_id = b.organization_id
        WHERE b.organization_id = $1 AND b.id = $2
        "#,
    )
    .bind(org.0)
    .bind(batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some((batch_code, param_ver, Some(params))) = batch_meta else {
        return Ok(None);
    };

    let day_start = occurred_at
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .map(|naive| DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc))
        .unwrap_or(occurred_at);
    let week_start = day_start - chrono::Duration::days(7);

    let daily_deaths: i64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(quantity), 0)::bigint
        FROM mortality_records
        WHERE organization_id = $1 AND batch_id = $2
          AND occurred_at >= $3 AND occurred_at <= $4
        "#,
    )
    .bind(org.0)
    .bind(batch_id)
    .bind(day_start)
    .bind(occurred_at)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let trailing_7d_deaths: i64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(quantity), 0)::bigint
        FROM mortality_records
        WHERE organization_id = $1 AND batch_id = $2
          AND occurred_at >= $3 AND occurred_at < $4
        "#,
    )
    .bind(org.0)
    .bind(batch_id)
    .bind(week_start)
    .bind(day_start)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let (cumulative_mort, net_stocked): (i64, i64) = sqlx::query_as(
        r#"
        SELECT
          GREATEST(0,
            COALESCE(SUM(CASE WHEN sm.movement_type = 'mortality' THEN -sm.quantity_delta
                              WHEN sm.movement_type = 'reversal' AND orig.movement_type = 'mortality' THEN -sm.quantity_delta
                              ELSE 0 END), 0)
          )::bigint,
          GREATEST(1,
            COALESCE(SUM(CASE WHEN sm.movement_type IN ('initial_stock','additional_stock','birth','purchase','transfer_in') THEN sm.quantity_delta
                              WHEN sm.movement_type = 'reversal' AND orig.movement_type IN ('initial_stock','additional_stock','birth','purchase','transfer_in') THEN sm.quantity_delta
                              ELSE 0 END), 0)
          )::bigint
        FROM stock_movements sm
        LEFT JOIN stock_movements orig
          ON orig.organization_id = sm.organization_id AND orig.id = sm.reversal_of
        WHERE sm.organization_id = $1 AND sm.batch_id = $2
        "#,
    )
    .bind(org.0)
    .bind(batch_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let start_of_day_pop = i64::from(pop_before_event).max(daily_deaths).max(1);
    let trailing_avg = Decimal::from(trailing_7d_deaths) / Decimal::from(7);

    let max_daily_pct = extract_profile_decimal(
        &params,
        &[
            "max_daily_mortality_percent",
            "daily_mortality_alert_percent",
        ],
    );
    let max_cum_pct = extract_profile_decimal(
        &params,
        &[
            "max_cumulative_mortality_percent",
            "cumulative_mortality_alert_percent",
        ],
    );
    let spike_mult =
        extract_profile_decimal(&params, &["mortality_spike_multiplier", "spike_multiplier"]);

    if max_daily_pct.is_none() && max_cum_pct.is_none() && spike_mult.is_none() {
        return Ok(None);
    }

    let eval = evaluate_mortality_spike(
        &MortalitySpikeInput {
            daily_mortality: daily_deaths,
            start_of_day_population: start_of_day_pop,
            trailing_avg_daily_mortality: trailing_avg,
            cumulative_mortality: cumulative_mort,
            total_stocked: net_stocked,
            max_daily_mortality_percent: max_daily_pct,
            max_cumulative_mortality_percent: max_cum_pct,
            spike_multiplier: spike_mult,
        },
        param_ver,
        occurred_at,
    )
    .map_err(|e| AppError::Validation(e.to_string()))?;

    if eval.value.is_spike {
        let dedup = format!("mort:spike:{batch_id}:{}", occurred_at.date_naive());
        OutboxWriter::append_dedup(
            conn,
            org,
            "production_batches",
            batch_id,
            "alert.mortality_spike",
            serde_json::json!({
                "batch_id": batch_id,
                "batch_code": batch_code,
                "daily_mortality": eval.value.daily_mortality,
                "daily_mortality_rate_percent": eval.value.daily_mortality_rate_percent,
                "cumulative_mortality_rate_percent": eval.value.cumulative_mortality_rate_percent,
                "reasons": eval.value.reasons,
                "severity": eval.value.severity.as_str(),
                "parameter_version": eval.parameter_version,
            }),
            &dedup,
        )
        .await?;
    }

    Ok(Some(eval.value))
}

#[utoipa::path(
    get,
    path = "/api/v1/farms/{id}/biosecurity-logs",
    params(
        ("id" = Uuid, Path, description = "Farm ID"),
        ("enclosure_id" = Option<Uuid>, Query, description = "Filter by enclosure (unit) ID"),
        ("activity_type" = Option<String>, Query, description = "Filter by activity type"),
        ("passed" = Option<bool>, Query, description = "Filter by pass/fail outcome"),
        ("limit" = Option<i64>, Query, description = "Page limit (1..200)")
    ),
    responses((status = 200, body = [BiosecurityLogDto])),
    tag = "Health & Biosecurity"
)]
pub async fn list_biosecurity_logs<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(farm_id): Path<Uuid>,
    Query(query): Query<BiosecurityLogQuery>,
) -> Result<Json<Vec<BiosecurityLogDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<BiosecurityLogDto> = sqlx::query_as(
        r#"
        SELECT id, farm_id, unit_id, activity_type, performed_at,
               agent_used, concentration, actor_name, passed, notes,
               created_at, created_by, updated_at, updated_by
        FROM biosecurity_logs
        WHERE organization_id = $1
          AND farm_id = $2
          AND ($3::uuid IS NULL OR unit_id = $3)
          AND ($4::text IS NULL OR activity_type = $4)
          AND ($5::bool IS NULL OR passed = $5)
        ORDER BY performed_at DESC, created_at DESC
        LIMIT $6
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(farm_id)
    .bind(query.enclosure_id)
    .bind(query.activity_type)
    .bind(query.passed)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/farms/{id}/biosecurity-logs",
    params(("id" = Uuid, Path, description = "Farm ID")),
    request_body = CreateBiosecurityLogRequest,
    responses((status = 201, body = BiosecurityLogDto)),
    tag = "Health & Biosecurity"
)]
pub async fn record_biosecurity_log<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(farm_id): Path<Uuid>,
    Json(req): Json<CreateBiosecurityLogRequest>,
) -> Result<(axum::http::StatusCode, Json<BiosecurityLogDto>), ApiError> {
    auth.require(Permission::HealthWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: BiosecurityLogDto = sqlx::query_as(
        r#"
        INSERT INTO biosecurity_logs (
            organization_id, farm_id, unit_id, activity_type, performed_at,
            agent_used, concentration, actor_name, passed, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id, farm_id, unit_id, activity_type, performed_at,
                  agent_used, concentration, actor_name, passed, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(farm_id)
    .bind(req.enclosure_id)
    .bind(&req.activity_type)
    .bind(req.performed_at)
    .bind(&req.agent_used)
    .bind(&req.concentration)
    .bind(&req.actor_name)
    .bind(req.passed.unwrap_or(true))
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "biosecurity_logs",
        row.id,
        "biosecurity_logs.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "biosecurity.logged",
        "biosecurity_logs",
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
        .route(
            "/api/v1/batches/{id}/vaccinations",
            get(list_vaccinations::<S>).post(schedule_vaccination::<S>),
        )
        .route(
            "/api/v1/vaccinations/{id}",
            patch(update_vaccination_status::<S>),
        )
        .route(
            "/api/v1/batches/{id}/health-records",
            get(list_health_records::<S>).post(record_health_event::<S>),
        )
        .route(
            "/api/v1/batches/{id}/mortalities",
            get(list_mortalities::<S>).post(record_mortality::<S>),
        )
        .route(
            "/api/v1/farms/{id}/biosecurity-logs",
            get(list_biosecurity_logs::<S>).post(record_biosecurity_log::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_vaccinations,
        schedule_vaccination,
        update_vaccination_status,
        list_health_records,
        record_health_event,
        list_mortalities,
        record_mortality,
        list_biosecurity_logs,
        record_biosecurity_log
    ),
    components(schemas(
        CreateVaccinationScheduleRequest,
        UpdateVaccinationStatusRequest,
        VaccinationScheduleDto,
        CreateHealthRecordRequest,
        HealthRecordDto,
        MortalityRecordDto,
        RecordMortalityRequest,
        MortalityResponse,
        MortalitySpikeEvaluation,
        AlertSeverity,
        CreateBiosecurityLogRequest,
        BiosecurityLogDto
    ))
)]
pub struct HealthApi;
