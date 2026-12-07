use crate::{CreateFarmRequest, FarmDto, UpdateFarmRequest};
use infra_auth::{
    check_base_version, AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome,
    SyncCommand, SyncOperationType,
};
use infra_db::{enforce_org_quota, map_sqlx_err, AuditLogger, QuotaResource};
use shared_kernel::AppError;
use sqlx::PgConnection;

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.entity_type != "farms" {
        return Ok(SyncApplyOutcome::Rejected {
            message: format!(
                "unsupported entity_type '{}' for mod-tenant",
                cmd.entity_type
            ),
        });
    }

    auth.require(Permission::FarmManage)?;

    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateFarmRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| AppError::Validation(format!("invalid farms create payload: {e}")))?;
            if req.code.trim().is_empty() || req.name.trim().is_empty() {
                return Err(AppError::Validation(
                    "farm code and name must not be empty".into(),
                ));
            }
            enforce_org_quota(conn, auth.organization_id, QuotaResource::Farms).await?;

            let farm: FarmDto = sqlx::query_as(
                r#"
                INSERT INTO farms (id, organization_id, code, name, address, latitude, longitude, created_by)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                RETURNING id, organization_id, code, name, address, latitude, longitude, status, version,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.code.trim())
            .bind(req.name.trim())
            .bind(&req.address)
            .bind(req.latitude)
            .bind(req.longitude)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snapshot = serde_json::to_value(&farm).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "farm.created",
                "farms",
                Some(farm.id),
                None,
                Some(snapshot.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: farm.id,
                response_payload: snapshot.clone(),
                outbox_event_type: "farms.create".into(),
                outbox_payload: snapshot,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateFarmRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| AppError::Validation(format!("invalid farms update payload: {e}")))?;

            let before_opt: Option<FarmDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, code, name, address, latitude, longitude, status, version,
                       created_at, created_by, updated_at, updated_by
                FROM farms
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
                return Err(AppError::NotFound("farm not found".into()));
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

            let after: FarmDto = sqlx::query_as(
                r#"
                UPDATE farms
                SET name = COALESCE($3, name),
                    address = COALESCE($4, address),
                    latitude = COALESCE($5, latitude),
                    longitude = COALESCE($6, longitude),
                    status = COALESCE($7, status),
                    version = version + 1,
                    updated_by = $8
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, code, name, address, latitude, longitude, status, version,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.name.as_deref().map(str::trim))
            .bind(&req.address)
            .bind(req.latitude)
            .bind(req.longitude)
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
                "farm.updated",
                "farms",
                Some(after.id),
                Some(before_val),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "farms.update".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "farms cannot be hard-deleted via sync; update status to 'inactive'".into(),
        }),
    }
}
