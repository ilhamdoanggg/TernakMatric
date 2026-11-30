use axum::extract::{Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use infra_auth::{ApiError, AppBackendState, AuthPrincipal, Permission, PlatformAdmin};
use infra_db::{enforce_org_quota, map_sqlx_err, AuditLogger, OutboxWriter, QuotaResource};
use mod_calculation::{
    compute_enclosure_geometry, compute_enclosure_total_biomass_kg,
    evaluate_multi_batch_enclosure_capacity, CalculationResult, CapacityEvaluation,
    CohortBiomassInput, EnclosureCohortOccupancyInput, EnclosureGeometry, UnitCapacitySpec,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use shared_kernel::AppError;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateEnclosureRequest {
    pub farm_id: Uuid,
    pub code: String,
    pub name: String,
    pub unit_type_id: Uuid,
    pub production_system_id: Option<Uuid>,
    pub geometry: Option<EnclosureGeometry>,
    pub dimensions: Option<serde_json::Value>,
    pub capacity_value: Option<Decimal>,
    pub capacity_unit: Option<String>,
    pub area_m2: Option<Decimal>,
    pub volume_m3: Option<Decimal>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateEnclosureRequest {
    pub name: Option<String>,
    pub geometry: Option<EnclosureGeometry>,
    pub dimensions: Option<serde_json::Value>,
    pub capacity_value: Option<Decimal>,
    pub capacity_unit: Option<String>,
    pub area_m2: Option<Decimal>,
    pub volume_m3: Option<Decimal>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct EnclosureDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub farm_id: Uuid,
    pub code: String,
    pub name: String,
    pub unit_type_id: Uuid,
    pub production_system_id: Option<Uuid>,
    pub dimensions: serde_json::Value,
    pub capacity_value: Option<Decimal>,
    pub capacity_unit: Option<String>,
    pub area_m2: Option<Decimal>,
    pub volume_m3: Option<Decimal>,
    pub status: String,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct UnitTypeDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub habitat: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpsertUnitTypeRequest {
    pub code: String,
    pub name: String,
    pub habitat: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct ProductionSystemDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CalculateCapacityRequest {
    pub requested_addition: Decimal,
    pub parameter_version: Option<i32>,
    #[serde(default)]
    pub species_profile_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct EnclosureActiveBatchDto {
    pub batch_id: Uuid,
    pub batch_code: String,
    pub species_id: Uuid,
    pub production_profile_id: Option<Uuid>,
    pub status: String,
    pub assigned_at: DateTime<Utc>,
    pub allocated_count: Option<i32>,
    pub current_population: i32,
    pub latest_abw_g: Option<Decimal>,
    pub estimated_biomass_kg: Option<Decimal>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct EnclosureDetailDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub farm_id: Uuid,
    pub code: String,
    pub name: String,
    pub unit_type_id: Uuid,
    pub production_system_id: Option<Uuid>,
    pub dimensions: serde_json::Value,
    pub capacity_value: Option<Decimal>,
    pub capacity_unit: Option<String>,
    pub area_m2: Option<Decimal>,
    pub volume_m3: Option<Decimal>,
    pub status: String,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
    pub active_batches: Vec<EnclosureActiveBatchDto>,
    pub total_active_headcount: i64,
    pub total_active_biomass_kg: Option<Decimal>,
    pub current_occupancy: Option<Decimal>,
    pub utilization_percent: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct ActiveCohortProfileRow {
    batch_id: Uuid,
    batch_code: String,
    species_id: Uuid,
    production_profile_id: Option<Uuid>,
    status: String,
    assigned_at: DateTime<Utc>,
    allocated_count: Option<i32>,
    current_population: i32,
    latest_abw_g: Option<Decimal>,
    profile_version: Option<i32>,
    profile_parameters: Option<serde_json::Value>,
}

#[utoipa::path(
    get,
    path = "/api/v1/unit-types",
    responses((status = 200, body = [UnitTypeDto])),
    tag = "Enclosure"
)]
pub async fn list_unit_types<S: AppBackendState>(
    State(state): State<S>,
    _auth: AuthPrincipal,
) -> Result<Json<Vec<UnitTypeDto>>, ApiError> {
    let rows: Vec<UnitTypeDto> = sqlx::query_as(
        "SELECT id, code, name, habitat, description FROM unit_types ORDER BY habitat ASC, name ASC",
    )
    .fetch_all(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    get,
    path = "/api/v1/production-systems",
    responses((status = 200, body = [ProductionSystemDto])),
    tag = "Enclosure"
)]
pub async fn list_production_systems<S: AppBackendState>(
    State(state): State<S>,
    _auth: AuthPrincipal,
) -> Result<Json<Vec<ProductionSystemDto>>, ApiError> {
    let rows: Vec<ProductionSystemDto> = sqlx::query_as(
        "SELECT id, code, name, description FROM production_systems ORDER BY name ASC",
    )
    .fetch_all(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    get,
    path = "/api/v1/enclosures",
    responses((status = 200, body = [EnclosureDto])),
    tag = "Enclosure"
)]
pub async fn list_enclosures<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<EnclosureDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<EnclosureDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
               dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
               created_at, created_by, updated_at, updated_by
        FROM production_units
        WHERE organization_id = $1
        ORDER BY created_at DESC
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/enclosures",
    request_body = CreateEnclosureRequest,
    responses((status = 201, body = EnclosureDto)),
    tag = "Enclosure"
)]
pub async fn create_enclosure<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateEnclosureRequest>,
) -> Result<(axum::http::StatusCode, Json<EnclosureDto>), ApiError> {
    auth.require(Permission::FarmManage).map_err(ApiError)?;

    let (derived_area, derived_volume, dims_json) = if let Some(geom) = &req.geometry {
        let calc = compute_enclosure_geometry(geom, Utc::now())
            .map_err(|e| ApiError(AppError::Validation(e.to_string())))?;
        let dims = serde_json::to_value(geom).unwrap_or_else(|_| serde_json::json!({}));
        (
            Some(calc.value.area_m2),
            calc.value.volume_m3,
            req.dimensions.unwrap_or(dims),
        )
    } else {
        (
            req.area_m2,
            req.volume_m3,
            req.dimensions.unwrap_or_else(|| serde_json::json!({})),
        )
    };

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    enforce_org_quota(
        &mut tx,
        auth.organization_id,
        QuotaResource::ProductionUnits,
    )
    .await
    .map_err(ApiError)?;

    let row: EnclosureDto = sqlx::query_as(
        r#"
        INSERT INTO production_units (
            organization_id, farm_id, code, name, unit_type_id, production_system_id,
            dimensions, capacity_value, capacity_unit, area_m2, volume_m3, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
                  dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.farm_id)
    .bind(req.code.trim())
    .bind(req.name.trim())
    .bind(req.unit_type_id)
    .bind(req.production_system_id)
    .bind(dims_json)
    .bind(req.capacity_value)
    .bind(&req.capacity_unit)
    .bind(derived_area)
    .bind(derived_volume)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "production_units",
        row.id,
        "production_units.create",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "enclosure.created",
        "production_units",
        Some(row.id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

async fn load_active_cohorts_for_unit(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    unit_id: Uuid,
) -> Result<Vec<ActiveCohortProfileRow>, ApiError> {
    sqlx::query_as(
        r#"
        SELECT bua.batch_id,
               b.batch_code,
               b.species_id,
               b.production_profile_id,
               b.status,
               bua.assigned_at,
               bua.allocated_count,
               COALESCE(pb.quantity, b.initial_count) AS current_population,
               COALESCE(
                   (SELECT gs.average_weight_g
                    FROM growth_samples gs
                    WHERE gs.organization_id = b.organization_id AND gs.batch_id = b.id
                    ORDER BY gs.sampled_at DESC, gs.created_at DESC
                    LIMIT 1),
                   b.initial_avg_weight_g
               ) AS latest_abw_g,
               spp.version AS profile_version,
               spp.parameters AS profile_parameters
        FROM batch_unit_assignments bua
        JOIN production_batches b
          ON b.organization_id = bua.organization_id AND b.id = bua.batch_id
        LEFT JOIN population_balances pb
          ON pb.organization_id = bua.organization_id AND pb.batch_id = bua.batch_id
        LEFT JOIN species_production_profiles spp
          ON spp.id = b.production_profile_id AND spp.organization_id = b.organization_id
        WHERE bua.organization_id = $1 AND bua.unit_id = $2 AND bua.released_at IS NULL
        ORDER BY bua.assigned_at ASC
        "#,
    )
    .bind(org_id)
    .bind(unit_id)
    .fetch_all(conn)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))
}

#[utoipa::path(
    get,
    path = "/api/v1/enclosures/{id}",
    params(("id" = Uuid, Path, description = "Enclosure ID")),
    responses((status = 200, body = EnclosureDetailDto)),
    tag = "Enclosure"
)]
pub async fn get_enclosure<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<EnclosureDetailDto>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: EnclosureDto = sqlx::query_as(
        r#"
        SELECT id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
               dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
               created_at, created_by, updated_at, updated_by
        FROM production_units
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let cohorts = load_active_cohorts_for_unit(&mut tx, auth.organization_id.0, id).await?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let now = Utc::now();
    let mut total_head: i64 = 0;
    let mut bio_inputs = Vec::new();
    let mut occ_inputs = Vec::with_capacity(cohorts.len());
    let mut active_batches = Vec::with_capacity(cohorts.len());

    for c in cohorts {
        total_head += i64::from(c.current_population);
        let bio_opt = c.latest_abw_g.map(|abw| {
            let input = CohortBiomassInput {
                estimated_population: i64::from(c.current_population),
                average_body_weight_g: abw,
                sampled_at: None,
            };
            bio_inputs.push(input);
            ((Decimal::from(c.current_population) * abw) / Decimal::from(1000)).round_dp(3)
        });
        occ_inputs.push(EnclosureCohortOccupancyInput {
            population_head: i64::from(c.current_population),
            average_body_weight_g: c.latest_abw_g,
            allocated_units: None,
            profile_parameters: c.profile_parameters,
        });
        active_batches.push(EnclosureActiveBatchDto {
            batch_id: c.batch_id,
            batch_code: c.batch_code,
            species_id: c.species_id,
            production_profile_id: c.production_profile_id,
            status: c.status,
            assigned_at: c.assigned_at,
            allocated_count: c.allocated_count,
            current_population: c.current_population,
            latest_abw_g: c.latest_abw_g,
            estimated_biomass_kg: bio_opt,
        });
    }

    let total_active_biomass_kg = if bio_inputs.is_empty() {
        None
    } else {
        compute_enclosure_total_biomass_kg(&bio_inputs, None, now)
            .ok()
            .map(|r| r.value)
    };

    let spec = UnitCapacitySpec {
        capacity_value: row.capacity_value,
        capacity_unit: row.capacity_unit.clone(),
        area_m2: row.area_m2,
        volume_m3: row.volume_m3,
        target_profile_parameters: None,
        target_profile_version: None,
    };
    let (current_occupancy, utilization_percent) = match evaluate_multi_batch_enclosure_capacity(
        &spec,
        &occ_inputs,
        None,
        Some(Decimal::ZERO),
        now,
    ) {
        Ok(eval) => (
            Some(eval.evaluation.value.current_occupancy),
            Some(eval.evaluation.value.utilization_percent),
        ),
        Err(_) => (None, None),
    };

    Ok(Json(EnclosureDetailDto {
        id: row.id,
        organization_id: row.organization_id,
        farm_id: row.farm_id,
        code: row.code,
        name: row.name,
        unit_type_id: row.unit_type_id,
        production_system_id: row.production_system_id,
        dimensions: row.dimensions,
        capacity_value: row.capacity_value,
        capacity_unit: row.capacity_unit,
        area_m2: row.area_m2,
        volume_m3: row.volume_m3,
        status: row.status,
        version: row.version,
        created_at: row.created_at,
        created_by: row.created_by,
        updated_at: row.updated_at,
        updated_by: row.updated_by,
        active_batches,
        total_active_headcount: total_head,
        total_active_biomass_kg,
        current_occupancy,
        utilization_percent,
    }))
}

#[utoipa::path(
    patch,
    path = "/api/v1/enclosures/{id}",
    params(("id" = Uuid, Path, description = "Enclosure ID")),
    request_body = UpdateEnclosureRequest,
    responses((status = 200, body = EnclosureDto)),
    tag = "Enclosure"
)]
pub async fn update_enclosure<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateEnclosureRequest>,
) -> Result<Json<EnclosureDto>, ApiError> {
    auth.require(Permission::FarmManage).map_err(ApiError)?;

    let (derived_area, derived_volume, derived_dims) = if let Some(geom) = &req.geometry {
        let calc = compute_enclosure_geometry(geom, Utc::now())
            .map_err(|e| ApiError(AppError::Validation(e.to_string())))?;
        let dims = serde_json::to_value(geom).unwrap_or_else(|_| serde_json::json!({}));
        (
            Some(calc.value.area_m2),
            calc.value.volume_m3,
            req.dimensions.or(Some(dims)),
        )
    } else {
        (req.area_m2, req.volume_m3, req.dimensions)
    };

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before: EnclosureDto = sqlx::query_as(
        r#"
        SELECT id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
               dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
               created_at, created_by, updated_at, updated_by
        FROM production_units WHERE organization_id = $1 AND id = $2 FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after: EnclosureDto = sqlx::query_as(
        r#"
        UPDATE production_units
        SET name = COALESCE($3, name),
            dimensions = COALESCE($4, dimensions),
            capacity_value = COALESCE($5, capacity_value),
            capacity_unit = COALESCE($6, capacity_unit),
            area_m2 = COALESCE($7, area_m2),
            volume_m3 = COALESCE($8, volume_m3),
            status = COALESCE($9, status),
            version = version + 1,
            updated_by = $10
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
                  dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .bind(req.name.as_deref().map(str::trim))
    .bind(derived_dims)
    .bind(req.capacity_value)
    .bind(&req.capacity_unit)
    .bind(derived_area)
    .bind(derived_volume)
    .bind(&req.status)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after_val = serde_json::to_value(&after).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "production_units",
        id,
        "production_units.update",
        after_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "enclosure.updated",
        "production_units",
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
    post,
    path = "/api/v1/enclosures/{id}/calculate-capacity",
    params(("id" = Uuid, Path, description = "Enclosure ID")),
    request_body = CalculateCapacityRequest,
    responses((status = 200, body = CalculationResult<CapacityEvaluation>)),
    tag = "Enclosure"
)]
pub async fn calculate_capacity<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<CalculateCapacityRequest>,
) -> Result<Json<CalculationResult<CapacityEvaluation>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let unit_row: (Option<Decimal>, Option<String>, Option<Decimal>, Option<Decimal>) =
        sqlx::query_as(
            "SELECT capacity_value, capacity_unit, area_m2, volume_m3 FROM production_units WHERE organization_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(auth.organization_id.0)
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let (target_params, target_param_ver): (Option<serde_json::Value>, Option<i32>) =
        if let Some(profile_id) = req.species_profile_id {
            let prof_opt: Option<(i32, serde_json::Value, bool, Option<DateTime<Utc>>)> =
                sqlx::query_as(
                    r#"
                    SELECT version, parameters, is_active, valid_until
                    FROM species_production_profiles
                    WHERE organization_id = $1 AND id = $2
                    "#,
                )
                .bind(auth.organization_id.0)
                .bind(profile_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| ApiError(map_sqlx_err(e)))?;

            let Some((ver, params, is_active, valid_until)) = prof_opt else {
                return Err(ApiError(AppError::NotFound(
                    "species production profile not found".into(),
                )));
            };
            if !is_active || valid_until.is_some_and(|u| u <= Utc::now()) {
                return Err(ApiError(AppError::Validation(
                    "species production profile is inactive or expired".into(),
                )));
            }
            if let Some(req_ver) = req.parameter_version {
                if req_ver != ver {
                    return Err(ApiError(AppError::Validation(format!(
                        "requested parameter_version {req_ver} does not match profile version {ver}"
                    ))));
                }
            }
            (Some(params), Some(ver))
        } else {
            (None, req.parameter_version)
        };

    let cohorts = load_active_cohorts_for_unit(&mut tx, auth.organization_id.0, id).await?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let first_cohort_ver = cohorts.iter().find_map(|c| c.profile_version);
    let occ_inputs: Vec<EnclosureCohortOccupancyInput> = cohorts
        .into_iter()
        .map(|c| EnclosureCohortOccupancyInput {
            population_head: i64::from(c.current_population),
            average_body_weight_g: c.latest_abw_g,
            allocated_units: None,
            profile_parameters: c.profile_parameters,
        })
        .collect();

    let spec = UnitCapacitySpec {
        capacity_value: unit_row.0,
        capacity_unit: unit_row.1,
        area_m2: unit_row.2,
        volume_m3: unit_row.3,
        target_profile_parameters: target_params,
        target_profile_version: target_param_ver.or(first_cohort_ver),
    };

    let multi = evaluate_multi_batch_enclosure_capacity(
        &spec,
        &occ_inputs,
        None,
        Some(req.requested_addition),
        Utc::now(),
    )
    .map_err(|e| ApiError(AppError::Validation(e.to_string())))?;

    Ok(Json(multi.evaluation))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/unit-types",
    request_body = UpsertUnitTypeRequest,
    responses((status = 200, body = UnitTypeDto)),
    tag = "Platform Admin"
)]
pub async fn admin_upsert_unit_type<S: AppBackendState>(
    State(state): State<S>,
    _admin: PlatformAdmin,
    Json(req): Json<UpsertUnitTypeRequest>,
) -> Result<Json<UnitTypeDto>, ApiError> {
    let code = req.code.trim().to_uppercase();
    let name = req.name.trim().to_string();
    let habitat = req.habitat.trim().to_lowercase();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "unit type code and name must not be empty".into(),
        )));
    }
    if !matches!(
        habitat.as_str(),
        "water" | "land" | "cage" | "pasture" | "hive" | "other"
    ) {
        return Err(ApiError(AppError::Validation(
            "habitat must be one of water, land, cage, pasture, hive, other".into(),
        )));
    }

    let row: UnitTypeDto = sqlx::query_as(
        r#"
        INSERT INTO unit_types (code, name, habitat, description)
        VALUES ($1, $2, $3, $4)
        ON CONFLICT (code) DO UPDATE
        SET name = EXCLUDED.name,
            habitat = EXCLUDED.habitat,
            description = COALESCE(EXCLUDED.description, unit_types.description)
        RETURNING id, code, name, habitat, description
        "#,
    )
    .bind(code)
    .bind(name)
    .bind(habitat)
    .bind(&req.description)
    .fetch_one(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(row))
}

