use crate::{CreateEnclosureRequest, EnclosureDto, UpdateEnclosureRequest};
use chrono::Utc;
use infra_auth::{
    check_base_version, AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome,
    SyncCommand, SyncOperationType,
};
use infra_db::{enforce_org_quota, map_sqlx_err, AuditLogger, QuotaResource};
use mod_calculation::compute_enclosure_geometry;
use shared_kernel::AppError;
use sqlx::PgConnection;

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.entity_type != "production_units" {
        return Ok(SyncApplyOutcome::Rejected {
            message: format!(
                "unsupported entity_type '{}' for mod-enclosure",
                cmd.entity_type
            ),
        });
    }

    auth.require(Permission::FarmManage)?;

    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateEnclosureRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid production_units create payload: {e}"))
                })?;

            if req.code.trim().is_empty() || req.name.trim().is_empty() {
                return Err(AppError::Validation(
                    "enclosure code and name must not be empty".into(),
                ));
            }

            enforce_org_quota(conn, auth.organization_id, QuotaResource::ProductionUnits).await?;

            let (derived_area, derived_volume, dims_json) = if let Some(geom) = &req.geometry {
                let calc = compute_enclosure_geometry(geom, Utc::now())
                    .map_err(|e| AppError::Validation(e.to_string()))?;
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

            let row: EnclosureDto = sqlx::query_as(
                r#"
                INSERT INTO production_units (
                    id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
                    dimensions, capacity_value, capacity_unit, area_m2, volume_m3, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
                RETURNING id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
                          dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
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
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "enclosure.created",
                "production_units",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "production_units.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateEnclosureRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid production_units update payload: {e}"))
                })?;

            let before_opt: Option<EnclosureDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
                       dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
                       created_at, created_by, updated_at, updated_by
                FROM production_units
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
                return Err(AppError::NotFound("enclosure not found".into()));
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

            let after: EnclosureDto = sqlx::query_as(
                r#"
                UPDATE production_units
                SET name = COALESCE($3, name),
                    capacity_value = COALESCE($4, capacity_value),
                    capacity_unit = COALESCE($5, capacity_unit),
                    status = COALESCE($6, status),
                    version = version + 1,
                    updated_by = $7
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, farm_id, code, name, unit_type_id, production_system_id,
                          dimensions, capacity_value, capacity_unit, area_m2, volume_m3, status, version,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.name.as_deref().map(str::trim))
            .bind(req.capacity_value)
            .bind(&req.capacity_unit)
            .bind(&req.status)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let after_val = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "enclosure.updated",
                "production_units",
                Some(after.id),
                Some(before_val),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "production_units.update".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message:
                "production_units cannot be hard-deleted via sync; update status to 'inactive'"
                    .into(),
        }),
    }
}
