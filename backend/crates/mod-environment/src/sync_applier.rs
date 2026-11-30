use crate::EnvironmentReadingDto;
use chrono::{DateTime, Utc};
use infra_auth::{
    AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome, SyncCommand, SyncOperationType,
};
use infra_db::{map_sqlx_err, AuditLogger};
use rust_decimal::Decimal;
use serde::Deserialize;
use shared_kernel::AppError;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct SyncEnvironmentReadingPayload {
    enclosure_id: Uuid,
    batch_id: Option<Uuid>,
    metric_id: Uuid,
    metric_value: Decimal,
    unit: String,
    measured_at: Option<DateTime<Utc>>,
    notes: Option<String>,
}

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.entity_type != "environment_readings" {
        return Ok(SyncApplyOutcome::Rejected {
            message: format!(
                "unsupported entity_type '{}' for mod-environment",
                cmd.entity_type
            ),
        });
    }

    auth.require(Permission::EnvironmentWrite)?;

    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "environment_readings sync only supports 'create'".into(),
        });
    }

    let req: SyncEnvironmentReadingPayload = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid environment_readings payload: {e}")))?;

    if req.unit.trim().is_empty() {
        return Err(AppError::Validation("unit must not be empty".into()));
    }

    let measured_at = req.measured_at.unwrap_or(cmd.device_occurred_at);
    let row: EnvironmentReadingDto = sqlx::query_as(
        r#"
        INSERT INTO environment_readings (
            id, organization_id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'manual', $9, $10)
        RETURNING id, unit_id, batch_id, metric_id, metric_value, unit, measured_at, source, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.enclosure_id)
    .bind(req.batch_id)
    .bind(req.metric_id)
    .bind(req.metric_value)
    .bind(req.unit.trim())
    .bind(measured_at)
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let snap = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "environment_reading.recorded",
        "environment_readings",
        Some(row.id),
        None,
        Some(snap.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: row.id,
        response_payload: snap.clone(),
        outbox_event_type: "environment_readings.create".into(),
        outbox_payload: snap,
    }))
}
