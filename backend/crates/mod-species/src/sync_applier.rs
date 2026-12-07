use crate::{
    validate_feeding_rate_basis, validate_growth_stage_input, CreateFeedingGuidelineRequest,
    CreateGrowthStageRequest, CreateProfileRequest, CreateSpeciesRequest, FeedingGuidelineDto,
    GrowthStageDto, SpeciesDto, SpeciesProfileDto, UpdateFeedingGuidelineRequest,
};
use chrono::{DateTime, Utc};
use infra_auth::{
    check_base_version, AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome,
    SyncCommand, SyncOperationType,
};
use infra_db::{map_sqlx_err, AuditLogger};
use rust_decimal::Decimal;
use serde::Deserialize;
use shared_kernel::AppError;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct SyncUpdateSpeciesPayload {
    common_name: Option<String>,
    scientific_name: Option<String>,
    description: Option<String>,
    is_active: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct SyncCreateProfilePayload {
    species_id: Uuid,
    #[serde(flatten)]
    profile: CreateProfileRequest,
}

#[derive(Debug, Deserialize)]
struct SyncUpdateProfilePayload {
    name: Option<String>,
    parameters: Option<serde_json::Value>,
    is_active: Option<bool>,
    valid_until: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
struct SyncCreateGrowthStagePayload {
    production_profile_id: Uuid,
    #[serde(flatten)]
    stage: CreateGrowthStageRequest,
}

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.entity_type.as_str() {
        "species" => {
            auth.require(Permission::SpeciesManage)?;
            apply_species(conn, auth, cmd).await
        }
        "species_production_profiles" => {
            auth.require(Permission::SpeciesManage)?;
            apply_profile(conn, auth, cmd, force_overwrite_version).await
        }
        "growth_stages" => {
            auth.require(Permission::SpeciesManage)?;
            apply_growth_stage(conn, auth, cmd).await
        }
        "feeding_guidelines" => {
            if auth.require(Permission::SpeciesManage).is_err()
                && auth.require(Permission::FeedingWrite).is_err()
            {
                return Err(AppError::Forbidden(
                    "missing permission species.manage or feeding.write".into(),
                ));
            }
            apply_feeding_guideline(conn, auth, cmd, force_overwrite_version).await
        }
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-species"),
        }),
    }
}

async fn apply_species(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateSpeciesRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid species create payload: {e}"))
                })?;
            if req.code.trim().is_empty() || req.common_name.trim().is_empty() {
                return Err(AppError::Validation(
                    "species code and common_name must not be empty".into(),
                ));
            }
            let row: SpeciesDto = sqlx::query_as(
                r#"
                INSERT INTO species (
                    id, organization_id, category, common_name, scientific_name, code, description, is_system, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, false, $8)
                RETURNING id, organization_id, category, common_name, scientific_name, code, description,
                          is_system, is_active, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.category.as_str())
            .bind(req.common_name.trim())
            .bind(&req.scientific_name)
            .bind(req.code.trim().to_uppercase())
            .bind(&req.description)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "species.created",
                "species",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "species.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: SyncUpdateSpeciesPayload = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid species update payload: {e}"))
                })?;

            let before_opt: Option<SpeciesDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, category, common_name, scientific_name, code, description,
                       is_system, is_active, created_at, created_by, updated_at, updated_by
                FROM species
                WHERE organization_id = $1 AND id = $2 AND is_system = false
                FOR UPDATE
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let Some(before) = before_opt else {
                return Err(AppError::NotFound("custom tenant species not found".into()));
            };

            let after: SpeciesDto = sqlx::query_as(
                r#"
                UPDATE species
                SET common_name = COALESCE($3, common_name),
                    scientific_name = COALESCE($4, scientific_name),
                    description = COALESCE($5, description),
                    is_active = COALESCE($6, is_active),
                    updated_by = $7
                WHERE organization_id = $1 AND id = $2 AND is_system = false
                RETURNING id, organization_id, category, common_name, scientific_name, code, description,
                          is_system, is_active, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.common_name.as_deref().map(str::trim))
            .bind(&req.scientific_name)
            .bind(&req.description)
            .bind(req.is_active)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "species.updated",
                "species",
                Some(after.id),
                Some(serde_json::to_value(&before).unwrap_or_default()),
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: snap.clone(),
                outbox_event_type: "species.update".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "species cannot be hard-deleted via sync; set is_active = false".into(),
        }),
    }
}

