use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, Utc};
use infra_auth::{require_idempotency_key, ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{map_sqlx_err, AuditLogger, OutboxWriter};
use mod_calculation::{
    compute_fcr, compute_feeding_variance_percent, compute_ration_requirement, CalculationResult,
    FcrInput, FcrMode, FcrSummary, FeedingRateBasis, RationInput,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{convert_mass_to_kg, AppError};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateWarehouseRequest {
    pub farm_id: Option<Uuid>,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateWarehouseRequest {
    pub farm_id: Option<Uuid>,
    pub name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct WarehouseDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub farm_id: Option<Uuid>,
    pub code: String,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateFeedProductRequest {
    pub sku: String,
    pub name: String,
    pub brand: Option<String>,
    pub pellet_size_mm: Option<Decimal>,
    pub protein_percent: Option<Decimal>,
    pub default_unit: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateFeedProductRequest {
    pub name: Option<String>,
    pub brand: Option<String>,
    pub pellet_size_mm: Option<Decimal>,
    pub protein_percent: Option<Decimal>,
    pub default_unit: Option<String>,
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FeedProductDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub sku: String,
    pub name: String,
    pub brand: Option<String>,
    pub pellet_size_mm: Option<Decimal>,
    pub protein_percent: Option<Decimal>,
    pub default_unit: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FeedUnitConversionDto {
    pub organization_id: Uuid,
    pub feed_product_id: Uuid,
    pub from_unit: String,
    pub to_unit: String,
    pub factor: Decimal,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateFeedUnitConversionRequest {
    pub from_unit: String,
    pub to_unit: String,
    pub factor: Decimal,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateFeedUnitConversionRequest {
    pub factor: Decimal,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InventoryLineInput {
    pub feed_product_id: Uuid,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_cost: Option<Decimal>,
    pub lot_code: Option<String>,
    pub expiry_date: Option<NaiveDate>,
    pub batch_id: Option<Uuid>,
    #[serde(default)]
    pub destination_warehouse_id: Option<Uuid>,
    #[serde(default)]
    pub direction: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateInventoryTxRequest {
    pub warehouse_id: Uuid,
    pub transaction_type: String,
    pub occurred_at: DateTime<Utc>,
    pub reference_code: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub reversal_of: Option<Uuid>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
    pub lines: Vec<InventoryLineInput>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ReverseInventoryTxRequest {
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub occurred_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InventoryTxResponse {
    pub id: Uuid,
    pub transaction_type: String,
    pub status: String,
    pub lines_count: usize,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct InventoryTransactionLineDto {
    pub id: Uuid,
    pub transaction_id: Uuid,
    pub feed_product_id: Uuid,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_cost: Option<Decimal>,
    pub lot_code: Option<String>,
    pub expiry_date: Option<NaiveDate>,
    pub destination_warehouse_id: Option<Uuid>,
    pub batch_id: Option<Uuid>,
    pub direction: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InventoryTransactionDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub warehouse_id: Uuid,
    pub transaction_type: String,
    pub status: String,
    pub occurred_at: DateTime<Utc>,
    pub reference_code: Option<String>,
    pub notes: Option<String>,
    pub reversal_of: Option<Uuid>,
    pub idempotency_key: Uuid,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
    pub lines: Vec<InventoryTransactionLineDto>,
}

#[derive(Debug, Deserialize)]
pub struct InventoryTxQuery {
    pub warehouse_id: Option<Uuid>,
    pub transaction_type: Option<String>,
    pub status: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RecordFeedingRequest {
    pub batch_id: Uuid,
    pub enclosure_id: Uuid,
    pub warehouse_id: Option<Uuid>,
    pub feed_product_id: Uuid,
    pub lot_code: Option<String>,
    pub fed_at: DateTime<Utc>,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_cost: Option<Decimal>,
    pub feeding_method: Option<String>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FeedingRecordResponse {
    pub id: Uuid,
    pub batch_id: Uuid,
    pub quantity_kg: Decimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended_daily_feed_kg: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feeding_variance_percent: Option<Decimal>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FeedingVarianceDto {
    pub batch_id: Uuid,
    pub target_date: NaiveDate,
    pub actual_daily_feed_kg: Decimal,
    pub recommended_daily_feed_kg: Decimal,
    pub variance: CalculationResult<Decimal>,
    pub growth_stage_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FeedingRecordDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub batch_id: Uuid,
    pub unit_id: Uuid,
    pub warehouse_id: Option<Uuid>,
    pub feed_product_id: Uuid,
    pub inventory_line_id: Option<Uuid>,
    pub fed_at: DateTime<Utc>,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_cost: Option<Decimal>,
    pub feeding_method: Option<String>,
    pub notes: Option<String>,
    pub version: i32,
    pub idempotency_key: Uuid,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct FeedingListQuery {
    pub batch_id: Option<Uuid>,
    pub enclosure_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct FcrQuery {
    pub mode: Option<FcrMode>,
}

#[derive(Debug, Deserialize)]
pub struct InventoryBalanceQuery {
    pub warehouse_id: Option<Uuid>,
    pub feed_product_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct InventoryBalanceDto {
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub warehouse_name: String,
    pub feed_product_id: Uuid,
    pub product_sku: String,
    pub product_name: String,
    pub default_unit: String,
    pub lot_code: String,
    pub quantity: Decimal,
    pub version: i32,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/api/v1/warehouses",
    responses((status = 200, body = [WarehouseDto])),
    tag = "Feeding & Inventory"
)]
pub async fn list_warehouses<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<WarehouseDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<WarehouseDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, farm_id, code, name, created_at, created_by, updated_at, updated_by
        FROM warehouses
        WHERE organization_id = $1
        ORDER BY created_at DESC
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
    path = "/api/v1/warehouses",
    request_body = CreateWarehouseRequest,
    responses((status = 201, body = WarehouseDto)),
    tag = "Feeding & Inventory"
)]
pub async fn create_warehouse<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateWarehouseRequest>,
) -> Result<(axum::http::StatusCode, Json<WarehouseDto>), ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: WarehouseDto = sqlx::query_as(
        r#"
        INSERT INTO warehouses (organization_id, farm_id, code, name, created_by)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, organization_id, farm_id, code, name, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.farm_id)
    .bind(req.code.trim())
    .bind(req.name.trim())
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "warehouses",
        row.id,
        "warehouses.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "warehouse.created",
        "warehouses",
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
    path = "/api/v1/feed-products",
    responses((status = 200, body = [FeedProductDto])),
    tag = "Feeding & Inventory"
)]
pub async fn list_feed_products<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<FeedProductDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<FeedProductDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, sku, name, brand, pellet_size_mm, protein_percent,
               default_unit, is_active, created_at, created_by, updated_at, updated_by
        FROM feed_products
        WHERE organization_id = $1 AND is_active = true
        ORDER BY name ASC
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
    path = "/api/v1/feed-products",
    request_body = CreateFeedProductRequest,
    responses((status = 201, body = FeedProductDto)),
    tag = "Feeding & Inventory"
)]
pub async fn create_feed_product<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateFeedProductRequest>,
) -> Result<(axum::http::StatusCode, Json<FeedProductDto>), ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: FeedProductDto = sqlx::query_as(
        r#"
        INSERT INTO feed_products (organization_id, sku, name, brand, pellet_size_mm, protein_percent, default_unit, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id, organization_id, sku, name, brand, pellet_size_mm, protein_percent,
                  default_unit, is_active, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.sku.trim())
    .bind(req.name.trim())
    .bind(&req.brand)
    .bind(req.pellet_size_mm)
    .bind(req.protein_percent)
    .bind(req.default_unit.as_deref().unwrap_or("kg"))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feed_products",
        row.id,
        "feed_products.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feed_product.created",
        "feed_products",
        Some(row.id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[derive(sqlx::FromRow)]
struct InventoryTxHeaderRow {
    id: Uuid,
    organization_id: Uuid,
    warehouse_id: Uuid,
    transaction_type: String,
    status: String,
    occurred_at: DateTime<Utc>,
    reference_code: Option<String>,
    notes: Option<String>,
    reversal_of: Option<Uuid>,
    idempotency_key: Uuid,
    created_at: DateTime<Utc>,
    created_by: Option<Uuid>,
    updated_at: DateTime<Utc>,
    updated_by: Option<Uuid>,
}

pub(crate) async fn convert_feed_qty_to_kg(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    feed_product_id: Uuid,
    quantity: Decimal,
    unit: &str,
) -> Result<Decimal, AppError> {
    let custom_factor: Option<Decimal> = sqlx::query_scalar(
        r#"
        SELECT factor FROM feed_unit_conversions
        WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = 'kg'
        "#,
    )
    .bind(org_id)
    .bind(feed_product_id)
    .bind(unit)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    convert_mass_to_kg(quantity, unit, custom_factor)
}

pub(crate) async fn apply_warehouse_balance_delta(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    actor_id: Uuid,
    warehouse_id: Uuid,
    feed_product_id: Uuid,
    lot_code: &str,
    delta_kg: Decimal,
) -> Result<Decimal, AppError> {
    let current_bal: Option<Decimal> = sqlx::query_scalar(
        r#"
        SELECT quantity FROM inventory_balances
        WHERE organization_id = $1 AND warehouse_id = $2 AND feed_product_id = $3 AND lot_code = $4
        FOR UPDATE
        "#,
    )
    .bind(org_id)
    .bind(warehouse_id)
    .bind(feed_product_id)
    .bind(lot_code)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let available = current_bal.unwrap_or(Decimal::ZERO);
    let next_bal = available + delta_kg;
    if next_bal < Decimal::ZERO {
        return Err(AppError::InsufficientBalance(format!(
            "warehouse inventory cannot go negative (available: {available}, requested delta: {delta_kg})"
        )));
    }

    sqlx::query(
        r#"
        INSERT INTO inventory_balances (organization_id, warehouse_id, feed_product_id, lot_code, quantity, updated_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (organization_id, warehouse_id, feed_product_id, lot_code)
        DO UPDATE SET quantity = EXCLUDED.quantity, version = inventory_balances.version + 1, updated_by = EXCLUDED.updated_by
        "#,
    )
    .bind(org_id)
    .bind(warehouse_id)
    .bind(feed_product_id)
    .bind(lot_code)
    .bind(next_bal)
    .bind(actor_id)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    Ok(next_bal)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn apply_inventory_line_balance_effect(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    actor_id: Uuid,
    source_warehouse_id: Uuid,
    transaction_type: &str,
    feed_product_id: Uuid,
    quantity: Decimal,
    unit: &str,
    lot_code: &str,
    destination_warehouse_id: Option<Uuid>,
    direction: &str,
) -> Result<(), AppError> {
    let qty_kg = convert_feed_qty_to_kg(conn, org_id, feed_product_id, quantity, unit).await?;
    match transaction_type {
        "receipt" | "return" => {
            apply_warehouse_balance_delta(
                conn,
                org_id,
                actor_id,
                source_warehouse_id,
                feed_product_id,
                lot_code,
                qty_kg,
            )
            .await?;
        }
        "issue" => {
            apply_warehouse_balance_delta(
                conn,
                org_id,
                actor_id,
                source_warehouse_id,
                feed_product_id,
                lot_code,
                -qty_kg,
            )
            .await?;
        }
        "adjustment" => {
            let signed = if direction == "out" { -qty_kg } else { qty_kg };
            apply_warehouse_balance_delta(
                conn,
                org_id,
                actor_id,
                source_warehouse_id,
                feed_product_id,
                lot_code,
                signed,
            )
            .await?;
        }
        "transfer" => {
            let Some(dest_wh) = destination_warehouse_id else {
                return Err(AppError::Validation(
                    "destination_warehouse_id is required on every line of a transfer transaction"
                        .into(),
                ));
            };
            if dest_wh == source_warehouse_id {
                return Err(AppError::Validation(
                    "destination_warehouse_id must differ from source warehouse_id".into(),
                ));
            }
            let dest_exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM warehouses WHERE organization_id = $1 AND id = $2)",
            )
            .bind(org_id)
            .bind(dest_wh)
            .fetch_one(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;
            if !dest_exists {
                return Err(AppError::NotFound("destination warehouse not found".into()));
            }

            if source_warehouse_id < dest_wh {
                apply_warehouse_balance_delta(
                    conn,
                    org_id,
                    actor_id,
                    source_warehouse_id,
                    feed_product_id,
                    lot_code,
                    -qty_kg,
                )
                .await?;
                apply_warehouse_balance_delta(
                    conn,
                    org_id,
                    actor_id,
                    dest_wh,
                    feed_product_id,
                    lot_code,
                    qty_kg,
                )
                .await?;
            } else {
                apply_warehouse_balance_delta(
                    conn,
                    org_id,
                    actor_id,
                    dest_wh,
                    feed_product_id,
                    lot_code,
                    qty_kg,
                )
                .await?;
                apply_warehouse_balance_delta(
                    conn,
                    org_id,
                    actor_id,
                    source_warehouse_id,
                    feed_product_id,
                    lot_code,
                    -qty_kg,
                )
                .await?;
            }
        }
        other => {
            return Err(AppError::Validation(format!(
                "unsupported transaction_type '{other}'"
            )));
        }
    }
    Ok(())
}

pub(crate) fn resolve_effective_line_direction(
    transaction_type: &str,
    requested_direction: Option<&str>,
) -> Result<&'static str, AppError> {
    match transaction_type {
        "receipt" | "return" => {
            if requested_direction.is_some_and(|d| d.trim() == "out") {
                return Err(AppError::Validation(format!(
                    "transaction_type '{transaction_type}' cannot have direction 'out'"
                )));
            }
            Ok("in")
        }
        "issue" | "transfer" => {
            if requested_direction.is_some_and(|d| d.trim() == "in") {
                return Err(AppError::Validation(format!(
                    "transaction_type '{transaction_type}' cannot have direction 'in'"
                )));
            }
            Ok("out")
        }
        "adjustment" => match requested_direction.map(str::trim) {
            None | Some("in") => Ok("in"),
            Some("out") => Ok("out"),
            Some(other) => Err(AppError::Validation(format!(
                "unsupported adjustment direction '{other}'; expected 'in' or 'out'"
            ))),
        },
        other => Err(AppError::Validation(format!(
            "unsupported transaction_type '{other}'"
        ))),
    }
}

pub(crate) fn validate_inventory_tx_lines(
    transaction_type: &str,
    source_warehouse_id: Uuid,
    lines: &[InventoryLineInput],
) -> Result<(), AppError> {
    if lines.is_empty() {
        return Err(AppError::Validation(
            "inventory transaction requires at least one line".into(),
        ));
    }
    let mut transfer_dest: Option<Uuid> = None;
    for line in lines {
        if line.quantity <= Decimal::ZERO {
            return Err(AppError::Validation(
                "inventory transaction line quantity must be > 0".into(),
            ));
        }
        validate_feed_unit_code(line.unit.trim())?;
        resolve_effective_line_direction(transaction_type, line.direction.as_deref())?;
        if transaction_type == "transfer" {
            let Some(dest) = line.destination_warehouse_id else {
                return Err(AppError::Validation(
                    "destination_warehouse_id is required on transfer lines".into(),
                ));
            };
            if dest == source_warehouse_id {
                return Err(AppError::Validation(
                    "destination_warehouse_id must differ from warehouse_id".into(),
                ));
            }
            if let Some(prev) = transfer_dest {
                if prev != dest {
                    return Err(AppError::Validation(
                        "all lines in a transfer transaction must target the same destination_warehouse_id".into(),
                    ));
                }
            } else {
                transfer_dest = Some(dest);
            }
        }
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/v1/inventory/transactions",
    params(
        ("warehouse_id" = Option<Uuid>, Query, description = "Filter by warehouse ID"),
        ("transaction_type" = Option<String>, Query, description = "Filter by transaction type"),
        ("status" = Option<String>, Query, description = "Filter by status (draft, posted, voided)"),
        ("limit" = Option<i64>, Query, description = "Page limit (1..200)")
    ),
    responses((status = 200, body = [InventoryTransactionDto])),
    tag = "Feeding & Inventory"
)]
pub async fn list_inventory_transactions<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<InventoryTxQuery>,
) -> Result<Json<Vec<InventoryTransactionDto>>, ApiError> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let headers: Vec<InventoryTxHeaderRow> = sqlx::query_as(
        r#"
        SELECT id, organization_id, warehouse_id, transaction_type, status, occurred_at,
               reference_code, notes, reversal_of, idempotency_key,
               created_at, created_by, updated_at, updated_by
        FROM inventory_transactions
        WHERE organization_id = $1
          AND ($2::uuid IS NULL OR warehouse_id = $2)
          AND ($3::text IS NULL OR transaction_type = $3)
          AND ($4::text IS NULL OR status = $4)
        ORDER BY occurred_at DESC, created_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.warehouse_id)
    .bind(query.transaction_type.as_deref())
    .bind(query.status.as_deref())
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let tx_ids: Vec<Uuid> = headers.iter().map(|h| h.id).collect();
    let lines: Vec<InventoryTransactionLineDto> = if tx_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            r#"
            SELECT id, transaction_id, feed_product_id, quantity, unit, unit_cost,
                   lot_code, expiry_date, destination_warehouse_id, batch_id, direction, created_at
            FROM inventory_transaction_lines
            WHERE organization_id = $1 AND transaction_id = ANY($2)
            ORDER BY created_at ASC
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(&tx_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?
    };

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut line_map: std::collections::HashMap<Uuid, Vec<InventoryTransactionLineDto>> =
        std::collections::HashMap::new();
    for line in lines {
        line_map.entry(line.transaction_id).or_default().push(line);
    }

    let out = headers
        .into_iter()
        .map(|h| InventoryTransactionDto {
            id: h.id,
            organization_id: h.organization_id,
            warehouse_id: h.warehouse_id,
            transaction_type: h.transaction_type,
            status: h.status,
            occurred_at: h.occurred_at,
            reference_code: h.reference_code,
            notes: h.notes,
            reversal_of: h.reversal_of,
            idempotency_key: h.idempotency_key,
            created_at: h.created_at,
            created_by: h.created_by,
            updated_at: h.updated_at,
            updated_by: h.updated_by,
            lines: line_map.remove(&h.id).unwrap_or_default(),
        })
        .collect();

    Ok(Json(out))
}

#[utoipa::path(
    post,
    path = "/api/v1/inventory/transactions",
    request_body = CreateInventoryTxRequest,
    responses((status = 201, body = InventoryTxResponse)),
    tag = "Feeding & Inventory"
)]
pub async fn create_inventory_transaction<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<CreateInventoryTxRequest>,
) -> Result<(axum::http::StatusCode, Json<InventoryTxResponse>), ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    let tx_type = req.transaction_type.trim().to_string();
    let tx_status = req
        .status
        .as_deref()
        .map(str::trim)
        .unwrap_or("posted")
        .to_string();
    if !matches!(tx_status.as_str(), "draft" | "posted") {
        return Err(ApiError(AppError::Validation(
            "initial inventory transaction status must be 'draft' or 'posted'".into(),
        )));
    }
    validate_inventory_tx_lines(&tx_type, req.warehouse_id, &req.lines).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let (tx_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO inventory_transactions (
            organization_id, warehouse_id, transaction_type, status, occurred_at,
            reference_code, notes, reversal_of, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.warehouse_id)
    .bind(&tx_type)
    .bind(&tx_status)
    .bind(req.occurred_at)
    .bind(&req.reference_code)
    .bind(&req.notes)
    .bind(req.reversal_of)
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    for line in &req.lines {
        let lot = line.lot_code.as_deref().unwrap_or("DEFAULT");
        let unit = line.unit.trim();
        let direction = resolve_effective_line_direction(&tx_type, line.direction.as_deref())
            .map_err(ApiError)?;

        if tx_status == "posted" {
            apply_inventory_line_balance_effect(
                &mut tx,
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
            .map_err(ApiError)?;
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
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    let snapshot = serde_json::json!({
        "id": tx_id,
        "warehouse_id": req.warehouse_id,
        "transaction_type": tx_type,
        "status": tx_status,
        "lines_count": req.lines.len(),
    });
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "inventory_transactions",
        tx_id,
        if tx_status == "posted" {
            "inventory_transactions.posted"
        } else {
            "inventory_transactions.drafted"
        },
        snapshot.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        if tx_status == "posted" {
            "inventory_transaction.posted"
        } else {
            "inventory_transaction.drafted"
        },
        "inventory_transactions",
        Some(tx_id),
        None,
        Some(snapshot),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(InventoryTxResponse {
            id: tx_id,
            transaction_type: tx_type,
            status: tx_status,
            lines_count: req.lines.len(),
            created_at,
            created_by,
        }),
    ))
}

#[derive(sqlx::FromRow)]
struct PostInventoryHeaderRow {
    warehouse_id: Uuid,
    transaction_type: String,
    status: String,
    created_at: DateTime<Utc>,
    created_by: Option<Uuid>,
}

#[utoipa::path(
    post,
    path = "/api/v1/inventory/transactions/{id}/post",
    params(("id" = Uuid, Path, description = "Draft Inventory Transaction ID")),
    responses((status = 200, body = InventoryTxResponse)),
    tag = "Feeding & Inventory"
)]
pub async fn post_inventory_transaction<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(tx_id): Path<Uuid>,
) -> Result<Json<InventoryTxResponse>, ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let header: Option<PostInventoryHeaderRow> = sqlx::query_as(
        r#"
        SELECT warehouse_id, transaction_type, status, created_at, created_by
        FROM inventory_transactions
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(PostInventoryHeaderRow {
        warehouse_id,
        transaction_type,
        status,
        created_at,
        created_by,
    }) = header
    else {
        return Err(ApiError(AppError::NotFound(
            "inventory transaction not found".into(),
        )));
    };
    if status != "draft" {
        return Err(ApiError(AppError::Conflict(format!(
            "cannot post inventory transaction with status '{status}'; expected 'draft'"
        ))));
    }

    let lines: Vec<InventoryTransactionLineDto> = sqlx::query_as(
        r#"
        SELECT id, transaction_id, feed_product_id, quantity, unit, unit_cost,
               lot_code, expiry_date, destination_warehouse_id, batch_id, direction, created_at
        FROM inventory_transaction_lines
        WHERE organization_id = $1 AND transaction_id = $2
        ORDER BY created_at ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    for line in &lines {
        let lot = line.lot_code.as_deref().unwrap_or("DEFAULT");
        apply_inventory_line_balance_effect(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            warehouse_id,
            &transaction_type,
            line.feed_product_id,
            line.quantity,
            &line.unit,
            lot,
            line.destination_warehouse_id,
            &line.direction,
        )
        .await
        .map_err(ApiError)?;
    }

    sqlx::query(
        "UPDATE inventory_transactions SET status = 'posted', updated_by = $3 WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let resp = InventoryTxResponse {
        id: tx_id,
        transaction_type,
        status: "posted".into(),
        lines_count: lines.len(),
        created_at,
        created_by,
    };
    let snap = serde_json::to_value(&resp).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "inventory_transactions",
        tx_id,
        "inventory_transactions.posted",
        snap.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "inventory_transaction.posted",
        "inventory_transactions",
        Some(tx_id),
        Some(serde_json::json!({ "status": "draft" })),
        Some(snap),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(resp))
}

#[utoipa::path(
    post,
    path = "/api/v1/inventory/transactions/{id}/void",
    params(("id" = Uuid, Path, description = "Draft Inventory Transaction ID")),
    responses((status = 200, body = InventoryTxResponse)),
    tag = "Feeding & Inventory"
)]
pub async fn void_inventory_transaction<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(tx_id): Path<Uuid>,
) -> Result<Json<InventoryTxResponse>, ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let header: Option<(String, String, DateTime<Utc>, Option<Uuid>)> = sqlx::query_as(
        r#"
        SELECT transaction_type, status, created_at, created_by
        FROM inventory_transactions
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((transaction_type, status, created_at, created_by)) = header else {
        return Err(ApiError(AppError::NotFound(
            "inventory transaction not found".into(),
        )));
    };
    if status == "posted" {
        return Err(ApiError(AppError::Conflict(
            "posted inventory transactions are immutable; use /reverse to record a compensating entry".into(),
        )));
    }
    if status == "voided" {
        return Err(ApiError(AppError::Conflict(
            "inventory transaction is already voided".into(),
        )));
    }

    let lines_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_transaction_lines WHERE organization_id = $1 AND transaction_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        "UPDATE inventory_transactions SET status = 'voided', updated_by = $3 WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let resp = InventoryTxResponse {
        id: tx_id,
        transaction_type,
        status: "voided".into(),
        lines_count: usize::try_from(lines_count).unwrap_or(0),
        created_at,
        created_by,
    };
    let snap = serde_json::to_value(&resp).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "inventory_transactions",
        tx_id,
        "inventory_transactions.voided",
        snap.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "inventory_transaction.voided",
        "inventory_transactions",
        Some(tx_id),
        Some(serde_json::json!({ "status": "draft" })),
        Some(snap),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(resp))
}

