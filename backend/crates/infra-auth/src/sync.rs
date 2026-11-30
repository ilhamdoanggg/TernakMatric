use crate::rbac::AuthPrincipal;
use chrono::{DateTime, Utc};
use infra_db::{map_sqlx_err, AuditLogger, OrganizationContext, OutboxWriter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_kernel::{AppError, DeviceId};
use sqlx::{Acquire, PgConnection, PgPool};
use std::future::Future;
use std::pin::Pin;
use utoipa::ToSchema;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SyncOperationType {
    Create,
    Update,
    Delete,
}

impl SyncOperationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Update => "update",
            Self::Delete => "delete",
        }
    }

    pub fn from_db_str(s: &str) -> Result<Self, AppError> {
        match s {
            "create" => Ok(Self::Create),
            "update" => Ok(Self::Update),
            "delete" => Ok(Self::Delete),
            other => Err(AppError::Validation(format!(
                "invalid sync operation_type '{other}'"
            ))),
        }
    }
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

/// Validates `base_version` against the live row `version` locked with `FOR UPDATE`.
/// When `force_overwrite_version` is false, missing `base_version` is rejected and a mismatched/stale
/// `base_version` yields a `stale_base_version` conflict carrying the current `server_snapshot`.
pub fn check_base_version(
    base_version: Option<i32>,
    server_version: i32,
    force_overwrite_version: bool,
    server_snapshot: Value,
) -> Option<SyncApplyOutcome> {
    if force_overwrite_version {
        return None;
    }
    match base_version {
        Some(base) if base == server_version => None,
        Some(base) => Some(SyncApplyOutcome::Conflict {
            conflict_type: "stale_base_version".into(),
            message: format!(
                "client base_version {base} does not match current server version {server_version}"
            ),
            server_snapshot: Some(server_snapshot),
        }),
        None => Some(SyncApplyOutcome::Rejected {
            message: "base_version is required for offline update operations".into(),
        }),
    }
}

/// Maps domain `AppError` returned inside a per-command savepoint into a `SyncApplyOutcome`
/// without aborting the surrounding batch push transaction, while propagating infrastructure failures.
pub fn classify_domain_error(err: AppError) -> Result<SyncApplyOutcome, AppError> {
    match err {
        AppError::InsufficientBalance(message) => Ok(SyncApplyOutcome::Conflict {
            conflict_type: "insufficient_balance".into(),
            message,
            server_snapshot: None,
        }),
        AppError::CapacityExceeded { message, details } => Ok(SyncApplyOutcome::Conflict {
            conflict_type: "capacity_exceeded".into(),
            message,
            server_snapshot: Some(details),
        }),
        AppError::Validation(message)
        | AppError::Forbidden(message)
        | AppError::NotFound(message)
        | AppError::Conflict(message) => Ok(SyncApplyOutcome::Rejected { message }),
        other @ (AppError::Unauthorized(_) | AppError::Database(_) | AppError::Internal(_)) => {
            Err(other)
        }
    }
}

#[derive(Debug, Clone)]
pub struct SyncAppliedEffect {
    pub entity_id: Uuid,
    pub response_payload: Value,
    pub outbox_event_type: String,
    pub outbox_payload: Value,
}

#[derive(Debug)]
pub enum SyncApplyOutcome {
    Applied(SyncAppliedEffect),
    Conflict {
        conflict_type: String,
        message: String,
        server_snapshot: Option<Value>,
    },
    Rejected {
        message: String,
    },
}

pub type SyncApplyFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SyncApplyOutcome, AppError>> + Send + 'a>>;

