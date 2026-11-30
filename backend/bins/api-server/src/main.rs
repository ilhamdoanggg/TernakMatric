use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_core::Stream;
use infra_auth::{
    ApiError, AppBackendState, AuthPrincipal, JwtConfig, JwtService, Permission, SyncApplyFuture,
    SyncApplyOutcome, SyncCommand, SyncDomainApplier,
};
use infra_db::{
    map_sqlx_err, resolve_custom_log_dir, sync_daily_logs_to_db, DailyLogAppender,
    RealtimeLogBroadcaster, SyncLogsResponse, SystemLogArchiveDto, SystemLogContentDto,
};
use mod_sync::SyncBackendState;
use serde::{Deserialize, Serialize};
use shared_kernel::error::ErrorEnvelope;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use utoipa::{OpenApi, ToSchema};

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub jwt: JwtService,
    pub log_broadcaster: RealtimeLogBroadcaster,
    pub log_dir: PathBuf,
}

impl AppBackendState for AppState {
    fn pool(&self) -> &PgPool {
        &self.pool
    }

    fn jwt(&self) -> &JwtService {
        &self.jwt
    }
}

impl SyncBackendState for AppState {
    fn sync_applier(&self) -> Arc<dyn SyncDomainApplier> {
        Arc::new(CompositeSyncApplier)
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub service: String,
    pub database: String,
}

#[utoipa::path(
    get,
    path = "/health",
    responses(
        (status = 200, body = HealthResponse),
        (status = 503, body = HealthResponse)
    ),
    tag = "System"
)]
async fn health(State(state): State<AppState>) -> (StatusCode, Json<HealthResponse>) {
    let db_ok = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&state.pool),
    )
    .await
    .is_ok_and(|res| res.is_ok());

    if db_ok {
        (
            StatusCode::OK,
            Json(HealthResponse {
                status: "ok".into(),
                service: "ternakmatric-api-server".into(),
                database: "connected".into(),
            }),
        )
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthResponse {
                status: "degraded".into(),
                service: "ternakmatric-api-server".into(),
                database: "unavailable".into(),
            }),
        )
    }
}

struct CompositeSyncApplier;