#[utoipa::path(
    post,
    path = "/api/v1/inventory/transactions/{id}/reverse",
    params(("id" = Uuid, Path, description = "Posted Inventory Transaction ID")),
    request_body = ReverseInventoryTxRequest,
    responses((status = 201, body = InventoryTxResponse)),
    tag = "Feeding & Inventory"
)]
pub async fn reverse_inventory_transaction<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Path(tx_id): Path<Uuid>,
    Json(req): Json<ReverseInventoryTxRequest>,
) -> Result<(axum::http::StatusCode, Json<InventoryTxResponse>), ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let orig_opt: Option<(Uuid, String, String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT warehouse_id, transaction_type, status, reference_code
        FROM inventory_transactions
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((orig_warehouse_id, orig_type, orig_status, orig_ref)) = orig_opt else {
        return Err(ApiError(AppError::NotFound(
            "inventory transaction not found".into(),
        )));
    };
    if orig_status != "posted" {
        return Err(ApiError(AppError::Validation(format!(
            "only posted inventory transactions can be reversed (status: '{orig_status}')"
        ))));
    }
    let already_reversed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM inventory_transactions WHERE organization_id = $1 AND reversal_of = $2)",
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if already_reversed {
        return Err(ApiError(AppError::Conflict(
            "inventory transaction has already been reversed".into(),
        )));
    }

    let orig_lines: Vec<InventoryTransactionLineDto> = sqlx::query_as(
        r#"
        SELECT id, transaction_id, feed_product_id, quantity, unit, unit_cost,
               lot_code, expiry_date, destination_warehouse_id, batch_id, direction, created_at
        FROM inventory_transaction_lines
        WHERE organization_id = $1 AND transaction_id = $2
        ORDER BY created_at ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(tx_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if orig_lines.is_empty() {
        return Err(ApiError(AppError::Validation(
            "cannot reverse an inventory transaction with no lines".into(),
        )));
    }

    let (rev_warehouse_id, rev_tx_type, swapped_dest): (Uuid, String, Option<Uuid>) =
        match orig_type.as_str() {
            "receipt" | "return" => (orig_warehouse_id, "adjustment".into(), None),
            "issue" => (orig_warehouse_id, "return".into(), None),
            "adjustment" => (orig_warehouse_id, "adjustment".into(), None),
            "transfer" => {
                let first_dest = orig_lines
                    .first()
                    .and_then(|l| l.destination_warehouse_id)
                    .ok_or_else(|| {
                        ApiError(AppError::Validation(
                            "original transfer transaction is missing destination_warehouse_id"
                                .into(),
                        ))
                    })?;
                if orig_lines
                    .iter()
                    .any(|l| l.destination_warehouse_id != Some(first_dest))
                {
                    return Err(ApiError(AppError::Validation(
                        "cannot automatically reverse transfer with mixed destination warehouses"
                            .into(),
                    )));
                }
                (first_dest, "transfer".into(), Some(orig_warehouse_id))
            }
            other => {
                return Err(ApiError(AppError::Validation(format!(
                    "unsupported transaction_type '{other}' for reversal"
                ))));
            }
        };

    let occurred_at = req.occurred_at.unwrap_or_else(Utc::now);
    let notes = req
        .reason
        .unwrap_or_else(|| format!("Reversal of inventory transaction {tx_id}"));

    let (rev_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO inventory_transactions (
            organization_id, warehouse_id, transaction_type, status, occurred_at,
            reference_code, notes, reversal_of, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, 'posted', $4, $5, $6, $7, $8, $9)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(rev_warehouse_id)
    .bind(&rev_tx_type)
    .bind(occurred_at)
    .bind(orig_ref)
    .bind(&notes)
    .bind(tx_id)
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    for line in &orig_lines {
        let lot = line.lot_code.as_deref().unwrap_or("DEFAULT");
        let (rev_dir, rev_dest): (&'static str, Option<Uuid>) = match orig_type.as_str() {
            "receipt" | "return" => ("out", None),
            "issue" => ("in", None),
            "adjustment" => {
                if line.direction == "out" {
                    ("in", None)
                } else {
                    ("out", None)
                }
            }
            "transfer" => ("out", swapped_dest),
            _ => unreachable!(),
        };

        apply_inventory_line_balance_effect(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            rev_warehouse_id,
            &rev_tx_type,
            line.feed_product_id,
            line.quantity,
            &line.unit,
            lot,
            rev_dest,
            rev_dir,
        )
        .await
        .map_err(ApiError)?;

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
        .bind(rev_id)
        .bind(line.feed_product_id)
        .bind(line.quantity)
        .bind(&line.unit)
        .bind(line.unit_cost)
        .bind(lot)
        .bind(line.expiry_date)
        .bind(rev_dest)
        .bind(line.batch_id)
        .bind(rev_dir)
        .bind(auth.user_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    let resp = InventoryTxResponse {
        id: rev_id,
        transaction_type: rev_tx_type,
        status: "posted".into(),
        lines_count: orig_lines.len(),
        created_at,
        created_by,
    };
    let snap = serde_json::to_value(&resp).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "inventory_transactions",
        rev_id,
        "inventory_transactions.reversed",
        snap.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "inventory_transaction.reversed",
        "inventory_transactions",
        Some(rev_id),
        Some(serde_json::json!({ "reversed_transaction_id": tx_id })),
        Some(snap),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(resp)))
}

#[utoipa::path(
    get,
    path = "/api/v1/feeding",
    params(
        ("batch_id" = Option<Uuid>, Query, description = "Filter by batch ID"),
        ("enclosure_id" = Option<Uuid>, Query, description = "Filter by enclosure ID"),
        ("limit" = Option<i64>, Query, description = "Page limit (1..200)")
    ),
    responses((status = 200, body = [FeedingRecordDto])),
    tag = "Feeding & Inventory"
)]
pub async fn list_feeding_records<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<FeedingListQuery>,
) -> Result<Json<Vec<FeedingRecordDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<FeedingRecordDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, batch_id, unit_id, warehouse_id, feed_product_id,
               inventory_line_id, fed_at, quantity, unit, unit_cost, feeding_method,
               notes, version, idempotency_key, created_at, created_by, updated_at, updated_by
        FROM feeding_records
        WHERE organization_id = $1
          AND ($2::uuid IS NULL OR batch_id = $2)
          AND ($3::uuid IS NULL OR unit_id = $3)
        ORDER BY fed_at DESC, created_at DESC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.batch_id)
    .bind(query.enclosure_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/feeding",
    request_body = RecordFeedingRequest,
    responses((status = 201, body = FeedingRecordResponse)),
    tag = "Feeding & Inventory"
)]
pub async fn record_feeding<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<RecordFeedingRequest>,
) -> Result<(axum::http::StatusCode, Json<FeedingRecordResponse>), ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    if req.quantity <= Decimal::ZERO {
        return Err(ApiError(AppError::Validation(
            "feeding quantity must be > 0".into(),
        )));
    }
    validate_feed_unit_code(req.unit.trim()).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let batch_status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM production_batches WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(batch_status) = batch_status else {
        return Err(ApiError(AppError::NotFound("batch not found".into())));
    };
    if matches!(batch_status.as_str(), "completed" | "cancelled") {
        return Err(ApiError(AppError::Validation(format!(
            "batch has terminal status '{batch_status}'; feeding records cannot be added"
        ))));
    }

    let qty_kg = convert_feed_qty_to_kg(
        &mut tx,
        auth.organization_id.0,
        req.feed_product_id,
        req.quantity,
        req.unit.trim(),
    )
    .await
    .map_err(ApiError)?;
    let mut inv_line_id: Option<Uuid> = None;

    if let Some(wh_id) = req.warehouse_id {
        let lot = req.lot_code.as_deref().unwrap_or("DEFAULT");
        apply_warehouse_balance_delta(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            wh_id,
            req.feed_product_id,
            lot,
            -qty_kg,
        )
        .await
        .map_err(ApiError)?;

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
        .bind(req.fed_at)
        .bind(&req.notes)
        .bind(idempotency_key)
        .bind(auth.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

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
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        inv_line_id = Some(line_id);
    }

    let (feeding_id, created_at, created_by): (Uuid, DateTime<Utc>, Option<Uuid>) = sqlx::query_as(
        r#"
        INSERT INTO feeding_records (
            organization_id, batch_id, unit_id, warehouse_id, feed_product_id, inventory_line_id,
            fed_at, quantity, unit, unit_cost, feeding_method, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
        RETURNING id, created_at, created_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(req.enclosure_id)
    .bind(req.warehouse_id)
    .bind(req.feed_product_id)
    .bind(inv_line_id)
    .bind(req.fed_at)
    .bind(req.quantity)
    .bind(req.unit.trim())
    .bind(req.unit_cost)
    .bind(&req.feeding_method)
    .bind(&req.notes)
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::json!({
        "id": feeding_id,
        "batch_id": req.batch_id,
        "feed_product_id": req.feed_product_id,
        "quantity_kg": qty_kg,
    });
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feeding_records",
        feeding_id,
        "feeding_records.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feeding.recorded",
        "feeding_records",
        Some(feeding_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    let variance_eval = evaluate_batch_daily_feeding_variance(
        &mut tx,
        auth.organization_id.0,
        req.batch_id,
        req.fed_at.date_naive(),
        Utc::now(),
    )
    .await
    .ok()
    .flatten();

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(FeedingRecordResponse {
            id: feeding_id,
            batch_id: req.batch_id,
            quantity_kg: qty_kg,
            recommended_daily_feed_kg: variance_eval.as_ref().map(|v| v.recommended_daily_feed_kg),
            feeding_variance_percent: variance_eval.as_ref().map(|v| v.variance.value),
            created_at,
            created_by,
        }),
    ))
}

#[derive(sqlx::FromRow)]
struct BatchGuidelineCandidate {
    stage_name: String,
    min_weight_g: Option<Decimal>,
    max_weight_g: Option<Decimal>,
    min_age_days: Option<i32>,
    max_age_days: Option<i32>,
    feeding_rate_value: Decimal,
    feeding_rate_basis: String,
    meals_per_day: Option<i32>,
    profile_version: i32,
}

#[derive(sqlx::FromRow)]
struct BatchFeedingVarianceMeta {
    production_profile_id: Option<Uuid>,
    start_date: NaiveDate,
    initial_avg_weight_g: Option<Decimal>,
    active_pop: i32,
}

pub(crate) async fn evaluate_batch_daily_feeding_variance(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    batch_id: Uuid,
    target_date: NaiveDate,
    now: DateTime<Utc>,
) -> Result<Option<FeedingVarianceDto>, AppError> {
    let batch_meta: Option<BatchFeedingVarianceMeta> = sqlx::query_as(
        r#"
        SELECT b.production_profile_id, b.start_date, b.initial_avg_weight_g,
               COALESCE(pb.quantity, b.initial_count) AS active_pop
        FROM production_batches b
        LEFT JOIN population_balances pb
          ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
        WHERE b.organization_id = $1 AND b.id = $2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(BatchFeedingVarianceMeta {
        production_profile_id: Some(profile_id),
        start_date,
        initial_avg_weight_g: init_abw,
        active_pop,
    }) = batch_meta
    else {
        return Ok(None);
    };

    let latest_sample: Option<(DateTime<Utc>, Option<Decimal>)> = sqlx::query_as(
        r#"
        SELECT sampled_at, average_weight_g
        FROM growth_samples
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY sampled_at DESC, created_at DESC
        LIMIT 1
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let effective_abw = latest_sample
        .as_ref()
        .and_then(|(_, abw)| *abw)
        .or(init_abw);
    let age_days = (target_date - start_date).num_days().max(0);

    let candidates: Vec<BatchGuidelineCandidate> = sqlx::query_as(
        r#"
        SELECT gs.name AS stage_name, gs.min_weight_g, gs.max_weight_g, gs.min_age_days, gs.max_age_days,
               fg.feeding_rate_value, fg.feeding_rate_basis, fg.meals_per_day, spp.version AS profile_version
        FROM growth_stages gs
        JOIN feeding_guidelines fg
          ON fg.organization_id = gs.organization_id
         AND fg.growth_stage_id = gs.id
         AND fg.is_active = true
        JOIN species_production_profiles spp
          ON spp.organization_id = gs.organization_id
         AND spp.id = gs.production_profile_id
        WHERE gs.organization_id = $1 AND gs.production_profile_id = $2
        ORDER BY gs.sort_order ASC, fg.version DESC
        "#,
    )
    .bind(org_id)
    .bind(profile_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let selected = candidates
        .iter()
        .find(|c| {
            let weight_ok = match effective_abw {
                Some(w) => {
                    c.min_weight_g.is_none_or(|lo| w >= lo)
                        && c.max_weight_g.is_none_or(|hi| w <= hi)
                }
                None => c.min_weight_g.is_none() && c.max_weight_g.is_none(),
            };
            let age_ok = c.min_age_days.is_none_or(|lo| age_days >= i64::from(lo))
                && c.max_age_days.is_none_or(|hi| age_days <= i64::from(hi));
            weight_ok && age_ok
        })
        .or_else(|| candidates.first());

    let Some(guideline) = selected else {
        return Ok(None);
    };

    let Ok(basis) = FeedingRateBasis::from_db_str(&guideline.feeding_rate_basis) else {
        return Ok(None);
    };
    let Ok(ration) = compute_ration_requirement(
        &RationInput {
            active_population: i64::from(active_pop),
            average_body_weight_g: effective_abw,
            feeding_rate_value: guideline.feeding_rate_value,
            feeding_rate_basis: basis,
            meals_per_day: guideline.meals_per_day,
            growth_stage_name: Some(guideline.stage_name.clone()),
            last_sample_at: latest_sample.map(|(at, _)| at),
        },
        Some(guideline.profile_version),
        now,
    ) else {
        return Ok(None);
    };

    if ration.value.daily_feed_kg <= Decimal::ZERO {
        return Ok(None);
    }

    let day_start = target_date
        .and_hms_opt(0, 0, 0)
        .map(|n| DateTime::<Utc>::from_naive_utc_and_offset(n, Utc))
        .unwrap_or(now);
    let day_end = day_start + chrono::Duration::days(1);

    let day_rows: Vec<FcrFeedingRow> = sqlx::query_as(
        r#"
        SELECT fr.quantity, fr.unit, fuc.factor
        FROM feeding_records fr
        LEFT JOIN feed_unit_conversions fuc
          ON fuc.organization_id = fr.organization_id
         AND fuc.feed_product_id = fr.feed_product_id
         AND fuc.from_unit = fr.unit
         AND fuc.to_unit = 'kg'
        WHERE fr.organization_id = $1
          AND fr.batch_id = $2
          AND fr.fed_at >= $3
          AND fr.fed_at < $4
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(day_start)
    .bind(day_end)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut actual_daily_kg = Decimal::ZERO;
    for r in day_rows {
        actual_daily_kg += convert_mass_to_kg(r.quantity, &r.unit, r.factor)?;
    }

    let variance = compute_feeding_variance_percent(
        actual_daily_kg,
        ration.value.daily_feed_kg,
        Some(guideline.profile_version),
        now,
    )
    .map_err(|e| AppError::Validation(e.to_string()))?;

    Ok(Some(FeedingVarianceDto {
        batch_id,
        target_date,
        actual_daily_feed_kg: actual_daily_kg.round_dp(3),
        recommended_daily_feed_kg: ration.value.daily_feed_kg,
        variance,
        growth_stage_name: Some(guideline.stage_name.clone()),
    }))
}

#[derive(Debug, Deserialize)]
pub struct FeedingVarianceQuery {
    pub date: Option<NaiveDate>,
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/feeding-variance",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses(
        (status = 200, body = FeedingVarianceDto),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Feeding & Inventory"
)]
pub async fn get_batch_feeding_variance<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Query(query): Query<FeedingVarianceQuery>,
) -> Result<Json<FeedingVarianceDto>, ApiError> {
    let now = Utc::now();
    let target_date = query.date.unwrap_or_else(|| now.date_naive());
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let dto = evaluate_batch_daily_feeding_variance(
        &mut tx,
        auth.organization_id.0,
        batch_id,
        target_date,
        now,
    )
    .await
    .map_err(ApiError)?
    .ok_or_else(|| {
        ApiError(AppError::NotFound(
            "batch has no active feeding guideline or profile parameters to evaluate feeding variance"
                .into(),
        ))
    })?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(dto))
}

#[derive(sqlx::FromRow)]
struct FcrFeedingRow {
    quantity: Decimal,
    unit: String,
    factor: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct FcrMovementBiomassRow {
    movement_type: String,
    reversed_movement_type: Option<String>,
    quantity_delta: i32,
    abw_at_event_g: Option<Decimal>,
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/fcr",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = CalculationResult<FcrSummary>)),
    tag = "Feeding & Inventory"
)]
pub async fn get_batch_fcr<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Query(query): Query<FcrQuery>,
) -> Result<Json<CalculationResult<FcrSummary>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let feed_rows: Vec<FcrFeedingRow> = sqlx::query_as(
        r#"
        SELECT fr.quantity, fr.unit, fuc.factor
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

    let mut total_feed_kg = Decimal::ZERO;
    for row in feed_rows {
        let converted =
            convert_mass_to_kg(row.quantity, &row.unit, row.factor).map_err(ApiError)?;
        total_feed_kg += converted;
    }

    let (init_count, init_abw): (i32, Option<Decimal>) = sqlx::query_as(
        "SELECT initial_count, initial_avg_weight_g FROM production_batches WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let alive_pop: i32 = sqlx::query_scalar(
        "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?
    .unwrap_or(init_count);

    let latest_sample: Option<(DateTime<Utc>, Option<Decimal>)> = sqlx::query_as(
        r#"
        SELECT sampled_at, average_weight_g FROM growth_samples
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY sampled_at DESC, created_at DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let fallback_abw_g = latest_sample
        .as_ref()
        .and_then(|s| s.1)
        .or(init_abw)
        .unwrap_or(Decimal::ZERO);

    let movement_rows: Vec<FcrMovementBiomassRow> = sqlx::query_as(
        r#"
        SELECT sm.movement_type,
               orig.movement_type AS reversed_movement_type,
               sm.quantity_delta,
               COALESCE(
                   (SELECT gs.average_weight_g
                    FROM growth_samples gs
                    WHERE gs.organization_id = sm.organization_id
                      AND gs.batch_id = sm.batch_id
                      AND gs.sampled_at <= sm.occurred_at
                    ORDER BY gs.sampled_at DESC, gs.created_at DESC
                    LIMIT 1),
                   $3
               ) AS abw_at_event_g
        FROM stock_movements sm
        LEFT JOIN stock_movements orig
          ON orig.organization_id = sm.organization_id
         AND orig.id = sm.reversal_of
        WHERE sm.organization_id = $1
          AND sm.batch_id = $2
          AND (
              sm.movement_type IN ('additional_stock','birth','purchase','transfer_in','mortality','cull')
              OR (sm.movement_type = 'reversal' AND orig.movement_type IN ('additional_stock','birth','purchase','transfer_in','mortality','cull'))
          )
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .bind(init_abw.unwrap_or(fallback_abw_g))
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let harvested_kg: Decimal = sqlx::query_scalar(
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

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let thousand = Decimal::from(1000);
    let mut added_stock_biomass_kg = Decimal::ZERO;
    let mut mortality_and_cull_biomass_kg = Decimal::ZERO;
    for mv in movement_rows {
        let effective_type = mv
            .reversed_movement_type
            .as_deref()
            .unwrap_or(mv.movement_type.as_str());
        let event_abw_g = mv.abw_at_event_g.unwrap_or(fallback_abw_g);
        match effective_type {
            "additional_stock" | "birth" | "purchase" | "transfer_in" => {
                added_stock_biomass_kg +=
                    (Decimal::from(mv.quantity_delta) * event_abw_g) / thousand;
            }
            "mortality" | "cull" => {
                mortality_and_cull_biomass_kg +=
                    (Decimal::from(-mv.quantity_delta) * event_abw_g) / thousand;
            }
            _ => {}
        }
    }

    let initial_biomass_kg =
        (Decimal::from(init_count) * init_abw.unwrap_or(Decimal::ZERO)) / thousand;
    let current_abw_g = latest_sample
        .as_ref()
        .and_then(|s| s.1)
        .unwrap_or(init_abw.unwrap_or(Decimal::ZERO));
    let current_standing_biomass_kg = (Decimal::from(alive_pop) * current_abw_g) / thousand;

    let res = compute_fcr(
        &FcrInput {
            total_feed_kg,
            initial_biomass_kg,
            added_stock_biomass_kg: added_stock_biomass_kg.max(Decimal::ZERO).round_dp(3),
            current_standing_biomass_kg,
            harvested_biomass_kg: harvested_kg,
            mortality_and_cull_biomass_kg: mortality_and_cull_biomass_kg
                .max(Decimal::ZERO)
                .round_dp(3),
            mode: query.mode.unwrap_or(FcrMode::Economic),
            last_sample_at: latest_sample.map(|s| s.0),
        },
        None,
        Utc::now(),
    )
    .map_err(|e| ApiError(AppError::Validation(e.to_string())))?;

    Ok(Json(res))
}

#[utoipa::path(
    get,
    path = "/api/v1/inventory/balances",
    responses((status = 200, body = [InventoryBalanceDto])),
    tag = "Feeding & Inventory"
)]
pub async fn list_inventory_balances<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<InventoryBalanceQuery>,
) -> Result<Json<Vec<InventoryBalanceDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<InventoryBalanceDto> = sqlx::query_as(
        r#"
        SELECT ib.warehouse_id, w.code AS warehouse_code, w.name AS warehouse_name,
               ib.feed_product_id, fp.sku AS product_sku, fp.name AS product_name,
               fp.default_unit, ib.lot_code, ib.quantity, ib.version, ib.updated_at, ib.updated_by
        FROM inventory_balances ib
        JOIN warehouses w
          ON w.id = ib.warehouse_id AND w.organization_id = ib.organization_id
        JOIN feed_products fp
          ON fp.id = ib.feed_product_id AND fp.organization_id = ib.organization_id
        WHERE ib.organization_id = $1
          AND ($2::uuid IS NULL OR ib.warehouse_id = $2)
          AND ($3::uuid IS NULL OR ib.feed_product_id = $3)
        ORDER BY w.name ASC, fp.name ASC, ib.lot_code ASC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.warehouse_id)
    .bind(query.feed_product_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

fn validate_feed_unit_code(unit: &str) -> Result<(), AppError> {
    match unit {
        "kg" | "g" | "bag" | "unit" | "liter" => Ok(()),
        other => Err(AppError::Validation(format!(
            "unsupported feed unit '{other}'; expected kg, g, bag, unit, or liter"
        ))),
    }
}

fn validate_feed_conversion_input(
    from_unit: &str,
    to_unit: &str,
    factor: Decimal,
) -> Result<(), AppError> {
    validate_feed_unit_code(from_unit)?;
    validate_feed_unit_code(to_unit)?;
    if from_unit == to_unit {
        return Err(AppError::Validation(
            "from_unit and to_unit must be different".into(),
        ));
    }
    if factor <= Decimal::ZERO {
        return Err(AppError::Validation("conversion factor must be > 0".into()));
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/v1/feed-products/{id}/conversions",
    params(("id" = Uuid, Path, description = "Feed Product ID")),
    responses((status = 200, body = [FeedUnitConversionDto])),
    tag = "Feeding & Inventory"
)]
pub async fn list_feed_unit_conversions<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(feed_product_id): Path<Uuid>,
) -> Result<Json<Vec<FeedUnitConversionDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<FeedUnitConversionDto> = sqlx::query_as(
        r#"
        SELECT organization_id, feed_product_id, from_unit, to_unit, factor,
               created_at, created_by, updated_at, updated_by
        FROM feed_unit_conversions
        WHERE organization_id = $1 AND feed_product_id = $2
        ORDER BY from_unit ASC, to_unit ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(feed_product_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/feed-products/{id}/conversions",
    params(("id" = Uuid, Path, description = "Feed Product ID")),
    request_body = CreateFeedUnitConversionRequest,
    responses(
        (status = 201, body = FeedUnitConversionDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Feeding & Inventory"
)]
pub async fn create_feed_unit_conversion<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(feed_product_id): Path<Uuid>,
    Json(req): Json<CreateFeedUnitConversionRequest>,
) -> Result<(axum::http::StatusCode, Json<FeedUnitConversionDto>), ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let from_unit = req.from_unit.trim();
    let to_unit = req.to_unit.trim();
    validate_feed_conversion_input(from_unit, to_unit, req.factor).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let prod_exists: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM feed_products WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(feed_product_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if prod_exists.is_none() {
        return Err(ApiError(AppError::NotFound(
            "feed product not found".into(),
        )));
    }

    let row: FeedUnitConversionDto = sqlx::query_as(
        r#"
        INSERT INTO feed_unit_conversions (
            organization_id, feed_product_id, from_unit, to_unit, factor, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING organization_id, feed_product_id, from_unit, to_unit, factor,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(feed_product_id)
    .bind(from_unit)
    .bind(to_unit)
    .bind(req.factor)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let row_val = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feed_unit_conversions",
        feed_product_id,
        "feed_unit_conversions.created",
        row_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feed_unit_conversion.created",
        "feed_unit_conversions",
        Some(feed_product_id),
        None,
        Some(row_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/feed-products/{id}/conversions/{from_unit}/{to_unit}",
    params(
        ("id" = Uuid, Path, description = "Feed Product ID"),
        ("from_unit" = String, Path, description = "Source unit (kg, g, bag, unit, liter)"),
        ("to_unit" = String, Path, description = "Target unit (kg, g, bag, unit, liter)")
    ),
    request_body = UpdateFeedUnitConversionRequest,
    responses(
        (status = 200, body = FeedUnitConversionDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Feeding & Inventory"
)]
pub async fn update_feed_unit_conversion<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path((feed_product_id, from_unit, to_unit)): Path<(Uuid, String, String)>,
    Json(req): Json<UpdateFeedUnitConversionRequest>,
) -> Result<Json<FeedUnitConversionDto>, ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let from_u = from_unit.trim();
    let to_u = to_unit.trim();
    validate_feed_conversion_input(from_u, to_u, req.factor).map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before_opt: Option<FeedUnitConversionDto> = sqlx::query_as(
        r#"
        SELECT organization_id, feed_product_id, from_unit, to_unit, factor,
               created_at, created_by, updated_at, updated_by
        FROM feed_unit_conversions
        WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = $4
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(feed_product_id)
    .bind(from_u)
    .bind(to_u)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(before) = before_opt else {
        return Err(ApiError(AppError::NotFound(
            "feed unit conversion not found".into(),
        )));
    };

    let after: FeedUnitConversionDto = sqlx::query_as(
        r#"
        UPDATE feed_unit_conversions
        SET factor = $5,
            updated_by = $6
        WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = $4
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
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after_val = serde_json::to_value(&after).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feed_unit_conversions",
        feed_product_id,
        "feed_unit_conversions.updated",
        after_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feed_unit_conversion.updated",
        "feed_unit_conversions",
        Some(feed_product_id),
        Some(serde_json::to_value(&before).unwrap_or_default()),
        Some(after_val),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(after))
}

#[utoipa::path(
    delete,
    path = "/api/v1/feed-products/{id}/conversions/{from_unit}/{to_unit}",
    params(
        ("id" = Uuid, Path, description = "Feed Product ID"),
        ("from_unit" = String, Path, description = "Source unit"),
        ("to_unit" = String, Path, description = "Target unit")
    ),
    responses(
        (status = 204, description = "Feed unit conversion deleted"),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Feeding & Inventory"
)]
pub async fn delete_feed_unit_conversion<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path((feed_product_id, from_unit, to_unit)): Path<(Uuid, String, String)>,
) -> Result<axum::http::StatusCode, ApiError> {
    auth.require(Permission::FeedingWrite).map_err(ApiError)?;
    let from_u = from_unit.trim();
    let to_u = to_unit.trim();

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before_opt: Option<FeedUnitConversionDto> = sqlx::query_as(
        r#"
        SELECT organization_id, feed_product_id, from_unit, to_unit, factor,
               created_at, created_by, updated_at, updated_by
        FROM feed_unit_conversions
        WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = $4
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(feed_product_id)
    .bind(from_u)
    .bind(to_u)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(before) = before_opt else {
        return Err(ApiError(AppError::NotFound(
            "feed unit conversion not found".into(),
        )));
    };

    sqlx::query(
        r#"
        DELETE FROM feed_unit_conversions
        WHERE organization_id = $1 AND feed_product_id = $2 AND from_unit = $3 AND to_unit = $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(feed_product_id)
    .bind(from_u)
    .bind(to_u)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let before_val = serde_json::to_value(&before).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "feed_unit_conversions",
        feed_product_id,
        "feed_unit_conversions.deleted",
        before_val.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "feed_unit_conversion.deleted",
        "feed_unit_conversions",
        Some(feed_product_id),
        Some(before_val),
        None,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(axum::http::StatusCode::NO_CONTENT)
}

pub mod sync_applier;
pub use sync_applier::apply_sync;

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/warehouses",
            get(list_warehouses::<S>).post(create_warehouse::<S>),
        )
        .route(
            "/api/v1/feed-products",
            get(list_feed_products::<S>).post(create_feed_product::<S>),
        )
        .route(
            "/api/v1/feed-products/{id}/conversions",
            get(list_feed_unit_conversions::<S>).post(create_feed_unit_conversion::<S>),
        )
        .route(
            "/api/v1/feed-products/{id}/conversions/{from_unit}/{to_unit}",
            patch(update_feed_unit_conversion::<S>).delete(delete_feed_unit_conversion::<S>),
        )
        .route(
            "/api/v1/inventory/balances",
            get(list_inventory_balances::<S>),
        )
        .route(
            "/api/v1/inventory/transactions",
            get(list_inventory_transactions::<S>).post(create_inventory_transaction::<S>),
        )
        .route(
            "/api/v1/inventory/transactions/{id}/post",
            post(post_inventory_transaction::<S>),
        )
        .route(
            "/api/v1/inventory/transactions/{id}/void",
            post(void_inventory_transaction::<S>),
        )
        .route(
            "/api/v1/inventory/transactions/{id}/reverse",
            post(reverse_inventory_transaction::<S>),
        )
        .route(
            "/api/v1/feeding",
            get(list_feeding_records::<S>).post(record_feeding::<S>),
        )
        .route("/api/v1/batches/{id}/fcr", get(get_batch_fcr::<S>))
        .route(
            "/api/v1/batches/{id}/feeding-variance",
            get(get_batch_feeding_variance::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_warehouses,
        create_warehouse,
        list_feed_products,
        create_feed_product,
        list_feed_unit_conversions,
        create_feed_unit_conversion,
        update_feed_unit_conversion,
        delete_feed_unit_conversion,
        list_inventory_balances,
        list_inventory_transactions,
        create_inventory_transaction,
        post_inventory_transaction,
        void_inventory_transaction,
        reverse_inventory_transaction,
        list_feeding_records,
        record_feeding,
        get_batch_fcr,
        get_batch_feeding_variance
    ),
    components(schemas(
        CreateWarehouseRequest,
        WarehouseDto,
        CreateFeedProductRequest,
        FeedProductDto,
        FeedUnitConversionDto,
        CreateFeedUnitConversionRequest,
        UpdateFeedUnitConversionRequest,
        InventoryBalanceDto,
        InventoryLineInput,
        CreateInventoryTxRequest,
        ReverseInventoryTxRequest,
        InventoryTransactionLineDto,
        InventoryTransactionDto,
        InventoryTxResponse,
        RecordFeedingRequest,
        FeedingRecordDto,
        FeedingRecordResponse,
        FeedingVarianceDto,
        CalculationResult<String>,
        FcrSummary,
        CalculationResult<FcrSummary>,
        ErrorEnvelope
    ))
)]
pub struct FeedingApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_feed_conversion_validation() {
        assert!(validate_feed_conversion_input("bag", "kg", Decimal::from(50)).is_ok());
        assert!(matches!(
            validate_feed_conversion_input("kg", "kg", Decimal::from(1)),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            validate_feed_conversion_input("bag", "kg", Decimal::ZERO),
            Err(AppError::Validation(_))
        ));
        assert!(matches!(
            validate_feed_conversion_input("ton", "kg", Decimal::from(1000)),
            Err(AppError::Validation(_))
        ));
    }
}