pub trait SyncDomainApplier: Send + Sync {
    fn apply_sync_command<'a>(
        &'a self,
        conn: &'a mut PgConnection,
        auth: &'a AuthPrincipal,
        cmd: &'a SyncCommand,
        force_overwrite_version: bool,
    ) -> SyncApplyFuture<'a>;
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

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SyncCommand {
    pub client_operation_id: Uuid,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub operation_type: SyncOperationType,
    pub base_version: Option<i32>,
    pub server_current_version: Option<i32>,
    pub device_occurred_at: DateTime<Utc>,
    pub payload: Value,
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

#[derive(sqlx::FromRow)]
struct SyncOperationReplayRow {
    client_operation_id: Uuid,
    operation_type: String,
    base_version: Option<i32>,
    device_occurred_at: DateTime<Utc>,
    payload: Value,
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

            let outcome = if let (Some(base), Some(current)) =
                (cmd.base_version, cmd.server_current_version)
            {
                if base < current {
                    Some(SyncApplyOutcome::Conflict {
                        conflict_type: "stale_base_version".into(),
                        message: format!(
                            "client base_version {base} is behind server_current_version {current}"
                        ),
                        server_snapshot: None,
                    })
                } else {
                    None
                }
            } else {
                None
            };

            let resolved_outcome = match outcome {
                Some(pre_conflict) => pre_conflict,
                None => {
                    let mut sp = tx.begin().await.map_err(map_sqlx_err)?;
                    match applier.apply_sync_command(&mut sp, auth, &cmd, false).await {
                        Ok(SyncApplyOutcome::Applied(effect)) => {
                            OutboxWriter::append(
                                &mut sp,
                                ctx.organization_id,
                                &cmd.entity_type,
                                effect.entity_id,
                                &effect.outbox_event_type,
                                effect.outbox_payload.clone(),
                            )
                            .await?;
                            sp.commit().await.map_err(map_sqlx_err)?;
                            SyncApplyOutcome::Applied(effect)
                        }
                        Ok(non_applied) => {
                            sp.rollback().await.map_err(map_sqlx_err)?;
                            non_applied
                        }
                        Err(err) => {
                            sp.rollback().await.map_err(map_sqlx_err)?;
                            classify_domain_error(err)?
                        }
                    }
                }
            };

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

                    sqlx::query(
                        r#"
                        INSERT INTO sync_conflicts (
                            organization_id, sync_operation_id, entity_type, entity_id,
                            conflict_type, server_snapshot, client_snapshot
                        )
                        VALUES ($1, $2, $3, $4, $5, $6, $7)
                        "#,
                    )
                    .bind(ctx.organization_id.0)
                    .bind(sync_op_id)
                    .bind(&cmd.entity_type)
                    .bind(cmd.entity_id)
                    .bind(&conflict_type)
                    .bind(&server_snapshot)
                    .bind(&cmd.payload)
                    .execute(&mut *tx)
                    .await
                    .map_err(map_sqlx_err)?;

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

    pub async fn pull_changes(
        pool: &PgPool,
        ctx: &OrganizationContext,
        after_cursor: i64,
        limit: i64,
    ) -> Result<SyncPullResponse, AppError> {
        let mut tx = ctx.begin_tx(pool).await?;
        let rows: Vec<infra_db::OutboxEventRow> = sqlx::query_as(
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

    /// Resolves an unresolved `sync_conflicts` record according to ADR 002:
    /// - Forbids `client_wins` on all ledger, balance projection, output, and financial entities.
    /// - `server_wins` / `manual`: discards the pending offline mutation and marks `sync_operations` rejected.
    /// - `client_wins` (non-ledger entities) / `merged` (with `merged_payload`): replays the domain mutation
    ///   inside a savepoint with full `FOR UPDATE` balance/capacity validation, updates `sync_operations` to `applied`,
    ///   and records `audit_logs` + `outbox_events` atomically.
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
    fn test_check_base_version_semantics() {
        let snap = serde_json::json!({ "version": 3 });

        // Matching base_version succeeds
        assert!(check_base_version(Some(3), 3, false, snap.clone()).is_none());

        // Stale base_version yields Conflict with server_snapshot
        match check_base_version(Some(2), 3, false, snap.clone()) {
            Some(SyncApplyOutcome::Conflict {
                conflict_type,
                server_snapshot,
                ..
            }) => {
                assert_eq!(conflict_type, "stale_base_version");
                assert_eq!(server_snapshot, Some(snap.clone()));
            }
            other => panic!("expected Conflict, got {other:?}"),
        }

        // Missing base_version on non-forced update is Rejected
        assert!(matches!(
            check_base_version(None, 3, false, snap.clone()),
            Some(SyncApplyOutcome::Rejected { .. })
        ));

        // Forced overwrite (e.g. authorized client_wins / merged resolution) bypasses version check
        assert!(check_base_version(Some(1), 3, true, snap).is_none());
    }

    #[test]
    fn test_classify_domain_error_preserves_batch_safety() {
        assert!(matches!(
            classify_domain_error(AppError::InsufficientBalance("low feed".into())).unwrap(),
            SyncApplyOutcome::Conflict { ref conflict_type, .. } if conflict_type == "insufficient_balance"
        ));
        assert!(matches!(
            classify_domain_error(AppError::CapacityExceeded {
                message: "full".into(),
                details: serde_json::json!({"fits": false}),
            })
            .unwrap(),
            SyncApplyOutcome::Conflict { ref conflict_type, .. } if conflict_type == "capacity_exceeded"
        ));
        assert!(matches!(
            classify_domain_error(AppError::Validation("bad qty".into())).unwrap(),
            SyncApplyOutcome::Rejected { .. }
        ));
        // Infrastructure DB errors must still bubble up
        assert!(classify_domain_error(AppError::Database("conn lost".into())).is_err());
    }
}
