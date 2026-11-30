use axum::extract::{Path, Query, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use infra_auth::{ApiError, AppBackendState, AuthPrincipal, Permission, PlatformAdmin};
use infra_db::{map_sqlx_err, with_user, AuditLogger, OutboxWriter};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{AppError, SpeciesCategory};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct SpeciesFilter {
    pub category: Option<SpeciesCategory>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateSpeciesRequest {
    pub category: SpeciesCategory,
    pub common_name: String,
    pub scientific_name: Option<String>,
    pub code: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SpeciesDto {
    pub id: Uuid,
    pub organization_id: Option<Uuid>,
    pub category: String,
    pub common_name: String,
    pub scientific_name: Option<String>,
    pub code: String,
    pub description: Option<String>,
    pub is_system: bool,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateGrowthStageRequest {
    pub name: String,
    pub min_weight_g: Option<Decimal>,
    pub max_weight_g: Option<Decimal>,
    pub min_age_days: Option<i32>,
    pub max_age_days: Option<i32>,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct GrowthStageDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub production_profile_id: Uuid,
    pub name: String,
    pub min_weight_g: Option<Decimal>,
    pub max_weight_g: Option<Decimal>,
    pub min_age_days: Option<i32>,
    pub max_age_days: Option<i32>,
    pub sort_order: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateProfileRequest {
    pub code: String,
    pub name: String,
    pub production_system_id: Option<Uuid>,
    pub parameters: serde_json::Value,
    pub version: Option<i32>,
    #[serde(default)]
    pub growth_stages: Option<Vec<CreateGrowthStageRequest>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SpeciesProfileDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub species_id: Uuid,
    pub code: String,
    pub name: String,
    pub production_system_id: Option<Uuid>,
    pub parameters: serde_json::Value,
    pub version: i32,
    pub is_active: bool,
    pub valid_from: DateTime<Utc>,
    pub valid_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct FeedingGuidelineQuery {
    pub growth_stage_id: Option<Uuid>,
    pub production_profile_id: Option<Uuid>,
    pub active_only: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateFeedingGuidelineRequest {
    pub growth_stage_id: Uuid,
    pub feeding_rate_value: Decimal,
    pub feeding_rate_basis: String,
    pub meals_per_day: Option<i32>,
    pub notes: Option<String>,
    pub source: Option<String>,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateFeedingGuidelineRequest {
    pub feeding_rate_value: Option<Decimal>,
    pub feeding_rate_basis: Option<String>,
    pub meals_per_day: Option<i32>,
    pub notes: Option<String>,
    pub source: Option<String>,
    pub is_active: Option<bool>,
    pub valid_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FeedingGuidelineDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub growth_stage_id: Uuid,
    pub feeding_rate_value: Decimal,
    pub feeding_rate_basis: String,
    pub meals_per_day: Option<i32>,
    pub notes: Option<String>,
    pub source: Option<String>,
    pub version: i32,
    pub is_active: bool,
    pub valid_from: DateTime<Utc>,
    pub valid_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

fn validate_growth_stage_input(stage: &CreateGrowthStageRequest) -> Result<(), AppError> {
    if stage.name.trim().is_empty() {
        return Err(AppError::Validation(
            "growth stage name must not be empty".into(),
        ));
    }
    if let Some(min_w) = stage.min_weight_g {
        if min_w < Decimal::ZERO {
            return Err(AppError::Validation("min_weight_g must be >= 0".into()));
        }
    }
    if let Some(max_w) = stage.max_weight_g {
        if max_w < Decimal::ZERO {
            return Err(AppError::Validation("max_weight_g must be >= 0".into()));
        }
    }
    if let (Some(min_w), Some(max_w)) = (stage.min_weight_g, stage.max_weight_g) {
        if max_w < min_w {
            return Err(AppError::Validation(
                "max_weight_g must be >= min_weight_g".into(),
            ));
        }
    }
    if let Some(min_a) = stage.min_age_days {
        if min_a < 0 {
            return Err(AppError::Validation("min_age_days must be >= 0".into()));
        }
    }
    if let Some(max_a) = stage.max_age_days {
        if max_a < 0 {
            return Err(AppError::Validation("max_age_days must be >= 0".into()));
        }
    }
    if let (Some(min_a), Some(max_a)) = (stage.min_age_days, stage.max_age_days) {
        if max_a < min_a {
            return Err(AppError::Validation(
                "max_age_days must be >= min_age_days".into(),
            ));
        }
    }
    Ok(())
}

fn validate_feeding_rate_basis(basis: &str) -> Result<(), AppError> {
    match basis {
        "percent_biomass"
        | "percent_body_weight"
        | "gram_per_head_day"
        | "kg_per_head_day" => Ok(()),
        other => Err(AppError::Validation(format!(
            "unsupported feeding_rate_basis '{other}'; expected percent_biomass, percent_body_weight, gram_per_head_day, or kg_per_head_day"
        ))),
    }
}

fn require_guideline_write_permission(auth: &AuthPrincipal) -> Result<(), ApiError> {
    if auth.require(Permission::SpeciesManage).is_ok()
        || auth.require(Permission::FeedingWrite).is_ok()
    {
        Ok(())
    } else {
        Err(ApiError(AppError::Forbidden(
            "missing permission species.manage or feeding.write".into(),
        )))
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/species",
    responses((status = 200, body = [SpeciesDto])),
    tag = "Species"
)]
pub async fn list_species<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(filter): Query<SpeciesFilter>,
) -> Result<Json<Vec<SpeciesDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let category_str = filter.category.map(|c| c.as_str().to_string());
    let rows: Vec<SpeciesDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, category, common_name, scientific_name, code, description,
               is_system, is_active, created_at, created_by, updated_at, updated_by
        FROM species
        WHERE (organization_id IS NULL OR organization_id = $1)
          AND ($2::text IS NULL OR category = $2)
          AND is_active = true
        ORDER BY is_system DESC, common_name ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(category_str)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/species",
    request_body = CreateSpeciesRequest,
    responses((status = 201, body = SpeciesDto)),
    tag = "Species"
)]
pub async fn create_custom_species<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateSpeciesRequest>,
) -> Result<(axum::http::StatusCode, Json<SpeciesDto>), ApiError> {
    auth.require(Permission::SpeciesManage).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: SpeciesDto = sqlx::query_as(
        r#"
        INSERT INTO species (organization_id, category, common_name, scientific_name, code, description, is_system, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, false, $7)
        RETURNING id, organization_id, category, common_name, scientific_name, code, description,
                  is_system, is_active, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.category.as_str())
    .bind(req.common_name.trim())
    .bind(&req.scientific_name)
    .bind(req.code.trim().to_uppercase())
    .bind(&req.description)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "species",
        row.id,
        "species.create",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "species.created",
        "species",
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
    path = "/api/v1/species/{id}/profiles",
    params(("id" = Uuid, Path, description = "Species ID")),
    responses((status = 200, body = [SpeciesProfileDto])),
    tag = "Species"
)]
pub async fn list_profiles<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(species_id): Path<Uuid>,
) -> Result<Json<Vec<SpeciesProfileDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<SpeciesProfileDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, species_id, code, name, production_system_id, parameters,
               version, is_active, valid_from, valid_until, created_at, created_by, updated_at, updated_by
        FROM species_production_profiles
        WHERE organization_id = $1 AND species_id = $2
        ORDER BY code ASC, version DESC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(species_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/species/{id}/profiles",
    params(("id" = Uuid, Path, description = "Species ID")),
    request_body = CreateProfileRequest,
    responses((status = 201, body = SpeciesProfileDto)),
    tag = "Species"
)]
pub async fn create_profile<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(species_id): Path<Uuid>,
    Json(req): Json<CreateProfileRequest>,
) -> Result<(axum::http::StatusCode, Json<SpeciesProfileDto>), ApiError> {
    auth.require(Permission::SpeciesManage).map_err(ApiError)?;
    if let Some(ref stages) = req.growth_stages {
        for stage in stages {
            validate_growth_stage_input(stage).map_err(ApiError)?;
        }
    }

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: SpeciesProfileDto = sqlx::query_as(
        r#"
        INSERT INTO species_production_profiles (
            organization_id, species_id, code, name, production_system_id, parameters, version, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, organization_id, species_id, code, name, production_system_id, parameters,
                  version, is_active, valid_from, valid_until, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(species_id)
    .bind(req.code.trim().to_uppercase())
    .bind(req.name.trim())
    .bind(req.production_system_id)
    .bind(&req.parameters)
    .bind(req.version.unwrap_or(1))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if let Some(stages) = &req.growth_stages {
        for stage in stages {
            sqlx::query(
                r#"
                INSERT INTO growth_stages (
                    organization_id, production_profile_id, name,
                    min_weight_g, max_weight_g, min_age_days, max_age_days, sort_order, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(row.id)
            .bind(stage.name.trim())
            .bind(stage.min_weight_g)
            .bind(stage.max_weight_g)
            .bind(stage.min_age_days)
            .bind(stage.max_age_days)
            .bind(stage.sort_order)
            .bind(auth.user_id.0)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
        }
    }

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "species_production_profiles",
        row.id,
        "species_production_profiles.create",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "species_profile.created",
        "species_production_profiles",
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
    path = "/api/v1/species/profiles/{profile_id}/growth-stages",
    params(("profile_id" = Uuid, Path, description = "Species Production Profile ID")),
    responses((status = 200, body = [GrowthStageDto])),
    tag = "Species"
)]
pub async fn list_growth_stages<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(profile_id): Path<Uuid>,
) -> Result<Json<Vec<GrowthStageDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<GrowthStageDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, production_profile_id, name, min_weight_g, max_weight_g,
               min_age_days, max_age_days, sort_order, created_at, created_by, updated_at, updated_by
        FROM growth_stages
        WHERE organization_id = $1 AND production_profile_id = $2
        ORDER BY sort_order ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(profile_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/species/profiles/{profile_id}/growth-stages",
    params(("profile_id" = Uuid, Path, description = "Species Production Profile ID")),
    request_body = CreateGrowthStageRequest,
    responses(
        (status = 201, body = GrowthStageDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Species"
)]
pub async fn create_growth_stage<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(profile_id): Path<Uuid>,
    Json(req): Json<CreateGrowthStageRequest>,
) -> Result<(axum::http::StatusCode, Json<GrowthStageDto>), ApiError> {
    auth.require(Permission::SpeciesManage).map_err(ApiError)?;
    validate_growth_stage_input(&req).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let profile_exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM species_production_profiles WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(profile_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if profile_exists.is_none() {
        return Err(ApiError(AppError::NotFound(
            "species production profile not found".into(),
        )));
    }

    let row: GrowthStageDto = sqlx::query_as(
        r#"
        INSERT INTO growth_stages (
            organization_id, production_profile_id, name,
            min_weight_g, max_weight_g, min_age_days, max_age_days, sort_order, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, organization_id, production_profile_id, name, min_weight_g, max_weight_g,
                  min_age_days, max_age_days, sort_order, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(profile_id)
    .bind(req.name.trim())
    .bind(req.min_weight_g)
    .bind(req.max_weight_g)
    .bind(req.min_age_days)
    .bind(req.max_age_days)
    .bind(req.sort_order)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "growth_stages",
        row.id,
        "growth_stages.create",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "growth_stage.created",
        "growth_stages",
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
    path = "/api/v1/feeding-guidelines",
    params(
        ("growth_stage_id" = Option<Uuid>, Query, description = "Filter by growth stage ID"),
        ("production_profile_id" = Option<Uuid>, Query, description = "Filter by species production profile ID"),
        ("active_only" = Option<bool>, Query, description = "Return only active guidelines"),
        ("limit" = Option<i64>, Query, description = "Page limit (1..200)")
    ),
    responses((status = 200, body = [FeedingGuidelineDto])),
    tag = "Species"
)]
pub async fn list_feeding_guidelines<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<FeedingGuidelineQuery>,
) -> Result<Json<Vec<FeedingGuidelineDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<FeedingGuidelineDto> = sqlx::query_as(
        r#"
        SELECT fg.id, fg.organization_id, fg.growth_stage_id, fg.feeding_rate_value,
               fg.feeding_rate_basis, fg.meals_per_day, fg.notes, fg.source,
               fg.version, fg.is_active, fg.valid_from, fg.valid_until,
               fg.created_at, fg.created_by, fg.updated_at, fg.updated_by
        FROM feeding_guidelines fg
        JOIN growth_stages gs
          ON gs.id = fg.growth_stage_id AND gs.organization_id = fg.organization_id
        WHERE fg.organization_id = $1
          AND ($2::uuid IS NULL OR fg.growth_stage_id = $2)
          AND ($3::uuid IS NULL OR gs.production_profile_id = $3)
          AND ($4::bool IS NULL OR $4 = false OR fg.is_active = true)
        ORDER BY gs.sort_order ASC, fg.version DESC, fg.created_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.growth_stage_id)
    .bind(query.production_profile_id)
    .bind(query.active_only)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/feeding-guidelines",
    request_body = CreateFeedingGuidelineRequest,
    responses(
        (status = 201, body = FeedingGuidelineDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Species"
)]
pub async fn create_feeding_guideline<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateFeedingGuidelineRequest>,
) -> Result<(axum::http::StatusCode, Json<FeedingGuidelineDto>), ApiError> {
    require_guideline_write_permission(&auth)?;

    let clean_basis = req.feeding_rate_basis.trim();
    validate_feeding_rate_basis(clean_basis).map_err(ApiError)?;
    if req.feeding_rate_value < Decimal::ZERO {
        return Err(ApiError(AppError::Validation(
            "feeding_rate_value must be >= 0".into(),
        )));
    }
    if let Some(meals) = req.meals_per_day {
        if meals <= 0 {
            return Err(ApiError(AppError::Validation(
                "meals_per_day must be > 0".into(),
            )));
        }
    }
    let effective_from = req.valid_from.unwrap_or_else(Utc::now);
    if let Some(until) = req.valid_until {
        if until <= effective_from {
            return Err(ApiError(AppError::Validation(
                "valid_until must be strictly after valid_from".into(),
            )));
        }
    }

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let stage_exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM growth_stages WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(req.growth_stage_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if stage_exists.is_none() {
        return Err(ApiError(AppError::NotFound(
            "growth stage not found".into(),
        )));
    }

    let row: FeedingGuidelineDto = sqlx::query_as(
        r#"
        INSERT INTO feeding_guidelines (
            organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
            meals_per_day, notes, source, valid_from, valid_until, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
                  meals_per_day, notes, source, version, is_active, valid_from, valid_until,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.growth_stage_id)
    .bind(req.feeding_rate_value)
    .bind(clean_basis)
    .bind(req.meals_per_day)
    .bind(&req.notes)
    .bind(&req.source)
    .bind(effective_from)
    .bind(req.valid_until)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feeding_guidelines",
        row.id,
        "feeding_guidelines.create",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feeding_guideline.created",
        "feeding_guidelines",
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
    path = "/api/v1/feeding-guidelines/{id}",
    params(("id" = Uuid, Path, description = "Feeding Guideline ID")),
    request_body = UpdateFeedingGuidelineRequest,
    responses(
        (status = 200, body = FeedingGuidelineDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Species"
)]
pub async fn update_feeding_guideline<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateFeedingGuidelineRequest>,
) -> Result<Json<FeedingGuidelineDto>, ApiError> {
    require_guideline_write_permission(&auth)?;

    let clean_basis = req.feeding_rate_basis.as_deref().map(str::trim);
    if let Some(basis) = clean_basis {
        validate_feeding_rate_basis(basis).map_err(ApiError)?;
    }
    if let Some(val) = req.feeding_rate_value {
        if val < Decimal::ZERO {
            return Err(ApiError(AppError::Validation(
                "feeding_rate_value must be >= 0".into(),
            )));
        }
    }
    if let Some(meals) = req.meals_per_day {
        if meals <= 0 {
            return Err(ApiError(AppError::Validation(
                "meals_per_day must be > 0".into(),
            )));
        }
    }

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before_opt: Option<FeedingGuidelineDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
               meals_per_day, notes, source, version, is_active, valid_from, valid_until,
               created_at, created_by, updated_at, updated_by
        FROM feeding_guidelines
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(before) = before_opt else {
        return Err(ApiError(AppError::NotFound(
            "feeding guideline not found".into(),
        )));
    };

    if let Some(until) = req.valid_until {
        if until <= before.valid_from {
            return Err(ApiError(AppError::Validation(
                "valid_until must be strictly after valid_from".into(),
            )));
        }
    }

    let after: FeedingGuidelineDto = sqlx::query_as(
        r#"
        UPDATE feeding_guidelines
        SET feeding_rate_value = COALESCE($3, feeding_rate_value),
            feeding_rate_basis = COALESCE($4, feeding_rate_basis),
            meals_per_day = COALESCE($5, meals_per_day),
            notes = COALESCE($6, notes),
            source = COALESCE($7, source),
            is_active = COALESCE($8, is_active),
            valid_until = COALESCE($9, valid_until),
            version = version + 1,
            updated_by = $10
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
                  meals_per_day, notes, source, version, is_active, valid_from, valid_until,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .bind(req.feeding_rate_value)
    .bind(clean_basis)
    .bind(req.meals_per_day)
    .bind(&req.notes)
    .bind(&req.source)
    .bind(req.is_active)
    .bind(req.valid_until)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after_val = serde_json::to_value(&after).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feeding_guidelines",
        id,
        "feeding_guidelines.update",
        after_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feeding_guideline.updated",
        "feeding_guidelines",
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
    delete,
    path = "/api/v1/feeding-guidelines/{id}",
    params(("id" = Uuid, Path, description = "Feeding Guideline ID")),
    responses(
        (status = 204, description = "Feeding guideline deleted"),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Species"
)]
pub async fn delete_feeding_guideline<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
) -> Result<axum::http::StatusCode, ApiError> {
    require_guideline_write_permission(&auth)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before_opt: Option<FeedingGuidelineDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
               meals_per_day, notes, source, version, is_active, valid_from, valid_until,
               created_at, created_by, updated_at, updated_by
        FROM feeding_guidelines
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(before) = before_opt else {
        return Err(ApiError(AppError::NotFound(
            "feeding guideline not found".into(),
        )));
    };

    sqlx::query("DELETE FROM feeding_guidelines WHERE organization_id = $1 AND id = $2")
        .bind(auth.organization_id.0)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let before_val = serde_json::to_value(&before).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feeding_guidelines",
        id,
        "feeding_guidelines.delete",
        before_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feeding_guideline.deleted",
        "feeding_guidelines",
        Some(id),
        Some(before_val),
        None,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/species",
    request_body = CreateSpeciesRequest,
    responses((status = 201, body = SpeciesDto)),
    tag = "Platform Admin"
)]
pub async fn admin_create_system_species<S: AppBackendState>(
    State(state): State<S>,
    admin: PlatformAdmin,
    Json(req): Json<CreateSpeciesRequest>,
) -> Result<(axum::http::StatusCode, Json<SpeciesDto>), ApiError> {
    if req.common_name.trim().is_empty() || req.code.trim().is_empty() {
        return Err(ApiError(AppError::Validation(
            "species common_name and code must not be empty".into(),
        )));
    }
    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_user(&mut *tx, admin.user_id)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row: SpeciesDto = sqlx::query_as(
        r#"
        INSERT INTO species (organization_id, category, common_name, scientific_name, code, description, is_system, created_by)
        VALUES (NULL, $1, $2, $3, $4, $5, true, $6)
        RETURNING id, organization_id, category, common_name, scientific_name, code, description,
                  is_system, is_active, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(req.category.as_str())
    .bind(req.common_name.trim())
    .bind(&req.scientific_name)
    .bind(req.code.trim().to_uppercase())
    .bind(&req.description)
    .bind(admin.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

pub mod sync_applier;
pub use sync_applier::apply_sync;

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/species",
            get(list_species::<S>).post(create_custom_species::<S>),
        )
        .route(
            "/api/v1/admin/species",
            post(admin_create_system_species::<S>),
        )
        .route(
            "/api/v1/species/{id}/profiles",
            get(list_profiles::<S>).post(create_profile::<S>),
        )
        .route(
            "/api/v1/species/profiles/{profile_id}/growth-stages",
            get(list_growth_stages::<S>).post(create_growth_stage::<S>),
        )
        .route(
            "/api/v1/feeding-guidelines",
            get(list_feeding_guidelines::<S>).post(create_feeding_guideline::<S>),
        )
        .route(
            "/api/v1/feeding-guidelines/{id}",
            patch(update_feeding_guideline::<S>).delete(delete_feeding_guideline::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_species,
        create_custom_species,
        admin_create_system_species,
        list_profiles,
        create_profile,
        list_growth_stages,
        create_growth_stage,
        list_feeding_guidelines,
        create_feeding_guideline,
        update_feeding_guideline,
        delete_feeding_guideline
    ),
    components(schemas(
        CreateSpeciesRequest,
        SpeciesDto,
        CreateGrowthStageRequest,
        GrowthStageDto,
        CreateProfileRequest,
        SpeciesProfileDto,
        CreateFeedingGuidelineRequest,
        UpdateFeedingGuidelineRequest,
        FeedingGuidelineDto,
        ErrorEnvelope
    ))
)]
pub struct SpeciesApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_feeding_rate_basis_and_growth_stage_validation() {
        for basis in [
            "percent_biomass",
            "percent_body_weight",
            "gram_per_head_day",
            "kg_per_head_day",
        ] {
            assert!(validate_feeding_rate_basis(basis).is_ok());
        }
        assert!(matches!(
            validate_feeding_rate_basis("arbitrary_unit"),
            Err(AppError::Validation(_))
        ));

        let valid_stage = CreateGrowthStageRequest {
            name: "Grower".into(),
            min_weight_g: Some(Decimal::from(50)),
            max_weight_g: Some(Decimal::from(250)),
            min_age_days: Some(15),
            max_age_days: Some(45),
            sort_order: 2,
        };
        assert!(validate_growth_stage_input(&valid_stage).is_ok());

        let inverted_weight_stage = CreateGrowthStageRequest {
            name: "Invalid".into(),
            min_weight_g: Some(Decimal::from(300)),
            max_weight_g: Some(Decimal::from(100)),
            min_age_days: None,
            max_age_days: None,
            sort_order: 1,
        };
        assert!(matches!(
            validate_growth_stage_input(&inverted_weight_stage),
            Err(AppError::Validation(_))
        ));
    }
}
