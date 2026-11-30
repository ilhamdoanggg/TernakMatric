use crate::{
    ensure_batch_writable, ensure_enclosure_biosecurity_ready, ensure_withdrawal_cleared,
    evaluate_enclosure_capacity_for_batch, resolve_transfer_timestamp,
    sync_tag_change_to_stock_movements, validate_batch_status_transition,
    validate_individual_tag_sex, validate_individual_tag_status,
    validate_transferable_batch_status, BatchDto, BatchUnitAssignmentDto, CreateBatchRequest,
    GrowthSampleDto, IndividualTagDto, ProductionOutputDto, UpdateBatchRequest,
};
use chrono::{DateTime, NaiveDate, Utc};
use infra_auth::{
    check_base_version, AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome,
    SyncCommand, SyncOperationType,
};
use infra_db::{map_sqlx_err, AuditLogger};
use mod_calculation::compute_abw_g;
use rust_decimal::Decimal;
use serde::Deserialize;
use shared_kernel::{AppError, MovementType, OutputType};
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct SyncBatchTransferPayload {
    batch_id: Uuid,
    to_enclosure_id: Uuid,
    transferred_at: Option<DateTime<Utc>>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SyncStockMovementPayload {
    batch_id: Uuid,
    movement_type: MovementType,
    quantity_delta: i32,
    occurred_at: Option<DateTime<Utc>>,
    reason: Option<String>,
    idempotency_key: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct SyncGrowthSamplePayload {
    batch_id: Uuid,
    sampled_at: Option<DateTime<Utc>>,
    sample_count: i32,
    total_sample_weight_g: Decimal,
    average_length_cm: Option<Decimal>,
    method: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SyncOutputPayload {
    batch_id: Uuid,
    output_type: OutputType,
    quantity: Decimal,
    unit: String,
    headcount_removed: Option<i32>,
    average_weight_g: Option<Decimal>,
    grade: Option<String>,
    occurred_at: Option<DateTime<Utc>>,
    notes: Option<String>,
    idempotency_key: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
struct SyncCreateTagPayload {
    batch_id: Uuid,
    tag_code: String,
    tag_type: Option<String>,
    sex: Option<String>,
    birth_date: Option<NaiveDate>,
    sire_tag_id: Option<Uuid>,
    dam_tag_id: Option<Uuid>,
    initial_weight_g: Option<Decimal>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SyncUpdateTagPayload {
    status: Option<String>,
    notes: Option<String>,
}

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    auth.require(Permission::ProductionWrite)?;

    match cmd.entity_type.as_str() {
        "production_batches" => {
            apply_production_batch(conn, auth, cmd, force_overwrite_version).await
        }
        "batch_unit_assignments" => apply_batch_transfer(conn, auth, cmd).await,
        "stock_movements" => apply_stock_movement(conn, auth, cmd).await,
        "growth_samples" => apply_growth_sample(conn, auth, cmd).await,
        "production_outputs" => apply_production_output(conn, auth, cmd).await,
        "individual_tags" => apply_individual_tag(conn, auth, cmd, force_overwrite_version).await,
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-production"),
        }),
    }
}

async fn ensure_batch_operational(
    conn: &mut PgConnection,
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
    validate_transferable_batch_status(&status)
}

async fn apply_production_batch(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateBatchRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid production_batches create payload: {e}"))
                })?;
            if req.initial_count <= 0 {
                return Err(AppError::Validation("initial_count must be > 0".into()));
            }

            ensure_enclosure_biosecurity_ready(conn, auth.organization_id.0, req.enclosure_id)
                .await?;
            evaluate_enclosure_capacity_for_batch(
                conn,
                auth.organization_id.0,
                req.enclosure_id,
                i64::from(req.initial_count),
                req.initial_avg_weight_g,
                req.production_profile_id,
                cmd.device_occurred_at,
                "enclosure not found",
                "only active enclosures can host new batches",
            )
            .await?;

            let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);

            let batch: BatchDto = sqlx::query_as(
                r#"
                INSERT INTO production_batches (
                    id, organization_id, batch_code, species_id, production_profile_id,
                    start_date, target_end_date, initial_count, initial_avg_weight_g, status, notes, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'active', $10, $11)
                RETURNING id, organization_id, batch_code, species_id, production_profile_id,
                          start_date, target_end_date, initial_count, initial_avg_weight_g, status, notes, version,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.batch_code.trim())
            .bind(req.species_id)
            .bind(req.production_profile_id)
            .bind(req.start_date)
            .bind(req.target_end_date)
            .bind(req.initial_count)
            .bind(req.initial_avg_weight_g)
            .bind(&req.notes)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            sqlx::query(
                r#"
                INSERT INTO batch_unit_assignments (organization_id, batch_id, unit_id, assigned_at, allocated_count, created_by)
                VALUES ($1, $2, $3, $4, $5, $6)
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(batch.id)
            .bind(req.enclosure_id)
            .bind(cmd.device_occurred_at)
            .bind(req.initial_count)
            .bind(auth.user_id.0)
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            sqlx::query(
                r#"
                INSERT INTO stock_movements (
                    organization_id, batch_id, movement_type, quantity_delta, occurred_at, idempotency_key, created_by
                )
                VALUES ($1, $2, 'initial_stock', $3, $4, $5, $6)
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(batch.id)
            .bind(req.initial_count)
            .bind(cmd.device_occurred_at)
            .bind(idem_key)
            .bind(auth.user_id.0)
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            sqlx::query(
                "INSERT INTO population_balances (organization_id, batch_id, quantity, updated_by) VALUES ($1, $2, $3, $4)",
            )
            .bind(auth.organization_id.0)
            .bind(batch.id)
            .bind(req.initial_count)
            .bind(auth.user_id.0)
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&batch).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "batch.created",
                "production_batches",
                Some(batch.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: batch.id,
                response_payload: snap.clone(),
                outbox_event_type: "production_batches.created".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateBatchRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid production_batches update payload: {e}"))
                })?;

            let before_opt: Option<BatchDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, batch_code, species_id, production_profile_id,
                       start_date, target_end_date, initial_count, initial_avg_weight_g, status, notes, version,
                       created_at, created_by, updated_at, updated_by
                FROM production_batches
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
                return Err(AppError::NotFound("batch not found".into()));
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

            let clean_status = req.status.as_deref().map(str::trim);
            if let Some(next_status) = clean_status {
                validate_batch_status_transition(&before.status, next_status)?;
            }

            let after: BatchDto = sqlx::query_as(
                r#"
                UPDATE production_batches
                SET target_end_date = COALESCE($3, target_end_date),
                    status = COALESCE($4, status),
                    notes = COALESCE($5, notes),
                    version = version + 1,
                    updated_by = $6
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, batch_code, species_id, production_profile_id,
                          start_date, target_end_date, initial_count, initial_avg_weight_g, status, notes, version,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.target_end_date)
            .bind(clean_status)
            .bind(&req.notes)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            if matches!(after.status.as_str(), "completed" | "cancelled") {
                sqlx::query(
                    "UPDATE batch_unit_assignments SET released_at = $3, updated_by = $4 WHERE organization_id = $1 AND batch_id = $2 AND released_at IS NULL",
                )
                .bind(auth.organization_id.0)
                .bind(after.id)
                .bind(cmd.device_occurred_at)
                .bind(auth.user_id.0)
                .execute(&mut *conn)
                .await
                .map_err(map_sqlx_err)?;
            }

            let after_val = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "batch.updated",
                "production_batches",
                Some(after.id),
                Some(before_val),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "production_batches.update".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message:
                "production_batches cannot be hard-deleted via sync; update status to 'cancelled'"
                    .into(),
        }),
    }
}