pub mod sync_applier;
pub use sync_applier::apply_sync;

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route("/api/v1/unit-types", get(list_unit_types::<S>))
        .route(
            "/api/v1/admin/unit-types",
            post(admin_upsert_unit_type::<S>),
        )
        .route(
            "/api/v1/production-systems",
            get(list_production_systems::<S>),
        )
        .route(
            "/api/v1/enclosures",
            get(list_enclosures::<S>).post(create_enclosure::<S>),
        )
        .route(
            "/api/v1/enclosures/{id}",
            get(get_enclosure::<S>).patch(update_enclosure::<S>),
        )
        .route(
            "/api/v1/enclosures/{id}/calculate-capacity",
            post(calculate_capacity::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(list_unit_types, admin_upsert_unit_type, list_production_systems, list_enclosures, create_enclosure, get_enclosure, update_enclosure, calculate_capacity),
    components(schemas(
        UnitTypeDto, UpsertUnitTypeRequest, ProductionSystemDto,
        CreateEnclosureRequest, UpdateEnclosureRequest, EnclosureDto,
        EnclosureActiveBatchDto, EnclosureDetailDto, CalculateCapacityRequest,
        EnclosureGeometry, CapacityEvaluation, CalculationResult<CapacityEvaluation>
    ))
)]
pub struct EnclosureApi;
