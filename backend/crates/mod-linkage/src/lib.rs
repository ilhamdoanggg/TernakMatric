use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use infra_auth::{require_idempotency_key, ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{map_sqlx_err, AuditLogger, OutboxWriter};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{convert_mass_to_kg, AppError};
use std::collections::HashMap;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

const SUPPLIER_CATEGORIES: &[&str] = &[
    "feed",
    "forage",
    "vitamin_vaccine",
    "disinfectant",
    "equipment",
    "stock",
    "other",
];
const BUYER_TYPES: &[&str] = &[
    "collector",
    "market",
    "cooperative",
    "slaughterhouse",
    "processor",
    "horeca",
    "other",
];
const PO_UNITS: &[&str] = &["kg", "g", "bag", "unit", "liter", "other"];
const PO_STATUSES: &[&str] = &["draft", "submitted", "confirmed", "received", "cancelled"];
const POOL_STATUSES: &[&str] = &["open", "locked", "ordered", "delivered", "cancelled"];

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SupplierDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub code: String,
    pub name: String,
    pub category: String,
    pub contact_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub service_area: Option<String>,
    pub address: Option<String>,
    pub is_verified: bool,
    pub is_active: bool,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateSupplierRequest {
    pub code: String,
    pub name: String,
    pub category: String,
    pub contact_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub service_area: Option<String>,
    pub address: Option<String>,
    pub is_verified: Option<bool>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SuppliersQuery {
    pub category: Option<String>,
    pub active_only: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SupplierCatalogItemDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub supplier_id: Uuid,
    pub feed_product_id: Option<Uuid>,
    pub sku: String,
    pub name: String,
    pub input_category: String,
    pub unit: String,
    pub moq: Decimal,
    pub indicative_price: Decimal,
    pub currency: String,
    pub nutrition_specs: Value,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateSupplierCatalogItemRequest {
    pub feed_product_id: Option<Uuid>,
    pub sku: String,
    pub name: String,
    pub input_category: String,
    pub unit: Option<String>,
    pub moq: Option<Decimal>,
    pub indicative_price: Decimal,
    pub currency: Option<String>,
    pub nutrition_specs: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct GroupBuyingPoolDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub code: String,
    pub title: String,
    pub supplier_id: Option<Uuid>,
    pub region: Option<String>,
    pub target_delivery_date: Option<NaiveDate>,
    pub status: String,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateGroupBuyingPoolRequest {
    pub code: String,
    pub title: String,
    pub supplier_id: Option<Uuid>,
    pub region: Option<String>,
    pub target_delivery_date: Option<NaiveDate>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct PurchaseOrderItemDto {
    pub id: Uuid,
    pub purchase_order_id: Uuid,
    pub catalog_item_id: Option<Uuid>,
    pub feed_product_id: Option<Uuid>,
    pub description: String,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_price: Decimal,
    pub line_total: Decimal,
    pub lot_code: Option<String>,
    pub expiry_date: Option<NaiveDate>,
}

#[derive(sqlx::FromRow)]
struct PurchaseOrderRow {
    id: Uuid,
    organization_id: Uuid,
    po_number: String,
    supplier_id: Uuid,
    warehouse_id: Uuid,
    group_buying_pool_id: Option<Uuid>,
    order_date: NaiveDate,
    expected_delivery_date: Option<NaiveDate>,
    status: String,
    total_amount: Decimal,
    currency: String,
    inventory_transaction_id: Option<Uuid>,
    financial_account_id: Option<Uuid>,
    notes: Option<String>,
    version: i32,
    created_at: DateTime<Utc>,
    created_by: Option<Uuid>,
    updated_at: DateTime<Utc>,
    updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PurchaseOrderDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub po_number: String,
    pub supplier_id: Uuid,
    pub warehouse_id: Uuid,
    pub group_buying_pool_id: Option<Uuid>,
    pub order_date: NaiveDate,
    pub expected_delivery_date: Option<NaiveDate>,
    pub status: String,
    pub total_amount: Decimal,
    pub currency: String,
    pub inventory_transaction_id: Option<Uuid>,
    pub financial_account_id: Option<Uuid>,
    pub notes: Option<String>,
    pub version: i32,
    pub items: Vec<PurchaseOrderItemDto>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct PurchaseOrdersQuery {
    pub status: Option<String>,
    pub supplier_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PurchaseOrderItemInput {
    pub catalog_item_id: Option<Uuid>,
    pub feed_product_id: Option<Uuid>,
    pub description: String,
    pub quantity: Decimal,
    pub unit: String,
    pub unit_price: Decimal,
    pub lot_code: Option<String>,
    pub expiry_date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreatePurchaseOrderRequest {
    pub po_number: String,
    pub supplier_id: Uuid,
    pub warehouse_id: Uuid,
    pub group_buying_pool_id: Option<Uuid>,
    pub order_date: NaiveDate,
    pub expected_delivery_date: Option<NaiveDate>,
    pub currency: Option<String>,
    pub financial_account_id: Option<Uuid>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
    pub items: Vec<PurchaseOrderItemInput>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdatePurchaseOrderStatusRequest {
    /// `"draft"`, `"submitted"`, `"confirmed"`, or `"cancelled"`.
    pub status: String,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ReceivePurchaseOrderRequest {
    pub occurred_at: Option<DateTime<Utc>>,
    pub batch_id: Option<Uuid>,
    pub farm_id: Option<Uuid>,
    pub expense_category_id: Option<Uuid>,
    pub financial_account_id: Option<Uuid>,
    pub record_expense: Option<bool>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct ReceivePurchaseOrderResponse {
    pub purchase_order: PurchaseOrderDto,
    pub inventory_transaction_id: Option<Uuid>,
    pub expense_id: Option<Uuid>,
    pub financial_ledger_entry_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct BuyerDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub code: String,
    pub name: String,
    pub buyer_type: String,
    pub preferred_species: Value,
    pub preferred_grades: Option<String>,
    pub payment_terms: Option<String>,
    pub contact_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub region: Option<String>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateBuyerRequest {
    pub code: String,
    pub name: String,
    pub buyer_type: String,
    pub preferred_species: Option<Value>,
    pub preferred_grades: Option<String>,
    pub payment_terms: Option<String>,
    pub contact_name: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub region: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct HarvestListingDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub batch_id: Uuid,
    pub species_id: Uuid,
    pub status: String,
    pub estimated_quantity_kg: Decimal,
    pub booked_quantity_kg: Decimal,
    pub estimated_abw_g: Option<Decimal>,
    pub size_grade: Option<String>,
    pub min_offer_price_per_kg: Decimal,
    pub hpp_reference_per_kg: Option<Decimal>,
    pub currency: String,
    pub harvest_window_start: NaiveDate,
    pub harvest_window_end: NaiveDate,
    pub location_label: Option<String>,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct HarvestListingCreateResponse {
    pub listing: HarvestListingDto,
    pub below_hpp_warning: bool,
}

#[derive(Debug, Deserialize)]
pub struct HarvestListingsQuery {
    pub status: Option<String>,
    pub batch_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateHarvestListingRequest {
    pub batch_id: Uuid,
    pub estimated_quantity_kg: Decimal,
    pub estimated_abw_g: Option<Decimal>,
    pub size_grade: Option<String>,
    pub min_offer_price_per_kg: Decimal,
    pub hpp_reference_per_kg: Option<Decimal>,
    pub currency: Option<String>,
    pub harvest_window_start: NaiveDate,
    pub harvest_window_end: NaiveDate,
    pub location_label: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct OfftakeOfferDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub harvest_listing_id: Uuid,
    pub buyer_id: Uuid,
    pub requested_quantity_kg: Decimal,
    pub offered_price_per_kg: Decimal,
    pub currency: String,
    pub pickup_date: Option<NaiveDate>,
    pub status: String,
    pub sale_id: Option<Uuid>,
    pub notes: Option<String>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct OfftakeOffersQuery {
    pub harvest_listing_id: Option<Uuid>,
    pub status: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateOfftakeOfferRequest {
    pub harvest_listing_id: Uuid,
    pub buyer_id: Uuid,
    pub requested_quantity_kg: Decimal,
    pub offered_price_per_kg: Decimal,
    pub currency: Option<String>,
    pub pickup_date: Option<NaiveDate>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RespondOfftakeOfferRequest {
    /// `"accept"`, `"reject"`, or `"cancel"`.
    pub decision: String,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FulfillOfftakeOfferRequest {
    pub sale_date: Option<NaiveDate>,
    pub actual_quantity_kg: Option<Decimal>,
    pub headcount_removed: Option<i32>,
    pub unit_price_per_kg: Option<Decimal>,
    pub average_weight_g: Option<Decimal>,
    pub grade: Option<String>,
    pub output_type: Option<String>,
    pub financial_account_id: Option<Uuid>,
    pub notes: Option<String>,
    #[serde(default)]
    pub idempotency_key: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FulfillOfftakeOfferResponse {
    pub offer: OfftakeOfferDto,
    pub sale_id: Uuid,
    pub production_output_id: Uuid,
    pub stock_movement_id: Option<Uuid>,
    pub total_sale_amount: Decimal,
    pub financial_ledger_entry_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BatchTraceabilityCardDto {
    pub batch_id: Uuid,
    pub batch_code: String,
    pub status: String,
    pub species_name: String,
    pub species_category: String,
    pub origin_source: Option<String>,
    pub origin_batch_code: Option<String>,
    pub start_date: NaiveDate,
    pub initial_count: i32,
    pub current_alive_population: i64,
    pub latest_abw_g: Option<Decimal>,
    pub latest_fcr: Option<Decimal>,
    pub latest_hpp_per_kg: Option<Decimal>,
    pub total_feed_events: i64,
    pub completed_vaccinations: i64,
    pub health_events: i64,
    pub attachment_count: i64,
    pub harvest_listings: Vec<HarvestListingDto>,
    pub fulfilled_offers: Vec<OfftakeOfferDto>,
}

#[derive(sqlx::FromRow)]
struct TraceBatchHeaderRow {
    batch_code: String,
    status: String,
    species_name: String,
    species_category: String,
    origin_source: Option<String>,
    origin_batch_code: Option<String>,
    start_date: NaiveDate,
    initial_count: i32,
    current_alive: i32,
}

#[derive(sqlx::FromRow)]
struct LockedPoRow {
    status: String,
    warehouse_id: Uuid,
    po_number: String,
    total_amount: Decimal,
    currency: String,
    financial_account_id: Option<Uuid>,
    order_date: NaiveDate,
}

#[derive(sqlx::FromRow)]
struct LockedOfferRow {
    harvest_listing_id: Uuid,
    buyer_id: Uuid,
    requested_quantity_kg: Decimal,
    offered_price_per_kg: Decimal,
    currency: String,
    status: String,
}

#[derive(sqlx::FromRow)]
struct LockedListingRow {
    batch_id: Uuid,
    estimated_quantity_kg: Decimal,
    booked_quantity_kg: Decimal,
    status: String,
}

fn validate_in_set(raw: &str, allowed: &[&str], field: &str) -> Result<String, AppError> {
    let norm = raw.trim().to_ascii_lowercase();
    if allowed.contains(&norm.as_str()) {
        Ok(norm)
    } else {
        Err(AppError::Validation(format!(
            "unsupported {field} '{raw}'; allowed: {}",
            allowed.join(", ")
        )))
    }
}

fn date_to_utc_noon(d: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&d.and_hms_opt(12, 0, 0).unwrap_or_default())
}

#[allow(clippy::too_many_arguments)]
async fn post_linkage_ledger_entry(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    user_id: Uuid,
    account_id: Uuid,
    entry_type: &str,
    signed_amount: Decimal,
    occurred_at: DateTime<Utc>,
    reference_type: &str,
    reference_id: Uuid,
    notes: Option<&str>,
    idempotency_key: Uuid,
) -> Result<Option<Uuid>, AppError> {
    let rounded = signed_amount.round_dp(2);
    if rounded == Decimal::ZERO {
        return Ok(None);
    }

    let acc_active: Option<bool> = sqlx::query_scalar(
        "SELECT is_active FROM financial_accounts WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(org_id)
    .bind(account_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(is_active) = acc_active else {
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

async fn load_purchase_order_dto(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    po_id: Uuid,
) -> Result<PurchaseOrderDto, AppError> {
    let row: Option<PurchaseOrderRow> = sqlx::query_as(
        r#"
        SELECT id, organization_id, po_number, supplier_id, warehouse_id, group_buying_pool_id,
               order_date, expected_delivery_date, status, total_amount,
               currency::text AS currency, inventory_transaction_id, financial_account_id,
               notes, version, created_at, created_by, updated_at, updated_by
        FROM purchase_orders
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(org_id)
    .bind(po_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(po) = row else {
        return Err(AppError::NotFound("purchase order not found".into()));
    };

    let items: Vec<PurchaseOrderItemDto> = sqlx::query_as(
        r#"
        SELECT id, purchase_order_id, catalog_item_id, feed_product_id, description,
               quantity, unit, unit_price, line_total, lot_code, expiry_date
        FROM purchase_order_items
        WHERE organization_id = $1 AND purchase_order_id = $2
        ORDER BY created_at ASC
        "#,
    )
    .bind(org_id)
    .bind(po_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    Ok(PurchaseOrderDto {
        id: po.id,
        organization_id: po.organization_id,
        po_number: po.po_number,
        supplier_id: po.supplier_id,
        warehouse_id: po.warehouse_id,
        group_buying_pool_id: po.group_buying_pool_id,
        order_date: po.order_date,
        expected_delivery_date: po.expected_delivery_date,
        status: po.status,
        total_amount: po.total_amount,
        currency: po.currency,
        inventory_transaction_id: po.inventory_transaction_id,
        financial_account_id: po.financial_account_id,
        notes: po.notes,
        version: po.version,
        items,
        created_at: po.created_at,
        created_by: po.created_by,
        updated_at: po.updated_at,
        updated_by: po.updated_by,
    })
}

fn check_po_status_transition(current: &str, target: &str) -> Result<(), AppError> {
    if target == "received" {
        return Err(AppError::Validation(
            "use POST /api/v1/linkage/purchase-orders/{id}/receive to receive a PO".into(),
        ));
    }
    let allowed = match current {
        "draft" => matches!(target, "draft" | "submitted" | "confirmed" | "cancelled"),
        "submitted" => matches!(target, "submitted" | "confirmed" | "cancelled"),
        "confirmed" => matches!(target, "confirmed" | "cancelled"),
        _ => false,
    };
    if !allowed {
        return Err(AppError::Conflict(format!(
            "invalid purchase order transition from '{current}' to '{target}'"
        )));
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/suppliers",
    params(
        ("category" = Option<String>, Query, description = "Filter by category"),
        ("active_only" = Option<bool>, Query, description = "Filter active suppliers"),
        ("limit" = Option<i64>, Query, description = "Max rows (1..200)")
    ),
    responses((status = 200, body = [SupplierDto])),
    tag = "Supply & Market Linkage"
)]
pub async fn list_suppliers<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<SuppliersQuery>,
) -> Result<Json<Vec<SupplierDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let cat = match query.category.as_deref() {
        Some(c) => Some(validate_in_set(c, SUPPLIER_CATEGORIES, "category").map_err(ApiError)?),
        None => None,
    };
    let active_only = query.active_only.unwrap_or(false);
    let limit = query.limit.unwrap_or(100).clamp(1, 200);

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<SupplierDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, category, contact_name, phone, email,
               service_area, address, is_verified, is_active, notes, version,
               created_at, created_by, updated_at, updated_by
        FROM suppliers
        WHERE organization_id = $1
          AND ($2::text IS NULL OR category = $2)
          AND ($3::boolean = false OR is_active = true)
        ORDER BY is_verified DESC, name ASC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(cat)
    .bind(active_only)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/suppliers",
    request_body = CreateSupplierRequest,
    responses(
        (status = 201, body = SupplierDto),
        (status = 400, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn create_supplier<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateSupplierRequest>,
) -> Result<(axum::http::StatusCode, Json<SupplierDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let code = req.code.trim();
    let name = req.name.trim();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "supplier code and name must not be empty".into(),
        )));
    }
    let category =
        validate_in_set(&req.category, SUPPLIER_CATEGORIES, "category").map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: SupplierDto = sqlx::query_as(
        r#"
        INSERT INTO suppliers (
            organization_id, code, name, category, contact_name, phone, email,
            service_area, address, is_verified, notes, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
        RETURNING id, organization_id, code, name, category, contact_name, phone, email,
                  service_area, address, is_verified, is_active, notes, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(code)
    .bind(name)
    .bind(&category)
    .bind(req.contact_name.as_deref().map(str::trim))
    .bind(req.phone.as_deref().map(str::trim))
    .bind(req.email.as_deref().map(str::trim))
    .bind(req.service_area.as_deref().map(str::trim))
    .bind(req.address.as_deref().map(str::trim))
    .bind(req.is_verified.unwrap_or(false))
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "suppliers",
        row.id,
        "suppliers.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "supplier.created",
        "suppliers",
        Some(row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/suppliers/{id}/catalog",
    params(("id" = Uuid, Path, description = "Supplier ID")),
    responses((status = 200, body = [SupplierCatalogItemDto]), (status = 404, body = ErrorEnvelope)),
    tag = "Supply & Market Linkage"
)]
pub async fn list_supplier_catalog<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(supplier_id): Path<Uuid>,
) -> Result<Json<Vec<SupplierCatalogItemDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM suppliers WHERE organization_id = $1 AND id = $2")
            .bind(auth.organization_id.0)
            .bind(supplier_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if exists.is_none() {
        return Err(ApiError(AppError::NotFound("supplier not found".into())));
    }

    let items: Vec<SupplierCatalogItemDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, supplier_id, feed_product_id, sku, name,
               input_category, unit, moq, indicative_price, currency::text AS currency,
               nutrition_specs, is_active, created_at, updated_at
        FROM supplier_catalog_items
        WHERE organization_id = $1 AND supplier_id = $2
        ORDER BY name ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(supplier_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(items))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/suppliers/{id}/catalog",
    params(("id" = Uuid, Path, description = "Supplier ID")),
    request_body = CreateSupplierCatalogItemRequest,
    responses(
        (status = 201, body = SupplierCatalogItemDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn create_supplier_catalog_item<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(supplier_id): Path<Uuid>,
    Json(req): Json<CreateSupplierCatalogItemRequest>,
) -> Result<(axum::http::StatusCode, Json<SupplierCatalogItemDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let sku = req.sku.trim();
    let name = req.name.trim();
    if sku.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "catalog item sku and name must not be empty".into(),
        )));
    }
    let category = validate_in_set(&req.input_category, SUPPLIER_CATEGORIES, "input_category")
        .map_err(ApiError)?;
    let unit =
        validate_in_set(req.unit.as_deref().unwrap_or("kg"), PO_UNITS, "unit").map_err(ApiError)?;
    let moq = req.moq.unwrap_or(Decimal::ONE);
    if moq <= Decimal::ZERO || req.indicative_price < Decimal::ZERO {
        return Err(ApiError(AppError::Validation(
            "moq must be > 0 and indicative_price >= 0".into(),
        )));
    }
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
    let exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM suppliers WHERE organization_id = $1 AND id = $2")
            .bind(auth.organization_id.0)
            .bind(supplier_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if exists.is_none() {
        return Err(ApiError(AppError::NotFound("supplier not found".into())));
    }

    let item: SupplierCatalogItemDto = sqlx::query_as(
        r#"
        INSERT INTO supplier_catalog_items (
            organization_id, supplier_id, feed_product_id, sku, name, input_category,
            unit, moq, indicative_price, currency, nutrition_specs, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
        RETURNING id, organization_id, supplier_id, feed_product_id, sku, name,
                  input_category, unit, moq, indicative_price, currency::text AS currency,
                  nutrition_specs, is_active, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(supplier_id)
    .bind(req.feed_product_id)
    .bind(sku)
    .bind(name)
    .bind(&category)
    .bind(&unit)
    .bind(moq)
    .bind(req.indicative_price.round_dp(2))
    .bind(&currency)
    .bind(req.nutrition_specs.unwrap_or_else(|| serde_json::json!({})))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&item).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "supplier_catalog_item.created",
        "supplier_catalog_items",
        Some(item.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(item)))
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/group-buying-pools",
    responses((status = 200, body = [GroupBuyingPoolDto])),
    tag = "Supply & Market Linkage"
)]
pub async fn list_group_buying_pools<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<GroupBuyingPoolDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<GroupBuyingPoolDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, title, supplier_id, region,
               target_delivery_date, status, notes, version, created_at, updated_at
        FROM group_buying_pools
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
    path = "/api/v1/linkage/group-buying-pools",
    request_body = CreateGroupBuyingPoolRequest,
    responses((status = 201, body = GroupBuyingPoolDto), (status = 400, body = ErrorEnvelope)),
    tag = "Supply & Market Linkage"
)]
pub async fn create_group_buying_pool<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateGroupBuyingPoolRequest>,
) -> Result<(axum::http::StatusCode, Json<GroupBuyingPoolDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let code = req.code.trim();
    let title = req.title.trim();
    if code.is_empty() || title.is_empty() {
        return Err(ApiError(AppError::Validation(
            "pool code and title must not be empty".into(),
        )));
    }
    let status = validate_in_set(
        req.status.as_deref().unwrap_or("open"),
        POOL_STATUSES,
        "status",
    )
    .map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: GroupBuyingPoolDto = sqlx::query_as(
        r#"
        INSERT INTO group_buying_pools (
            organization_id, code, title, supplier_id, region,
            target_delivery_date, status, notes, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
        RETURNING id, organization_id, code, title, supplier_id, region,
                  target_delivery_date, status, notes, version, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(code)
    .bind(title)
    .bind(req.supplier_id)
    .bind(req.region.as_deref().map(str::trim))
    .bind(req.target_delivery_date)
    .bind(&status)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "group_buying_pool.created",
        "group_buying_pools",
        Some(row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/purchase-orders",
    params(
        ("status" = Option<String>, Query, description = "Filter by PO status"),
        ("supplier_id" = Option<Uuid>, Query, description = "Filter by supplier ID"),
        ("limit" = Option<i64>, Query, description = "Max rows (1..200)")
    ),
    responses((status = 200, body = [PurchaseOrderDto])),
    tag = "Supply & Market Linkage"
)]
pub async fn list_purchase_orders<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<PurchaseOrdersQuery>,
) -> Result<Json<Vec<PurchaseOrderDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let status_filter = match query.status.as_deref() {
        Some(s) => Some(validate_in_set(s, PO_STATUSES, "status").map_err(ApiError)?),
        None => None,
    };
    let limit = query.limit.unwrap_or(100).clamp(1, 200);

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let po_rows: Vec<PurchaseOrderRow> = sqlx::query_as(
        r#"
        SELECT id, organization_id, po_number, supplier_id, warehouse_id, group_buying_pool_id,
               order_date, expected_delivery_date, status, total_amount,
               currency::text AS currency, inventory_transaction_id, financial_account_id,
               notes, version, created_at, created_by, updated_at, updated_by
        FROM purchase_orders
        WHERE organization_id = $1
          AND ($2::text IS NULL OR status = $2)
          AND ($3::uuid IS NULL OR supplier_id = $3)
        ORDER BY order_date DESC, created_at DESC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(status_filter)
    .bind(query.supplier_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut items_by_po: HashMap<Uuid, Vec<PurchaseOrderItemDto>> = HashMap::new();
    if !po_rows.is_empty() {
        let po_ids: Vec<Uuid> = po_rows.iter().map(|p| p.id).collect();
        let all_items: Vec<PurchaseOrderItemDto> = sqlx::query_as(
            r#"
            SELECT id, purchase_order_id, catalog_item_id, feed_product_id, description,
                   quantity, unit, unit_price, line_total, lot_code, expiry_date
            FROM purchase_order_items
            WHERE organization_id = $1 AND purchase_order_id = ANY($2)
            ORDER BY created_at ASC
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(&po_ids)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
        for it in all_items {
            items_by_po
                .entry(it.purchase_order_id)
                .or_default()
                .push(it);
        }
    }

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let out = po_rows
        .into_iter()
        .map(|po| {
            let items = items_by_po.remove(&po.id).unwrap_or_default();
            PurchaseOrderDto {
                id: po.id,
                organization_id: po.organization_id,
                po_number: po.po_number,
                supplier_id: po.supplier_id,
                warehouse_id: po.warehouse_id,
                group_buying_pool_id: po.group_buying_pool_id,
                order_date: po.order_date,
                expected_delivery_date: po.expected_delivery_date,
                status: po.status,
                total_amount: po.total_amount,
                currency: po.currency,
                inventory_transaction_id: po.inventory_transaction_id,
                financial_account_id: po.financial_account_id,
                notes: po.notes,
                version: po.version,
                items,
                created_at: po.created_at,
                created_by: po.created_by,
                updated_at: po.updated_at,
                updated_by: po.updated_by,
            }
        })
        .collect();
    Ok(Json(out))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/purchase-orders",
    request_body = CreatePurchaseOrderRequest,
    responses(
        (status = 201, body = PurchaseOrderDto),
        (status = 400, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn create_purchase_order<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<CreatePurchaseOrderRequest>,
) -> Result<(axum::http::StatusCode, Json<PurchaseOrderDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    let po_number = req.po_number.trim();
    if po_number.is_empty() || req.items.is_empty() {
        return Err(ApiError(AppError::Validation(
            "po_number and at least one item are required".into(),
        )));
    }
    if let (Some(expected), order) = (req.expected_delivery_date, req.order_date) {
        if expected < order {
            return Err(ApiError(AppError::Validation(
                "expected_delivery_date cannot be earlier than order_date".into(),
            )));
        }
    }

    let mut prepared = Vec::with_capacity(req.items.len());
    let mut total_amount = Decimal::ZERO;
    for item in &req.items {
        let desc = item.description.trim();
        if desc.is_empty() || item.quantity <= Decimal::ZERO || item.unit_price < Decimal::ZERO {
            return Err(ApiError(AppError::Validation(
                "PO item description must be non-empty, quantity > 0, unit_price >= 0".into(),
            )));
        }
        let unit = validate_in_set(&item.unit, PO_UNITS, "unit").map_err(ApiError)?;
        let line_total = (item.quantity * item.unit_price).round_dp(2);
        total_amount += line_total;
        prepared.push((item, unit, line_total));
    }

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

    let po_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO purchase_orders (
            organization_id, po_number, supplier_id, warehouse_id, group_buying_pool_id,
            order_date, expected_delivery_date, status, total_amount, currency,
            financial_account_id, notes, idempotency_key, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, 'submitted', $8, $9, $10, $11, $12, $13, $13)
        RETURNING id
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(po_number)
    .bind(req.supplier_id)
    .bind(req.warehouse_id)
    .bind(req.group_buying_pool_id)
    .bind(req.order_date)
    .bind(req.expected_delivery_date)
    .bind(total_amount.round_dp(2))
    .bind(&currency)
    .bind(req.financial_account_id)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    for (item, unit, line_total) in prepared {
        sqlx::query(
            r#"
            INSERT INTO purchase_order_items (
                organization_id, purchase_order_id, catalog_item_id, feed_product_id,
                description, quantity, unit, unit_price, line_total, lot_code, expiry_date,
                created_by, updated_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $12)
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(po_id)
        .bind(item.catalog_item_id)
        .bind(item.feed_product_id)
        .bind(item.description.trim())
        .bind(item.quantity)
        .bind(&unit)
        .bind(item.unit_price.round_dp(2))
        .bind(line_total)
        .bind(item.lot_code.as_deref().map(str::trim))
        .bind(item.expiry_date)
        .bind(auth.user_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    let dto = load_purchase_order_dto(&mut tx, auth.organization_id.0, po_id)
        .await
        .map_err(ApiError)?;
    let payload = serde_json::to_value(&dto).unwrap_or_default();

    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "purchase_orders",
        po_id,
        "purchase_orders.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "purchase_order.created",
        "purchase_orders",
        Some(po_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(dto)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/linkage/purchase-orders/{id}/status",
    params(("id" = Uuid, Path, description = "Purchase Order ID")),
    request_body = UpdatePurchaseOrderStatusRequest,
    responses(
        (status = 200, body = PurchaseOrderDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn update_purchase_order_status<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(po_id): Path<Uuid>,
    Json(req): Json<UpdatePurchaseOrderStatusRequest>,
) -> Result<Json<PurchaseOrderDto>, ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let next_status = validate_in_set(&req.status, PO_STATUSES, "status").map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let current_status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM purchase_orders WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(po_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(cur) = current_status else {
        return Err(ApiError(AppError::NotFound(
            "purchase order not found".into(),
        )));
    };
    check_po_status_transition(&cur, &next_status).map_err(ApiError)?;

    sqlx::query(
        r#"
        UPDATE purchase_orders
        SET status = $3,
            notes = COALESCE($4, notes),
            version = version + 1,
            updated_at = now(),
            updated_by = $5
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(po_id)
    .bind(&next_status)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let dto = load_purchase_order_dto(&mut tx, auth.organization_id.0, po_id)
        .await
        .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "purchase_order.status_updated",
        "purchase_orders",
        Some(po_id),
        Some(serde_json::json!({ "status": cur })),
        Some(serde_json::json!({ "status": next_status })),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(dto))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/purchase-orders/{id}/receive",
    params(("id" = Uuid, Path, description = "Purchase Order ID")),
    request_body = ReceivePurchaseOrderRequest,
    responses(
        (status = 200, body = ReceivePurchaseOrderResponse),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn receive_purchase_order<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Path(po_id): Path<Uuid>,
    Json(req): Json<ReceivePurchaseOrderRequest>,
) -> Result<Json<ReceivePurchaseOrderResponse>, ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    let occurred_at = req.occurred_at.unwrap_or_else(Utc::now);

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let po_opt: Option<LockedPoRow> = sqlx::query_as(
        r#"
        SELECT status, warehouse_id, po_number, total_amount, currency::text AS currency,
               financial_account_id, order_date
        FROM purchase_orders
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(po_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(po) = po_opt else {
        return Err(ApiError(AppError::NotFound(
            "purchase order not found".into(),
        )));
    };
    if !matches!(po.status.as_str(), "draft" | "submitted" | "confirmed") {
        return Err(ApiError(AppError::Conflict(format!(
            "cannot receive purchase order in status '{}'",
            po.status
        ))));
    }

    let items: Vec<PurchaseOrderItemDto> = sqlx::query_as(
        r#"
        SELECT id, purchase_order_id, catalog_item_id, feed_product_id, description,
               quantity, unit, unit_price, line_total, lot_code, expiry_date
        FROM purchase_order_items
        WHERE organization_id = $1 AND purchase_order_id = $2
        ORDER BY created_at ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(po_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let conv_rows: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
        "SELECT feed_product_id, from_unit, factor FROM feed_unit_conversions WHERE organization_id = $1 AND to_unit = 'kg'",
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let mut conv_map: HashMap<(Uuid, String), Decimal> = HashMap::new();
    for (fp_id, unit, factor) in conv_rows {
        conv_map.insert((fp_id, unit.to_ascii_lowercase()), factor);
    }

    let feed_items: Vec<&PurchaseOrderItemDto> = items
        .iter()
        .filter(|it| it.feed_product_id.is_some())
        .collect();

    let inv_tx_id = if !feed_items.is_empty() {
        let tx_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO inventory_transactions (
                organization_id, warehouse_id, transaction_type, status, occurred_at,
                reference_code, notes, idempotency_key, created_by
            )
            VALUES ($1, $2, 'receipt', 'posted', $3, $4, $5, $6, $7)
            RETURNING id
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(po.warehouse_id)
        .bind(occurred_at)
        .bind(&po.po_number)
        .bind(req.notes.as_deref().map(str::trim))
        .bind(idempotency_key)
        .bind(auth.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        for it in feed_items {
            let fp_id = it
                .feed_product_id
                .ok_or_else(|| ApiError(AppError::Internal("feed_product_id vanished".into())))?;
            let lot = it
                .lot_code
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("DEFAULT");
            let factor = conv_map
                .get(&(fp_id, it.unit.to_ascii_lowercase()))
                .copied();
            let qty_kg = convert_mass_to_kg(it.quantity, &it.unit, factor).map_err(ApiError)?;

            sqlx::query(
                r#"
                INSERT INTO inventory_transaction_lines (
                    organization_id, transaction_id, feed_product_id, quantity, unit, unit_cost,
                    lot_code, expiry_date, batch_id, direction, created_by
                )
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'in', $10)
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(tx_id)
            .bind(fp_id)
            .bind(it.quantity)
            .bind(&it.unit)
            .bind(Some(it.unit_price))
            .bind(lot)
            .bind(it.expiry_date)
            .bind(req.batch_id)
            .bind(auth.user_id.0)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

            let existing_bal: Option<Decimal> = sqlx::query_scalar(
                r#"
                SELECT quantity
                FROM inventory_balances
                WHERE organization_id = $1 AND warehouse_id = $2
                  AND feed_product_id = $3 AND lot_code = $4
                FOR UPDATE
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(po.warehouse_id)
            .bind(fp_id)
            .bind(lot)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

            let next_bal = existing_bal.unwrap_or(Decimal::ZERO) + qty_kg;
            sqlx::query(
                r#"
                INSERT INTO inventory_balances (
                    organization_id, warehouse_id, feed_product_id, lot_code, quantity, updated_by
                )
                VALUES ($1, $2, $3, $4, $5, $6)
                ON CONFLICT (organization_id, warehouse_id, feed_product_id, lot_code)
                DO UPDATE SET quantity = EXCLUDED.quantity,
                              version = inventory_balances.version + 1,
                              updated_by = EXCLUDED.updated_by
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(po.warehouse_id)
            .bind(fp_id)
            .bind(lot)
            .bind(next_bal)
            .bind(auth.user_id.0)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
        }
        Some(tx_id)
    } else {
        None
    };

    let effective_account_id = req.financial_account_id.or(po.financial_account_id);
    let mut expense_id = None;
    let mut ledger_entry_id = None;

    if req.record_expense.unwrap_or(true) && po.total_amount > Decimal::ZERO {
        let wh_farm_id: Option<Uuid> = if req.farm_id.is_some() {
            req.farm_id
        } else {
            sqlx::query_scalar(
                "SELECT farm_id FROM warehouses WHERE organization_id = $1 AND id = $2",
            )
            .bind(auth.organization_id.0)
            .bind(po.warehouse_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?
            .flatten()
        };

        let desc = format!("PO {} receipt", po.po_number);
        let exp_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO expenses (
                organization_id, batch_id, farm_id, category_id, financial_account_id,
                expense_date, description, quantity, unit_cost, total_amount, currency,
                idempotency_key, created_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, 1, $8, $8, $9, $10, $11)
            RETURNING id
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(req.batch_id)
        .bind(wh_farm_id)
        .bind(req.expense_category_id)
        .bind(effective_account_id)
        .bind(occurred_at.date_naive().max(po.order_date))
        .bind(&desc)
        .bind(po.total_amount)
        .bind(&po.currency)
        .bind(idempotency_key)
        .bind(auth.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        expense_id = Some(exp_id);
        if let Some(acc_id) = effective_account_id {
            ledger_entry_id = post_linkage_ledger_entry(
                &mut tx,
                auth.organization_id.0,
                auth.user_id.0,
                acc_id,
                "expense",
                -po.total_amount,
                occurred_at,
                "purchase_orders",
                po_id,
                Some(&desc),
                idempotency_key,
            )
            .await
            .map_err(ApiError)?;
        }
    }

    sqlx::query(
        r#"
        UPDATE purchase_orders
        SET status = 'received',
            inventory_transaction_id = $3,
            financial_account_id = COALESCE($4, financial_account_id),
            version = version + 1,
            updated_at = now(),
            updated_by = $5
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(po_id)
    .bind(inv_tx_id)
    .bind(effective_account_id)
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let updated_po = load_purchase_order_dto(&mut tx, auth.organization_id.0, po_id)
        .await
        .map_err(ApiError)?;
    let resp = ReceivePurchaseOrderResponse {
        purchase_order: updated_po,
        inventory_transaction_id: inv_tx_id,
        expense_id,
        financial_ledger_entry_id: ledger_entry_id,
    };
    let payload = serde_json::to_value(&resp).unwrap_or_default();

    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "purchase_orders",
        po_id,
        "purchase_orders.received",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "purchase_order.received",
        "purchase_orders",
        Some(po_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(resp))
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/buyers",
    responses((status = 200, body = [BuyerDto])),
    tag = "Supply & Market Linkage"
)]
pub async fn list_buyers<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<BuyerDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<BuyerDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, buyer_type, preferred_species, preferred_grades,
               payment_terms, contact_name, phone, email, region, is_active, notes,
               version, created_at, updated_at
        FROM buyers
        WHERE organization_id = $1
        ORDER BY is_active DESC, name ASC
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
    path = "/api/v1/linkage/buyers",
    request_body = CreateBuyerRequest,
    responses((status = 201, body = BuyerDto), (status = 400, body = ErrorEnvelope)),
    tag = "Supply & Market Linkage"
)]
pub async fn create_buyer<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateBuyerRequest>,
) -> Result<(axum::http::StatusCode, Json<BuyerDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let code = req.code.trim();
    let name = req.name.trim();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "buyer code and name must not be empty".into(),
        )));
    }
    let buyer_type =
        validate_in_set(&req.buyer_type, BUYER_TYPES, "buyer_type").map_err(ApiError)?;

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let row: BuyerDto = sqlx::query_as(
        r#"
        INSERT INTO buyers (
            organization_id, code, name, buyer_type, preferred_species, preferred_grades,
            payment_terms, contact_name, phone, email, region, notes, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13)
        RETURNING id, organization_id, code, name, buyer_type, preferred_species, preferred_grades,
                  payment_terms, contact_name, phone, email, region, is_active, notes,
                  version, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(code)
    .bind(name)
    .bind(&buyer_type)
    .bind(
        req.preferred_species
            .unwrap_or_else(|| serde_json::json!([])),
    )
    .bind(req.preferred_grades.as_deref().map(str::trim))
    .bind(req.payment_terms.as_deref().map(str::trim))
    .bind(req.contact_name.as_deref().map(str::trim))
    .bind(req.phone.as_deref().map(str::trim))
    .bind(req.email.as_deref().map(str::trim))
    .bind(req.region.as_deref().map(str::trim))
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&row).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "buyer.created",
        "buyers",
        Some(row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(row)))
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/harvest-listings",
    params(
        ("status" = Option<String>, Query, description = "Filter listing status"),
        ("batch_id" = Option<Uuid>, Query, description = "Filter by batch ID"),
        ("limit" = Option<i64>, Query, description = "Max rows (1..200)")
    ),
    responses((status = 200, body = [HarvestListingDto])),
    tag = "Supply & Market Linkage"
)]
pub async fn list_harvest_listings<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<HarvestListingsQuery>,
) -> Result<Json<Vec<HarvestListingDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<HarvestListingDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, batch_id, species_id, status,
               estimated_quantity_kg, booked_quantity_kg, estimated_abw_g, size_grade,
               min_offer_price_per_kg, hpp_reference_per_kg, currency::text AS currency,
               harvest_window_start, harvest_window_end, location_label, notes,
               version, created_at, updated_at
        FROM harvest_listings
        WHERE organization_id = $1
          AND ($2::text IS NULL OR status = $2)
          AND ($3::uuid IS NULL OR batch_id = $3)
        ORDER BY harvest_window_start ASC, created_at DESC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(
        query
            .status
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase()),
    )
    .bind(query.batch_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/harvest-listings",
    request_body = CreateHarvestListingRequest,
    responses(
        (status = 201, body = HarvestListingCreateResponse),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn create_harvest_listing<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateHarvestListingRequest>,
) -> Result<(axum::http::StatusCode, Json<HarvestListingCreateResponse>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    if req.estimated_quantity_kg <= Decimal::ZERO
        || req.min_offer_price_per_kg < Decimal::ZERO
        || req.harvest_window_end < req.harvest_window_start
    {
        return Err(ApiError(AppError::Validation(
            "estimated_quantity_kg must be > 0, min_offer_price_per_kg >= 0, and window_end >= window_start".into(),
        )));
    }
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

    let species_id_opt: Option<Uuid> = sqlx::query_scalar(
        "SELECT species_id FROM production_batches WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(species_id) = species_id_opt else {
        return Err(ApiError(AppError::NotFound("batch not found".into())));
    };

    let hpp_ref = match req.hpp_reference_per_kg {
        Some(h) if h >= Decimal::ZERO => Some(h.round_dp(2)),
        Some(_) => {
            return Err(ApiError(AppError::Validation(
                "hpp_reference_per_kg must be >= 0".into(),
            )));
        }
        None => {
            let latest_hpp: Option<Value> = sqlx::query_scalar(
                r#"
                SELECT result_snapshot
                FROM calculation_runs
                WHERE organization_id = $1 AND batch_id = $2 AND calculation_type = 'hpp'
                ORDER BY calculated_at DESC
                LIMIT 1
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(req.batch_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

            latest_hpp.and_then(|v| {
                v.get("value")
                    .and_then(|val| val.as_str().and_then(|s| s.parse::<Decimal>().ok()))
                    .map(|d| d.round_dp(2))
            })
        }
    };

    let below_hpp_warning = hpp_ref.is_some_and(|h| req.min_offer_price_per_kg < h);

    let listing: HarvestListingDto = sqlx::query_as(
        r#"
        INSERT INTO harvest_listings (
            organization_id, batch_id, species_id, status, estimated_quantity_kg,
            estimated_abw_g, size_grade, min_offer_price_per_kg, hpp_reference_per_kg,
            currency, harvest_window_start, harvest_window_end, location_label, notes,
            created_by, updated_by
        )
        VALUES ($1, $2, $3, 'published', $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)
        RETURNING id, organization_id, batch_id, species_id, status,
                  estimated_quantity_kg, booked_quantity_kg, estimated_abw_g, size_grade,
                  min_offer_price_per_kg, hpp_reference_per_kg, currency::text AS currency,
                  harvest_window_start, harvest_window_end, location_label, notes,
                  version, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.batch_id)
    .bind(species_id)
    .bind(req.estimated_quantity_kg.round_dp(3))
    .bind(req.estimated_abw_g)
    .bind(req.size_grade.as_deref().map(str::trim))
    .bind(req.min_offer_price_per_kg.round_dp(2))
    .bind(hpp_ref)
    .bind(&currency)
    .bind(req.harvest_window_start)
    .bind(req.harvest_window_end)
    .bind(req.location_label.as_deref().map(str::trim))
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&listing).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "harvest_listings",
        listing.id,
        "harvest_listings.published",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "harvest_listing.created",
        "harvest_listings",
        Some(listing.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((
        axum::http::StatusCode::CREATED,
        Json(HarvestListingCreateResponse {
            listing,
            below_hpp_warning,
        }),
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/traceability",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = BatchTraceabilityCardDto), (status = 404, body = ErrorEnvelope)),
    tag = "Supply & Market Linkage"
)]
pub async fn get_batch_traceability<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
) -> Result<Json<BatchTraceabilityCardDto>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let header: Option<TraceBatchHeaderRow> = sqlx::query_as(
        r#"
        SELECT b.batch_code, b.status, sp.common_name AS species_name, sp.category AS species_category,
               b.origin_source, b.origin_batch_code, b.start_date, b.initial_count,
               COALESCE(pb.quantity, b.initial_count) AS current_alive
        FROM production_batches b
        JOIN species sp ON sp.id = b.species_id
        LEFT JOIN population_balances pb
          ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
        WHERE b.organization_id = $1 AND b.id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(hdr) = header else {
        return Err(ApiError(AppError::NotFound("batch not found".into())));
    };

    let latest_abw_g: Option<Decimal> = sqlx::query_scalar(
        r#"
        SELECT average_weight_g FROM growth_samples
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY sampled_at DESC, created_at DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?
    .flatten();

    let latest_fcr_val: Option<Value> = sqlx::query_scalar(
        r#"
        SELECT result_snapshot FROM calculation_runs
        WHERE organization_id = $1 AND batch_id = $2 AND calculation_type = 'fcr'
        ORDER BY calculated_at DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let latest_hpp_val: Option<Value> = sqlx::query_scalar(
        r#"
        SELECT result_snapshot FROM calculation_runs
        WHERE organization_id = $1 AND batch_id = $2 AND calculation_type = 'hpp'
        ORDER BY calculated_at DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let total_feed_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM feeding_records WHERE organization_id = $1 AND batch_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let completed_vaccinations: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM vaccination_schedules WHERE organization_id = $1 AND batch_id = $2 AND status = 'completed'",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let health_events: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM health_records WHERE organization_id = $1 AND batch_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let attachment_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM attachments WHERE organization_id = $1 AND entity_id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let harvest_listings: Vec<HarvestListingDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, batch_id, species_id, status,
               estimated_quantity_kg, booked_quantity_kg, estimated_abw_g, size_grade,
               min_offer_price_per_kg, hpp_reference_per_kg, currency::text AS currency,
               harvest_window_start, harvest_window_end, location_label, notes,
               version, created_at, updated_at
        FROM harvest_listings
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY created_at DESC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let fulfilled_offers: Vec<OfftakeOfferDto> = sqlx::query_as(
        r#"
        SELECT o.id, o.organization_id, o.harvest_listing_id, o.buyer_id,
               o.requested_quantity_kg, o.offered_price_per_kg, o.currency::text AS currency,
               o.pickup_date, o.status, o.sale_id, o.notes, o.version, o.created_at, o.updated_at
        FROM offtake_offers o
        JOIN harvest_listings hl
          ON hl.organization_id = o.organization_id AND hl.id = o.harvest_listing_id
        WHERE o.organization_id = $1 AND hl.batch_id = $2 AND o.status = 'fulfilled'
        ORDER BY o.updated_at DESC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let latest_fcr = latest_fcr_val.and_then(|v| {
        v.get("value")
            .and_then(|val| val.get("fcr"))
            .and_then(|f| f.as_str().and_then(|s| s.parse::<Decimal>().ok()))
    });
    let latest_hpp_per_kg = latest_hpp_val.and_then(|v| {
        v.get("value")
            .and_then(|f| f.as_str().and_then(|s| s.parse::<Decimal>().ok()))
    });

    Ok(Json(BatchTraceabilityCardDto {
        batch_id,
        batch_code: hdr.batch_code,
        status: hdr.status,
        species_name: hdr.species_name,
        species_category: hdr.species_category,
        origin_source: hdr.origin_source,
        origin_batch_code: hdr.origin_batch_code,
        start_date: hdr.start_date,
        initial_count: hdr.initial_count,
        current_alive_population: i64::from(hdr.current_alive),
        latest_abw_g,
        latest_fcr,
        latest_hpp_per_kg,
        total_feed_events,
        completed_vaccinations,
        health_events,
        attachment_count,
        harvest_listings,
        fulfilled_offers,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/linkage/offtake-offers",
    params(
        ("harvest_listing_id" = Option<Uuid>, Query, description = "Filter by harvest listing ID"),
        ("status" = Option<String>, Query, description = "Filter by offer status"),
        ("limit" = Option<i64>, Query, description = "Max rows (1..200)")
    ),
    responses((status = 200, body = [OfftakeOfferDto])),
    tag = "Supply & Market Linkage"
)]
pub async fn list_offtake_offers<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<OfftakeOffersQuery>,
) -> Result<Json<Vec<OfftakeOfferDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<OfftakeOfferDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, harvest_listing_id, buyer_id, requested_quantity_kg,
               offered_price_per_kg, currency::text AS currency, pickup_date, status,
               sale_id, notes, version, created_at, updated_at
        FROM offtake_offers
        WHERE organization_id = $1
          AND ($2::uuid IS NULL OR harvest_listing_id = $2)
          AND ($3::text IS NULL OR status = $3)
        ORDER BY created_at DESC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.harvest_listing_id)
    .bind(
        query
            .status
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase()),
    )
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/offtake-offers",
    request_body = CreateOfftakeOfferRequest,
    responses(
        (status = 201, body = OfftakeOfferDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn create_offtake_offer<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Json(req): Json<CreateOfftakeOfferRequest>,
) -> Result<(axum::http::StatusCode, Json<OfftakeOfferDto>), ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    if req.requested_quantity_kg <= Decimal::ZERO || req.offered_price_per_kg < Decimal::ZERO {
        return Err(ApiError(AppError::Validation(
            "requested_quantity_kg must be > 0 and offered_price_per_kg >= 0".into(),
        )));
    }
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

    let listing_opt: Option<LockedListingRow> = sqlx::query_as(
        r#"
        SELECT batch_id, estimated_quantity_kg, booked_quantity_kg, status
        FROM harvest_listings
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.harvest_listing_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(listing) = listing_opt else {
        return Err(ApiError(AppError::NotFound(
            "harvest listing not found".into(),
        )));
    };
    if !matches!(listing.status.as_str(), "published" | "partially_booked") {
        return Err(ApiError(AppError::Conflict(format!(
            "cannot submit offer to listing in status '{}'",
            listing.status
        ))));
    }
    let remaining = listing.estimated_quantity_kg - listing.booked_quantity_kg;
    if req.requested_quantity_kg > remaining {
        return Err(ApiError(AppError::InsufficientBalance(format!(
            "requested {0} kg exceeds unbooked listing supply {remaining} kg",
            req.requested_quantity_kg
        ))));
    }

    let offer: OfftakeOfferDto = sqlx::query_as(
        r#"
        INSERT INTO offtake_offers (
            organization_id, harvest_listing_id, buyer_id, requested_quantity_kg,
            offered_price_per_kg, currency, pickup_date, status, notes,
            idempotency_key, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending', $8, $9, $10, $10)
        RETURNING id, organization_id, harvest_listing_id, buyer_id, requested_quantity_kg,
                  offered_price_per_kg, currency::text AS currency, pickup_date, status,
                  sale_id, notes, version, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.harvest_listing_id)
    .bind(req.buyer_id)
    .bind(req.requested_quantity_kg.round_dp(3))
    .bind(req.offered_price_per_kg.round_dp(2))
    .bind(&currency)
    .bind(req.pickup_date)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&offer).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "offtake_offers",
        offer.id,
        "offtake_offers.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "offtake_offer.created",
        "offtake_offers",
        Some(offer.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(offer)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/linkage/offtake-offers/{id}/respond",
    params(("id" = Uuid, Path, description = "Offtake Offer ID")),
    request_body = RespondOfftakeOfferRequest,
    responses(
        (status = 200, body = OfftakeOfferDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn respond_offtake_offer<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(offer_id): Path<Uuid>,
    Json(req): Json<RespondOfftakeOfferRequest>,
) -> Result<Json<OfftakeOfferDto>, ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let next_status = match req.decision.trim().to_ascii_lowercase().as_str() {
        "accept" => "accepted",
        "reject" => "rejected",
        "cancel" => "cancelled",
        other => {
            return Err(ApiError(AppError::Validation(format!(
                "unsupported decision '{other}'; expected accept, reject, or cancel"
            ))));
        }
    };

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let offer_opt: Option<LockedOfferRow> = sqlx::query_as(
        r#"
        SELECT harvest_listing_id, buyer_id, requested_quantity_kg,
               offered_price_per_kg, currency::text AS currency, status
        FROM offtake_offers
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(offer) = offer_opt else {
        return Err(ApiError(AppError::NotFound(
            "offtake offer not found".into(),
        )));
    };

    let listing_opt: Option<LockedListingRow> = sqlx::query_as(
        r#"
        SELECT batch_id, estimated_quantity_kg, booked_quantity_kg, status
        FROM harvest_listings
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer.harvest_listing_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(listing) = listing_opt else {
        return Err(ApiError(AppError::NotFound(
            "harvest listing not found".into(),
        )));
    };

    let valid = matches!(
        (offer.status.as_str(), next_status),
        ("pending", "accepted" | "rejected" | "cancelled") | ("accepted", "cancelled")
    );
    if !valid {
        return Err(ApiError(AppError::Conflict(format!(
            "cannot apply '{next_status}' to offer in status '{}'",
            offer.status
        ))));
    }

    if next_status == "accepted" {
        let new_booked = listing.booked_quantity_kg + offer.requested_quantity_kg;
        if new_booked > listing.estimated_quantity_kg {
            return Err(ApiError(AppError::InsufficientBalance(
                "accepting offer exceeds listing estimated_quantity_kg".into(),
            )));
        }
        let next_listing_status = "partially_booked";
        sqlx::query(
            r#"
            UPDATE harvest_listings
            SET booked_quantity_kg = $3,
                status = $4,
                version = version + 1,
                updated_at = now(),
                updated_by = $5
            WHERE organization_id = $1 AND id = $2
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(offer.harvest_listing_id)
        .bind(new_booked)
        .bind(next_listing_status)
        .bind(auth.user_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    } else if offer.status == "accepted" && next_status == "cancelled" {
        let new_booked =
            (listing.booked_quantity_kg - offer.requested_quantity_kg).max(Decimal::ZERO);
        let next_listing_status = if new_booked == Decimal::ZERO {
            "published"
        } else {
            "partially_booked"
        };
        sqlx::query(
            r#"
            UPDATE harvest_listings
            SET booked_quantity_kg = $3,
                status = $4,
                version = version + 1,
                updated_at = now(),
                updated_by = $5
            WHERE organization_id = $1 AND id = $2
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(offer.harvest_listing_id)
        .bind(new_booked)
        .bind(next_listing_status)
        .bind(auth.user_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    let updated_offer: OfftakeOfferDto = sqlx::query_as(
        r#"
        UPDATE offtake_offers
        SET status = $3,
            notes = COALESCE($4, notes),
            version = version + 1,
            updated_at = now(),
            updated_by = $5
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, harvest_listing_id, buyer_id, requested_quantity_kg,
                  offered_price_per_kg, currency::text AS currency, pickup_date, status,
                  sale_id, notes, version, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer_id)
    .bind(next_status)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&updated_offer).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "offtake_offer.responded",
        "offtake_offers",
        Some(offer_id),
        Some(serde_json::json!({ "status": offer.status })),
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(updated_offer))
}

#[utoipa::path(
    post,
    path = "/api/v1/linkage/offtake-offers/{id}/fulfill",
    params(("id" = Uuid, Path, description = "Offtake Offer ID")),
    request_body = FulfillOfftakeOfferRequest,
    responses(
        (status = 200, body = FulfillOfftakeOfferResponse),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope)
    ),
    tag = "Supply & Market Linkage"
)]
pub async fn fulfill_offtake_offer<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    headers: HeaderMap,
    Path(offer_id): Path<Uuid>,
    Json(req): Json<FulfillOfftakeOfferRequest>,
) -> Result<Json<FulfillOfftakeOfferResponse>, ApiError> {
    auth.require(Permission::FinanceWrite).map_err(ApiError)?;
    let idempotency_key =
        require_idempotency_key(&headers, req.idempotency_key).map_err(ApiError)?;
    let output_type = req
        .output_type
        .as_deref()
        .unwrap_or("meat")
        .trim()
        .to_ascii_lowercase();
    if !matches!(
        output_type.as_str(),
        "meat" | "egg" | "milk" | "fry" | "offspring" | "cull"
    ) {
        return Err(ApiError(AppError::Validation(format!(
            "unsupported output_type '{output_type}'"
        ))));
    }
    if let Some(hc) = req.headcount_removed {
        if hc < 0 {
            return Err(ApiError(AppError::Validation(
                "headcount_removed must be >= 0".into(),
            )));
        }
    }

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let offer_opt: Option<LockedOfferRow> = sqlx::query_as(
        r#"
        SELECT harvest_listing_id, buyer_id, requested_quantity_kg,
               offered_price_per_kg, currency::text AS currency, status
        FROM offtake_offers
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(offer) = offer_opt else {
        return Err(ApiError(AppError::NotFound(
            "offtake offer not found".into(),
        )));
    };
    if !matches!(offer.status.as_str(), "pending" | "accepted") {
        return Err(ApiError(AppError::Conflict(format!(
            "cannot fulfill offer in status '{}'",
            offer.status
        ))));
    }

    let listing_opt: Option<LockedListingRow> = sqlx::query_as(
        r#"
        SELECT batch_id, estimated_quantity_kg, booked_quantity_kg, status
        FROM harvest_listings
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer.harvest_listing_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(listing) = listing_opt else {
        return Err(ApiError(AppError::NotFound(
            "harvest listing not found".into(),
        )));
    };

    let buyer_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM buyers WHERE organization_id = $1 AND id = $2")
            .bind(auth.organization_id.0)
            .bind(offer.buyer_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let actual_qty_kg = req
        .actual_quantity_kg
        .unwrap_or(offer.requested_quantity_kg)
        .round_dp(3);
    let unit_price = req
        .unit_price_per_kg
        .unwrap_or(offer.offered_price_per_kg)
        .round_dp(2);
    if actual_qty_kg <= Decimal::ZERO || unit_price < Decimal::ZERO {
        return Err(ApiError(AppError::Validation(
            "actual_quantity_kg must be > 0 and unit_price_per_kg >= 0".into(),
        )));
    }
    let sale_date = req.sale_date.unwrap_or_else(|| Utc::now().date_naive());
    let occurred_at = date_to_utc_noon(sale_date);

    let batch_status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM production_batches WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(listing.batch_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(b_status) = batch_status else {
        return Err(ApiError(AppError::NotFound("batch not found".into())));
    };
    if !matches!(b_status.as_str(), "active" | "harvesting") {
        return Err(ApiError(AppError::Conflict(format!(
            "cannot record harvest sale for batch in status '{b_status}'"
        ))));
    }

    let headcount_removed = req.headcount_removed.unwrap_or(0);
    let stock_movement_id = if headcount_removed > 0 {
        let cur_pop: i32 = sqlx::query_scalar(
            "SELECT quantity FROM population_balances WHERE organization_id = $1 AND batch_id = $2 FOR UPDATE",
        )
        .bind(auth.organization_id.0)
        .bind(listing.batch_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?
        .unwrap_or(0);
        if headcount_removed > cur_pop {
            return Err(ApiError(AppError::InsufficientBalance(format!(
                "headcount_removed {headcount_removed} exceeds batch population {cur_pop}"
            ))));
        }

        let mv_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO stock_movements (
                organization_id, batch_id, movement_type, quantity_delta,
                occurred_at, reason, idempotency_key, created_by
            )
            VALUES ($1, $2, 'harvest', $3, $4, 'Offtake fulfillment', $5, $6)
            RETURNING id
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(listing.batch_id)
        .bind(-headcount_removed)
        .bind(occurred_at)
        .bind(idempotency_key)
        .bind(auth.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        sqlx::query(
            r#"
            UPDATE population_balances
            SET quantity = $3, version = version + 1, updated_by = $4
            WHERE organization_id = $1 AND batch_id = $2
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(listing.batch_id)
        .bind(cur_pop - headcount_removed)
        .bind(auth.user_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        Some(mv_id)
    } else {
        None
    };

    let output_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO production_outputs (
            organization_id, batch_id, stock_movement_id, occurred_at, output_type,
            quantity, unit, average_weight_g, grade, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, 'kg', $7, $8, $9, $10, $11)
        RETURNING id
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(listing.batch_id)
    .bind(stock_movement_id)
    .bind(occurred_at)
    .bind(&output_type)
    .bind(actual_qty_kg)
    .bind(req.average_weight_g)
    .bind(req.grade.as_deref().map(str::trim))
    .bind(req.notes.as_deref().map(str::trim))
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let total_sale_amount = (actual_qty_kg * unit_price).round_dp(2);
    let sale_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO sales (
            organization_id, batch_id, financial_account_id, sale_date,
            buyer_name, currency, notes, idempotency_key, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(listing.batch_id)
    .bind(req.financial_account_id)
    .bind(sale_date)
    .bind(buyer_name.as_deref())
    .bind(&offer.currency)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(idempotency_key)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let item_desc = format!("Offtake fulfillment ({} kg)", actual_qty_kg.round_dp(3));
    sqlx::query(
        r#"
        INSERT INTO sale_items (
            organization_id, sale_id, production_output_id, description,
            quantity, unit, unit_price, line_total
        )
        VALUES ($1, $2, $3, $4, $5, 'kg', $6, $7)
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(sale_id)
    .bind(Some(output_id))
    .bind(&item_desc)
    .bind(actual_qty_kg)
    .bind(unit_price)
    .bind(total_sale_amount)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let ledger_entry_id = if let Some(acc_id) = req.financial_account_id {
        post_linkage_ledger_entry(
            &mut tx,
            auth.organization_id.0,
            auth.user_id.0,
            acc_id,
            "sale",
            total_sale_amount,
            occurred_at,
            "offtake_offers",
            offer_id,
            Some(&item_desc),
            idempotency_key,
        )
        .await
        .map_err(ApiError)?
    } else {
        None
    };

    let next_booked = if offer.status == "accepted" {
        listing.booked_quantity_kg
    } else {
        (listing.booked_quantity_kg + actual_qty_kg).min(listing.estimated_quantity_kg)
    };
    let next_listing_status = if next_booked >= listing.estimated_quantity_kg {
        "fulfilled"
    } else {
        "partially_booked"
    };
    sqlx::query(
        r#"
        UPDATE harvest_listings
        SET booked_quantity_kg = $3,
            status = $4,
            version = version + 1,
            updated_at = now(),
            updated_by = $5
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer.harvest_listing_id)
    .bind(next_booked)
    .bind(next_listing_status)
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let updated_offer: OfftakeOfferDto = sqlx::query_as(
        r#"
        UPDATE offtake_offers
        SET status = 'fulfilled',
            sale_id = $3,
            notes = COALESCE($4, notes),
            version = version + 1,
            updated_at = now(),
            updated_by = $5
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, harvest_listing_id, buyer_id, requested_quantity_kg,
                  offered_price_per_kg, currency::text AS currency, pickup_date, status,
                  sale_id, notes, version, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(offer_id)
    .bind(sale_id)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let resp = FulfillOfftakeOfferResponse {
        offer: updated_offer,
        sale_id,
        production_output_id: output_id,
        stock_movement_id,
        total_sale_amount,
        financial_ledger_entry_id: ledger_entry_id,
    };
    let payload = serde_json::to_value(&resp).unwrap_or_default();

    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "offtake_offers",
        offer_id,
        "offtake_offers.fulfilled",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "offtake_offer.fulfilled",
        "offtake_offers",
        Some(offer_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(resp))
}

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/linkage/suppliers",
            get(list_suppliers::<S>).post(create_supplier::<S>),
        )
        .route(
            "/api/v1/linkage/suppliers/{id}/catalog",
            get(list_supplier_catalog::<S>).post(create_supplier_catalog_item::<S>),
        )
        .route(
            "/api/v1/linkage/group-buying-pools",
            get(list_group_buying_pools::<S>).post(create_group_buying_pool::<S>),
        )
        .route(
            "/api/v1/linkage/purchase-orders",
            get(list_purchase_orders::<S>).post(create_purchase_order::<S>),
        )
        .route(
            "/api/v1/linkage/purchase-orders/{id}/status",
            patch(update_purchase_order_status::<S>),
        )
        .route(
            "/api/v1/linkage/purchase-orders/{id}/receive",
            post(receive_purchase_order::<S>),
        )
        .route(
            "/api/v1/linkage/buyers",
            get(list_buyers::<S>).post(create_buyer::<S>),
        )
        .route(
            "/api/v1/linkage/harvest-listings",
            get(list_harvest_listings::<S>).post(create_harvest_listing::<S>),
        )
        .route(
            "/api/v1/batches/{id}/traceability",
            get(get_batch_traceability::<S>),
        )
        .route(
            "/api/v1/linkage/offtake-offers",
            get(list_offtake_offers::<S>).post(create_offtake_offer::<S>),
        )
        .route(
            "/api/v1/linkage/offtake-offers/{id}/respond",
            patch(respond_offtake_offer::<S>),
        )
        .route(
            "/api/v1/linkage/offtake-offers/{id}/fulfill",
            post(fulfill_offtake_offer::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_suppliers,
        create_supplier,
        list_supplier_catalog,
        create_supplier_catalog_item,
        list_group_buying_pools,
        create_group_buying_pool,
        list_purchase_orders,
        create_purchase_order,
        update_purchase_order_status,
        receive_purchase_order,
        list_buyers,
        create_buyer,
        list_harvest_listings,
        create_harvest_listing,
        get_batch_traceability,
        list_offtake_offers,
        create_offtake_offer,
        respond_offtake_offer,
        fulfill_offtake_offer,
    ),
    components(schemas(
        SupplierDto,
        CreateSupplierRequest,
        SupplierCatalogItemDto,
        CreateSupplierCatalogItemRequest,
        GroupBuyingPoolDto,
        CreateGroupBuyingPoolRequest,
        PurchaseOrderItemDto,
        PurchaseOrderDto,
        PurchaseOrderItemInput,
        CreatePurchaseOrderRequest,
        UpdatePurchaseOrderStatusRequest,
        ReceivePurchaseOrderRequest,
        ReceivePurchaseOrderResponse,
        BuyerDto,
        CreateBuyerRequest,
        HarvestListingDto,
        HarvestListingCreateResponse,
        CreateHarvestListingRequest,
        OfftakeOfferDto,
        CreateOfftakeOfferRequest,
        RespondOfftakeOfferRequest,
        FulfillOfftakeOfferRequest,
        FulfillOfftakeOfferResponse,
        BatchTraceabilityCardDto,
    ))
)]
pub struct LinkageApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_po_transitions_and_enum_guards() {
        assert!(check_po_status_transition("draft", "submitted").is_ok());
        assert!(check_po_status_transition("submitted", "confirmed").is_ok());
        assert!(check_po_status_transition("confirmed", "cancelled").is_ok());
        assert!(check_po_status_transition("draft", "received").is_err());
        assert!(check_po_status_transition("received", "cancelled").is_err());
        assert!(check_po_status_transition("cancelled", "submitted").is_err());

        assert_eq!(
            validate_in_set("Vitamin_Vaccine", SUPPLIER_CATEGORIES, "category").unwrap(),
            "vitamin_vaccine"
        );
        assert!(validate_in_set("unknown", BUYER_TYPES, "buyer_type").is_err());
    }
}
