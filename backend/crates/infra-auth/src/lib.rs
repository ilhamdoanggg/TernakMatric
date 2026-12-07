pub mod error;
pub mod extractor;
pub mod jwt;
pub mod rbac;
pub mod sync;

pub use error::ApiError;
pub use extractor::{
    require_idempotency_key, resolve_idempotency_key, AppBackendState, AuthenticatedUser,
    PlatformAdmin,
};
pub use jwt::{JwtClaims, JwtConfig, JwtService, JwtTokenKind};
pub use rbac::{
    load_principal_on_conn, verify_membership_and_permissions, AuthPrincipal, Permission,
};
pub use sync::{
    check_base_version, classify_domain_error, SyncAppliedEffect, SyncApplyFuture,
    SyncApplyOutcome, SyncCommand, SyncDomainApplier, SyncOperationType,
};