async fn apply_batch_transfer(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "batch_unit_assignments sync only supports 'create' transfer commands".into(),
        });
    }

    let req: SyncBatchTransferPayload =
        serde_json::from_value(cmd.payload.clone()).map_err(|e| {
            AppError::Validation(format!(
                "invalid batch_unit_assignments transfer payload: {e}"
            ))
        })?;

    let batch_opt: Option<BatchDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, batch_code, species_id, production_profile_id,
               start_date, target_end_date, initial_count, initial_avg_weight_g, status, notes, version,
               created_at, created_by, updated_at, updated_by
        FROM production_batches
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(batch) = batch_opt else {
        return Err(AppError::NotFound("batch not found".into()));
    };

    validate_transferable_batch_status(&batch.status)?;

    let pop_opt: Option<i32> = sqlx::query_scalar(
        "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;
    let batch_population = pop_opt.unwrap_or(batch.initial_count);

    let current_assignment: Option<(Uuid, Uuid, DateTime<Utc>)> = sqlx::query_as(
        r#"
        SELECT id, unit_id, assigned_at
        FROM batch_unit_assignments
        WHERE organization_id = $1 AND batch_id = $2 AND released_at IS NULL
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    if let Some((_, prev_unit_id, _)) = current_assignment {
        if prev_unit_id == req.to_enclosure_id {
            return Ok(SyncApplyOutcome::Rejected {
                message: "batch is already assigned to target enclosure".into(),
            });
        }
    }

    let effective_at = resolve_transfer_timestamp(
        req.transferred_at,
        cmd.device_occurred_at,
        current_assignment.map(|a| a.2),
    )?;

    let latest_batch_abw_g: Option<Decimal> = sqlx::query_scalar(
        r#"
        SELECT average_weight_g
        FROM growth_samples
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY sampled_at DESC, created_at DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?
    .flatten()
    .or(batch.initial_avg_weight_g);

    ensure_enclosure_biosecurity_ready(conn, auth.organization_id.0, req.to_enclosure_id).await?;
    evaluate_enclosure_capacity_for_batch(
        conn,
        auth.organization_id.0,
        req.to_enclosure_id,
        i64::from(batch_population),
        latest_batch_abw_g,
        batch.production_profile_id,
        effective_at,
        "target enclosure not found",
        "only active enclosures can receive transfers",
    )
    .await?;

    let prev_assignment_id = current_assignment.map(|a| a.0);
    let previous_enclosure_id = current_assignment.map(|a| a.1);

    if let Some(prev_id) = prev_assignment_id {
        sqlx::query(
            "UPDATE batch_unit_assignments SET released_at = $3, updated_by = $4 WHERE organization_id = $1 AND id = $2 AND released_at IS NULL",
        )
        .bind(auth.organization_id.0)
        .bind(prev_id)
        .bind(effective_at)
        .bind(auth.user_id.0)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;
    }

    let assignment: BatchUnitAssignmentDto = sqlx::query_as(
        r#"
        INSERT INTO batch_unit_assignments (
            id, organization_id, batch_id, unit_id, assigned_at, allocated_count, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, organization_id, batch_id, unit_id AS enclosure_id,
                  assigned_at, released_at, allocated_count, notes,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.to_enclosure_id)
    .bind(effective_at)
    .bind(batch_population)
    .bind(
        req.notes
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    sqlx::query(
        r#"
        UPDATE production_batches
        SET status = CASE WHEN status = 'planned' THEN 'active' ELSE status END,
            version = version + 1,
            updated_by = $3
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(auth.user_id.0)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let out_payload = serde_json::json!({
        "assignment_id": assignment.id,
        "batch_id": req.batch_id,
        "from_enclosure_id": previous_enclosure_id,
        "to_enclosure_id": req.to_enclosure_id,
        "allocated_count": batch_population,
        "transferred_at": effective_at,
    });

    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "batch.transferred",
        "batch_unit_assignments",
        Some(assignment.id),
        Some(serde_json::json!({
            "batch_id": req.batch_id,
            "previous_assignment_id": prev_assignment_id,
            "from_enclosure_id": previous_enclosure_id,
        })),
        Some(out_payload.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: assignment.id,
        response_payload: serde_json::to_value(&assignment).unwrap_or_default(),
        outbox_event_type: "production_batches.transferred".into(),
        outbox_payload: out_payload,
    }))
}

async fn apply_stock_movement(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "stock_movements is an append-only ledger; use reversal or adjustment".into(),
        });
    }

    let req: SyncStockMovementPayload =
        serde_json::from_value(cmd.payload.clone()).map_err(|e| {
            AppError::Validation(format!("invalid stock_movements create payload: {e}"))
        })?;
    if req.quantity_delta == 0 {
        return Err(AppError::Validation(
            "quantity_delta must not be zero".into(),
        ));
    }

    ensure_batch_operational(conn, auth.organization_id.0, req.batch_id).await?;

    let current_qty: i32 = sqlx::query_scalar(
        "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let new_qty = if req.movement_type.affects_live_headcount() {
        let candidate = current_qty + req.quantity_delta;
        if candidate < 0 {
            return Ok(SyncApplyOutcome::Conflict {
                conflict_type: "insufficient_balance".into(),
                message: format!(
                    "population cannot become negative (available: {current_qty}, delta: {})",
                    req.quantity_delta
                ),
                server_snapshot: Some(serde_json::json!({
                    "batch_id": req.batch_id,
                    "available_population": current_qty,
                })),
            });
        }
        candidate
    } else {
        current_qty
    };

    let occurred_at = req.occurred_at.unwrap_or(cmd.device_occurred_at);
    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);

    let movement_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO stock_movements (
            id, organization_id, batch_id, movement_type, quantity_delta, occurred_at, reason, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.movement_type.as_str())
    .bind(req.quantity_delta)
    .bind(occurred_at)
    .bind(&req.reason)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    if req.movement_type.affects_live_headcount() {
        sqlx::query(
            "UPDATE population_balances SET quantity = $3, version = version + 1, updated_by = $4 WHERE organization_id = $1 AND batch_id = $2",
        )
        .bind(auth.organization_id.0)
        .bind(req.batch_id)
        .bind(new_qty)
        .bind(auth.user_id.0)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;
    }

    let after = serde_json::json!({
        "id": movement_id,
        "batch_id": req.batch_id,
        "movement_type": req.movement_type.as_str(),
        "quantity_delta": req.quantity_delta,
        "current_population": new_qty,
    });

    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "stock_movement.recorded",
        "stock_movements",
        Some(movement_id),
        Some(serde_json::json!({ "population": current_qty })),
        Some(after.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: movement_id,
        response_payload: after.clone(),
        outbox_event_type: "stock_movements.create".into(),
        outbox_payload: after,
    }))
}

