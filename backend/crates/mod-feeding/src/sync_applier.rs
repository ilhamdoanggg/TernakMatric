use crate::{CreateInventoryTxRequest, FeedingRecordResponse, InventoryTxResponse};
use chrono::{DateTime, Utc};
use infra_auth::{
    AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome, SyncCommand, SyncOperationType,
};
use infra_db::{map_sqlx_err, AuditLogger};
use rust_decimal::Decimal;
use serde::Deserialize;
use shared_kernel::units::convert_mass_to_kg;
use shared_kernel::AppError;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct SyncFeedingPayload {
    batch_id: Uuid,
    enclosure_id: Uuid,
    warehouse_id: Option<Uuid>,
    feed_product_id: Uuid,
    fed_at: Option<DateTime<Utc>>,
    quantity: Decimal,
    unit: String,
    unit_cost: Option<Decimal>,
    lot_code: Option<String>,
    feeding_method: Option<String>,
    notes: Option<String>,
    idempotency_key: Option<Uuid>,
}

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    auth.require(Permission::FeedingWrite)?;

    match cmd.entity_type.as_str() {
        "feeding_records" => apply_feeding_record(conn, auth, cmd).await,
        "inventory_transactions" => apply_inventory_tx(conn, auth, cmd).await,
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-feeding"),
        }),
    }
}

