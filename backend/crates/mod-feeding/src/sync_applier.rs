use crate::{
    apply_inventory_line_balance_effect, apply_warehouse_balance_delta, convert_feed_qty_to_kg,
    resolve_effective_line_direction, validate_feed_conversion_input, validate_feed_unit_code,
    validate_inventory_tx_lines, CreateFeedProductRequest, CreateInventoryTxRequest,
    CreateWarehouseRequest, FeedProductDto, FeedUnitConversionDto, FeedingRecordResponse,
    InventoryTxResponse, UpdateFeedProductRequest, UpdateWarehouseRequest, WarehouseDto,
};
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

#[derive(Debug, Deserialize)]
struct SyncFeedUnitConversionPayload {
    feed_product_id: Option<Uuid>,
    from_unit: String,
    to_unit: String,
    factor: Decimal,
}

#[derive(Debug, Deserialize)]
struct SyncDeleteFeedUnitConversionPayload {
    feed_product_id: Option<Uuid>,
    from_unit: String,
    to_unit: String,
}

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    auth.require(Permission::FeedingWrite)?;

    match cmd.entity_type.as_str() {
        "warehouses" => apply_warehouse(conn, auth, cmd).await,
        "feed_products" => apply_feed_product(conn, auth, cmd).await,
        "feed_unit_conversions" => apply_feed_unit_conversion(conn, auth, cmd).await,
        "feeding_records" => apply_feeding_record(conn, auth, cmd).await,
        "inventory_transactions" => apply_inventory_tx(conn, auth, cmd).await,
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-feeding"),
        }),
    }
}

async fn apply_warehouse(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateWarehouseRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid warehouses create payload: {e}"))
                })?;
            if req.code.trim().is_empty() || req.name.trim().is_empty() {
                return Err(AppError::Validation(
                    "warehouse code and name must not be empty".into(),
                ));
            }
            let row: WarehouseDto = sqlx::query_as(
                r#"
                INSERT INTO warehouses (id, organization_id, farm_id, code, name, created_by)
                VALUES ($1, $2, $3, $4, $5, $6)
                RETURNING id, organization_id, farm_id, code, name, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.farm_id)
            .bind(req.code.trim())
            .bind(req.name.trim())
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                "warehouse.created",
                "warehouses",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "warehouses.created".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateWarehouseRequest =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!("invalid warehouses update payload: {e}"))
                })?;
            let before_opt: Option<WarehouseDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, farm_id, code, name, created_at, created_by, updated_at, updated_by
                FROM warehouses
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
                return Err(AppError::NotFound("warehouse not found".into()));
            };
            let after: WarehouseDto = sqlx::query_as(
                r#"
                UPDATE warehouses
                SET farm_id = COALESCE($3, farm_id),
                    name = COALESCE($4, name),
                    updated_by = $5
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, farm_id, code, name, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.farm_id)
            .bind(req.name.as_deref().map(str::trim))
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let after_val = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                "warehouse.updated",
                "warehouses",
                Some(after.id),
                Some(serde_json::to_value(&before).unwrap_or_default()),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "warehouses.updated".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "warehouses cannot be hard-deleted via sync".into(),
        }),
    }
}

async fn apply_feed_product(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateFeedProductRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid feed_products create payload: {e}"))
                })?;
            if req.sku.trim().is_empty() || req.name.trim().is_empty() {
                return Err(AppError::Validation(
                    "feed product sku and name must not be empty".into(),
                ));
            }
            let default_unit = req.default_unit.as_deref().map(str::trim).unwrap_or("kg");
            validate_feed_unit_code(default_unit)?;

            let row: FeedProductDto = sqlx::query_as(
                r#"
                INSERT INTO feed_products (
                    id, organization_id, sku, name, brand, pellet_size_mm, protein_percent, default_unit, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                RETURNING id, organization_id, sku, name, brand, pellet_size_mm, protein_percent,
                          default_unit, is_active, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(req.sku.trim())
            .bind(req.name.trim())
            .bind(&req.brand)
            .bind(req.pellet_size_mm)
            .bind(req.protein_percent)
            .bind(default_unit)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                "feed_product.created",
                "feed_products",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "feed_products.created".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateFeedProductRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid feed_products update payload: {e}"))
                })?;
            if let Some(ref du) = req.default_unit {
                validate_feed_unit_code(du.trim())?;
            }
            let before_opt: Option<FeedProductDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, sku, name, brand, pellet_size_mm, protein_percent,
                       default_unit, is_active, created_at, created_by, updated_at, updated_by
                FROM feed_products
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
                return Err(AppError::NotFound("feed product not found".into()));
            };
            let after: FeedProductDto = sqlx::query_as(
                r#"
                UPDATE feed_products
                SET name = COALESCE($3, name),
                    brand = COALESCE($4, brand),
                    pellet_size_mm = COALESCE($5, pellet_size_mm),
                    protein_percent = COALESCE($6, protein_percent),
                    default_unit = COALESCE($7, default_unit),
                    is_active = COALESCE($8, is_active),
                    updated_by = $9
                WHERE organization_id = $1 AND id = $2
                RETURNING id, organization_id, sku, name, brand, pellet_size_mm, protein_percent,
                          default_unit, is_active, created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
            .bind(req.name.as_deref().map(str::trim))
            .bind(&req.brand)
            .bind(req.pellet_size_mm)
            .bind(req.protein_percent)
            .bind(req.default_unit.as_deref().map(str::trim))
            .bind(req.is_active)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let after_val = serde_json::to_value(&after).unwrap_or_default();
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                "feed_product.updated",
                "feed_products",
                Some(after.id),
                Some(serde_json::to_value(&before).unwrap_or_default()),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "feed_products.updated".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "feed_products cannot be hard-deleted via sync; set is_active = false".into(),
        }),
    }
}

