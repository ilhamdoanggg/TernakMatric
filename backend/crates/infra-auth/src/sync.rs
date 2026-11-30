use crate::rbac::AuthPrincipal;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_kernel::AppError;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use utoipa::ToSchema;
use uuid::Uuid;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_base_version_semantics() {
        let snap = serde_json::json!({ "version": 3 });

        assert!(check_base_version(Some(3), 3, false, snap.clone()).is_none());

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

        assert!(matches!(
            check_base_version(None, 3, false, snap.clone()),
            Some(SyncApplyOutcome::Rejected { .. })
        ));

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
        assert!(classify_domain_error(AppError::Database("conn lost".into())).is_err());
    }
}