async fn apply_feeding_record(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "feeding_records is append-only; use inventory adjustment/return".into(),
        });
    }

    let req: SyncFeedingPayload = serde_json::from_value(cmd.payload.clone()).map_err(|e| {
        AppError::Validation(format!(
            "invalid feeding_records create payload (requires batch_id, enclosure_id, feed_product_id, quantity, unit): {e}"
        ))
    })?;

    if req.quantity <= Decimal::ZERO {
        return Err(AppError::Validation("feeding quantity must be > 0".into()));
    }

    let custom_factor: Option<Decimal> = sqlx::query_scalar(
        r#"
        SELECT factor FROM feed_unit_conversions
        WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = 'kg'
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.feed_product_id)
    .bind(&req.unit)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let qty_kg = convert_mass_to_kg(req.quantity, &req.unit, custom_factor)?;
    let fed_at = req.fed_at.unwrap_or(cmd.device_occurred_at);
    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);
    let mut inv_line_id: Option<Uuid> = None;

    if let Some(wh_id) = req.warehouse_id {
        let lot = req.lot_code.as_deref().unwrap_or("DEFAULT");
        let bal: Decimal = sqlx::query_scalar(
            r#"
            SELECT quantity FROM inventory_balances
            WHERE organization_id = $1 AND warehouse_id = $2 AND feed_product_id = $3 AND lot_code = $4
            FOR UPDATE
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(wh_id)
        .bind(req.feed_product_id)
        .bind(lot)
        .fetch_optional(&mut *conn)
        .await
        .map_err(map_sqlx_err)?
        .unwrap_or(Decimal::ZERO);

        if bal - qty_kg < Decimal::ZERO {
            return Ok(SyncApplyOutcome::Conflict {
                conflict_type: "insufficient_balance".into(),
                message: format!(
                    "insufficient feed stock in warehouse (available: {bal} kg, requested: {qty_kg} kg)"
                ),
                server_snapshot: Some(serde_json::json!({
                    "warehouse_id": wh_id,
                    "feed_product_id": req.feed_product_id,
                    "lot_code": lot,
                    "available_kg": bal,
                })),
            });
        }

        let inv_tx_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO inventory_transactions (
                organization_id, warehouse_id, transaction_type, status, occurred_at, notes, idempotency_key, created_by
            )
            VALUES ($1, $2, 'issue', 'posted', $3, $4, $5, $6)
            RETURNING id
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(wh_id)
        .bind(fed_at)
        .bind(&req.notes)
        .bind(idem_key)
        .bind(auth.user_id.0)
        .fetch_one(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        let line_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO inventory_transaction_lines (
                organization_id, transaction_id, feed_product_id, quantity, unit, unit_cost, lot_code, batch_id, created_by
            )
            VALUES ($1, $2, $3, $4, 'kg', $5, $6, $7, $8)
            RETURNING id
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(inv_tx_id)
        .bind(req.feed_product_id)
        .bind(qty_kg)
        .bind(req.unit_cost)
        .bind(lot)
        .bind(req.batch_id)
        .bind(auth.user_id.0)
        .fetch_one(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        sqlx::query(
            r#"
            UPDATE inventory_balances
            SET quantity = quantity - $5, version = version + 1, updated_by = $6
            WHERE organization_id = $1 AND warehouse_id = $2 AND feed_product_id = $3 AND lot_code = $4
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(wh_id)
        .bind(req.feed_product_id)
        .bind(lot)
        .bind(qty_kg)
        .bind(auth.user_id.0)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        inv_line_id = Some(line_id);
    }

    let (feeding_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO feeding_records (
            id, organization_id, batch_id, unit_id, warehouse_id, feed_product_id, inventory_line_id,
            fed_at, quantity, unit, unit_cost, feeding_method, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.enclosure_id)
    .bind(req.warehouse_id)
    .bind(req.feed_product_id)
    .bind(inv_line_id)
    .bind(fed_at)
    .bind(req.quantity)
    .bind(&req.unit)
    .bind(req.unit_cost)
    .bind(&req.feeding_method)
    .bind(&req.notes)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let resp = FeedingRecordResponse {
        id: feeding_id,
        batch_id: req.batch_id,
        quantity_kg: qty_kg,
        created_at,
        created_by,
    };
    let resp_val = serde_json::to_value(&resp).unwrap_or_default();

    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "feeding.recorded",
        "feeding_records",
        Some(feeding_id),
        None,
        Some(resp_val.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: feeding_id,
        response_payload: resp_val.clone(),
        outbox_event_type: "feeding_records.create".into(),
        outbox_payload: resp_val,
    }))
}

async fn apply_inventory_tx(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "inventory_transactions is an append-only ledger; use reversal or adjustment"
                .into(),
        });
    }

    let req: CreateInventoryTxRequest =
        serde_json::from_value(cmd.payload.clone()).map_err(|e| {
            AppError::Validation(format!(
                "invalid inventory_transactions create payload: {e}"
            ))
        })?;
    if req.lines.is_empty() {
        return Err(AppError::Validation(
            "inventory transaction requires at least one line".into(),
        ));
    }

    let (tx_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO inventory_transactions (
            id, organization_id, warehouse_id, transaction_type, status, occurred_at,
            reference_code, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, 'posted', $5, $6, $7, $8, $9)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.warehouse_id)
    .bind(&req.transaction_type)
    .bind(req.occurred_at)
    .bind(&req.reference_code)
    .bind(&req.notes)
    .bind(req.idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    for line in &req.lines {
        let lot = line.lot_code.as_deref().unwrap_or("DEFAULT");
        let custom_factor: Option<Decimal> = sqlx::query_scalar(
            r#"
            SELECT factor FROM feed_unit_conversions
            WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = 'kg'
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(line.feed_product_id)
        .bind(&line.unit)
        .fetch_optional(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        let qty_kg = convert_mass_to_kg(line.quantity, &line.unit, custom_factor)?;
        let delta = match req.transaction_type.as_str() {
            "receipt" | "return" => qty_kg,
            "issue" | "transfer" => -qty_kg,
            "adjustment" => qty_kg,
            other => {
                return Err(AppError::Validation(format!(
                    "unsupported transaction_type '{other}'"
                )));
            }
        };

        let current_bal: Option<Decimal> = sqlx::query_scalar(
            r#"
            SELECT quantity FROM inventory_balances
            WHERE organization_id = $1 AND warehouse_id = $2 AND feed_product_id = $3 AND lot_code = $4
            FOR UPDATE
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(req.warehouse_id)
        .bind(line.feed_product_id)
        .bind(lot)
        .fetch_optional(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        let available = current_bal.unwrap_or(Decimal::ZERO);
        let next_bal = available + delta;
        if next_bal < Decimal::ZERO {
            return Ok(SyncApplyOutcome::Conflict {
                conflict_type: "insufficient_balance".into(),
                message: format!(
                    "warehouse inventory cannot go negative (available: {available}, requested delta: {delta})"
                ),
                server_snapshot: Some(serde_json::json!({
                    "warehouse_id": req.warehouse_id,
                    "feed_product_id": line.feed_product_id,
                    "lot_code": lot,
                    "available_kg": available,
                })),
            });
        }

        sqlx::query(
            r#"
            INSERT INTO inventory_transaction_lines (
                organization_id, transaction_id, feed_product_id, quantity, unit, unit_cost, lot_code, expiry_date, batch_id, created_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(tx_id)
        .bind(line.feed_product_id)
        .bind(line.quantity)
        .bind(&line.unit)
        .bind(line.unit_cost)
        .bind(lot)
        .bind(line.expiry_date)
        .bind(line.batch_id)
        .bind(auth.user_id.0)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        sqlx::query(
            r#"
            INSERT INTO inventory_balances (organization_id, warehouse_id, feed_product_id, lot_code, quantity, updated_by)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (organization_id, warehouse_id, feed_product_id, lot_code)
            DO UPDATE SET quantity = EXCLUDED.quantity, version = inventory_balances.version + 1, updated_by = EXCLUDED.updated_by
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(req.warehouse_id)
        .bind(line.feed_product_id)
        .bind(lot)
        .bind(next_bal)
        .bind(auth.user_id.0)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;
    }

    let resp = InventoryTxResponse {
        id: tx_id,
        transaction_type: req.transaction_type,
        lines_count: req.lines.len(),
        created_at,
        created_by,
    };
    let resp_val = serde_json::to_value(&resp).unwrap_or_default();

    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "inventory_transaction.posted",
        "inventory_transactions",
        Some(tx_id),
        None,
        Some(resp_val.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: tx_id,
        response_payload: resp_val.clone(),
        outbox_event_type: "inventory_transactions.create".into(),
        outbox_payload: resp_val,
    }))
}