async fn apply_feed_unit_conversion(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create | SyncOperationType::Update => {
            let req: SyncFeedUnitConversionPayload = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid feed_unit_conversions payload: {e}"))
                })?;
            let feed_product_id = req.feed_product_id.unwrap_or(cmd.entity_id);
            let from_u = req.from_unit.trim();
            let to_u = req.to_unit.trim();
            validate_feed_conversion_input(from_u, to_u, req.factor)?;

            let row: FeedUnitConversionDto = sqlx::query_as(
                r#"
                INSERT INTO feed_unit_conversions (
                    organization_id, feed_product_id, from_unit, to_unit, factor, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6)
                ON CONFLICT (feed_product_id, from_unit, to_unit) DO UPDATE
                SET factor = EXCLUDED.factor, updated_by = $6
                RETURNING organization_id, feed_product_id, from_unit, to_unit, factor,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(feed_product_id)
            .bind(from_u)
            .bind(to_u)
            .bind(req.factor)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            let event_type = if cmd.operation_type == SyncOperationType::Create {
                "feed_unit_conversions.created"
            } else {
                "feed_unit_conversions.updated"
            };
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                event_type,
                "feed_unit_conversions",
                Some(feed_product_id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: feed_product_id,
                response_payload: snap.clone(),
                outbox_event_type: event_type.into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Delete => {
            let req: SyncDeleteFeedUnitConversionPayload =
                serde_json::from_value(cmd.payload.clone()).map_err(|e| {
                    AppError::Validation(format!(
                        "invalid feed_unit_conversions delete payload: {e}"
                    ))
                })?;
            let feed_product_id = req.feed_product_id.unwrap_or(cmd.entity_id);
            let res = sqlx::query(
                r#"
                DELETE FROM feed_unit_conversions
                WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = $4
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(feed_product_id)
            .bind(req.from_unit.trim())
            .bind(req.to_unit.trim())
            .execute(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;
            if res.rows_affected() == 0 {
                return Err(AppError::NotFound("feed unit conversion not found".into()));
            }
            let snap = serde_json::json!({
                "feed_product_id": feed_product_id,
                "from_unit": req.from_unit.trim(),
                "to_unit": req.to_unit.trim(),
            });
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                "feed_unit_conversion.deleted",
                "feed_unit_conversions",
                Some(feed_product_id),
                Some(snap.clone()),
                None,
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: feed_product_id,
                response_payload: snap.clone(),
                outbox_event_type: "feed_unit_conversions.deleted".into(),
                outbox_payload: snap,
            }))
        }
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
    validate_feed_unit_code(req.unit.trim())?;

    let batch_status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM production_batches WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;
    let Some(batch_status) = batch_status else {
        return Err(AppError::NotFound("batch not found".into()));
    };
    if matches!(batch_status.as_str(), "completed" | "cancelled") {
        return Err(AppError::Validation(format!(
            "batch has terminal status '{batch_status}'; feeding records cannot be added"
        )));
    }

    let qty_kg = convert_feed_qty_to_kg(
        conn,
        auth.organization_id.0,
        req.feed_product_id,
        req.quantity,
        req.unit.trim(),
    )
    .await?;
    let fed_at = req.fed_at.unwrap_or(cmd.device_occurred_at);
    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);
    let mut inv_line_id: Option<Uuid> = None;

    if let Some(wh_id) = req.warehouse_id {
        let lot = req.lot_code.as_deref().unwrap_or("DEFAULT");
        if let Err(err) = apply_warehouse_balance_delta(
            conn,
            auth.organization_id.0,
            auth.user_id.0,
            wh_id,
            req.feed_product_id,
            lot,
            -qty_kg,
        )
        .await
        {
            if let AppError::InsufficientBalance(msg) = err {
                return Ok(SyncApplyOutcome::Conflict {
                    conflict_type: "insufficient_balance".into(),
                    message: msg,
                    server_snapshot: Some(serde_json::json!({
                        "warehouse_id": wh_id,
                        "feed_product_id": req.feed_product_id,
                        "lot_code": lot,
                    })),
                });
            }
            return Err(err);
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
                organization_id, transaction_id, feed_product_id, quantity, unit, unit_cost, lot_code, batch_id, direction, created_by
            )
            VALUES ($1, $2, $3, $4, 'kg', $5, $6, $7, 'out', $8)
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
    .bind(req.unit.trim())
    .bind(req.unit_cost)
    .bind(&req.feeding_method)
    .bind(&req.notes)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let variance_eval = crate::evaluate_batch_daily_feeding_variance(
        &mut *conn,
        auth.organization_id.0,
        req.batch_id,
        fed_at.date_naive(),
        Utc::now(),
    )
    .await
    .ok()
    .flatten();

    let resp = FeedingRecordResponse {
        id: feeding_id,
        batch_id: req.batch_id,
        quantity_kg: qty_kg,
        recommended_daily_feed_kg: variance_eval.as_ref().map(|v| v.recommended_daily_feed_kg),
        feeding_variance_percent: variance_eval.as_ref().map(|v| v.variance.value),
        created_at,
        created_by,
    };
    let resp_val = serde_json::to_value(&resp).unwrap_or_default();

    AuditLogger::record(
        conn,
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
    let tx_type = req.transaction_type.trim().to_string();
    let tx_status = req
        .status
        .as_deref()
        .map(str::trim)
        .unwrap_or("posted")
        .to_string();
    if !matches!(tx_status.as_str(), "draft" | "posted") {
        return Err(AppError::Validation(
            "initial inventory transaction status must be 'draft' or 'posted'".into(),
        ));
    }
    validate_inventory_tx_lines(&tx_type, req.warehouse_id, &req.lines)?;
    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);

    let (tx_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO inventory_transactions (
            id, organization_id, warehouse_id, transaction_type, status, occurred_at,
            reference_code, notes, reversal_of, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.warehouse_id)
    .bind(&tx_type)
    .bind(&tx_status)
    .bind(req.occurred_at)
    .bind(&req.reference_code)
    .bind(&req.notes)
    .bind(req.reversal_of)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    for line in &req.lines {
        let lot = line.lot_code.as_deref().unwrap_or("DEFAULT");
        let unit = line.unit.trim();
        let direction = resolve_effective_line_direction(&tx_type, line.direction.as_deref())?;

        if tx_status == "posted" {
            if let Err(err) = apply_inventory_line_balance_effect(
                conn,
                auth.organization_id.0,
                auth.user_id.0,
                req.warehouse_id,
                &tx_type,
                line.feed_product_id,
                line.quantity,
                unit,
                lot,
                line.destination_warehouse_id,
                direction,
            )
            .await
            {
                if let AppError::InsufficientBalance(msg) = err {
                    return Ok(SyncApplyOutcome::Conflict {
                        conflict_type: "insufficient_balance".into(),
                        message: msg,
                        server_snapshot: Some(serde_json::json!({
                            "warehouse_id": req.warehouse_id,
                            "feed_product_id": line.feed_product_id,
                            "lot_code": lot,
                        })),
                    });
                }
                return Err(err);
            }
        }

        sqlx::query(
            r#"
            INSERT INTO inventory_transaction_lines (
                organization_id, transaction_id, feed_product_id, quantity, unit, unit_cost,
                lot_code, expiry_date, destination_warehouse_id, batch_id, direction, created_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(tx_id)
        .bind(line.feed_product_id)
        .bind(line.quantity)
        .bind(unit)
        .bind(line.unit_cost)
        .bind(lot)
        .bind(line.expiry_date)
        .bind(line.destination_warehouse_id)
        .bind(line.batch_id)
        .bind(direction)
        .bind(auth.user_id.0)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;
    }

    let resp = InventoryTxResponse {
        id: tx_id,
        transaction_type: tx_type,
        status: tx_status,
        lines_count: req.lines.len(),
        created_at,
        created_by,
    };
    let resp_val = serde_json::to_value(&resp).unwrap_or_default();

    AuditLogger::record(
        conn,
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
