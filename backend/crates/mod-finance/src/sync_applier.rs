use crate::{
    validate_and_sum_sale_items, CreateExpenseCategoryRequest, CreateExpenseRequest,
    CreateSaleRequest, ExpenseCategoryDto, ExpenseDto, SaleResponse, UpdateExpenseCategoryRequest,
};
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
        "expense_categories" => apply_expense_category(conn, auth, cmd).await,
        "expenses" => apply_expense(conn, auth, cmd).await,
        "sales" => apply_sale(conn, auth, cmd).await,
        other => Ok(SyncApplyOutcome::Rejected {
            message: format!("unsupported entity_type '{other}' for mod-finance"),
        }),
    }
}

async fn apply_expense_category(
    conn: &mut PgConnection,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
) -> Result<SyncApplyOutcome, AppError> {
    match cmd.operation_type {
        SyncOperationType::Create => {
            let req: CreateExpenseCategoryRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid expense_categories create payload: {e}"))
                })?;
            let code = req.code.trim().to_uppercase();
            let name = req.name.trim().to_string();
            if code.is_empty() || name.is_empty() {
                return Err(AppError::Validation(
                    "expense category code and name must not be empty".into(),
                ));
            }
            let row: ExpenseCategoryDto = sqlx::query_as(
                r#"
                INSERT INTO expense_categories (id, organization_id, code, name, is_system, created_by)
                VALUES ($1, $2, $3, $4, false, $5)
                RETURNING id, organization_id, code, name, is_system,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(cmd.entity_id)
            .bind(auth.organization_id.0)
            .bind(code)
            .bind(name)
            .bind(auth.user_id.0)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let snap = serde_json::to_value(&row).unwrap_or_default();
            AuditLogger::record(
                conn,
                auth.organization_id,
                Some(auth.user_id),
                "expense_category.created",
                "expense_categories",
                Some(row.id),
                None,
                Some(snap.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: row.id,
                response_payload: snap.clone(),
                outbox_event_type: "expense_categories.created".into(),
                outbox_payload: snap,
            }))
        }
        SyncOperationType::Update => {
            let req: UpdateExpenseCategoryRequest = serde_json::from_value(cmd.payload.clone())
                .map_err(|e| {
                    AppError::Validation(format!("invalid expense_categories update payload: {e}"))
                })?;
            let before_opt: Option<ExpenseCategoryDto> = sqlx::query_as(
                r#"
                SELECT id, organization_id, code, name, is_system,
                       created_at, created_by, updated_at, updated_by
                FROM expense_categories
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
                return Err(AppError::NotFound(
                    "tenant expense category not found".into(),
                ));
            };
            let after: ExpenseCategoryDto = sqlx::query_as(
                r#"
                UPDATE expense_categories
                SET name = COALESCE($3, name),
                    updated_by = $4
                WHERE organization_id = $1 AND id = $2 AND is_system = false
                RETURNING id, organization_id, code, name, is_system,
                          created_at, created_by, updated_at, updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(cmd.entity_id)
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
                "expense_category.updated",
                "expense_categories",
                Some(after.id),
                Some(serde_json::to_value(&before).unwrap_or_default()),
                Some(after_val.clone()),
            )
            .await?;

            Ok(SyncApplyOutcome::Applied(SyncAppliedEffect {
                entity_id: after.id,
                response_payload: after_val.clone(),
                outbox_event_type: "expense_categories.updated".into(),
                outbox_payload: after_val,
            }))
        }
        SyncOperationType::Delete => Ok(SyncApplyOutcome::Rejected {
            message: "expense_categories cannot be hard-deleted via sync".into(),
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

    if req.quantity <= Decimal::ZERO
        || req.unit_cost < Decimal::ZERO
        || req.description.trim().is_empty()
    {
        return Err(AppError::Validation(
            "expense description must not be empty, quantity > 0, and unit_cost >= 0".into(),
        ));
    }

    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);
    let total_amount = (req.quantity * req.unit_cost).round_dp(2);
    let row: ExpenseDto = sqlx::query_as(
        r#"
        INSERT INTO expenses (
            id, organization_id, batch_id, farm_id, category_id, financial_account_id,
            expense_date, description, quantity, unit_cost, total_amount, currency,
            idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
        RETURNING id, batch_id, farm_id, category_id, financial_account_id, expense_date,
                  description, quantity, unit_cost, total_amount, currency::text AS currency,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.farm_id)
    .bind(req.category_id)
    .bind(req.financial_account_id)
    .bind(req.expense_date)
    .bind(req.description.trim())
    .bind(req.quantity)
    .bind(req.unit_cost)
    .bind(total_amount)
    .bind(req.currency.as_deref().unwrap_or("IDR"))
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    if let Some(acc_id) = req.financial_account_id {
        crate::post_account_ledger_entry(
            conn,
            auth.organization_id.0,
            auth.user_id.0,
            acc_id,
            "expense",
            -total_amount,
            crate::date_to_utc_noon(req.expense_date),
            Some("expenses"),
            Some(row.id),
            Some(req.description.trim()),
            idem_key,
        )
        .await?;
    }

    let snap = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        conn,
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

    let total_amount =
        match validate_and_sum_sale_items(conn, auth.organization_id.0, req.batch_id, &req.items)
            .await
        {
            Ok(total) => total,
            Err(AppError::InsufficientBalance(msg)) => {
                return Ok(SyncApplyOutcome::Conflict {
                    conflict_type: "insufficient_balance".into(),
                    message: msg,
                    server_snapshot: Some(serde_json::json!({ "batch_id": req.batch_id })),
                });
            }
            Err(err) => return Err(err),
        };

    let idem_key = req.idempotency_key.unwrap_or(cmd.client_operation_id);
    let (sale_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO sales (
            id, organization_id, batch_id, financial_account_id, sale_date,
            buyer_name, currency, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(cmd.entity_id)
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.financial_account_id)
    .bind(req.sale_date)
    .bind(&req.buyer_name)
    .bind(req.currency.as_deref().unwrap_or("IDR"))
    .bind(&req.notes)
    .bind(idem_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    if let Some(acc_id) = req.financial_account_id {
        crate::post_account_ledger_entry(
            conn,
            auth.organization_id.0,
            auth.user_id.0,
            acc_id,
            "sale",
            total_amount,
            crate::date_to_utc_noon(req.sale_date),
            Some("sales"),
            Some(sale_id),
            req.notes.as_deref(),
            idem_key,
        )
        .await?;
    }

    for item in &req.items {
        let line_total = (item.quantity * item.unit_price).round_dp(2);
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
        .bind(item.unit.trim())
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
        conn,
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
