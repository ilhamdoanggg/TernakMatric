use axum::extract::{Path as AxumPath, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use infra_auth::{
    classify_domain_error, load_principal_on_conn, ApiError, AppBackendState, AuthPrincipal,
    Permission, SyncApplyOutcome, SyncCommand, SyncDomainApplier, SyncOperationType,
};
use infra_db::{
    enforce_org_feature, map_sqlx_err, with_organization, with_user, AuditLogger,
    OrganizationContext,
};
use infra_outbox::OutboxWriter;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{AppError, DeviceId, OrganizationId, UserId};
use sqlx::{Acquire, PgConnection, PgPool, Postgres, Transaction};
use std::sync::Arc;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

pub const LEDGER_AND_FINANCE_ENTITIES: &[&str] = &[
    "stock_movements",
    "population_balances",
    "inventory_transactions",
    "inventory_transaction_lines",
    "inventory_balances",
    "production_outputs",
    "expenses",
    "sales",
    "feeding_records",
    "mortality_records",
];

/// State capability required by the offline sync & IoT device HTTP handlers.
pub trait SyncBackendState: AppBackendState {
    fn sync_applier(&self) -> Arc<dyn SyncDomainApplier>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyncStatus {
    Pending,
    Applied,
    Rejected,
    Conflict,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolution {
    ServerWins,
    ClientWins,
    Merged,
    Manual,
}

impl ConflictResolution {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ServerWins => "server_wins",
            Self::ClientWins => "client_wins",
            Self::Merged => "merged",
            Self::Manual => "manual",
        }
    }
}

/// Enforces ADR 002: `client_wins` is forbidden for population, inventory, output, and financial ledgers.
pub fn validate_conflict_resolution(
    entity_type: &str,
    resolution: ConflictResolution,
) -> Result<(), AppError> {
    if resolution == ConflictResolution::ClientWins
        && LEDGER_AND_FINANCE_ENTITIES.contains(&entity_type)
    {
        return Err(AppError::Validation(format!(
            "client_wins resolution is forbidden for ledger/finance entity '{entity_type}'"
        )));
    }
    Ok(())
}

/// Verifies write permission for the entity type targeted by an offline sync conflict resolution.
pub fn required_permission_for_sync_entity(
    entity_type: &str,
    auth: &AuthPrincipal,
) -> Result<(), AppError> {
    match entity_type {
        "farms" | "production_units" => auth.require(Permission::FarmManage),
        "species" | "species_production_profiles" | "growth_stages" => {
            auth.require(Permission::SpeciesManage)
        }
        "feeding_guidelines" => {
            if auth.require(Permission::SpeciesManage).is_ok()
                || auth.require(Permission::FeedingWrite).is_ok()
            {
                Ok(())
            } else {
                Err(AppError::Forbidden(
                    "missing permission species.manage or feeding.write".into(),
                ))
            }
        }
        "production_batches"
        | "batch_unit_assignments"
        | "stock_movements"
        | "individual_tags"
        | "growth_samples"
        | "production_outputs" => auth.require(Permission::ProductionWrite),
        "feeding_records"
        | "inventory_transactions"
        | "warehouses"
        | "feed_products"
        | "feed_unit_conversions" => auth.require(Permission::FeedingWrite),
        "environment_readings" => auth.require(Permission::EnvironmentWrite),
        "mortality_records" | "health_records" | "vaccination_schedules" | "biosecurity_logs" => {
            auth.require(Permission::HealthWrite)
        }
        "expenses" | "sales" | "expense_categories" => auth.require(Permission::FinanceWrite),
        _ => auth.require(Permission::OrgManage),
    }
}

pub fn hash_iot_api_key(raw_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw_key.as_bytes());
    hex::encode(hasher.finalize())
}