impl SyncDomainApplier for CompositeSyncApplier {
    fn apply_sync_command<'a>(
        &'a self,
        conn: &'a mut sqlx::PgConnection,
        auth: &'a AuthPrincipal,
        cmd: &'a SyncCommand,
        force_overwrite_version: bool,
    ) -> SyncApplyFuture<'a> {
        Box::pin(async move {
            match cmd.entity_type.as_str() {
                "farms" => mod_tenant::apply_sync(conn, auth, cmd, force_overwrite_version).await,
                "production_units" => {
                    mod_enclosure::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "species"
                | "species_production_profiles"
                | "growth_stages"
                | "feeding_guidelines" => {
                    mod_species::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "production_batches"
                | "batch_unit_assignments"
                | "stock_movements"
                | "individual_tags"
                | "growth_samples"
                | "production_outputs" => {
                    mod_production::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "warehouses"
                | "feed_products"
                | "feed_unit_conversions"
                | "feeding_records"
                | "inventory_transactions" => mod_feeding::apply_sync(conn, auth, cmd).await,
                "environment_readings" => mod_environment::apply_sync(conn, auth, cmd).await,
                "mortality_records"
                | "health_records"
                | "vaccination_schedules"
                | "biosecurity_logs" => {
                    mod_health::apply_sync(conn, auth, cmd, force_overwrite_version).await
                }
                "expense_categories" | "expenses" | "sales" => {
                    mod_finance::apply_sync(conn, auth, cmd).await
                }
                "population_balances"
                | "inventory_balances"
                | "inventory_transaction_lines" => Ok(SyncApplyOutcome::Rejected {
                    message: format!(
                        "projection/line entity '{}' cannot be mutated directly; submit the parent ledger command",
                        cmd.entity_type
                    ),
                }),
                other => Ok(SyncApplyOutcome::Rejected {
                    message: format!("unsupported sync entity_type '{other}'"),
                }),
            }
        })
    }
}

pub struct MpscLogStream {
    receiver: tokio::sync::mpsc::Receiver<String>,
}

impl MpscLogStream {
    pub fn new(receiver: tokio::sync::mpsc::Receiver<String>) -> Self {
        Self { receiver }
    }
}

impl Stream for MpscLogStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        match self.receiver.poll_recv(cx) {
            Poll::Ready(Some(line)) => Poll::Ready(Some(Ok(Event::default().data(line)))),
            Poll::Ready(None) => Poll::Ready(None),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ListLogsQuery {
    pub service_name: Option<String>,
    pub status: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LogContentQuery {
    pub limit: Option<usize>,
    pub tail: Option<bool>,
}

#[utoipa::path(
    get,
    path = "/api/v1/system/logs",
    params(
        ("service_name" = Option<String>, Query, description = "Filter by service name"),
        ("status" = Option<String>, Query, description = "Filter by status (active/archived)"),
        ("limit" = Option<i64>, Query, description = "Page limit (1..200)")
    ),
    responses((status = 200, body = [SystemLogArchiveDto])),
    tag = "System"
)]
async fn list_system_logs(
    State(state): State<AppState>,
    auth: AuthPrincipal,
    Query(q): Query<ListLogsQuery>,
) -> Result<Json<Vec<SystemLogArchiveDto>>, ApiError> {
    auth.require(Permission::OrgManage).map_err(ApiError)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);

    let mut tx = auth
        .context()
        .begin_tx(&state.pool)
        .await
        .map_err(ApiError)?;
    let rows: Vec<SystemLogArchiveDto> = sqlx::query_as(
        r#"
        SELECT
            id, organization_id, log_date, service_name, file_name, file_path,
            file_size_bytes, line_count, status, checksum_sha256, archived_at, created_at, updated_at
        FROM system_log_archives
        WHERE ($1::uuid IS NULL OR organization_id IS NULL OR organization_id = $1)
          AND ($2::text IS NULL OR service_name = $2)
          AND ($3::text IS NULL OR status = $3)
        ORDER BY log_date DESC, created_at DESC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(q.service_name)
    .bind(q.status)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    Ok(Json(rows))
}

#[utoipa::path(
    get,
    path = "/api/v1/system/logs/{file_name}/content",
    params(
        ("file_name" = String, Path, description = "Log file name (e.g. 27-11-2026.log)"),
        ("limit" = Option<usize>, Query, description = "Max lines to return (1..2000)"),
        ("tail" = Option<bool>, Query, description = "Return last N lines instead of first N lines")
    ),
    responses((status = 200, body = SystemLogContentDto)),
    tag = "System"
)]
async fn get_system_log_content(
    State(state): State<AppState>,
    auth: AuthPrincipal,
    AxumPath(file_name): AxumPath<String>,
    Query(q): Query<LogContentQuery>,
) -> Result<Json<SystemLogContentDto>, ApiError> {
    auth.require(Permission::OrgManage).map_err(ApiError)?;
    let res =
        infra_db::read_log_file_lines(&state.log_dir, &file_name, q.limit, q.tail.unwrap_or(true))
            .map_err(ApiError)?;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/api/v1/system/logs/sync",
    responses((status = 200, body = SyncLogsResponse)),
    tag = "System"
)]
async fn sync_system_logs(
    State(state): State<AppState>,
    auth: AuthPrincipal,
) -> Result<Json<SyncLogsResponse>, ApiError> {
    auth.require(Permission::OrgManage).map_err(ApiError)?;
    let synced = sync_daily_logs_to_db(
        &state.pool,
        &state.log_dir,
        "api-server",
        Some(auth.organization_id.0),
    )
    .await
    .map_err(ApiError)?;

    Ok(Json(SyncLogsResponse {
        scanned_files: synced.len(),
        synced_archives: synced.len(),
        log_dir: state.log_dir.to_string_lossy().to_string(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/system/logs/stream",
    responses((status = 200, description = "Server-Sent Events text/event-stream with realtime log lines")),
    tag = "System"
)]
async fn stream_system_logs(
    State(state): State<AppState>,
    auth: AuthPrincipal,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError> {
    auth.require(Permission::OrgManage).map_err(ApiError)?;
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(100);
    let mut b_rx = state.log_broadcaster.sender().subscribe();

    tokio::spawn(async move {
        loop {
            match b_rx.recv().await {
                Ok(line) => {
                    if tx.send(line).await.is_err() {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let _ = tx
                        .send("[log buffer lagged - some lines dropped]".to_string())
                        .await;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    break;
                }
            }
        }
    });

    let stream = MpscLogStream::new(rx);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

struct MergeModuleApis;

impl utoipa::Modify for MergeModuleApis {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        for module_api in [
            mod_sync::SyncApi::openapi(),
            mod_tenant::TenantApi::openapi(),
            mod_enclosure::EnclosureApi::openapi(),
            mod_species::SpeciesApi::openapi(),
            mod_production::ProductionApi::openapi(),
            mod_feeding::FeedingApi::openapi(),
            mod_environment::EnvironmentApi::openapi(),
            mod_health::HealthApi::openapi(),
            mod_finance::FinanceApi::openapi(),
            mod_analytics::AnalyticsApi::openapi(),
            mod_notifications::NotificationsApi::openapi(),
            mod_attachments::AttachmentsApi::openapi(),
            mod_linkage::LinkageApi::openapi(),
        ] {
            openapi.merge(module_api);
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "TernakMatric API",
        version = "1.0.0",
        description = "Multi-tenant Smart Animal Production Management Platform API"
    ),
    paths(
        health,
        list_system_logs, get_system_log_content, sync_system_logs, stream_system_logs
    ),
    components(schemas(
        HealthResponse, ErrorEnvelope,
        SystemLogArchiveDto, SystemLogContentDto, SyncLogsResponse,
        ListLogsQuery, LogContentQuery
    )),
    modifiers(&MergeModuleApis)
)]
pub struct ApiDoc;

async fn openapi_json() -> Json<utoipa::openapi::OpenApi> {
    Json(ApiDoc::openapi())
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/api-docs/openapi.json", get(openapi_json))
        .route("/api/v1/system/logs", get(list_system_logs))
        .route(
            "/api/v1/system/logs/{file_name}/content",
            get(get_system_log_content),
        )
        .route("/api/v1/system/logs/sync", post(sync_system_logs))
        .route("/api/v1/system/logs/stream", get(stream_system_logs))
        .merge(mod_sync::router::<AppState>())
        .merge(mod_tenant::router::<AppState>())
        .merge(mod_enclosure::router::<AppState>())
        .merge(mod_species::router::<AppState>())
        .merge(mod_production::router::<AppState>())
        .merge(mod_feeding::router::<AppState>())
        .merge(mod_environment::router::<AppState>())
        .merge(mod_health::router::<AppState>())
        .merge(mod_finance::router::<AppState>())
        .merge(mod_analytics::router::<AppState>())
        .merge(mod_notifications::router::<AppState>())
        .merge(mod_attachments::router::<AppState>())
        .merge(mod_linkage::router::<AppState>())
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    infra_db::load_env_files();

    let log_dir = resolve_custom_log_dir();
    let broadcaster = RealtimeLogBroadcaster::new(500);
    let appender = DailyLogAppender::new(&log_dir, broadcaster.clone());

    tracing_subscriber::fmt()
        .with_env_filter(
            std::env::var("RUST_LOG").unwrap_or_else(|_| "api_server=info,tower_http=info".into()),
        )
        .with_writer(std::sync::Mutex::new(appender))
        .init();

    let args: Vec<String> = std::env::args().collect();
    if let Some(pos) = args.iter().position(|a| a == "--export-openapi") {
        let out_path = args
            .get(pos + 1)
            .map(|s| s.as_str())
            .unwrap_or("../packages/api-contracts/openapi/ternakmatric.v1.json");
        let spec = serde_json::to_string_pretty(&ApiDoc::openapi())?;
        if let Some(parent) = std::path::Path::new(out_path).parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(out_path, spec)?;
        println!("Exported OpenAPI specification to {out_path}");
        return Ok(());
    }

    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ternakmatric:ternakmatric@localhost:5432/ternakmatric".into()
    });
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .connect_lazy(&db_url)?;

    let state = AppState {
        pool,
        jwt: JwtService::new(JwtConfig::from_env()?),
        log_broadcaster: broadcaster,
        log_dir,
    };

    let addr: SocketAddr = std::env::var("BIND_ADDR")
        .unwrap_or_else(|_| "0.0.0.0:8080".into())
        .parse()?;
    tracing::info!("TernakMatric API server listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, build_router(state)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_openapi_spec_builds_with_all_module_paths() {
        let spec = ApiDoc::openapi();
        let json = serde_json::to_string(&spec).unwrap();
        assert!(!json.contains("\"//"));
        assert!(json.contains("\"/api/v1/auth/refresh\""));
        assert!(json.contains("\"/api/v1/auth/logout\""));
        assert!(json.contains("\"/api/v1/auth/accept-invite\""));
        assert!(json.contains("\"/api/v1/plans\""));
        assert!(json.contains("\"/api/v1/subscriptions/current\""));
        assert!(json.contains("\"/api/v1/admin/plans\""));
        assert!(json.contains("\"/api/v1/admin/subscriptions\""));
        assert!(json.contains("\"/api/v1/admin/organizations/{id}/subscription\""));
        assert!(json.contains("\"/api/v1/admin/unit-types\""));
        assert!(json.contains("\"/api/v1/admin/species\""));
        assert!(json.contains("\"refresh_token\""));
        assert!(json.contains("\"/api/v1/unit-types\""));
        assert!(json.contains("\"/api/v1/production-systems\""));
        assert!(json.contains("\"/api/v1/enclosures\""));
        assert!(json.contains("\"/api/v1/species/profiles/{profile_id}/growth-stages\""));
        assert!(json.contains("\"/api/v1/feeding-guidelines\""));
        assert!(json.contains("\"/api/v1/feeding-guidelines/{id}\""));
        assert!(json.contains("\"/api/v1/batches\""));
        assert!(json.contains("\"/api/v1/batches/summary\""));
        assert!(json.contains("\"/api/v1/batches/{id}\""));
        assert!(json.contains("\"get_batch\""));
        assert!(json.contains("\"/api/v1/batches/{id}/transfer\""));
        assert!(json.contains("\"transfer_batch\""));
        assert!(json.contains("\"/api/v1/batches/{id}/harvest-forecast\""));
        assert!(json.contains("\"forecast_batch_harvest\""));
        assert!(json.contains("\"/api/v1/batches/{id}/stock-movements\""));
        assert!(json.contains("\"/api/v1/stock-movements/{id}/reverse\""));
        assert!(json.contains("\"/api/v1/batches/{batch_id}/tags/{tag_id}\""));
        assert!(json.contains("\"update_individual_tag\""));
        assert!(json.contains("\"/api/v1/batches/{id}/growth-samples\""));
        assert!(json.contains("\"list_growth_samples\""));
        assert!(json.contains("\"/api/v1/batches/{id}/outputs\""));
        assert!(json.contains("\"list_outputs\""));
        assert!(json.contains("\"/api/v1/feed-products/{id}/conversions\""));
        assert!(json.contains("\"/api/v1/feed-products/{id}/conversions/{from_unit}/{to_unit}\""));
        assert!(json.contains("\"/api/v1/inventory/balances\""));
        assert!(json.contains("\"/api/v1/inventory/transactions\""));
        assert!(json.contains("\"/api/v1/inventory/transactions/{id}/post\""));
        assert!(json.contains("\"/api/v1/inventory/transactions/{id}/void\""));
        assert!(json.contains("\"/api/v1/inventory/transactions/{id}/reverse\""));
        assert!(json.contains("\"/api/v1/feeding\""));
        assert!(json.contains("\"/api/v1/batches/{id}/environment\""));
        assert!(json.contains("\"/api/v1/environment/readings\""));
        assert!(json.contains("\"/api/v1/batches/{id}/vaccinations\""));
        assert!(json.contains("\"/api/v1/batches/{id}/health-records\""));
        assert!(json.contains("\"list_health_records\""));
        assert!(json.contains("\"/api/v1/batches/{id}/mortalities\""));
        assert!(json.contains("\"list_mortalities\""));
        assert!(json.contains("\"/api/v1/farms/{id}/biosecurity-logs\""));
        assert!(json.contains("\"list_biosecurity_logs\""));
        assert!(json.contains("\"/api/v1/finance/expense-categories\""));
        assert!(json.contains("\"/api/v1/finance/expenses\""));
        assert!(json.contains("\"list_expenses\""));
        assert!(json.contains("\"/api/v1/finance/sales\""));
        assert!(json.contains("\"list_sales\""));
        assert!(json.contains("\"/api/v1/batches/{id}/financial-summary\""));
        assert!(json.contains("\"/api/v1/sync/devices\""));
        assert!(json.contains("\"/api/v1/sync/devices/{id}/revoke\""));
        assert!(json.contains("\"/api/v1/sync/push\""));
        assert!(json.contains("\"/api/v1/sync/conflicts/{id}/resolve\""));
        assert!(json.contains("\"sync_resolve_conflict\""));
        assert!(json.contains("\"/api/v1/audit-logs\""));
        assert!(json.contains("\"/api/v1/farms/{id}\""));
        assert!(json.contains("\"/api/v1/system/logs\""));
        assert!(json.contains("\"/api/v1/system/logs/{file_name}/content\""));
        assert!(json.contains("\"/api/v1/system/logs/sync\""));
        assert!(json.contains("\"/api/v1/system/logs/stream\""));
        assert!(json.contains("\"/api/v1/iot/devices\""));
        assert!(json.contains("\"/api/v1/iot/devices/{id}/rotate-key\""));
        assert!(json.contains("\"/api/v1/iot/ingest\""));
        assert!(json.contains("\"/api/v1/analytics/overview\""));
        assert!(json.contains("\"/api/v1/analytics/feed-stock-projections\""));
        assert!(json.contains("\"/api/v1/analytics/comparisons\""));
        assert!(json.contains("\"/api/v1/analytics/calculation-runs\""));
        assert!(json.contains("\"/api/v1/analytics/batches/{id}/snapshot\""));
        assert!(json.contains("\"/api/v1/batches/{id}/analytics\""));
        assert!(json.contains("\"/api/v1/batches/{id}/break-even-simulation\""));
        assert!(json.contains("\"/api/v1/batches/{id}/ration-plan\""));
        assert!(json.contains("\"/api/v1/batches/{id}/feeding-variance\""));
        assert!(json.contains("\"/api/v1/notifications\""));
        assert!(json.contains("\"/api/v1/notifications/{id}/read\""));
        assert!(json.contains("\"/api/v1/notifications/read-all\""));
        assert!(json.contains("\"/api/v1/notifications/preferences\""));
        assert!(json.contains("\"/api/v1/attachments\""));
        assert!(json.contains("\"/api/v1/attachments/{id}\""));
        assert!(json.contains("\"/api/v1/attachments/{id}/content\""));
        assert!(json.contains("\"/api/v1/finance/accounts\""));
        assert!(json.contains("\"/api/v1/finance/accounts/{id}\""));
        assert!(json.contains("\"/api/v1/finance/accounts/{id}/ledger\""));
        assert!(json.contains("\"/api/v1/finance/accounts/transfer\""));
        assert!(json.contains("\"/api/v1/linkage/suppliers\""));
        assert!(json.contains("\"/api/v1/linkage/suppliers/{id}/catalog\""));
        assert!(json.contains("\"/api/v1/linkage/group-buying-pools\""));
        assert!(json.contains("\"/api/v1/linkage/purchase-orders\""));
        assert!(json.contains("\"/api/v1/linkage/purchase-orders/{id}/status\""));
        assert!(json.contains("\"/api/v1/linkage/purchase-orders/{id}/receive\""));
        assert!(json.contains("\"/api/v1/linkage/buyers\""));
        assert!(json.contains("\"/api/v1/linkage/harvest-listings\""));
        assert!(json.contains("\"/api/v1/batches/{id}/traceability\""));
        assert!(json.contains("\"/api/v1/linkage/offtake-offers\""));
        assert!(json.contains("\"/api/v1/linkage/offtake-offers/{id}/respond\""));
        assert!(json.contains("\"/api/v1/linkage/offtake-offers/{id}/fulfill\""));
    }
}
