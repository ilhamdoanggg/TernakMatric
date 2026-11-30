use crate::{
    ensure_batch_writable_for_health, BiosecurityLogDto, HealthRecordDto, MortalityResponse,
    UpdateVaccinationStatusRequest, VaccinationScheduleDto,
};
use chrono::{DateTime, NaiveDate, Utc};
use infra_auth::{
    check_base_version, AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome,
    SyncCommand, SyncOperationType,
};
use infra_db::{map_sqlx_err, AuditLogger};
use serde::Deserialize;
use shared_kernel::AppError;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct SyncMortalityPayload {
    batch_id: Uuid,
    quantity: i32,
    occurred_at: Option<DateTime<Utc>>,
    suspected_cause: Option<String>,
    notes: Option<String>,
    idempotency_key: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct SyncHealthRecordPayload {
    batch_id: Uuid,
    observed_at: Option<DateTime<Utc>>,
    category: String,
    description: String,
    treatment_product: Option<String>,
    dosage: Option<String>,
    withdrawal_days: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct SyncVaccinationPayload {
    batch_id: Uuid,
    vaccine_name: String,
    target_disease: Option<String>,
    route: String,
    scheduled_date: NaiveDate,
    dosage: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SyncBiosecurityPayload {
    farm_id: Uuid,
    enclosure_id: Option<Uuid>,
    activity_type: String,
    performed_at: Option<DateTime<Utc>>,
    agent_used: Option<String>,
    concentration: Option<String>,
    actor_name: Option<String>,
    passed: Option<bool>,
    notes: Option<String>,
}

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    auth.require(Permission::HealthWrite)?;

    match cmd.entity_type.as_str() {
        "mortality_records" => apply_mortality(conn, auth, cmd).await,
        "health_records" => apply_health_record(conn, auth, cmd).await,
        "vaccination_schedules" => {
            apply_vaccination_schedule(conn, auth, cmd, force_overwrite_version).await
        }
        "biosecurity_logs" => apply_biosecurity_log(conn, auth, cmd).await,
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-health"),
        }),
    }
}

async fn apply_mortality(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "mortality_records is append-only; use stock_movements reversal/adjustment"
                .into(),
        });
    }

    let req: SyncMortalityPayload = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid mortality_records payload: {e}")))?;

    if req.quantity <= 0 {
        return Err(AppError::Validation(
            "mortality quantity must be > 0".into(),
        ));
    }
    ensure_batch_writable_for_health(conn, auth.organization_id.0, req.batch_id).await?;

    let current_pop_opt: Option<i32> = sqlx::query_scalar(
        "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(current_pop) = current_pop_opt else {
        return Err(AppError::NotFound(
            "batch population balance not found".into(),
        ));
    };

    let remaining = current_pop - req.quantity;
    if remaining < 0 {
        return Ok(SyncApplyOutcome::Conflict {
            conflict_type: "insufficient_balance".into(),
            message: format!(
                "mortality {} exceeds available population {}",
                req.quantity, current_pop
            ),
            server_snapshot: Some(serde_json::json!({
                "batch_id": req.batch_id,
                "available_population": current_pop,
            })),
        });
    }

    let occurred_at = req.occurred_at.unwrap_or(cmd.device_occurred_at);
    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);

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
    .bind(req.batch_id)
    .bind(-req.quantity)
    .bind(occurred_at)
    .bind(&req.suspected_cause)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    sqlx::query(
        "UPDATE population_balances SET quantity = $3, version = version + 1, updated_by = $4 WHERE organization_id = $1 AND batch_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(remaining)
    .bind(auth.user_id.0)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let (mortality_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) =
        sqlx::query_as(
            r#"
            INSERT INTO mortality_records (
                id, organization_id, batch_id, stock_movement_id, quantity, occurred_at, suspected_cause, notes, created_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            RETURNING id, created_at, created_by
            "#,
        )
        .bind(cmd.entity_id)
        .bind(auth.organization_id.0)
        .bind(req.batch_id)
        .bind(movement_id)
        .bind(req.quantity)
        .bind(occurred_at)
        .bind(&req.suspected_cause)
        .bind(&req.notes)
        .bind(auth.user_id.0)
        .fetch_one(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

    let spike_alert = crate::evaluate_and_emit_mortality_spike(
        &mut *conn,
        auth.organization_id,
        req.batch_id,
        current_pop,
        occurred_at,
    )
    .await?;

    let resp = MortalityResponse {
        id: mortality_id,
        stock_movement_id: movement_id,
        remaining_population: remaining,
        spike_alert,
        created_at,
        created_by,
    };
    let resp_val = serde_json::to_value(&resp).unwrap_or_default();

    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "mortality.recorded",
        "mortality_records",
        Some(mortality_id),
        Some(serde_json::json!({ "population": current_pop })),
        Some(serde_json::json!({ "population": remaining, "mortality": req.quantity })),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: mortality_id,
        response_payload: resp_val.clone(),
        outbox_event_type: "mortality_records.create".into(),
        outbox_payload: resp_val,
    }))
}