async fn apply_growth_sample(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "growth_samples sync only supports 'create'".into(),
        });
    }

    let req: SyncGrowthSamplePayload = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid growth_samples create payload: {e}")))?;

    ensure_batch_operational(conn, auth.organization_id.0, req.batch_id).await?;

    let abw = compute_abw_g(
        req.total_sample_weight_g,
        req.sample_count as i64,
        Utc::now(),
    )
    .map_err(|e| AppError::Validation(e.to_string()))?;

    let sampled_at = req.sampled_at.unwrap_or(cmd.device_occurred_at);

    let row: GrowthSampleDto = sqlx::query_as(
        r#"
        INSERT INTO growth_samples (
            id, organization_id, batch_id, sampled_at, sample_count, total_sample_weight_g,
            average_weight_g, average_length_cm, method, notes, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id, batch_id, sampled_at, sample_count, total_sample_weight_g,
                  average_weight_g, average_length_cm, method, notes, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(sampled_at)
    .bind(req.sample_count)
    .bind(req.total_sample_weight_g)
    .bind(abw.value)
    .bind(req.average_length_cm)
    .bind(&req.method)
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
        "growth_sample.recorded",
        "growth_samples",
        Some(row.id),
        None,
        Some(snap.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: row.id,
        response_payload: snap.clone(),
        outbox_event_type: "growth_samples.create".into(),
        outbox_payload: snap,
    }))
}