async fn apply_profile(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: SyncCreateProfilePayload = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!(
                        "invalid species_production_profiles create payload: {e}"
                    ))
                })?;

            if let Some(ref stages) = req.profile.growth_stages {
                for stage in stages {
                    validate_growth_stage_input(stage)?;
                }
            }

            let row: SpeciesProfileDto = sqlx::query_as(
                r#"
                INSERT INTO species_production_profiles (
                    id, organization_id, species_id, code, name, production_system_id, parameters, version, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                RETURNING id, organization_id, species_id, code, name, production_system_id, parameters,
                          version, is_active, valid_from, valid_until, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.species_id)
            .bind(req.profile.code.trim().to_uppercase())
            .bind(req.profile.name.trim())
            .bind(req.profile.production_system_id)
            .bind(&req.profile.parameters)
            .bind(req.profile.version.unwrap_or(1))
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            if let Some(stages) = &req.profile.growth_stages {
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
                    .execute(&mut *conn)
                    .await
                    .map_err(map_sqlx_err)?;
                }
            }

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "species_profile.created",
                "species_production_profiles",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "species_production_profiles.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: SyncUpdateProfilePayload = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!(
                        "invalid species_production_profiles update payload: {e}"
                    ))
                })?;

            let before_opt: Option<SpeciesProfileDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, species_id, code, name, production_system_id, parameters,
                       version, is_active, valid_from, valid_until, created_at, created_by, updated_at, updated_by
                FROM species_production_profiles
                WHERE organization_id = $1 AND id = $2
                FOR UPDATE
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let Some(before) = before_opt else {
                return Err(AppError::NotFound(
                    "species production profile not found".into(),
                ));
            };

            let before_val = serde_json::to_value(&before).unwrap_or_default();
            if let Some(conflict_or_reject) = check_base_version(
                cmd.base_version,
                before.version,
                force_overwrite_version,
                before_val.clone(),
            ) {
                return Ok(conflict_or_reject);
            }

            if let Some(until) = req.valid_until {
                if until <= before.valid_from {
                    return Err(AppError::Validation(
                        "valid_until must be strictly after valid_from".into(),
                    ));
                }
            }

            let after: SpeciesProfileDto = sqlx::query_as(
                r#"
                UPDATE species_production_profiles
                SET name = COALESCE($3, name),
                    parameters = COALESCE($4, parameters),
                    is_active = COALESCE($5, is_active),
                    valid_until = COALESCE($6, valid_until),
                    updated_by = $7
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, species_id, code, name, production_system_id, parameters,
                          version, is_active, valid_from, valid_until, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.name.as_deref().map(str::trim))
            .bind(&req.parameters)
            .bind(req.is_active)
            .bind(req.valid_until)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "species_profile.updated",
                "species_production_profiles",
                Some(after.id),
                Some(before_val),
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: snap.clone(),
                outbox_event_type: "species_production_profiles.update".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message:
                "species_production_profiles cannot be hard-deleted via sync; publish a new version or deactivate".into(),
        }),
    }
}

async fn apply_growth_stage(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: SyncCreateGrowthStagePayload = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid growth_stages create payload: {e}"))
                })?;
            validate_growth_stage_input(&req.stage)?;

            let row: GrowthStageDto = sqlx::query_as(
                r#"
                INSERT INTO growth_stages (
                    id, organization_id, production_profile_id, name,
                    min_weight_g, max_weight_g, min_age_days, max_age_days, sort_order, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                RETURNING id, organization_id, production_profile_id, name, min_weight_g, max_weight_g,
                          min_age_days, max_age_days, sort_order, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.production_profile_id)
            .bind(req.stage.name.trim())
            .bind(req.stage.min_weight_g)
            .bind(req.stage.max_weight_g)
            .bind(req.stage.min_age_days)
            .bind(req.stage.max_age_days)
            .bind(req.stage.sort_order)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "growth_stage.created",
                "growth_stages",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "growth_stages.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: CreateGrowthStageRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid growth_stages update payload: {e}"))
                })?;
            validate_growth_stage_input(&req)?;

            let before_opt: Option<GrowthStageDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, production_profile_id, name, min_weight_g, max_weight_g,
                       min_age_days, max_age_days, sort_order, created_at, created_by, updated_at, updated_by
                FROM growth_stages
                WHERE organization_id = $1 AND id = $2
                FOR UPDATE
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let Some(before) = before_opt else {
                return Err(AppError::NotFound("growth stage not found".into()));
            };

            let after: GrowthStageDto = sqlx::query_as(
                r#"
                UPDATE growth_stages
                SET name = $3,
                    min_weight_g = $4,
                    max_weight_g = $5,
                    min_age_days = $6,
                    max_age_days = $7,
                    sort_order = $8,
                    updated_by = $9
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, production_profile_id, name, min_weight_g, max_weight_g,
                          min_age_days, max_age_days, sort_order, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.name.trim())
            .bind(req.min_weight_g)
            .bind(req.max_weight_g)
            .bind(req.min_age_days)
            .bind(req.max_age_days)
            .bind(req.sort_order)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "growth_stage.updated",
                "growth_stages",
                Some(after.id),
                Some(serde_json::to_value(&before).unwrap_or_default()),
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: snap.clone(),
                outbox_event_type: "growth_stages.update".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "growth_stages cannot be hard-deleted via sync".into(),
        }),
    }
}

