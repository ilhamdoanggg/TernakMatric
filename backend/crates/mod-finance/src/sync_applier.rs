use crate::{CreateExpenseRequest, CreateSaleRequest, ExpenseDto, SaleResponse};
use chrono::{DateTime, Utc};
use infra_auth::{
    AuthPrincipal, Permission, SyncAppliedEffect, SyncApplyOutcome, SyncCommand, SyncOperationType,
};
use infra_db::{map_sqlx_err, AuditLogger};
use rust_decimal::Decimal;
use shared_kernel::AppError;
use sqlx::PgConnection;
use uuid::Uuid;

pub async fn apply_sync(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    auth.require(Permission::FinanceWrite)?;

    match cmd.entity_type.as_str() {
        "expenses" => apply_expense(conn, auth, cmd).await,
        "sales" => apply_sale(conn, auth, cmd).await,
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-finance"),
        }),
    }
}

async fn apply_expense(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "expenses cannot be mutated or deleted via offline sync".into(),
        });
    }

    let req: CreateExpenseRequest = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid expenses create payload: {e}")))?;

    if req.quantity <= Decimal::ZERO || req.unit_cost < Decimal::ZERO {
        return Err(AppError::Validation(
            "expense quantity must be > 0 and unit_cost >= 0".into(),
        ));
    }

    let total_amount = (req.quantity * req.unit_cost).round_dp(2);
    let row: ExpenseDto = sqlx::query_as(
        r#"
        INSERT INTO expenses (
            id, organization_id, batch_id, farm_id, category_id, expense_date,
            description, quantity, unit_cost, total_amount, currency, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        RETURNING id, batch_id, farm_id, category_id, expense_date, description, quantity, unit_cost, total_amount,
                  currency::text AS currency, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.farm_id)
    .bind(req.category_id)
    .bind(req.expense_date)
    .bind(req.description.trim())
    .bind(req.quantity)
    .bind(req.unit_cost)
    .bind(total_amount)
    .bind(req.currency.as_deref().unwrap_or("IDR"))
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let snap = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "expense.recorded",
        "expenses",
        Some(row.id),
        None,
        Some(snap.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: row.id,
        response_payload: snap.clone(),
        outbox_event_type: "expenses.create".into(),
        outbox_payload: snap,
    }))
}

async fn apply_sale(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    if cmd.operation_type != SyncOperationType::Create {
        return Ok(SyncApplyOutcome::Rejected {
            message: "sales cannot be mutated or deleted via offline sync".into(),
        });
    }

    let req: CreateSaleRequest = serde_json::from_value(cmd.payload.clone())
        .map_err(|e| AppError::Validation(format!("invalid sales create payload: {e}")))?;

    if req.items.is_empty() {
        return Err(AppError::Validation(
            "sale must contain at least one item".into(),
        ));
    }

    let (sale_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO sales (id, organization_id, batch_id, sale_date, buyer_name, currency, notes, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.sale_date)
    .bind(&req.buyer_name)
    .bind(req.currency.as_deref().unwrap_or("IDR"))
    .bind(&req.notes)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut total_amount = Decimal::ZERO;
    for item in &req.items {
        let line_total = (item.quantity * item.unit_price).round_dp(2);
        total_amount += line_total;
        sqlx::query(
            r#"
            INSERT INTO sale_items (
                organization_id, sale_id, production_output_id, description, quantity, unit, unit_price, line_total
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(sale_id)
        .bind(item.production_output_id)
        .bind(item.description.trim())
        .bind(item.quantity)
        .bind(&item.unit)
        .bind(item.unit_price)
        .bind(line_total)
        .execute(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;
    }

    let resp = SaleResponse {
        id: sale_id,
        batch_id: req.batch_id,
        total_amount,
        items_count: req.items.len(),
        created_at,
        created_by,
    };
    let resp_val = serde_json::to_value(&resp).unwrap_or_default();

    AuditLogger::record(
        &mut *conn,
        auth.organization_id,
        Some(auth.user_id),
        "sale.recorded",
        "sales",
        Some(sale_id),
        None,
        Some(resp_val.clone()),
    )
    .await?;

    Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
        entity_id: sale_id,
        response_payload: resp_val.clone(),
        outbox_event_type: "sales.create".into(),
        outbox_payload: resp_val,
    }))
}
