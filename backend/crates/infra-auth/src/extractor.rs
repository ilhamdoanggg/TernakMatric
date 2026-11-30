use crate::error::ApiError;
use crate::jwt::JwtService;
use crate::rbac::{verify_membership_and_permissions, AuthPrincipal};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::HeaderMap;
use infra_db::map_sqlx_err;
use shared_kernel::{AppError, OrganizationId, UserId};
use sqlx::PgPool;
use uuid::Uuid;

pub trait AppBackendState: Clone + Send + Sync + 'static {
    fn pool(&self) -> &PgPool;
    fn jwt(&self) -> &JwtService;
}

#[derive(Debug, Clone)]
pub struct AuthenticatedUser {
    pub user_id: UserId,
    pub email: String,
    pub jti: Uuid,
    pub exp: i64,
}

#[derive(Debug, Clone)]
pub struct PlatformAdmin {
    pub user_id: UserId,
    pub email: String,
    pub jti: Uuid,
    pub exp: i64,
}

fn extract_bearer(parts: &Parts) -> Result<&str, ApiError> {
    let header = parts
        .headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| {
            ApiError(AppError::Unauthorized(
                "missing Authorization header".into(),
            ))
        })?;
    header
        .strip_prefix("Bearer ")
        .ok_or_else(|| ApiError(AppError::Unauthorized("expected Bearer token".into())))
}

/// Resolves an idempotency key from optional HTTP `Idempotency-Key` header and/or JSON body field.
/// Rejects conflicting values when both are provided.
pub fn resolve_idempotency_key(
    headers: &HeaderMap,
    body_key: Option<Uuid>,
    required: bool,
) -> Result<Option<Uuid>, AppError> {
    let header_key = match headers.get("idempotency-key") {
        Some(raw_val) => {
            let s = raw_val
                .to_str()
                .map_err(|_| {
                    AppError::Validation("invalid Idempotency-Key header encoding".into())
                })?
                .trim();
            if s.is_empty() {
                None
            } else {
                Some(Uuid::parse_str(s).map_err(|_| {
                    AppError::Validation("Idempotency-Key header must be a valid UUID".into())
                })?)
            }
        }
        None => None,
    };

    if let (Some(h), Some(b)) = (header_key, body_key) {
        if h != b {
            return Err(AppError::Validation(
                "Idempotency-Key header does not match JSON body idempotency_key".into(),
            ));
        }
    }

    let resolved = header_key.or(body_key);
    if required && resolved.is_none() {
        return Err(AppError::Validation(
            "idempotency_key (via Idempotency-Key header or JSON body) is required".into(),
        ));
    }
    Ok(resolved)
}

/// Requires an idempotency key from either HTTP `Idempotency-Key` header or JSON body field.
pub fn require_idempotency_key(
    headers: &HeaderMap,
    body_key: Option<Uuid>,
) -> Result<Uuid, AppError> {
    resolve_idempotency_key(headers, body_key, true)?
        .ok_or_else(|| AppError::Validation("idempotency_key is required".into()))
}

impl<S: AppBackendState> FromRequestParts<S> for AuthenticatedUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let token = extract_bearer(parts)?;
        let claims = state.jwt().verify_token(token).map_err(ApiError)?;
        let valid_session: bool = sqlx::query_scalar(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM users WHERE id = $1 AND status = 'active'
            ) AND NOT EXISTS (
                SELECT 1 FROM revoked_tokens WHERE jti = $2
            )
            "#,
        )
        .bind(claims.sub)
        .bind(claims.jti)
        .fetch_one(state.pool())
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        if !valid_session {
            return Err(ApiError(AppError::Unauthorized(
                "token has been revoked or user account is inactive".into(),
            )));
        }

        Ok(Self {
            user_id: UserId(claims.sub),
            email: claims.email,
            jti: claims.jti,
            exp: claims.exp,
        })
    }
}

impl<S: AppBackendState> FromRequestParts<S> for PlatformAdmin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let user = AuthenticatedUser::from_request_parts(parts, state).await?;
        let is_admin: bool = sqlx::query_scalar(
            "SELECT COALESCE(is_platform_admin, false) FROM users WHERE id = $1 AND status = 'active'",
        )
        .bind(user.user_id.0)
        .fetch_optional(state.pool())
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?
        .unwrap_or(false);

        if !is_admin {
            return Err(ApiError(AppError::Forbidden(
                "platform super admin privileges required".into(),
            )));
        }

        Ok(Self {
            user_id: user.user_id,
            email: user.email,
            jti: user.jti,
            exp: user.exp,
        })
    }
}

impl<S: AppBackendState> FromRequestParts<S> for AuthPrincipal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let user = AuthenticatedUser::from_request_parts(parts, state).await?;
        let org_raw = parts
            .headers
            .get("x-organization-id")
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| {
                ApiError(AppError::Unauthorized(
                    "missing X-Organization-Id header".into(),
                ))
            })?;
        let org_uuid = Uuid::parse_str(org_raw).map_err(|_| {
            ApiError(AppError::Validation(
                "invalid X-Organization-Id UUID".into(),
            ))
        })?;

        verify_membership_and_permissions(state.pool(), user.user_id, OrganizationId(org_uuid))
            .await
            .map_err(ApiError)
    }
}