async fn apply_production_output(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "production_outputs is an append-only ledger".into(),
        });
    }

    let req: SyncOutputPayload = serde_json::from_value(cmd.payload.clone()).map_err(|e| {
        AppError::Validation(format!("invalid production_outputs create payload: {e}"))
    })?;
    if req.quantity <= Decimal::ZERO {
        return Err(AppError::Validation("output quantity must be > 0".into()));
    }

    ensure_batch_operational(conn, auth.organization_id.0, req.batch_id).await?;

    let occurred_at = req.occurred_at.unwrap_or(cmd.device_occurred_at);
    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);

    ensure_withdrawal_cleared(
        conn,
        auth.organization_id.0,
        req.batch_id,
        occurred_at,
        req.output_type,
    )
    .await?;

    let mut movement_id: Option<Uuid> = None;
    if req.output_type.reduces_population_when_harvested() {
        let removed = req.headcount_removed.unwrap_or(0);
        if removed > 0 {
            let current_qty: i32 = sqlx::query_scalar(
                "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2 FOR UPDATE",
            )
            .bind(auth.organization_id.0)
            .bind(req.batch_id)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            if current_qty - removed < 0 {
                return Ok(SyncApplyOutcome::Conflict {
                    conflict_type: "insufficient_balance".into(),
                    message: format!(
                        "harvest headcount {removed} exceeds available population {current_qty}"
                    ),
                    server_snapshot: Some(serde_json::json!({
                        "batch_id": req.batch_id,
                        "available_population": current_qty,
                    })),
                });
            }

            let mid: Uuid = sqlx::query_scalar(
                r#"
                INSERT INTO stock_movements (
                    organization_id, batch_id, movement_type, quantity_delta, occurred_at, idempotency_key, created_by
                )
                VALUES ($1, $2, 'harvest', $3, $4, $5, $6)
                RETURNING id
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(req.batch_id)
            .bind(-removed)
            .bind(occurred_at)
            .bind(idem_key)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            sqlx::query(
                "UPDATE population_balances SET quantity = quantity - $3, version = version + 1, updated_by = $4 WHERE organization_id = $1 AND batch_id = $2",
            )
            .bind(auth.organization_id.0)
            .bind(req.batch_id)
            .bind(removed)
            .bind(auth.user_id.0)
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            movement_id = Some(mid);
        }
    }

    let output_type_str = match req.output_type {
        OutputType::Meat => "meat",
        OutputType::Egg => "egg",
        OutputType::Milk => "milk",
        OutputType::Fry => "fry",
        OutputType::Cull => "cull",
        OutputType::Offspring => "offspring",
        OutputType::Other => "other",
    };

    let row: ProductionOutputDto = sqlx::query_as(
        r#"
        INSERT INTO production_outputs (
            id, organization_id, batch_id, stock_movement_id, occurred_at, output_type,
            quantity, unit, average_weight_g, grade, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        RETURNING id, batch_id, stock_movement_id, occurred_at, output_type,
                  quantity, unit, average_weight_g, grade, notes, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(movement_id)
    .bind(occurred_at)
    .bind(output_type_str)
    .bind(req.quantity)
    .bind(req.unit.trim())
    .bind(req.average_weight_g)
    .bind(&req.grade)
    .bind(&req.notes)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let snap = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "output.recorded",
        "production_outputs",
        Some(row.id),
        None,
        Some(snap.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: row.id,
        response_payload: snap.clone(),
        outbox_event_type: "production_outputs.create".into(),
        outbox_payload: snap,
    }))
}