fn generate_iot_api_key() -> (String, String, String) {
    let raw_key = format!(
        "tmk_iot_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let prefix: String = raw_key.chars().take(16).collect();
    let hash = hash_iot_api_key(&raw_key);
    (raw_key, prefix, hash)
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegisterDeviceRequest {
    pub device_label: Option<String>,
    pub platform: String,
    pub device_public_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegisterDeviceResponse {
    pub id: Uuid,
    pub device_public_id: String,
    pub platform: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct DeviceDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub user_id: Uuid,
    pub device_label: Option<String>,
    pub platform: String,
    pub device_public_id: String,
    pub unit_id: Option<Uuid>,
    pub api_key_prefix: Option<String>,
    pub last_seen_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegisterIotDeviceRequest {
    pub device_label: String,
    pub device_public_id: String,
    pub unit_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RegisterIotDeviceResponse {
    pub device: DeviceDto,
    /// Raw API key returned once upon registration or rotation (`X-Device-Key` header).
    pub api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SyncPushRequest {
    pub device_id: DeviceId,
    pub commands: Vec<SyncCommand>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SyncPushItemResult {
    pub client_operation_id: Uuid,
    pub entity_id: Uuid,
    pub status: SyncStatus,
    pub deduplicated: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SyncPushResponse {
    pub results: Vec<SyncPushItemResult>,
    pub latest_cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct OutboxChangeEvent {
    pub cursor: i64,
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub event_type: String,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SyncPullResponse {
    pub events: Vec<OutboxChangeEvent>,
    pub next_cursor: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SyncConflictRecord {
    pub id: Uuid,
    pub sync_operation_id: Uuid,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub conflict_type: String,
    pub server_snapshot: Option<Value>,
    pub client_snapshot: Option<Value>,
    pub resolution: Option<String>,
    pub resolved_by: Option<Uuid>,
    pub resolved_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResolveSyncConflictRequest {
    pub resolution: ConflictResolution,
    pub merged_payload: Option<Value>,
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PullQuery {
    pub cursor: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct SyncOperationReplayRow {
    client_operation_id: Uuid,
    operation_type: String,
    base_version: Option<i32>,
    device_occurred_at: DateTime<Utc>,
    payload: Value,
}

#[derive(sqlx::FromRow)]
struct PendingSyncRow {
    id: Uuid,
    client_operation_id: Uuid,
    entity_type: String,
    entity_id: Uuid,
    operation_type: String,
    base_version: Option<i32>,
    device_occurred_at: DateTime<Utc>,
    payload: Value,
    device_user_id: Uuid,
    device_revoked_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SyncQueueProcessReport {
    pub applied: usize,
    pub conflicts: usize,
    pub rejected: usize,
}

async fn run_command_with_savepoint(
    tx: &mut Transaction<'_, Postgres>,
    auth: &AuthPrincipal,
    cmd: &SyncCommand,
    applier: &dyn SyncDomainApplier,
) -> Result<SyncApplyOutcome, AppError> {
    if let (Some(base), Some(current)) = (cmd.base_version, cmd.server_current_version) {
        if base < current {
            return Ok(SyncApplyOutcome::Conflict {
                conflict_type: "stale_base_version".into(),
                message: format!(
                    "client base_version {base} is behind server_current_version {current}"
                ),
                server_snapshot: None,
            });
        }
    }

    let mut sp = tx.begin().await.map_err(map_sqlx_err)?;
    match applier.apply_sync_command(&mut sp, auth, cmd, false).await {
        Ok(SyncApplyOutcome::Applied(effect)) => {
            OutboxWriter::append(
                &mut sp,
                auth.organization_id,
                &cmd.entity_type,
                effect.entity_id,
                &effect.outbox_event_type,
                effect.outbox_payload.clone(),
            )
            .await?;
            sp.commit().await.map_err(map_sqlx_err)?;
            Ok(SyncApplyOutcome::Applied(effect))
        }
        Ok(non_applied) => {
            sp.rollback().await.map_err(map_sqlx_err)?;
            Ok(non_applied)
        }
        Err(err) => {
            sp.rollback().await.map_err(map_sqlx_err)?;
            classify_domain_error(err)
        }
    }
}

struct NewSyncConflict<'a> {
    organization_id: OrganizationId,
    sync_operation_id: Uuid,
    entity_type: &'a str,
    entity_id: Uuid,
    conflict_type: &'a str,
    server_snapshot: Option<&'a Value>,
    client_snapshot: &'a Value,
}

async fn insert_sync_conflict(
    conn: &mut PgConnection,
    conflict: NewSyncConflict<'_>,
) -> Result<(), AppError> {
    sqlx::query(
        r#"
        INSERT INTO sync_conflicts (
            organization_id, sync_operation_id, entity_type, entity_id,
            conflict_type, server_snapshot, client_snapshot
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        "#,
    )
    .bind(conflict.organization_id.0)
    .bind(conflict.sync_operation_id)
    .bind(conflict.entity_type)
    .bind(conflict.entity_id)
    .bind(conflict.conflict_type)
    .bind(conflict.server_snapshot)
    .bind(conflict.client_snapshot)
    .execute(conn)
    .await
    .map_err(map_sqlx_err)?;
    Ok(())
}

pub struct SyncService;

impl SyncService {
    pub async fn register_device(
        pool: &PgPool,
        ctx: &OrganizationContext,
        req: RegisterDeviceRequest,
    ) -> Result<RegisterDeviceResponse, AppError> {
        let mut tx = ctx.begin_tx(pool).await?;
        let row: (Uuid, DateTime<Utc>) = sqlx::query_as(
            r#"
            INSERT INTO devices (organization_id, user_id, device_label, platform, device_public_id, last_seen_at)
            VALUES ($1, $2, $3, $4, $5, now())
            ON CONFLICT (organization_id, device_public_id)
            DO UPDATE SET last_seen_at = now(), device_label = COALESCE(EXCLUDED.device_label, devices.device_label)
            RETURNING id, created_at
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(ctx.user_id.0)
        .bind(&req.device_label)
        .bind(&req.platform)
        .bind(&req.device_public_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;
        tx.commit().await.map_err(map_sqlx_err)?;

        Ok(RegisterDeviceResponse {
            id: row.0,
            device_public_id: req.device_public_id,
            platform: req.platform,
            created_at: row.1,
        })
    }

    pub async fn list_devices(
        pool: &PgPool,
        auth: &AuthPrincipal,
    ) -> Result<Vec<DeviceDto>, AppError> {
        let mut tx = auth.context().begin_tx(pool).await?;
        let see_all = auth.require(Permission::OrgManage).is_ok();
        let rows: Vec<DeviceDto> = sqlx::query_as(
            r#"
            SELECT id, organization_id, user_id, device_label, platform, device_public_id,
                   unit_id, api_key_prefix, last_seen_at, revoked_at, created_at, updated_at
            FROM devices
            WHERE organization_id = $1
              AND ($2::bool OR user_id = $3)
            ORDER BY created_at DESC
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(see_all)
        .bind(auth.user_id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;
        tx.commit().await.map_err(map_sqlx_err)?;
        Ok(rows)
    }

    pub async fn revoke_device(
        pool: &PgPool,
        auth: &AuthPrincipal,
        device_id: Uuid,
    ) -> Result<DeviceDto, AppError> {
        let ctx = auth.context();
        let mut tx = ctx.begin_tx(pool).await?;

        let before_opt: Option<DeviceDto> = sqlx::query_as(
            r#"
            SELECT id, organization_id, user_id, device_label, platform, device_public_id,
                   unit_id, api_key_prefix, last_seen_at, revoked_at, created_at, updated_at
            FROM devices
            WHERE organization_id = $1 AND id = $2
            FOR UPDATE
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(device_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let Some(before) = before_opt else {
            return Err(AppError::NotFound("device not found".into()));
        };

        if auth.require(Permission::OrgManage).is_err() && before.user_id != auth.user_id.0 {
            return Err(AppError::Forbidden(
                "only org managers or the device owner can revoke a device".into(),
            ));
        }

        if before.revoked_at.is_some() {
            return Err(AppError::Conflict("device is already revoked".into()));
        }

        let after: DeviceDto = sqlx::query_as(
            r#"
            UPDATE devices
            SET revoked_at = now(),
                updated_by = $3
            WHERE organization_id = $1 AND id = $2
            RETURNING id, organization_id, user_id, device_label, platform, device_public_id,
                      unit_id, api_key_prefix, last_seen_at, revoked_at, created_at, updated_at
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(device_id)
        .bind(ctx.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let after_val = serde_json::to_value(&after).unwrap_or_default();
        OutboxWriter::append(
            &mut tx,
            ctx.organization_id,
            "devices",
            after.id,
            "devices.revoked",
            after_val.clone(),
        )
        .await?;

        AuditLogger::record(
            &mut tx,
            ctx.organization_id,
            Some(ctx.user_id),
            "device.revoked",
            "devices",
            Some(after.id),
            Some(serde_json::to_value(&before).unwrap_or_default()),
            Some(after_val),
        )
        .await?;

        tx.commit().await.map_err(map_sqlx_err)?;
        Ok(after)
    }

    pub async fn register_iot_device(
        pool: &PgPool,
        auth: &AuthPrincipal,
        req: RegisterIotDeviceRequest,
    ) -> Result<RegisterIotDeviceResponse, AppError> {
        auth.require(Permission::EnvironmentWrite)?;
        if req.device_label.trim().is_empty() || req.device_public_id.trim().is_empty() {
            return Err(AppError::Validation(
                "device_label and device_public_id must not be empty".into(),
            ));
        }

        let ctx = auth.context();
        let mut tx = ctx.begin_tx(pool).await?;
        enforce_org_feature(&mut tx, auth.organization_id, "iot").await?;

        if let Some(unit_id) = req.unit_id {
            let exists: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM production_units WHERE organization_id = $1 AND id = $2",
            )
            .bind(ctx.organization_id.0)
            .bind(unit_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;
            if exists.is_none() {
                return Err(AppError::NotFound("enclosure unit not found".into()));
            }
        }

        let (raw_key, key_prefix, key_hash) = generate_iot_api_key();

        let device: DeviceDto = sqlx::query_as(
            r#"
            INSERT INTO devices (
                organization_id, user_id, device_label, platform, device_public_id,
                unit_id, api_key_hash, api_key_prefix, created_by
            )
            VALUES ($1, $2, $3, 'iot', $4, $5, $6, $7, $2)
            RETURNING id, organization_id, user_id, device_label, platform, device_public_id,
                      unit_id, api_key_prefix, last_seen_at, revoked_at, created_at, updated_at
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(ctx.user_id.0)
        .bind(req.device_label.trim())
        .bind(req.device_public_id.trim())
        .bind(req.unit_id)
        .bind(&key_hash)
        .bind(&key_prefix)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let device_val = serde_json::to_value(&device).unwrap_or_default();
        OutboxWriter::append(
            &mut tx,
            ctx.organization_id,
            "devices",
            device.id,
            "devices.iot_registered",
            device_val.clone(),
        )
        .await?;

        AuditLogger::record(
            &mut tx,
            ctx.organization_id,
            Some(ctx.user_id),
            "iot_device.registered",
            "devices",
            Some(device.id),
            None,
            Some(device_val),
        )
        .await?;

        tx.commit().await.map_err(map_sqlx_err)?;
        Ok(RegisterIotDeviceResponse {
            device,
            api_key: raw_key,
        })
    }

    pub async fn rotate_iot_device_key(
        pool: &PgPool,
        auth: &AuthPrincipal,
        device_id: Uuid,
    ) -> Result<RegisterIotDeviceResponse, AppError> {
        auth.require(Permission::EnvironmentWrite)?;
        let ctx = auth.context();
        let mut tx = ctx.begin_tx(pool).await?;
        enforce_org_feature(&mut tx, auth.organization_id, "iot").await?;

        let before_opt: Option<DeviceDto> = sqlx::query_as(
            r#"
            SELECT id, organization_id, user_id, device_label, platform, device_public_id,
                   unit_id, api_key_prefix, last_seen_at, revoked_at, created_at, updated_at
            FROM devices
            WHERE organization_id = $1 AND id = $2 AND platform = 'iot'
            FOR UPDATE
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(device_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let Some(before) = before_opt else {
            return Err(AppError::NotFound("IoT device not found".into()));
        };
        if before.revoked_at.is_some() {
            return Err(AppError::Validation(
                "cannot rotate API key for a revoked device".into(),
            ));
        }

        let (raw_key, key_prefix, key_hash) = generate_iot_api_key();

        let after: DeviceDto = sqlx::query_as(
            r#"
            UPDATE devices
            SET api_key_hash = $3,
                api_key_prefix = $4,
                updated_by = $5
            WHERE organization_id = $1 AND id = $2
            RETURNING id, organization_id, user_id, device_label, platform, device_public_id,
                      unit_id, api_key_prefix, last_seen_at, revoked_at, created_at, updated_at
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(device_id)
        .bind(&key_hash)
        .bind(&key_prefix)
        .bind(ctx.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        AuditLogger::record(
            &mut tx,
            ctx.organization_id,
            Some(ctx.user_id),
            "iot_device.key_rotated",
            "devices",
            Some(after.id),
            Some(serde_json::to_value(&before).unwrap_or_default()),
            Some(serde_json::to_value(&after).unwrap_or_default()),
        )
        .await?;

        tx.commit().await.map_err(map_sqlx_err)?;
        Ok(RegisterIotDeviceResponse {
            device: after,
            api_key: raw_key,
        })
    }

    /// Processes offline commands idempotently using `(organization_id, device_id, client_operation_id)`,
    /// executes real domain mutations inside per-command savepoints with `FOR UPDATE` row locks,
    /// and records conflicts (`stale_base_version`, `insufficient_balance`, `capacity_exceeded`) or
    /// deterministic rejections without silently overwriting server state.
    pub async fn push_commands(
        pool: &PgPool,
        auth: &AuthPrincipal,
        req: SyncPushRequest,
        applier: &dyn SyncDomainApplier,
    ) -> Result<SyncPushResponse, AppError> {
        let ctx = auth.context();
        let mut tx = ctx.begin_tx(pool).await?;

        let device_row: Option<(Option<DateTime<Utc>>,)> = sqlx::query_as(
            r#"
            UPDATE devices
            SET last_seen_at = now(),
                updated_by = $3
            WHERE organization_id = $1 AND id = $2
            RETURNING revoked_at
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(req.device_id.0)
        .bind(ctx.user_id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let Some((revoked_at,)) = device_row else {
            return Err(AppError::NotFound(
                "device not found in active organization".into(),
            ));
        };
        if revoked_at.is_some() {
            return Err(AppError::Forbidden("device has been revoked".into()));
        }

        let mut results = Vec::with_capacity(req.commands.len());

        for cmd in req.commands {
            let existing: Option<(Uuid, String)> = sqlx::query_as(
                r#"
                SELECT entity_id, status
                FROM sync_operations
                WHERE organization_id = $1 AND device_id = $2 AND client_operation_id = $3
                "#,
            )
            .bind(ctx.organization_id.0)
            .bind(req.device_id.0)
            .bind(cmd.client_operation_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;

            if let Some((recorded_entity_id, existing_status)) = existing {
                let status = match existing_status.as_str() {
                    "applied" => SyncStatus::Applied,
                    "conflict" => SyncStatus::Conflict,
                    "rejected" => SyncStatus::Rejected,
                    _ => SyncStatus::Pending,
                };
                results.push(SyncPushItemResult {
                    client_operation_id: cmd.client_operation_id,
                    entity_id: recorded_entity_id,
                    status,
                    deduplicated: true,
                    message: Some("operation already processed (idempotent replay)".into()),
                });
                continue;
            }

            let resolved_outcome = run_command_with_savepoint(&mut tx, auth, &cmd, applier).await?;

            match resolved_outcome {
                SyncApplyOutcome::Applied(effect) => {
                    sqlx::query(
                        r#"
                        INSERT INTO sync_operations (
                            organization_id, device_id, client_operation_id, entity_type, entity_id,
                            operation_type, base_version, device_occurred_at, payload,
                            status, processed_at, response_payload, updated_by
                        )
                        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'applied', now(), $10, $11)
                        "#,
                    )
                    .bind(ctx.organization_id.0)
                    .bind(req.device_id.0)
                    .bind(cmd.client_operation_id)
                    .bind(&cmd.entity_type)
                    .bind(effect.entity_id)
                    .bind(cmd.operation_type.as_str())
                    .bind(cmd.base_version)
                    .bind(cmd.device_occurred_at)
                    .bind(&cmd.payload)
                    .bind(&effect.response_payload)
                    .bind(ctx.user_id.0)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;

                    results.push(SyncPushItemResult {
                        client_operation_id: cmd.client_operation_id,
                        entity_id: effect.entity_id,
                        status: SyncStatus::Applied,
                        deduplicated: false,
                        message: None,
                    });
                }
                SyncApplyOutcome::Conflict {
                    conflict_type,
                    message,
                    server_snapshot,
                } => {
                    let resp_payload = serde_json::json!({
                        "conflict_type": conflict_type,
                        "message": message,
                    });
                    let sync_op_id: Uuid = sqlx::query_scalar(
                        r#"
                        INSERT INTO sync_operations (
                            organization_id, device_id, client_operation_id, entity_type, entity_id,
                            operation_type, base_version, device_occurred_at, payload,
                            status, processed_at, response_payload, updated_by
                        )
                        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'conflict', now(), $10, $11)
                        RETURNING id
                        "#,
                    )
                    .bind(ctx.organization_id.0)
                    .bind(req.device_id.0)
                    .bind(cmd.client_operation_id)
                    .bind(&cmd.entity_type)
                    .bind(cmd.entity_id)
                    .bind(cmd.operation_type.as_str())
                    .bind(cmd.base_version)
                    .bind(cmd.device_occurred_at)
                    .bind(&cmd.payload)
                    .bind(&resp_payload)
                    .bind(ctx.user_id.0)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;

                    insert_sync_conflict(
                        &mut tx,
                        NewSyncConflict {
                            organization_id: ctx.organization_id,
                            sync_operation_id: sync_op_id,
                            entity_type: &cmd.entity_type,
                            entity_id: cmd.entity_id,
                            conflict_type: &conflict_type,
                            server_snapshot: server_snapshot.as_ref(),
                            client_snapshot: &cmd.payload,
                        },
                    )
                    .await?;

                    results.push(SyncPushItemResult {
                        client_operation_id: cmd.client_operation_id,
                        entity_id: cmd.entity_id,
                        status: SyncStatus::Conflict,
                        deduplicated: false,
                        message: Some(message),
                    });
                }
                SyncApplyOutcome::Rejected { message } => {
                    let resp_payload = serde_json::json!({ "message": message });
                    sqlx::query(
                        r#"
                        INSERT INTO sync_operations (
                            organization_id, device_id, client_operation_id, entity_type, entity_id,
                            operation_type, base_version, device_occurred_at, payload,
                            status, processed_at, response_payload, updated_by
                        )
                        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'rejected', now(), $10, $11)
                        "#,
                    )
                    .bind(ctx.organization_id.0)
                    .bind(req.device_id.0)
                    .bind(cmd.client_operation_id)
                    .bind(&cmd.entity_type)
                    .bind(cmd.entity_id)
                    .bind(cmd.operation_type.as_str())
                    .bind(cmd.base_version)
                    .bind(cmd.device_occurred_at)
                    .bind(&cmd.payload)
                    .bind(&resp_payload)
                    .bind(ctx.user_id.0)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;

                    results.push(SyncPushItemResult {
                        client_operation_id: cmd.client_operation_id,
                        entity_id: cmd.entity_id,
                        status: SyncStatus::Rejected,
                        deduplicated: false,
                        message: Some(message),
                    });
                }
            }
        }

        let latest_cursor: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(id), 0) FROM outbox_events WHERE organization_id = $1",
        )
        .bind(ctx.organization_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        tx.commit().await.map_err(map_sqlx_err)?;

        Ok(SyncPushResponse {
            results,
            latest_cursor,
        })
    }

    pub async fn process_pending_operations_for_org(
        pool: &PgPool,
        organization_id: OrganizationId,
        applier: &dyn SyncDomainApplier,
        limit: i64,
    ) -> Result<SyncQueueProcessReport, AppError> {
        let mut list_tx = pool.begin().await.map_err(map_sqlx_err)?;
        with_organization(&mut *list_tx, organization_id)
            .await
            .map_err(map_sqlx_err)?;
        let pending_ids: Vec<Uuid> = sqlx::query_scalar(
            r#"
            SELECT id
            FROM sync_operations
            WHERE organization_id = $1 AND status = 'pending'
            ORDER BY received_at ASC
            LIMIT $2
            "#,
        )
        .bind(organization_id.0)
        .bind(limit.clamp(1, 200))
        .fetch_all(&mut *list_tx)
        .await
        .map_err(map_sqlx_err)?;
        list_tx.commit().await.map_err(map_sqlx_err)?;

        let mut report = SyncQueueProcessReport::default();

        for op_id in pending_ids {
            let mut tx = pool.begin().await.map_err(map_sqlx_err)?;
            with_organization(&mut *tx, organization_id)
                .await
                .map_err(map_sqlx_err)?;

            let pending_opt: Option<PendingSyncRow> = sqlx::query_as(
                r#"
                SELECT so.id, so.client_operation_id, so.entity_type, so.entity_id,
                       so.operation_type, so.base_version, so.device_occurred_at, so.payload,
                       d.user_id AS device_user_id, d.revoked_at AS device_revoked_at
                FROM sync_operations so
                JOIN devices d
                  ON d.id = so.device_id AND d.organization_id = so.organization_id
                WHERE so.organization_id = $1 AND so.id = $2 AND so.status = 'pending'
                FOR UPDATE OF so SKIP LOCKED
                "#,
            )
            .bind(organization_id.0)
            .bind(op_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(map_sqlx_err)?;

            let Some(row) = pending_opt else {
                tx.commit().await.map_err(map_sqlx_err)?;
                continue;
            };

            if row.device_revoked_at.is_some() {
                sqlx::query(
                    r#"
                    UPDATE sync_operations
                    SET status = 'rejected',
                        processed_at = now(),
                        response_payload = $3
                    WHERE organization_id = $1 AND id = $2
                    "#,
                )
                .bind(organization_id.0)
                .bind(row.id)
                .bind(serde_json::json!({ "message": "device has been revoked" }))
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_err)?;
                tx.commit().await.map_err(map_sqlx_err)?;
                report.rejected += 1;
                continue;
            }

            let device_user_id = UserId(row.device_user_id);
            let principal =
                match load_principal_on_conn(&mut tx, device_user_id, organization_id).await {
                    Ok(p) => p,
                    Err(AppError::Forbidden(reason)) => {
                        sqlx::query(
                            r#"
                            UPDATE sync_operations
                            SET status = 'rejected',
                                processed_at = now(),
                                response_payload = $3
                            WHERE organization_id = $1 AND id = $2
                            "#,
                        )
                        .bind(organization_id.0)
                        .bind(row.id)
                        .bind(serde_json::json!({ "message": reason }))
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_err)?;
                        tx.commit().await.map_err(map_sqlx_err)?;
                        report.rejected += 1;
                        continue;
                    }
                    Err(err) => return Err(err),
                };

            with_user(&mut *tx, principal.user_id)
                .await
                .map_err(map_sqlx_err)?;

            let outcome = match SyncOperationType::from_db_str(&row.operation_type) {
                Ok(op_type) => {
                    let cmd = SyncCommand {
                        client_operation_id: row.client_operation_id,
                        entity_type: row.entity_type.clone(),
                        entity_id: row.entity_id,
                        operation_type: op_type,
                        base_version: row.base_version,
                        server_current_version: None,
                        device_occurred_at: row.device_occurred_at,
                        payload: row.payload.clone(),
                    };
                    run_command_with_savepoint(&mut tx, &principal, &cmd, applier).await?
                }
                Err(err) => classify_domain_error(err)?,
            };

            match outcome {
                SyncApplyOutcome::Applied(effect) => {
                    sqlx::query(
                        r#"
                        UPDATE sync_operations
                        SET status = 'applied',
                            entity_id = $3,
                            processed_at = now(),
                            response_payload = $4,
                            updated_by = $5
                        WHERE organization_id = $1 AND id = $2
                        "#,
                    )
                    .bind(organization_id.0)
                    .bind(row.id)
                    .bind(effect.entity_id)
                    .bind(&effect.response_payload)
                    .bind(principal.user_id.0)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;
                    report.applied += 1;
                }
                SyncApplyOutcome::Conflict {
                    conflict_type,
                    message,
                    server_snapshot,
                } => {
                    let resp_payload = serde_json::json!({
                        "conflict_type": conflict_type,
                        "message": message,
                    });
                    sqlx::query(
                        r#"
                        UPDATE sync_operations
                        SET status = 'conflict',
                            processed_at = now(),
                            response_payload = $3,
                            updated_by = $4
                        WHERE organization_id = $1 AND id = $2
                        "#,
                    )
                    .bind(organization_id.0)
                    .bind(row.id)
                    .bind(&resp_payload)
                    .bind(principal.user_id.0)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;

                    insert_sync_conflict(
                        &mut tx,
                        NewSyncConflict {
                            organization_id,
                            sync_operation_id: row.id,
                            entity_type: &row.entity_type,
                            entity_id: row.entity_id,
                            conflict_type: &conflict_type,
                            server_snapshot: server_snapshot.as_ref(),
                            client_snapshot: &row.payload,
                        },
                    )
                    .await?;
                    report.conflicts += 1;
                }
                SyncApplyOutcome::Rejected { message } => {
                    sqlx::query(
                        r#"
                        UPDATE sync_operations
                        SET status = 'rejected',
                            processed_at = now(),
                            response_payload = $3,
                            updated_by = $4
                        WHERE organization_id = $1 AND id = $2
                        "#,
                    )
                    .bind(organization_id.0)
                    .bind(row.id)
                    .bind(serde_json::json!({ "message": message }))
                    .bind(principal.user_id.0)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;
                    report.rejected += 1;
                }
            }

            tx.commit().await.map_err(map_sqlx_err)?;
        }

        Ok(report)
    }

    pub async fn pull_changes(
        pool: &PgPool,
        ctx: &OrganizationContext,
        after_cursor: i64,
        limit: i64,
    ) -> Result<SyncPullResponse, AppError> {
        let mut tx = ctx.begin_tx(pool).await?;
        let rows: Vec<infra_outbox::OutboxEventRow> = sqlx::query_as(
            r#"
            SELECT id, organization_id, aggregate_type, aggregate_id, event_type, payload, created_at, published_at
            FROM outbox_events
            WHERE organization_id = $1 AND id > $2
            ORDER BY id ASC
            LIMIT $3
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(after_cursor)
        .bind(limit.clamp(1, 500))
        .fetch_all(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;
        tx.commit().await.map_err(map_sqlx_err)?;

        let next_cursor = rows.last().map(|r| r.id).unwrap_or(after_cursor);
        let events = rows
            .into_iter()
            .map(|r| OutboxChangeEvent {
                cursor: r.id,
                aggregate_type: r.aggregate_type,
                aggregate_id: r.aggregate_id,
                event_type: r.event_type,
                payload: r.payload,
                created_at: r.created_at,
            })
            .collect();

        Ok(SyncPullResponse {
            events,
            next_cursor,
        })
    }

    pub async fn list_conflicts(
        pool: &PgPool,
        ctx: &OrganizationContext,
    ) -> Result<Vec<SyncConflictRecord>, AppError> {
        let mut tx = ctx.begin_tx(pool).await?;
        let rows: Vec<SyncConflictRecord> = sqlx::query_as(
            r#"
            SELECT id, sync_operation_id, entity_type, entity_id, conflict_type,
                   server_snapshot, client_snapshot, resolution, resolved_by, resolved_at, created_at
            FROM sync_conflicts
            WHERE organization_id = $1 AND resolved_at IS NULL
            ORDER BY created_at DESC
            "#,
        )
        .bind(ctx.organization_id.0)
        .fetch_all(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;
        tx.commit().await.map_err(map_sqlx_err)?;
        Ok(rows)
    }

    pub async fn resolve_conflict(
        pool: &PgPool,
        auth: &AuthPrincipal,
        conflict_id: Uuid,
        req: ResolveSyncConflictRequest,
        applier: &dyn SyncDomainApplier,
    ) -> Result<SyncConflictRecord, AppError> {
        if req.resolution == ConflictResolution::Merged && req.merged_payload.is_none() {
            return Err(AppError::Validation(
                "merged_payload is required when resolution is 'merged'".into(),
            ));
        }

        let ctx = auth.context();
        let mut tx = ctx.begin_tx(pool).await?;

        let conflict_opt: Option<SyncConflictRecord> = sqlx::query_as(
            r#"
            SELECT id, sync_operation_id, entity_type, entity_id, conflict_type,
                   server_snapshot, client_snapshot, resolution, resolved_by, resolved_at, created_at
            FROM sync_conflicts
            WHERE organization_id = $1 AND id = $2
            FOR UPDATE
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(conflict_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let Some(before) = conflict_opt else {
            return Err(AppError::NotFound("sync conflict not found".into()));
        };

        if before.resolved_at.is_some() {
            return Err(AppError::Conflict(
                "sync conflict is already resolved".into(),
            ));
        }

        required_permission_for_sync_entity(&before.entity_type, auth)?;
        validate_conflict_resolution(&before.entity_type, req.resolution)?;

        let op_row: SyncOperationReplayRow = sqlx::query_as(
            r#"
            SELECT client_operation_id, operation_type, base_version, device_occurred_at, payload
            FROM sync_operations
            WHERE organization_id = $1 AND id = $2
            FOR UPDATE
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(before.sync_operation_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        let clean_notes = req
            .notes
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        match req.resolution {
            ConflictResolution::ServerWins | ConflictResolution::Manual => {
                let op_response = serde_json::json!({
                    "resolution": req.resolution.as_str(),
                    "notes": clean_notes,
                });
                sqlx::query(
                    r#"
                    UPDATE sync_operations
                    SET status = 'rejected',
                        processed_at = now(),
                        response_payload = $3,
                        updated_by = $4
                    WHERE organization_id = $1 AND id = $2
                    "#,
                )
                .bind(ctx.organization_id.0)
                .bind(before.sync_operation_id)
                .bind(&op_response)
                .bind(ctx.user_id.0)
                .execute(&mut *tx)
                .await
                .map_err(map_sqlx_err)?;
            }
            ConflictResolution::ClientWins | ConflictResolution::Merged => {
                let effective_payload = match req.resolution {
                    ConflictResolution::Merged => req.merged_payload.clone().unwrap_or_default(),
                    _ => op_row.payload.clone(),
                };

                let op_type = SyncOperationType::from_db_str(&op_row.operation_type)?;
                let replay_cmd = SyncCommand {
                    client_operation_id: op_row.client_operation_id,
                    entity_type: before.entity_type.clone(),
                    entity_id: before.entity_id,
                    operation_type: op_type,
                    base_version: op_row.base_version,
                    server_current_version: None,
                    device_occurred_at: op_row.device_occurred_at,
                    payload: effective_payload,
                };

                let mut sp = tx.begin().await.map_err(map_sqlx_err)?;
                let outcome = match applier
                    .apply_sync_command(&mut sp, auth, &replay_cmd, true)
                    .await
                {
                    Ok(o) => o,
                    Err(err) => {
                        sp.rollback().await.map_err(map_sqlx_err)?;
                        return Err(err);
                    }
                };

                match outcome {
                    SyncApplyOutcome::Applied(effect) => {
                        OutboxWriter::append(
                            &mut sp,
                            ctx.organization_id,
                            &before.entity_type,
                            effect.entity_id,
                            &effect.outbox_event_type,
                            effect.outbox_payload.clone(),
                        )
                        .await?;
                        sp.commit().await.map_err(map_sqlx_err)?;

                        sqlx::query(
                            r#"
                            UPDATE sync_operations
                            SET status = 'applied',
                                entity_id = $3,
                                processed_at = now(),
                                response_payload = $4,
                                updated_by = $5
                            WHERE organization_id = $1 AND id = $2
                            "#,
                        )
                        .bind(ctx.organization_id.0)
                        .bind(before.sync_operation_id)
                        .bind(effect.entity_id)
                        .bind(&effect.response_payload)
                        .bind(ctx.user_id.0)
                        .execute(&mut *tx)
                        .await
                        .map_err(map_sqlx_err)?;
                    }
                    SyncApplyOutcome::Conflict { message, .. } => {
                        sp.rollback().await.map_err(map_sqlx_err)?;
                        return Err(AppError::InsufficientBalance(format!(
                            "conflict resolution failed validation: {message}"
                        )));
                    }
                    SyncApplyOutcome::Rejected { message } => {
                        sp.rollback().await.map_err(map_sqlx_err)?;
                        return Err(AppError::Validation(format!(
                            "conflict resolution payload rejected: {message}"
                        )));
                    }
                }
            }
        }

        let resolved: SyncConflictRecord = sqlx::query_as(
            r#"
            UPDATE sync_conflicts
            SET resolution = $3,
                resolved_by = $4,
                resolved_at = now(),
                updated_by = $4
            WHERE organization_id = $1 AND id = $2
            RETURNING id, sync_operation_id, entity_type, entity_id, conflict_type,
                      server_snapshot, client_snapshot, resolution, resolved_by, resolved_at, created_at
            "#,
        )
        .bind(ctx.organization_id.0)
        .bind(conflict_id)
        .bind(req.resolution.as_str())
        .bind(ctx.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(map_sqlx_err)?;

        OutboxWriter::append(
            &mut tx,
            ctx.organization_id,
            "sync_conflicts",
            resolved.id,
            "sync_conflicts.resolved",
            serde_json::json!({
                "conflict_id": resolved.id,
                "sync_operation_id": resolved.sync_operation_id,
                "entity_type": resolved.entity_type,
                "entity_id": resolved.entity_id,
                "resolution": req.resolution.as_str(),
                "notes": clean_notes,
            }),
        )
        .await?;

        AuditLogger::record(
            &mut tx,
            ctx.organization_id,
            Some(ctx.user_id),
            "sync_conflict.resolved",
            "sync_conflicts",
            Some(resolved.id),
            Some(serde_json::to_value(&before).unwrap_or_default()),
            Some(serde_json::to_value(&resolved).unwrap_or_default()),
        )
        .await?;

        tx.commit().await.map_err(map_sqlx_err)?;
        Ok(resolved)
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/sync/devices",
    responses((status = 200, body = [DeviceDto]), (status = 403, body = ErrorEnvelope)),
    tag = "Offline Sync"
)]
pub async fn sync_list_devices<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<DeviceDto>>, ApiError> {
    let rows = SyncService::list_devices(state.pool(), &auth)
        .await
        .map_err(ApiError)?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/sync/devices",
    request_body = RegisterDeviceRequest,
    responses((status = 201, body = RegisterDeviceResponse)),
    tag = "Offline Sync"
)]
pub async fn sync_register_device<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<RegisterDeviceRequest>,
) -> Result<(axum::http::StatusCode, Json<RegisterDeviceResponse>), ApiError> {
    let res = SyncService::register_device(state.pool(), &auth.context(), req)
        .await
        .map_err(ApiError)?;
    Ok((axum::http::StatusCode::CREATED, Json(res)))
}

#[utoipa::path(
    post,
    path = "/api/v1/sync/devices/{id}/revoke",
    params(("id" = Uuid, Path, description = "Device ID")),
    responses(
        (status = 200, body = DeviceDto),
        (status = 403, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Offline Sync"
)]
pub async fn sync_revoke_device<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    AxumPath(device_id): AxumPath<Uuid>,
) -> Result<Json<DeviceDto>, ApiError> {
    let row = SyncService::revoke_device(state.pool(), &auth, device_id)
        .await
        .map_err(ApiError)?;
    Ok(Json(row))
}

#[utoipa::path(
    post,
    path = "/api/v1/iot/devices",
    request_body = RegisterIotDeviceRequest,
    responses((status = 201, body = RegisterIotDeviceResponse), (status = 403, body = ErrorEnvelope)),
    tag = "IoT Devices"
)]
pub async fn register_iot_device<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<RegisterIotDeviceRequest>,
) -> Result<(axum::http::StatusCode, Json<RegisterIotDeviceResponse>), ApiError> {
    let res = SyncService::register_iot_device(state.pool(), &auth, req)
        .await
        .map_err(ApiError)?;
    Ok((axum::http::StatusCode::CREATED, Json(res)))
}

#[utoipa::path(
    post,
    path = "/api/v1/iot/devices/{id}/rotate-key",
    params(("id" = Uuid, Path, description = "IoT Device ID")),
    responses(
        (status = 200, body = RegisterIotDeviceResponse),
        (status = 403, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "IoT Devices"
)]
pub async fn rotate_iot_device_key<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    AxumPath(device_id): AxumPath<Uuid>,
) -> Result<Json<RegisterIotDeviceResponse>, ApiError> {
    let res = SyncService::rotate_iot_device_key(state.pool(), &auth, device_id)
        .await
        .map_err(ApiError)?;
    Ok(Json(res))
}

#[utoipa::path(
    post,
    path = "/api/v1/sync/push",
    request_body = SyncPushRequest,
    responses(
        (status = 200, body = SyncPushResponse),
        (status = 403, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Offline Sync"
)]
pub async fn sync_push<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<SyncPushRequest>,
) -> Result<Json<SyncPushResponse>, ApiError> {
    let applier = state.sync_applier();
    let res = SyncService::push_commands(state.pool(), &auth, req, applier.as_ref())
        .await
        .map_err(ApiError)?;
    Ok(Json(res))
}

#[utoipa::path(
    get,
    path = "/api/v1/sync/pull",
    responses((status = 200, body = SyncPullResponse)),
    tag = "Offline Sync"
)]
pub async fn sync_pull<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(q): Query<PullQuery>,
) -> Result<Json<SyncPullResponse>, ApiError> {
    let res = SyncService::pull_changes(
        state.pool(),
        &auth.context(),
        q.cursor.unwrap_or(0),
        q.limit.unwrap_or(100),
    )
    .await
    .map_err(ApiError)?;
    Ok(Json(res))
}

#[utoipa::path(
    get,
    path = "/api/v1/sync/conflicts",
    responses((status = 200, body = [SyncConflictRecord])),
    tag = "Offline Sync"
)]
pub async fn sync_conflicts<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<SyncConflictRecord>>, ApiError> {
    let rows = SyncService::list_conflicts(state.pool(), &auth.context())
        .await
        .map_err(ApiError)?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/sync/conflicts/{id}/resolve",
    params(("id" = Uuid, Path, description = "Sync Conflict ID")),
    request_body = ResolveSyncConflictRequest,
    responses(
        (status = 200, body = SyncConflictRecord),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope),
        (status = 409, body = ErrorEnvelope),
        (status = 422, body = ErrorEnvelope)
    ),
    tag = "Offline Sync"
)]
pub async fn sync_resolve_conflict<S: SyncBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    AxumPath(id): AxumPath<Uuid>,
    Json(req): Json<ResolveSyncConflictRequest>,
) -> Result<Json<SyncConflictRecord>, ApiError> {
    let applier = state.sync_applier();
    let resolved = SyncService::resolve_conflict(state.pool(), &auth, id, req, applier.as_ref())
        .await
        .map_err(ApiError)?;
    Ok(Json(resolved))
}

pub fn router<S: SyncBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/sync/devices",
            get(sync_list_devices::<S>).post(sync_register_device::<S>),
        )
        .route(
            "/api/v1/sync/devices/{id}/revoke",
            post(sync_revoke_device::<S>),
        )
        .route("/api/v1/iot/devices", post(register_iot_device::<S>))
        .route(
            "/api/v1/iot/devices/{id}/rotate-key",
            post(rotate_iot_device_key::<S>),
        )
        .route("/api/v1/sync/push", post(sync_push::<S>))
        .route("/api/v1/sync/pull", get(sync_pull::<S>))
        .route("/api/v1/sync/conflicts", get(sync_conflicts::<S>))
        .route(
            "/api/v1/sync/conflicts/{id}/resolve",
            post(sync_resolve_conflict::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        sync_list_devices,
        sync_register_device,
        sync_revoke_device,
        register_iot_device,
        rotate_iot_device_key,
        sync_push,
        sync_pull,
        sync_conflicts,
        sync_resolve_conflict
    ),
    components(schemas(
        DeviceDto,
        RegisterDeviceRequest,
        RegisterDeviceResponse,
        RegisterIotDeviceRequest,
        RegisterIotDeviceResponse,
        SyncCommand,
        SyncOperationType,
        SyncStatus,
        SyncPushRequest,
        SyncPushItemResult,
        SyncPushResponse,
        OutboxChangeEvent,
        SyncPullResponse,
        SyncConflictRecord,
        ConflictResolution,
        ResolveSyncConflictRequest
    ))
)]
pub struct SyncApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_wins_forbidden_on_ledgers() {
        for entity in LEDGER_AND_FINANCE_ENTITIES {
            let err = validate_conflict_resolution(entity, ConflictResolution::ClientWins);
            assert!(err.is_err(), "expected error for {entity}");
            assert!(validate_conflict_resolution(entity, ConflictResolution::ServerWins).is_ok());
            assert!(validate_conflict_resolution(entity, ConflictResolution::Merged).is_ok());
            assert!(validate_conflict_resolution(entity, ConflictResolution::Manual).is_ok());
        }
        assert!(validate_conflict_resolution("farms", ConflictResolution::ClientWins).is_ok());
        assert!(
            validate_conflict_resolution("production_units", ConflictResolution::ClientWins)
                .is_ok()
        );
    }

    #[test]
    fn test_conflict_resolution_permission_gates_all_resolutions() {
        let viewer = AuthPrincipal {
            user_id: UserId::new(),
            organization_id: OrganizationId::new(),
            roles: vec!["VIEWER".into()],
            permissions: ["analytics.read".into()].into_iter().collect(),
        };
        assert!(matches!(
            required_permission_for_sync_entity("feeding_records", &viewer),
            Err(AppError::Forbidden(_))
        ));
        assert!(matches!(
            required_permission_for_sync_entity("farms", &viewer),
            Err(AppError::Forbidden(_))
        ));

        let operator = AuthPrincipal {
            user_id: UserId::new(),
            organization_id: OrganizationId::new(),
            roles: vec!["FARM_OPERATOR".into()],
            permissions: ["feeding.write".into(), "production.write".into()]
                .into_iter()
                .collect(),
        };
        assert!(required_permission_for_sync_entity("feeding_records", &operator).is_ok());
        assert!(required_permission_for_sync_entity("stock_movements", &operator).is_ok());
        assert!(matches!(
            required_permission_for_sync_entity("expenses", &operator),
            Err(AppError::Forbidden(_))
        ));
    }

    #[test]
    fn test_iot_key_generation_and_deterministic_hashing() {
        let (raw, prefix, hash) = generate_iot_api_key();
        assert!(raw.starts_with("tmk_iot_"));
        assert_eq!(prefix.len(), 16);
        assert_eq!(hash.len(), 64);
        assert_eq!(hash_iot_api_key(&raw), hash);
    }
}