async fn apply_feeding_guideline(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateFeedingGuidelineRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid feeding_guidelines create payload: {e}"))
                })?;

            let clean_basis = req.feeding_rate_basis.trim();
            validate_feeding_rate_basis(clean_basis)?;
            if req.feeding_rate_value < Decimal::ZERO {
                return Err(AppError::Validation(
                    "feeding_rate_value must be >= 0".into(),
                ));
            }
            if let Some(meals) = req.meals_per_day {
                if meals <= 0 {
                    return Err(AppError::Validation("meals_per_day must be > 0".into()));
                }
            }
            let effective_from = req.valid_from.unwrap_or(cmd.device_occurred_at);
            if let Some(until) = req.valid_until {
                if until <= effective_from {
                    return Err(AppError::Validation(
                        "valid_until must be strictly after valid_from".into(),
                    ));
                }
            }

            let row: FeedingGuidelineDto = sqlx::query_as(
                r#"
                INSERT INTO feeding_guidelines (
                    id, organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
                    meals_per_day, notes, source, valid_from, valid_until, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                RETURNING id, organization_id, growth_stage_id, feeding_rate_value, feeding_rate_basis,
                          meals_per_day, notes, source, version, is_active, valid_from, valid_until,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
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
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "feeding_guideline.created",
                "feeding_guidelines",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "feeding_guidelines.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateFeedingGuidelineRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid feeding_guidelines update payload: {e}"))
                })?;

            let clean_basis = req.feeding_rate_basis.as_deref().map(str::trim);
            if let Some(basis) = clean_basis {
                validate_feeding_rate_basis(basis)?;
            }
            if let Some(val) = req.feeding_rate_value {
                if val < Decimal::ZERO {
                    return Err(AppError::Validation(
                        "feeding_rate_value must be >= 0".into(),
                    ));
                }
            }
            if let Some(meals) = req.meals_per_day {
                if meals <= 0 {
                    return Err(AppError::Validation("meals_per_day must be > 0".into()));
                }
            }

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
            .bind(cmd.entity_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let Some(before) = before_opt else {
                return Err(AppError::NotFound("feeding guideline not found".into()));
            };

            let before_val = serde_json::to_value(&before).unwrap_or_default();
            if let Some(conflict_or_reject) = check_base_version(
                cmd.base_version,
                before.version,
                force_overwrite_version,
                before_val.clone(),
            ) {
                return Ok(conflict_or_reject);
            }

            if let Some(until) = req.valid_until {
                if until <= before.valid_from {
                    return Err(AppError::Validation(
                        "valid_until must be strictly after valid_from".into(),
                    ));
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
            .bind(cmd.entity_id)
            .bind(req.feeding_rate_value)
            .bind(clean_basis)
            .bind(req.meals_per_day)
            .bind(&req.notes)
            .bind(&req.source)
            .bind(req.is_active)
            .bind(req.valid_until)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "feeding_guideline.updated",
                "feeding_guidelines",
                Some(after.id),
                Some(before_val),
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: snap.clone(),
                outbox_event_type: "feeding_guidelines.update".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Delete => {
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
            .bind(cmd.entity_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let Some(before) = before_opt else {
                return Err(AppError::NotFound("feeding guideline not found".into()));
            };
            let before_val = serde_json::to_value(&before).unwrap_or_default();

            sqlx::query("DELETE FROM feeding_guidelines WHERE organization_id = $1 AND id = $2")
                .bind(auth.organization_id.0)
                .bind(cmd.entity_id)
                .execute(&mut *conn)
                .await
                .map_err(map_sqlx_err)?;

            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "feeding_guideline.deleted",
                "feeding_guidelines",
                Some(cmd.entity_id),
                Some(before_val.clone()),
                None,
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: cmd.entity_id,
                response_payload: before_val.clone(),
                outbox_event_type: "feeding_guidelines.delete".into(),
                outbox_payload: before_val,
            }))
        }
    }
}