async fn apply_individual_tag(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    force_overwrite_version: bool,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: SyncCreateTagPayload =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid individual_tags create payload: {e}"))
                })?;
            if let Some(ref sx) = req.sex {
                validate_individual_tag_sex(sx.trim())?;
            }

            let row: IndividualTagDto = sqlx::query_as(
                r#"
                INSERT INTO individual_tags (
                    id, organization_id, batch_id, tag_code, tag_type, sex, birth_date,
                    sire_tag_id, dam_tag_id, initial_weight_g, notes, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
                RETURNING id, batch_id, tag_code, tag_type, sex, birth_date, sire_tag_id, dam_tag_id,
                          initial_weight_g, status, notes, version, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.batch_id)
            .bind(req.tag_code.trim())
            .bind(req.tag_type.as_deref().unwrap_or("ear_tag"))
            .bind(req.sex.as_deref().map(str::trim).unwrap_or("unknown"))
            .bind(req.birth_date)
            .bind(req.sire_tag_id)
            .bind(req.dam_tag_id)
            .bind(req.initial_weight_g)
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
                "individual_tag.registered",
                "individual_tags",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "individual_tags.create".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: SyncUpdateTagPayload =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid individual_tags update payload: {e}"))
                })?;
            if let Some(ref st) = req.status {
                validate_individual_tag_status(st.trim())?;
            }

            let before_opt: Option<IndividualTagDto> = sqlx::query_as(
                r#"
                SELECT id, batch_id, tag_code, tag_type, sex, birth_date, sire_tag_id, dam_tag_id,
                       initial_weight_g, status, notes, version, created_at, created_by, updated_at, updated_by
                FROM individual_tags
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
                return Err(AppError::NotFound("individual tag not found".into()));
            };
            ensure_batch_writable(conn, auth.organization_id.0, before.batch_id, false).await?;

            let before_val = serde_json::to_value(&before).unwrap_or_default();
            if let Some(conflict_or_reject) = check_base_version(
                cmd.base_version,
                before.version,
                force_overwrite_version,
                before_val.clone(),
            ) {
                return Ok(conflict_or_reject);
            }

            let after: IndividualTagDto = sqlx::query_as(
                r#"
                UPDATE individual_tags
                SET status = COALESCE($3, status),
                    notes = COALESCE($4, notes),
                    version = version + 1,
                    updated_by = $5
                WHERE organization_id = $1 AND id = $2
                RETURNING id, batch_id, tag_code, tag_type, sex, birth_date, sire_tag_id, dam_tag_id,
                          initial_weight_g, status, notes, version, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.status.as_deref().map(str::trim))
            .bind(&req.notes)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            sync_tag_change_to_stock_movements(
                conn,
                auth.organization_id.0,
                auth.user_id.0,
                before.batch_id,
                &before.status,
                &after,
                cmd.device_occurred_at,
                cmd.client_operation_id,
            )
            .await?;

            let after_val = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                &mut *conn,
                auth.organization_id,
                Some(auth.user_id),
                "individual_tag.updated",
                "individual_tags",
                Some(after.id),
                Some(before_val),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "individual_tags.update".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "individual_tags cannot be hard-deleted via sync".into(),
        }),
    }
}