async fn apply_health_record(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "health_records sync only supports 'create'".into(),
        });
    }

    let req: SyncHealthRecordPayload = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid health_records payload: {e}")))?;
    ensure_batch_writable_for_health(conn, auth.organization_id.0, req.batch_id).await?;

    let observed_at = req.observed_at.unwrap_or(cmd.device_occurred_at);
    let row: HealthRecordDto = sqlx::query_as(
        r#"
        INSERT INTO health_records (
            id, organization_id, batch_id, observed_at, category, description,
            treatment_product, dosage, withdrawal_days, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, batch_id, observed_at, category, description, treatment_product, dosage, withdrawal_days,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(observed_at)
    .bind(&req.category)
    .bind(req.description.trim())
    .bind(&req.treatment_product)
    .bind(&req.dosage)
    .bind(req.withdrawal_days)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let snap = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "health_record.created",
        "health_records",
        Some(row.id),
        None,
        Some(snap.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: row.id,
        response_payload: snap.clone(),
        outbox_event_type: "health_records.create".into(),
        outbox_payload: snap,
    }))
}

async fn apply_vaccination_schedule(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: SyncVaccinationPayload =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!(
                        "invalid vaccination_schedules create payload: {e}"
                    ))
                })?;
            ensure_batch_writable_for_health(conn, auth.organization_id.0, req.batch_id).await?;

            let row: VaccinationScheduleDto = sqlx::query_as(
                r#"
                INSERT INTO vaccination_schedules (
                    id, organization_id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage, notes, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                RETURNING id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage,
                          status, completed_at, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.batch_id)
            .bind(req.vaccine_name.trim())
            .bind(&req.target_disease)
            .bind(&req.route)
            .bind(req.scheduled_date)
            .bind(&req.dosage)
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
                "vaccination.scheduled",
                "vaccination_schedules",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "vaccination_schedules.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateVaccinationStatusRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                AppError::Validation(format!("invalid vaccination_schedules update payload: {e}"))
            })?;

            #[derive(sqlx::FromRow)]
            struct VaccWithVersion {
                id: Uuid,
                batch_id: Uuid,
                vaccine_name: String,
                target_disease: Option<String>,
                route: String,
                scheduled_date: NaiveDate,
                dosage: Option<String>,
                status: String,
                completed_at: Option<DateTime<Utc>>,
                version: i32,
                created_at: DateTime<Utc>,
                created_by: Option<Uuid>,
                updated_at: DateTime<Utc>,
                updated_by: Option<Uuid>,
            }

            let row_opt: Option<VaccWithVersion> = sqlx::query_as(
                r#"
                SELECT id, batch_id, vaccine_name, target_disease, route, scheduled_date, dosage,
                       status, completed_at, version, created_at, created_by, updated_at, updated_by
                FROM vaccination_schedules
                WHERE organization_id = $1 AND id = $2
                FOR UPDATE
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let Some(v) = row_opt else {
                return Err(AppError::NotFound("vaccination schedule not found".into()));
            };

            let before_dto = VaccinationScheduleDto {
                id: v.id,
                batch_id: v.batch_id,
                vaccine_name: v.vaccine_name,
                target_disease: v.target_disease,
                route: v.route,
                scheduled_date: v.scheduled_date,
                dosage: v.dosage,
                status: v.status,
                completed_at: v.completed_at,
                created_at: v.created_at,
                created_by: v.created_by,
                updated_at: v.updated_at,
                updated_by: v.updated_by,
            };
            let before_val = serde_json::to_value(&before_dto).unwrap_or_default();

            if let Some(conflict_or_reject) = check_base_version(
                cmd.base_version,
                v.version,
                force_overwrite_version,
                before_val.clone(),
            ) {
                return Ok(conflict_or_reject);
            }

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
            .bind(cmd.entity_id)
            .bind(&req.status)
            .bind(req.completed_at)
            .bind(&req.notes)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let after_val = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "vaccination.updated",
                "vaccination_schedules",
                Some(after.id),
                Some(before_val),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "vaccination_schedules.update".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message:
                "vaccination_schedules cannot be hard-deleted via sync; update status to 'cancelled'"
                    .into(),
        }),
    }
}

async fn apply_biosecurity_log(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "biosecurity_logs sync only supports 'create'".into(),
        });
    }

    let req: SyncBiosecurityPayload = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid biosecurity_logs payload: {e}")))?;

    let performed_at = req.performed_at.unwrap_or(cmd.device_occurred_at);
    let row: BiosecurityLogDto = sqlx::query_as(
        r#"
        INSERT INTO biosecurity_logs (
            id, organization_id, farm_id, unit_id, activity_type, performed_at,
            agent_used, concentration, actor_name, passed, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING id, farm_id, unit_id, activity_type, performed_at,
                  agent_used, concentration, actor_name, passed, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.farm_id)
    .bind(req.enclosure_id)
    .bind(&req.activity_type)
    .bind(performed_at)
    .bind(&req.agent_used)
    .bind(&req.concentration)
    .bind(&req.actor_name)
    .bind(req.passed.unwrap_or(true))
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
        "biosecurity.logged",
        "biosecurity_logs",
        Some(row.id),
        None,
        Some(snap.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: row.id,
        response_payload: snap.clone(),
        outbox_event_type: "biosecurity_logs.create".into(),
        outbox_payload: snap,
    }))
}
