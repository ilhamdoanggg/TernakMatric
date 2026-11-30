use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use infra_auth::{require_idempotency_key, ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{map_sqlx_err, AuditLogger, OutboxWriter};
use mod_calculation::{
    compute_batch_pnl, compute_hpp_per_kg_live, compute_hpp_per_output_unit, BatchPnlSummary,
    CalculationResult, CostBreakdown, HppBasis,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{convert_mass_to_kg, AppError};
use std::collections::HashMap;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

fn derive_sub_idempotency_key(base: Uuid, tag: &[u8]) -> Uuid {
    let mut hasher = Sha256::new();
    hasher.update(base.as_bytes());
    hasher.update(tag);
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateExpenseCategoryRequest {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateExpenseCategoryRequest {
    pub name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct ExpenseCategoryDto {
    pub id: Uuid,
    pub organization_id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub is_system: bool,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct ExpenseQuery {
    pub batch_id: Option<Uuid>,
    pub farm_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct SaleQuery {
    pub batch_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateExpenseRequest {
    pub batch_id: Option<Uuid>,
    pub farm_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    #[serde(default)]
    pub financial_account_id: Option<Uuid>,
    pub expense_date: NaiveDate,
    pub description: String,
    pub quantity: Decimal,
    pub unit_cost: Decimal,
    pub currency: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct ExpenseDto {
    pub id: Uuid,
    pub batch_id: Option<Uuid>,
    pub farm_id: Option<Uuid>,
    pub category_id: Option<Uuid>,
    pub financial_account_id: Option<Uuid>,
    pub expense_date: NaiveDate,
    pub description: String,
    pub quantity: Decimal,
    pub unit_cost: Decimal,
    pub total_amount: Decimal,
    pub currency: String,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SaleItemDto {
    pub id: Uuid,
    pub sale_id: Uuid,
    pub production_output_id: Option<Uuid>,
    pub description: String,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_price: Decimal,
    pub line_total: Decimal,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SaleDto {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub financial_account_id: Option<Uuid>,
    pub sale_date: NaiveDate,
    pub buyer_name: Option<String>,
    pub currency: String,
    pub notes: Option<String>,
    pub total_amount: Decimal,
    pub items: Vec<SaleItemDto>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(sqlx::FromRow)]
struct SaleRow {
    id: Uuid,
    batch_id: Uuid,
    financial_account_id: Option<Uuid>,
    sale_date: NaiveDate,
    buyer_name: Option<String>,
    currency: String,
    notes: Option<String>,
    version: i32,
    created_at: DateTime<Utc>,
    created_by: Option<Uuid>,
    updated_at: DateTime<Utc>,
    updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SaleItemInput {
    pub production_output_id: Option<Uuid>,
    pub description: String,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_price: Decimal,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateSaleRequest {
    pub batch_id: Uuid,
    #[serde(default)]
    pub financial_account_id: Option<Uuid>,
    pub sale_date: NaiveDate,
    pub buyer_name: Option<String>,
    pub currency: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
    pub items: Vec<SaleItemInput>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SaleResponse {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub total_amount: Decimal,
    pub items_count: usize,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BatchFinancialSummaryResponse {
    pub batch_id: Uuid,
    pub costs: CostBreakdown,
    pub pnl: CalculationResult<BatchPnlSummary>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub hpp_per_kg_live: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub hpp_per_output_unit: Option<CalculationResult<Decimal>>,
}

#[utoipa::path(
    get,
    path = "/api/v1/finance/expense-categories",
    responses((status = 200, body = [ExpenseCategoryDto])),
    tag = "Finance & HPP"
)]
pub async fn list_expense_categories<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<ExpenseCategoryDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<ExpenseCategoryDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, is_system,
               created_at, created_by, updated_at, updated_by
        FROM expense_categories
        WHERE organization_id IS NULL OR organization_id = $1
        ORDER BY is_system DESC, name ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/finance/expense-categories",
    request_body = CreateExpenseCategoryRequest,
    responses((status = 201, body = ExpenseCategoryDto)),
    tag = "Finance & HPP"
)]
pub async fn create_expense_category<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateExpenseCategoryRequest>,
) -> Result<(axum::http::StatusCode, Json<ExpenseCategoryDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let code = req.code.trim().to_uppercase();
    let name = req.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "expense category code and name must not be empty".into(),
        )));
    }
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: ExpenseCategoryDto = sqlx::query_as(
        r#"
        INSERT INTO expense_categories (organization_id, code, name, is_system, created_by)
        VALUES ($1, $2, $3, false, $4)
        RETURNING id, organization_id, code, name, is_system,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(code)
    .bind(name)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let snap = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "expense_categories",
        row.id,
        "expense_categories.created",
        snap.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "expense_category.created",
        "expense_categories",
        Some(row.id),
        None,
        Some(snap),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    get,
    path = "/api/v1/finance/expenses",
    responses((status = 200, body = [ExpenseDto])),
    tag = "Finance & HPP"
)]
pub async fn list_expenses<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<ExpenseQuery>,
) -> Result<Json<Vec<ExpenseDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<ExpenseDto> = sqlx::query_as(
        r#"
        SELECT id, batch_id, farm_id, category_id, financial_account_id, expense_date, description,
               quantity, unit_cost, total_amount, currency::text AS currency,
               created_at, created_by, updated_at, updated_by
        FROM expenses
        WHERE organization_id = $1
          AND ($2::uuid IS NULL OR batch_id = $2)
          AND ($3::uuid IS NULL OR farm_id = $3)
          AND ($4::uuid IS NULL OR category_id = $4)
        ORDER BY expense_date DESC, created_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.batch_id)
    .bind(query.farm_id)
    .bind(query.category_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/finance/expenses",
    request_body = CreateExpenseRequest,
    responses((status = 201, body = ExpenseDto)),
    tag = "Finance & HPP"
)]
pub async fn record_expense<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<CreateExpenseRequest>,
) -> Result<(axum::http::StatusCode, Json<ExpenseDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    if req.quantity <= Decimal::ZERO
        || req.unit_cost < Decimal::ZERO
        || req.description.trim().is_empty()
    {
        return Err(ApiError(AppError::Validation(
            "expense description must not be empty, quantity > 0, and unit_cost >= 0".into(),
        )));
    }
    let total_amount = (req.quantity * req.unit_cost).round_dp(2);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: ExpenseDto = sqlx::query_as(
        r#"
        INSERT INTO expenses (
            organization_id, batch_id, farm_id, category_id, financial_account_id, expense_date,
            description, quantity, unit_cost, total_amount, currency, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        RETURNING id, batch_id, farm_id, category_id, financial_account_id, expense_date, description,
                  quantity, unit_cost, total_amount, currency::text AS currency,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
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
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if let Some(acc_id) = req.financial_account_id {
        post_account_ledger_entry(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            acc_id,
            "expense",
            -total_amount,
            date_to_utc_noon(req.expense_date),
            Some("expenses"),
            Some(row.id),
            Some(req.description.trim()),
            idempotency_key,
        )
        .await
        .map_err(ApiError)?;
    }

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "expenses",
        row.id,
        "expenses.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "expense.recorded",
        "expenses",
        Some(row.id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    get,
    path = "/api/v1/finance/sales",
    responses((status = 200, body = [SaleDto])),
    tag = "Finance & HPP"
)]
pub async fn list_sales<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<SaleQuery>,
) -> Result<Json<Vec<SaleDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let sale_rows: Vec<SaleRow> = sqlx::query_as(
        r#"
        SELECT id, batch_id, financial_account_id, sale_date, buyer_name,
               currency::text AS currency, notes, version, created_at, created_by, updated_at, updated_by
        FROM sales
        WHERE organization_id = $1
          AND ($2::uuid IS NULL OR batch_id = $2)
        ORDER BY sale_date DESC, created_at DESC
        LIMIT $3
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.batch_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut items_by_sale: HashMap<Uuid, Vec<SaleItemDto>> = HashMap::new();
    if !sale_rows.is_empty() {
        let sale_ids: Vec<Uuid> = sale_rows.iter().map(|s| s.id).collect();
        let items: Vec<SaleItemDto> = sqlx::query_as(
            r#"
            SELECT id, sale_id, production_output_id, description, quantity, unit, unit_price, line_total
            FROM sale_items
            WHERE organization_id = $1 AND sale_id = ANY($2)
            ORDER BY created_at ASC
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(&sale_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        for item in items {
            items_by_sale.entry(item.sale_id).or_default().push(item);
        }
    }

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let out = sale_rows
        .into_iter()
        .map(|s| {
            let items = items_by_sale.remove(&s.id).unwrap_or_default();
            let total_amount = items
                .iter()
                .fold(Decimal::ZERO, |acc, item| acc + item.line_total);
            SaleDto {
                id: s.id,
                batch_id: s.batch_id,
                financial_account_id: s.financial_account_id,
                sale_date: s.sale_date,
                buyer_name: s.buyer_name,
                currency: s.currency,
                notes: s.notes,
                total_amount,
                items,
                version: s.version,
                created_at: s.created_at,
                created_by: s.created_by,
                updated_at: s.updated_at,
                updated_by: s.updated_by,
            }
        })
        .collect();

    Ok(Json(out))
}

fn convert_compatible_qty(
    qty: Decimal,
    item_unit: &str,
    output_unit: &str,
) -> Result<Decimal, AppError> {
    if item_unit == output_unit {
        return Ok(qty);
    }
    if matches!(item_unit, "kg" | "g") && matches!(output_unit, "kg" | "g") {
        let in_kg = convert_mass_to_kg(qty, item_unit, None)?;
        return if output_unit == "kg" {
            Ok(in_kg)
        } else {
            Ok((in_kg * Decimal::from(1000)).round_dp(3))
        };
    }
    Err(AppError::Validation(format!(
        "sale item unit '{item_unit}' is incompatible with referenced production output unit '{output_unit}'"
    )))
}

pub(crate) async fn validate_and_sum_sale_items(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    batch_id: Uuid,
    items: &[SaleItemInput],
) -> Result<Decimal, AppError> {
    if items.is_empty() {
        return Err(AppError::Validation(
            "sale must contain at least one item".into(),
        ));
    }

    let mut total_amount = Decimal::ZERO;
    let mut output_ids: Vec<Uuid> = Vec::new();
    for item in items {
        if item.description.trim().is_empty() || item.unit.trim().is_empty() {
            return Err(AppError::Validation(
                "sale item description and unit must not be empty".into(),
            ));
        }
        if item.quantity <= Decimal::ZERO || item.unit_price < Decimal::ZERO {
            return Err(AppError::Validation(
                "sale item quantity must be > 0 and unit_price >= 0".into(),
            ));
        }
        total_amount += (item.quantity * item.unit_price).round_dp(2);
        if let Some(oid) = item.production_output_id {
            if !output_ids.contains(&oid) {
                output_ids.push(oid);
            }
        }
    }
    output_ids.sort();

    for oid in output_ids {
        let output_opt: Option<(Uuid, Decimal, String)> = sqlx::query_as(
            r#"
            SELECT batch_id, quantity, unit
            FROM production_outputs
            WHERE organization_id = $1 AND id = $2
            FOR UPDATE
            "#,
        )
        .bind(org_id)
        .bind(oid)
        .fetch_optional(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        let Some((out_batch_id, out_qty, out_unit)) = output_opt else {
            return Err(AppError::NotFound(format!(
                "referenced production output '{oid}' not found"
            )));
        };
        if out_batch_id != batch_id {
            return Err(AppError::Validation(format!(
                "production output '{oid}' belongs to a different batch"
            )));
        }

        let mut requested_qty = Decimal::ZERO;
        for item in items {
            if item.production_output_id == Some(oid) {
                requested_qty +=
                    convert_compatible_qty(item.quantity, item.unit.trim(), &out_unit)?;
            }
        }

        let sold_rows: Vec<(Decimal, String)> = sqlx::query_as(
            "SELECT quantity, unit FROM sale_items WHERE organization_id = $1 AND production_output_id = $2",
        )
        .bind(org_id)
        .bind(oid)
        .fetch_all(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        let mut already_sold = Decimal::ZERO;
        for (sq, su) in sold_rows {
            already_sold += convert_compatible_qty(sq, &su, &out_unit)?;
        }

        let remaining = out_qty - already_sold;
        if requested_qty > remaining {
            return Err(AppError::InsufficientBalance(format!(
                "sale quantity {requested_qty} {out_unit} exceeds remaining unsold output {remaining} {out_unit} (output {oid})"
            )));
        }
    }

    Ok(total_amount)
}

pub(crate) fn classify_and_accumulate_expense(
    costs: &mut CostBreakdown,
    category_code: Option<&str>,
    amount: Decimal,
) {
    match category_code.map(|s| s.trim().to_uppercase()).as_deref() {
        Some("BREEDING_STOCK" | "STOCK" | "SEED" | "FINGERLING" | "DOC") => {
            costs.stock_cost += amount;
        }
        Some("FEED") => {
            costs.feed_cost += amount;
        }
        Some("MEDICINE" | "VACCINE" | "HEALTH") => {
            costs.health_and_vaccine_cost += amount;
        }
        _ => {
            costs.operational_cost += amount;
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/finance/sales",
    request_body = CreateSaleRequest,
    responses((status = 201, body = SaleResponse)),
    tag = "Finance & HPP"
)]
pub async fn record_sale<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<CreateSaleRequest>,
) -> Result<(axum::http::StatusCode, Json<SaleResponse>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let total_amount =
        validate_and_sum_sale_items(&mut tx, auth.organization_id.0, req.batch_id, &req.items)
            .await
            .map_err(ApiError)?;

    let (sale_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO sales (
            organization_id, batch_id, financial_account_id, sale_date,
            buyer_name, currency, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.financial_account_id)
    .bind(req.sale_date)
    .bind(&req.buyer_name)
    .bind(req.currency.as_deref().unwrap_or("IDR"))
    .bind(&req.notes)
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if let Some(acc_id) = req.financial_account_id {
        post_account_ledger_entry(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            acc_id,
            "sale",
            total_amount,
            date_to_utc_noon(req.sale_date),
            Some("sales"),
            Some(sale_id),
            req.notes.as_deref(),
            idempotency_key,
        )
        .await
        .map_err(ApiError)?;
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
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    let payload = serde_json::json!({
        "id": sale_id,
        "batch_id": req.batch_id,
        "total_amount": total_amount,
        "items_count": req.items.len(),
    });
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "sales",
        sale_id,
        "sales.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "sale.recorded",
        "sales",
        Some(sale_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(SaleResponse {
            id: sale_id,
            batch_id: req.batch_id,
            total_amount,
            items_count: req.items.len(),
            created_at,
            created_by,
        }),
    ))
}

#[derive(sqlx::FromRow)]
struct FinFeedingRow {
    quantity: Decimal,
    unit: String,
    unit_cost: Option<Decimal>,
    factor: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct FinExpenseRow {
    farm_id: Option<Uuid>,
    expense_date: NaiveDate,
    category_code: Option<String>,
    total_amount: Decimal,
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/financial-summary",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = BatchFinancialSummaryResponse)),
    tag = "Finance & HPP"
)]
pub async fn get_batch_financial_summary<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
) -> Result<Json<BatchFinancialSummaryResponse>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let batch_start_opt: Option<NaiveDate> = sqlx::query_scalar(
        "SELECT start_date FROM production_batches WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(batch_start_date) = batch_start_opt else {
        return Err(ApiError(AppError::NotFound("batch not found".into())));
    };

    let feed_rows: Vec<FinFeedingRow> = sqlx::query_as(
        r#"
        SELECT fr.quantity, fr.unit, fr.unit_cost, fuc.factor
        FROM feeding_records fr
        LEFT JOIN feed_unit_conversions fuc
          ON fuc.organization_id = fr.organization_id
         AND fuc.feed_product_id = fr.feed_product_id
         AND fuc.from_unit = fr.unit
         AND fuc.to_unit = 'kg'
        WHERE fr.organization_id = $1 AND fr.batch_id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut costs = CostBreakdown {
        stock_cost: Decimal::ZERO,
        feed_cost: Decimal::ZERO,
        health_and_vaccine_cost: Decimal::ZERO,
        operational_cost: Decimal::ZERO,
    };

    for row in feed_rows {
        if let Some(unit_cost) = row.unit_cost {
            let qty_kg =
                convert_mass_to_kg(row.quantity, &row.unit, row.factor).map_err(ApiError)?;
            costs.feed_cost += (qty_kg * unit_cost).round_dp(2);
        }
    }

    let direct_expenses: Vec<(Option<String>, Decimal)> = sqlx::query_as(
        r#"
        SELECT ec.code, e.total_amount
        FROM expenses e
        LEFT JOIN expense_categories ec ON ec.id = e.category_id
        WHERE e.organization_id = $1 AND e.batch_id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    for (cat_code, total) in direct_expenses {
        classify_and_accumulate_expense(&mut costs, cat_code.as_deref(), total);
    }

    let farm_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT pu.farm_id
        FROM batch_unit_assignments bua
        JOIN production_units pu
          ON pu.organization_id = bua.organization_id AND pu.id = bua.unit_id
        WHERE bua.organization_id = $1 AND bua.batch_id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if !farm_ids.is_empty() {
        let farm_expenses: Vec<FinExpenseRow> = sqlx::query_as(
            r#"
            SELECT e.farm_id, e.expense_date, ec.code AS category_code, e.total_amount
            FROM expenses e
            LEFT JOIN expense_categories ec ON ec.id = e.category_id
            WHERE e.organization_id = $1
              AND e.batch_id IS NULL
              AND e.farm_id = ANY($2)
              AND e.expense_date >= $3
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(&farm_ids)
        .bind(batch_start_date)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        for fe in farm_expenses {
            let Some(farm_id) = fe.farm_id else {
                continue;
            };
            let cohort_weights: Vec<(Uuid, i64)> = sqlx::query_as(
                r#"
                SELECT DISTINCT b.id, COALESCE(pb.quantity, b.initial_count)::bigint
                FROM production_batches b
                JOIN batch_unit_assignments bua
                  ON bua.organization_id = b.organization_id AND bua.batch_id = b.id
                JOIN production_units pu
                  ON pu.organization_id = bua.organization_id AND pu.id = bua.unit_id
                LEFT JOIN population_balances pb
                  ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
                WHERE b.organization_id = $1
                  AND pu.farm_id = $2
                  AND b.status <> 'cancelled'
                  AND b.start_date <= $3
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(farm_id)
            .bind(fe.expense_date)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

            let count = cohort_weights.len() as i64;
            if count == 0 {
                continue;
            }
            let total_weight: i64 = cohort_weights.iter().map(|(_, w)| (*w).max(0)).sum();
            let this_weight: i64 = cohort_weights
                .iter()
                .find(|(bid, _)| *bid == batch_id)
                .map(|(_, w)| (*w).max(0))
                .unwrap_or(0);

            let allocated = if total_weight > 0 {
                (fe.total_amount * Decimal::from(this_weight) / Decimal::from(total_weight))
                    .round_dp(2)
            } else {
                (fe.total_amount / Decimal::from(count)).round_dp(2)
            };
            classify_and_accumulate_expense(&mut costs, fe.category_code.as_deref(), allocated);
        }
    }

    costs.stock_cost = costs.stock_cost.round_dp(2);
    costs.feed_cost = costs.feed_cost.round_dp(2);
    costs.health_and_vaccine_cost = costs.health_and_vaccine_cost.round_dp(2);
    costs.operational_cost = costs.operational_cost.round_dp(2);

    let revenue: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(si.line_total), 0)
        FROM sale_items si
        JOIN sales s ON s.id = si.sale_id AND s.organization_id = si.organization_id
        WHERE s.organization_id = $1 AND s.batch_id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let harvested_live_kg: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(CASE WHEN unit = 'g' THEN quantity / 1000 ELSE quantity END), 0)
        FROM production_outputs
        WHERE organization_id = $1 AND batch_id = $2 AND output_type IN ('meat','fry','cull') AND unit IN ('kg','g')
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let standing_pop: i32 = sqlx::query_scalar(
        "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?
    .unwrap_or(0);

    let latest_abw_g: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(average_weight_g, 0)
        FROM growth_samples
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY sampled_at DESC LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?
    .unwrap_or(Decimal::ZERO);

    let primary_unit_output: Option<(String, Decimal)> = sqlx::query_as(
        r#"
        SELECT unit, COALESCE(SUM(quantity), 0) AS total_qty
        FROM production_outputs
        WHERE organization_id = $1
          AND batch_id = $2
          AND output_type IN ('egg','milk','fry','offspring')
        GROUP BY unit
        ORDER BY total_qty DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let now = Utc::now();
    let pnl = compute_batch_pnl(&costs, revenue, now)
        .map_err(|e| ApiError(AppError::Validation(e.to_string())))?;

    let standing_kg = (Decimal::from(standing_pop) * latest_abw_g) / Decimal::from(1000);
    let basis = if harvested_live_kg > Decimal::ZERO && standing_kg == Decimal::ZERO {
        HppBasis::RealizedHarvestOnly
    } else {
        HppBasis::RealizedPlusStandingBiomass
    };
    let hpp_per_kg_live =
        compute_hpp_per_kg_live(&costs, harvested_live_kg, standing_kg, basis, now).ok();

    let hpp_per_output_unit = primary_unit_output
        .and_then(|(unit, qty)| compute_hpp_per_output_unit(&costs, qty, &unit, now).ok());

    Ok(Json(BatchFinancialSummaryResponse {
        batch_id,
        costs,
        pnl,
        hpp_per_kg_live,
        hpp_per_output_unit,
    }))
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FinancialAccountDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub code: String,
    pub name: String,
    pub account_type: String,
    pub currency: String,
    pub opening_balance: Decimal,
    pub current_balance: Decimal,
    pub is_active: bool,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateFinancialAccountRequest {
    pub code: String,
    pub name: String,
    /// `"cash"`, `"bank"`, `"e_wallet"`, or `"other"`.
    pub account_type: String,
    pub currency: Option<String>,
    pub opening_balance: Option<Decimal>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateFinancialAccountRequest {
    pub name: Option<String>,
    pub is_active: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FinancialLedgerEntryDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub account_id: Uuid,
    pub entry_type: String,
    pub amount: Decimal,
    pub occurred_at: DateTime<Utc>,
    pub reference_type: Option<String>,
    pub reference_id: Option<Uuid>,
    pub notes: Option<String>,
    pub idempotency_key: Uuid,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct FinancialLedgerQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TransferFundsRequest {
    pub from_account_id: Uuid,
    pub to_account_id: Uuid,
    pub amount: Decimal,
    pub occurred_at: Option<DateTime<Utc>>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TransferFundsResponse {
    pub from_account: FinancialAccountDto,
    pub to_account: FinancialAccountDto,
    pub transfer_amount: Decimal,
    pub out_entry_id: Uuid,
    pub in_entry_id: Uuid,
}

fn validate_account_type(raw: &str) -> Result<String, AppError> {
    let norm = raw.trim().to_ascii_lowercase();
    if matches!(norm.as_str(), "cash" | "bank" | "e_wallet" | "other") {
        Ok(norm)
    } else {
        Err(AppError::Validation(format!(
            "unsupported account_type '{raw}'; expected cash, bank, e_wallet, or other"
        )))
    }
}

pub(crate) fn date_to_utc_noon(d: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&d.and_hms_opt(12, 0, 0).unwrap_or_default())
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn post_account_ledger_entry(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    user_id: Uuid,
    account_id: Uuid,
    entry_type: &str,
    signed_amount: Decimal,
    occurred_at: DateTime<Utc>,
    reference_type: Option<&str>,
    reference_id: Option<Uuid>,
    notes: Option<&str>,
    idempotency_key: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let rounded = signed_amount.round_dp(2);
    if rounded == Decimal::ZERO {
        return Ok(None);
    }

    let account: Option<(Decimal, bool)> = sqlx::query_as(
        r#"
        SELECT current_balance, is_active
        FROM financial_accounts
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(org_id)
    .bind(account_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some((_cur_bal, is_active)) = account else {
        return Err(AppError::NotFound("financial account not found".into()));
    };
    if !is_active {
        return Err(AppError::Validation(
            "cannot post ledger entry to inactive financial account".into(),
        ));
    }

    sqlx::query(
        r#"
        UPDATE financial_accounts
        SET current_balance = current_balance + $3,
            version = version + 1,
            updated_by = $4
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(org_id)
    .bind(account_id)
    .bind(rounded)
    .bind(user_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let entry_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO financial_ledger_entries (
            organization_id, account_id, entry_type, amount, occurred_at,
            reference_type, reference_id, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id
        "#,
    )
    .bind(org_id)
    .bind(account_id)
    .bind(entry_type)
    .bind(rounded)
    .bind(occurred_at)
    .bind(reference_type)
    .bind(reference_id)
    .bind(notes)
    .bind(idempotency_key)
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    Ok(Some(entry_id))
}

#[utoipa::path(
    get,
    path = "/api/v1/finance/accounts",
    responses((status = 200, body = [FinancialAccountDto])),
    tag = "Finance & HPP"
)]
pub async fn list_financial_accounts<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<FinancialAccountDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<FinancialAccountDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, account_type, currency::text AS currency,
               opening_balance, current_balance, is_active, notes, version,
               created_at, created_by, updated_at, updated_by
        FROM financial_accounts
        WHERE organization_id = $1
        ORDER BY is_active DESC, code ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/finance/accounts",
    request_body = CreateFinancialAccountRequest,
    responses(
        (status = 201, body = FinancialAccountDto),
        (status = 400, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Finance & HPP"
)]
pub async fn create_financial_account<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<CreateFinancialAccountRequest>,
) -> Result<(axum::http::StatusCode, Json<FinancialAccountDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let code = req.code.trim();
    let name = req.name.trim();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "account code and name must not be empty".into(),
        )));
    }
    let acc_type = validate_account_type(&req.account_type).map_err(ApiError)?;
    let opening = req.opening_balance.unwrap_or(Decimal::ZERO).round_dp(2);
    let idem_key = if opening != Decimal::ZERO {
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?
    } else {
        req.idempotency_key.unwrap_or_else(Uuid::new_v4)
    };
    let currency = req
        .currency
        .as_deref()
        .map(str::trim)
        .filter(|s| s.len() == 3)
        .unwrap_or("IDR")
        .to_ascii_uppercase();

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let row: FinancialAccountDto = sqlx::query_as(
        r#"
        INSERT INTO financial_accounts (
            organization_id, code, name, account_type, currency,
            opening_balance, current_balance, notes, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, 0, $7, $8, $8)
        RETURNING id, organization_id, code, name, account_type, currency::text AS currency,
                  opening_balance, current_balance, is_active, notes, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(code)
    .bind(name)
    .bind(&acc_type)
    .bind(&currency)
    .bind(opening)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut final_row = row;
    if opening != Decimal::ZERO {
        post_account_ledger_entry(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            final_row.id,
            "opening",
            opening,
            Utc::now(),
            Some("financial_accounts"),
            Some(final_row.id),
            Some("Opening balance"),
            idem_key,
        )
        .await
        .map_err(ApiError)?;

        final_row = sqlx::query_as(
            r#"
            SELECT id, organization_id, code, name, account_type, currency::text AS currency,
                   opening_balance, current_balance, is_active, notes, version,
                   created_at, created_by, updated_at, updated_by
            FROM financial_accounts
            WHERE organization_id = $1 AND id = $2
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(final_row.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    let payload = serde_json::to_value(&final_row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "financial_accounts",
        final_row.id,
        "financial_accounts.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "financial_account.created",
        "financial_accounts",
        Some(final_row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(final_row)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/finance/accounts/{id}",
    params(("id" = Uuid, Path, description = "Financial account ID")),
    request_body = UpdateFinancialAccountRequest,
    responses(
        (status = 200, body = FinancialAccountDto),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Finance & HPP"
)]
pub async fn update_financial_account<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(account_id): Path<Uuid>,
    Json(req): Json<UpdateFinancialAccountRequest>,
) -> Result<Json<FinancialAccountDto>, ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    if let Some(ref name) = req.name {
        if name.trim().is_empty() {
            return Err(ApiError(AppError::Validation(
                "account name cannot be empty".into(),
            )));
        }
    }

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let updated: Option<FinancialAccountDto> = sqlx::query_as(
        r#"
        UPDATE financial_accounts
        SET name = COALESCE($3, name),
            is_active = COALESCE($4, is_active),
            notes = COALESCE($5, notes),
            version = version + 1,
            updated_at = now(),
            updated_by = $6
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, code, name, account_type, currency::text AS currency,
                  opening_balance, current_balance, is_active, notes, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(account_id)
    .bind(req.name.as_deref().map(str::trim))
    .bind(req.is_active)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(row) = updated else {
        return Err(ApiError(AppError::NotFound(
            "financial account not found".into(),
        )));
    };

    let payload = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "financial_account.updated",
        "financial_accounts",
        Some(row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(row))
}

#[utoipa::path(
    get,
    path = "/api/v1/finance/accounts/{id}/ledger",
    params(
        ("id" = Uuid, Path, description = "Financial account ID"),
        ("limit" = Option<i64>, Query, description = "Max ledger entries (1..200)")
    ),
    responses(
        (status = 200, body = [FinancialLedgerEntryDto]),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Finance & HPP"
)]
pub async fn list_financial_account_ledger<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(account_id): Path<Uuid>,
    Query(query): Query<FinancialLedgerQuery>,
) -> Result<Json<Vec<FinancialLedgerEntryDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM financial_accounts WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if exists.is_none() {
        return Err(ApiError(AppError::NotFound(
            "financial account not found".into(),
        )));
    }

    let entries: Vec<FinancialLedgerEntryDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, account_id, entry_type, amount, occurred_at,
               reference_type, reference_id, notes, idempotency_key, created_at, created_by
        FROM financial_ledger_entries
        WHERE organization_id = $1 AND account_id = $2
        ORDER BY occurred_at DESC, created_at DESC
        LIMIT $3
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(account_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(entries))
}

#[utoipa::path(
    post,
    path = "/api/v1/finance/accounts/transfer",
    request_body = TransferFundsRequest,
    responses(
        (status = 201, body = TransferFundsResponse),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Finance & HPP"
)]
pub async fn transfer_financial_funds<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<TransferFundsRequest>,
) -> Result<(axum::http::StatusCode, Json<TransferFundsResponse>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    let amount = req.amount.round_dp(2);
    if amount <= Decimal::ZERO {
        return Err(ApiError(AppError::Validation(
            "transfer amount must be > 0".into(),
        )));
    }
    if req.from_account_id == req.to_account_id {
        return Err(ApiError(AppError::Validation(
            "source and destination accounts must differ".into(),
        )));
    }
    let occurred_at = req.occurred_at.unwrap_or_else(Utc::now);

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    // Deterministic UUID lock ordering prevents deadlock on concurrent bidirectional transfers
    let (first_id, second_id) = if req.from_account_id < req.to_account_id {
        (req.from_account_id, req.to_account_id)
    } else {
        (req.to_account_id, req.from_account_id)
    };
    let locked: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT id, currency::text AS currency
        FROM financial_accounts
        WHERE organization_id = $1 AND id IN ($2, $3)
        ORDER BY id ASC
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(first_id)
    .bind(second_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if locked.len() != 2 {
        return Err(ApiError(AppError::NotFound(
            "source or destination financial account not found".into(),
        )));
    }
    if locked[0].1 != locked[1].1 {
        return Err(ApiError(AppError::Validation(
            "inter-account transfer requires matching currency".into(),
        )));
    }

    let out_key = derive_sub_idempotency_key(idempotency_key, b":transfer_out");
    let in_key = derive_sub_idempotency_key(idempotency_key, b":transfer_in");

    let out_entry_id = post_account_ledger_entry(
        &mut tx,
        auth.organization_id.0,
        auth.user_id.0,
        req.from_account_id,
        "transfer_out",
        -amount,
        occurred_at,
        Some("financial_accounts"),
        Some(req.to_account_id),
        req.notes.as_deref(),
        out_key,
    )
    .await
    .map_err(ApiError)?
    .ok_or_else(|| {
        ApiError(AppError::Validation(
            "transfer amount cannot be zero".into(),
        ))
    })?;

    let in_entry_id = post_account_ledger_entry(
        &mut tx,
        auth.organization_id.0,
        auth.user_id.0,
        req.to_account_id,
        "transfer_in",
        amount,
        occurred_at,
        Some("financial_accounts"),
        Some(req.from_account_id),
        req.notes.as_deref(),
        in_key,
    )
    .await
    .map_err(ApiError)?
    .ok_or_else(|| {
        ApiError(AppError::Validation(
            "transfer amount cannot be zero".into(),
        ))
    })?;

    let from_account: FinancialAccountDto = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, account_type, currency::text AS currency,
               opening_balance, current_balance, is_active, notes, version,
               created_at, created_by, updated_at, updated_by
        FROM financial_accounts
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.from_account_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let to_account: FinancialAccountDto = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, account_type, currency::text AS currency,
               opening_balance, current_balance, is_active, notes, version,
               created_at, created_by, updated_at, updated_by
        FROM financial_accounts
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.to_account_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let resp = TransferFundsResponse {
        from_account,
        to_account,
        transfer_amount: amount,
        out_entry_id,
        in_entry_id,
    };
    let payload = serde_json::to_value(&resp).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "financial_accounts",
        req.from_account_id,
        "financial_accounts.transferred",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "financial_account.transferred",
        "financial_accounts",
        Some(req.from_account_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(resp)))
}

pub mod sync_applier;
pub use sync_applier::apply_sync;

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/finance/expense-categories",
            get(list_expense_categories::<S>).post(create_expense_category::<S>),
        )
        .route(
            "/api/v1/finance/expenses",
            get(list_expenses::<S>).post(record_expense::<S>),
        )
        .route(
            "/api/v1/finance/sales",
            get(list_sales::<S>).post(record_sale::<S>),
        )
        .route(
            "/api/v1/finance/accounts",
            get(list_financial_accounts::<S>).post(create_financial_account::<S>),
        )
        .route(
            "/api/v1/finance/accounts/{id}",
            patch(update_financial_account::<S>),
        )
        .route(
            "/api/v1/finance/accounts/{id}/ledger",
            get(list_financial_account_ledger::<S>),
        )
        .route(
            "/api/v1/finance/accounts/transfer",
            post(transfer_financial_funds::<S>),
        )
        .route(
            "/api/v1/batches/{id}/financial-summary",
            get(get_batch_financial_summary::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_expense_categories,
        create_expense_category,
        list_expenses,
        record_expense,
        list_sales,
        record_sale,
        list_financial_accounts,
        create_financial_account,
        update_financial_account,
        list_financial_account_ledger,
        transfer_financial_funds,
        get_batch_financial_summary
    ),
    components(schemas(
        ExpenseCategoryDto,
        CreateExpenseCategoryRequest,
        CreateExpenseRequest, ExpenseDto,
        SaleItemInput, SaleItemDto, SaleDto, CreateSaleRequest, SaleResponse,
        FinancialAccountDto, CreateFinancialAccountRequest, UpdateFinancialAccountRequest,
        FinancialLedgerEntryDto, TransferFundsRequest, TransferFundsResponse,
        CostBreakdown, BatchPnlSummary, CalculationResult<BatchPnlSummary>,
        CalculationResult<String>, BatchFinancialSummaryResponse
    ))
)]
pub struct FinanceApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_derive_sub_idempotency_key_and_account_type() {
        let base = Uuid::new_v4();
        let out_k = derive_sub_idempotency_key(base, b":transfer_out");
        let in_k = derive_sub_idempotency_key(base, b":transfer_in");
        assert_ne!(out_k, in_k);
        assert_ne!(out_k, base);
        assert_eq!(out_k, derive_sub_idempotency_key(base, b":transfer_out"));

        assert_eq!(validate_account_type("E_Wallet").unwrap(), "e_wallet");
        assert!(validate_account_type("crypto").is_err());
    }
}
