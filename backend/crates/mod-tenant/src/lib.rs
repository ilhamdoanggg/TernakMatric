use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Path, Query, State};
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use infra_auth::{
    ApiError, AppBackendState, AuthPrincipal, AuthenticatedUser, Permission, PlatformAdmin,
};
use infra_db::{
    enforce_org_quota, map_sqlx_err, with_organization, with_user, AuditLogRow, AuditLogger,
    OutboxWriter, QuotaResource,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{AppError, OrganizationId, UserId};
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RegisterRequest {
    pub email: String,
    pub display_name: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RefreshTokenRequest {
    pub refresh_token: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Default)]
pub struct LogoutRequest {
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct LogoutResponse {
    pub revoked: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AcceptInviteRequest {
    pub token: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AuthTokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub token_type: String,
    pub expires_in_seconds: i64,
    pub refresh_expires_in_seconds: i64,
    pub user_id: Uuid,
    pub email: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateOrganizationRequest {
    pub name: String,
    pub slug: String,
    pub timezone: Option<String>,
    pub default_currency: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct OrganizationDto {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub timezone: String,
    pub default_currency: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct InviteMemberRequest {
    pub user_email: String,
    pub role_code: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct MemberDto {
    pub id: Uuid,
    pub user_id: Uuid,
    pub email: String,
    pub display_name: String,
    pub status: String,
    pub role_codes: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitation_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invitation_expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct PlanDto {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub limits: serde_json::Value,
    pub features: serde_json::Value,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpsertPlanRequest {
    pub code: String,
    pub name: String,
    pub limits: serde_json::Value,
    pub features: serde_json::Value,
    #[serde(default)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct SubscriptionDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub plan_id: Uuid,
    pub plan_code: String,
    pub plan_name: String,
    pub limits: serde_json::Value,
    pub features: serde_json::Value,
    pub status: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub external_customer_ref: Option<String>,
    pub external_subscription_ref: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AssignSubscriptionRequest {
    pub plan_code: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub ends_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub external_customer_ref: Option<String>,
    #[serde(default)]
    pub external_subscription_ref: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SubscriptionQuery {
    pub organization_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateFarmRequest {
    pub code: String,
    pub name: String,
    pub address: Option<String>,
    pub latitude: Option<Decimal>,
    pub longitude: Option<Decimal>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpdateFarmRequest {
    pub name: Option<String>,
    pub address: Option<String>,
    pub latitude: Option<Decimal>,
    pub longitude: Option<Decimal>,
    pub status: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct FarmDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub code: String,
    pub name: String,
    pub address: Option<String>,
    pub latitude: Option<Decimal>,
    pub longitude: Option<Decimal>,
    pub status: String,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct AuditLogQuery {
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AuditLogDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub actor_email: Option<String>,
    pub actor_display_name: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<Uuid>,
    pub before_data: Option<serde_json::Value>,
    pub after_data: Option<serde_json::Value>,
    pub occurred_at: DateTime<Utc>,
}

impl From<AuditLogRow> for AuditLogDto {
    fn from(r: AuditLogRow) -> Self {
        Self {
            id: r.id,
            organization_id: r.organization_id,
            actor_user_id: r.actor_user_id,
            actor_email: r.actor_email,
            actor_display_name: r.actor_display_name,
            action: r.action,
            entity_type: r.entity_type,
            entity_id: r.entity_id,
            before_data: r.before_data,
            after_data: r.after_data,
            occurred_at: r.occurred_at,
        }
    }
}

fn hash_password_sync(password: &str) -> Result<String, AppError> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| AppError::Internal(format!("password hashing failed: {e}")))?;
    Ok(hash.to_string())
}

fn verify_password_sync(password: &str, stored_hash: &str) -> bool {
    let Ok(parsed_hash) = PasswordHash::new(stored_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed_hash)
        .is_ok()
}

fn build_auth_token_response(
    jwt: &infra_auth::JwtService,
    user_id: Uuid,
    email: String,
) -> Result<AuthTokenResponse, ApiError> {
    let access_token = jwt.issue_token(UserId(user_id), &email).map_err(ApiError)?;
    let refresh_token = jwt
        .issue_refresh_token(UserId(user_id), &email)
        .map_err(ApiError)?;
    Ok(AuthTokenResponse {
        access_token,
        refresh_token,
        token_type: "Bearer".into(),
        expires_in_seconds: jwt.access_ttl_seconds(),
        refresh_expires_in_seconds: jwt.refresh_ttl_seconds(),
        user_id,
        email,
    })
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/register",
    request_body = RegisterRequest,
    responses((status = 201, body = AuthTokenResponse), (status = 409, body = ErrorEnvelope)),
    tag = "Tenant & Auth"
)]
pub async fn register<S: AppBackendState>(
    State(state): State<S>,
    Json(req): Json<RegisterRequest>,
) -> Result<(axum::http::StatusCode, Json<AuthTokenResponse>), ApiError> {
    let email = req.email.trim().to_lowercase();
    let display_name = req.display_name.trim().to_string();
    if email.is_empty()
        || display_name.is_empty()
        || req.password.len() < 8
        || req.password.len() > 1024
    {
        return Err(ApiError(AppError::Validation(
            "valid email, display_name, and password (8..=1024 chars) required".into(),
        )));
    }

    let plain_password = req.password;
    let password_hash = tokio::task::spawn_blocking(move || hash_password_sync(&plain_password))
        .await
        .map_err(|e| ApiError(AppError::Internal(format!("password task failed: {e}"))))?
        .map_err(ApiError)?;

    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (email, display_name, password_hash) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&email)
    .bind(&display_name)
    .bind(password_hash)
    .fetch_one(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let token_res = build_auth_token_response(state.jwt(), user_id, email)?;
    Ok((axum::http::StatusCode::CREATED, Json(token_res)))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/login",
    request_body = LoginRequest,
    responses((status = 200, body = AuthTokenResponse), (status = 401, body = ErrorEnvelope)),
    tag = "Tenant & Auth"
)]
pub async fn login<S: AppBackendState>(
    State(state): State<S>,
    Json(req): Json<LoginRequest>,
) -> Result<Json<AuthTokenResponse>, ApiError> {
    let email_input = req.email.trim().to_lowercase();
    if email_input.is_empty() || req.password.is_empty() || req.password.len() > 1024 {
        return Err(ApiError(AppError::Unauthorized(
            "invalid credentials".into(),
        )));
    }

    let row: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT id, email, password_hash FROM users WHERE email = $1 AND status = 'active'",
    )
    .bind(&email_input)
    .fetch_optional(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((user_id, email, Some(stored_hash))) = row else {
        return Err(ApiError(AppError::Unauthorized(
            "invalid credentials".into(),
        )));
    };

    let plain_password = req.password;
    let valid =
        tokio::task::spawn_blocking(move || verify_password_sync(&plain_password, &stored_hash))
            .await
            .map_err(|e| {
                ApiError(AppError::Internal(format!(
                    "password verify task failed: {e}"
                )))
            })?;
    if !valid {
        return Err(ApiError(AppError::Unauthorized(
            "invalid credentials".into(),
        )));
    }

    let token_res = build_auth_token_response(state.jwt(), user_id, email)?;
    Ok(Json(token_res))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/refresh",
    request_body = RefreshTokenRequest,
    responses((status = 200, body = AuthTokenResponse), (status = 401, body = ErrorEnvelope)),
    tag = "Tenant & Auth"
)]
pub async fn refresh_token<S: AppBackendState>(
    State(state): State<S>,
    Json(req): Json<RefreshTokenRequest>,
) -> Result<Json<AuthTokenResponse>, ApiError> {
    let raw_token = req.refresh_token.trim();
    if raw_token.is_empty() {
        return Err(ApiError(AppError::Unauthorized(
            "refresh_token must not be empty".into(),
        )));
    }

    let claims = state
        .jwt()
        .verify_refresh_token(raw_token)
        .map_err(ApiError)?;

    if !claims.jti.is_nil() {
        let is_revoked: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM revoked_tokens WHERE jti = $1)")
                .bind(claims.jti)
                .fetch_one(state.pool())
                .await
                .map_err(|e| ApiError(map_sqlx_err(e)))?;
        if is_revoked {
            return Err(ApiError(AppError::Unauthorized(
                "refresh token has been revoked".into(),
            )));
        }
    }

    let active_user: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, email FROM users WHERE id = $1 AND status = 'active'")
            .bind(claims.sub)
            .fetch_optional(state.pool())
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((user_id, email)) = active_user else {
        return Err(ApiError(AppError::Unauthorized(
            "user account is inactive or not found".into(),
        )));
    };

    let token_res = build_auth_token_response(state.jwt(), user_id, email)?;
    Ok(Json(token_res))
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    request_body = LogoutRequest,
    responses((status = 200, body = LogoutResponse), (status = 401, body = ErrorEnvelope)),
    tag = "Tenant & Auth"
)]
pub async fn logout<S: AppBackendState>(
    State(state): State<S>,
    user: AuthenticatedUser,
    payload: Option<Json<LogoutRequest>>,
) -> Result<Json<LogoutResponse>, ApiError> {
    let access_exp = DateTime::from_timestamp(user.exp, 0).unwrap_or_else(Utc::now);
    let refresh_claims = payload
        .and_then(|Json(req)| req.refresh_token)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|raw| state.jwt().verify_refresh_token(&raw))
        .transpose()
        .map_err(ApiError)?;

    if let Some(ref claims) = refresh_claims {
        if claims.sub != user.user_id.0 {
            return Err(ApiError(AppError::Forbidden(
                "refresh token does not belong to authenticated user".into(),
            )));
        }
    }

    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if !user.jti.is_nil() {
        sqlx::query(
            r#"
            INSERT INTO revoked_tokens (jti, user_id, token_type, expires_at)
            VALUES ($1, $2, 'access', $3)
            ON CONFLICT (jti) DO NOTHING
            "#,
        )
        .bind(user.jti)
        .bind(user.user_id.0)
        .bind(access_exp)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    }

    if let Some(claims) = refresh_claims {
        if !claims.jti.is_nil() {
            let refresh_exp = DateTime::from_timestamp(claims.exp, 0).unwrap_or_else(Utc::now);
            sqlx::query(
                r#"
                INSERT INTO revoked_tokens (jti, user_id, token_type, expires_at)
                VALUES ($1, $2, 'refresh', $3)
                ON CONFLICT (jti) DO NOTHING
                "#,
            )
            .bind(claims.jti)
            .bind(user.user_id.0)
            .bind(refresh_exp)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
        }
    }

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(LogoutResponse { revoked: true }))
}

#[derive(Debug, sqlx::FromRow)]
struct ResolvedInviteRow {
    invitation_id: Uuid,
    organization_id: Uuid,
    member_id: Uuid,
    user_id: Uuid,
    role_code: String,
    expires_at: DateTime<Utc>,
    accepted_at: Option<DateTime<Utc>>,
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/accept-invite",
    request_body = AcceptInviteRequest,
    responses(
        (status = 200, body = AuthTokenResponse),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Tenant & Auth"
)]
pub async fn accept_invite<S: AppBackendState>(
    State(state): State<S>,
    Json(req): Json<AcceptInviteRequest>,
) -> Result<Json<AuthTokenResponse>, ApiError> {
    let raw_token = req.token.trim().to_string();
    if raw_token.is_empty() {
        return Err(ApiError(AppError::Validation(
            "invitation token must not be empty".into(),
        )));
    }

    let resolved: Option<ResolvedInviteRow> = sqlx::query_as(
        r#"
        SELECT invitation_id, organization_id, member_id, user_id, role_code, expires_at, accepted_at
        FROM resolve_invitation_by_token_hash(encode(sha256(convert_to($1, 'UTF8')), 'hex'))
        "#,
    )
    .bind(&raw_token)
    .fetch_optional(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(invite) = resolved else {
        return Err(ApiError(AppError::NotFound(
            "invitation token not found or invalid".into(),
        )));
    };
    if invite.accepted_at.is_some() {
        return Err(ApiError(AppError::Conflict(
            "invitation has already been accepted".into(),
        )));
    }
    if invite.expires_at <= Utc::now() {
        return Err(ApiError(AppError::Validation(
            "invitation token has expired".into(),
        )));
    }

    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_user(&mut *tx, UserId(invite.user_id))
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_organization(&mut *tx, OrganizationId(invite.organization_id))
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let locked_accepted_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT accepted_at FROM organization_invitations WHERE organization_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(invite.organization_id)
    .bind(invite.invitation_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if locked_accepted_at.is_some() {
        return Err(ApiError(AppError::Conflict(
            "invitation has already been accepted".into(),
        )));
    }

    let user_row: (String, String, Option<String>) =
        sqlx::query_as("SELECT email, status, password_hash FROM users WHERE id = $1 FOR UPDATE")
            .bind(invite.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if user_row.1 == "suspended" || user_row.1 == "deleted" {
        return Err(ApiError(AppError::Forbidden(
            "invited user account is suspended or deleted".into(),
        )));
    }

    let new_password_hash = if user_row.2.is_none() || user_row.1 == "invited" {
        let Some(pw) = req.password else {
            return Err(ApiError(AppError::Validation(
                "password (8..=1024 chars) is required to activate an invited account".into(),
            )));
        };
        if pw.len() < 8 || pw.len() > 1024 {
            return Err(ApiError(AppError::Validation(
                "password must be 8..=1024 characters".into(),
            )));
        }
        let hash = tokio::task::spawn_blocking(move || hash_password_sync(&pw))
            .await
            .map_err(|e| ApiError(AppError::Internal(format!("password task failed: {e}"))))?
            .map_err(ApiError)?;
        Some(hash)
    } else {
        None
    };

    let clean_display_name = req
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    sqlx::query(
        r#"
        UPDATE users
        SET password_hash = COALESCE($2, password_hash),
            display_name = COALESCE($3, display_name),
            status = 'active',
            updated_by = $1
        WHERE id = $1
        "#,
    )
    .bind(invite.user_id)
    .bind(new_password_hash)
    .bind(clean_display_name)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        r#"
        UPDATE organization_members
        SET status = 'active',
            joined_at = COALESCE(joined_at, now()),
            updated_by = $3
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(invite.organization_id)
    .bind(invite.member_id)
    .bind(invite.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        r#"
        INSERT INTO member_roles (organization_id, member_id, role_id)
        SELECT $1, $2, id FROM roles
        WHERE (organization_id IS NULL OR organization_id = $1) AND code = $3
        ON CONFLICT (member_id, role_id) DO NOTHING
        "#,
    )
    .bind(invite.organization_id)
    .bind(invite.member_id)
    .bind(&invite.role_code)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        "UPDATE organization_invitations SET accepted_at = now(), updated_by = $3 WHERE organization_id = $1 AND id = $2",
    )
    .bind(invite.organization_id)
    .bind(invite.invitation_id)
    .bind(invite.user_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::json!({
        "member_id": invite.member_id,
        "user_id": invite.user_id,
        "role_code": invite.role_code,
    });
    let org_id = OrganizationId(invite.organization_id);
    let actor_id = UserId(invite.user_id);
    AuditLogger::record(
        &mut tx,
        org_id,
        Some(actor_id),
        "member.invite_accepted",
        "organization_members",
        Some(invite.member_id),
        None,
        Some(payload.clone()),
    )
    .await
    .map_err(ApiError)?;

    OutboxWriter::append(
        &mut tx,
        org_id,
        "organization_members",
        invite.member_id,
        "organization_members.invite_accepted",
        payload,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    let token_res = build_auth_token_response(state.jwt(), invite.user_id, user_row.0)?;
    Ok(Json(token_res))
}

#[utoipa::path(
    get,
    path = "/api/v1/organizations",
    responses((status = 200, body = [OrganizationDto])),
    tag = "Tenant & Auth"
)]
pub async fn list_organizations<S: AppBackendState>(
    State(state): State<S>,
    user: AuthenticatedUser,
) -> Result<Json<Vec<OrganizationDto>>, ApiError> {
    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_user(&mut *tx, user.user_id)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let rows: Vec<OrganizationDto> = sqlx::query_as(
        r#"
        SELECT o.id, o.name, o.slug, o.timezone, o.default_currency::text AS default_currency,
               o.status, o.created_at, o.created_by, o.updated_at, o.updated_by
        FROM organizations o
        JOIN organization_members m ON m.organization_id = o.id
        WHERE m.user_id = $1 AND m.status = 'active'
        ORDER BY o.created_at DESC
        "#,
    )
    .bind(user.user_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/organizations",
    request_body = CreateOrganizationRequest,
    responses((status = 201, body = OrganizationDto)),
    tag = "Tenant & Auth"
)]
pub async fn create_organization<S: AppBackendState>(
    State(state): State<S>,
    user: AuthenticatedUser,
    Json(req): Json<CreateOrganizationRequest>,
) -> Result<(axum::http::StatusCode, Json<OrganizationDto>), ApiError> {
    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_user(&mut *tx, user.user_id)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let org: OrganizationDto = sqlx::query_as(
        r#"
        INSERT INTO organizations (name, slug, timezone, default_currency, created_by)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id, name, slug, timezone, default_currency::text AS default_currency,
                  status, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(req.name.trim())
    .bind(req.slug.trim().to_lowercase())
    .bind(req.timezone.as_deref().unwrap_or("Asia/Jakarta"))
    .bind(req.default_currency.as_deref().unwrap_or("IDR"))
    .bind(user.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    with_organization(&mut *tx, OrganizationId(org.id))
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let member_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO organization_members (organization_id, user_id, status, joined_at, created_by)
        VALUES ($1, $2, 'active', now(), $2)
        RETURNING id
        "#,
    )
    .bind(org.id)
    .bind(user.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        r#"
        INSERT INTO member_roles (organization_id, member_id, role_id)
        SELECT $1, $2, id FROM roles WHERE organization_id IS NULL AND code = 'ORG_OWNER'
        "#,
    )
    .bind(org.id)
    .bind(member_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    sqlx::query(
        r#"
        INSERT INTO subscriptions (organization_id, plan_id, status, starts_at, created_by)
        SELECT $1, id, 'active', now(), $2
        FROM plans
        WHERE code = 'FREE' AND is_active = true
        LIMIT 1
        "#,
    )
    .bind(org.id)
    .bind(user.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let org_snapshot = serde_json::json!({ "name": org.name, "slug": org.slug });
    AuditLogger::record(
        &mut tx,
        OrganizationId(org.id),
        Some(user.user_id),
        "organization.created",
        "organizations",
        Some(org.id),
        None,
        Some(org_snapshot.clone()),
    )
    .await
    .map_err(ApiError)?;

    OutboxWriter::append(
        &mut tx,
        OrganizationId(org.id),
        "organizations",
        org.id,
        "organizations.created",
        org_snapshot,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(org)))
}

#[utoipa::path(
    get,
    path = "/api/v1/organizations/{id}/members",
    params(("id" = Uuid, Path, description = "Organization ID")),
    responses((status = 200, body = [MemberDto])),
    tag = "Tenant & Auth"
)]
pub async fn list_members<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<MemberDto>>, ApiError> {
    if id != auth.organization_id.0 {
        return Err(ApiError(AppError::Forbidden(
            "organization path mismatch".into(),
        )));
    }
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows: Vec<MemberDto> = sqlx::query_as(
        r#"
        SELECT m.id, u.id AS user_id, u.email, u.display_name, m.status,
               COALESCE(array_agg(r.code) FILTER (WHERE r.code IS NOT NULL), '{}') AS role_codes,
               NULL::text AS invitation_token,
               NULL::timestamptz AS invitation_expires_at
        FROM organization_members m
        JOIN users u ON u.id = m.user_id
        LEFT JOIN member_roles mr ON mr.member_id = m.id AND mr.organization_id = m.organization_id
        LEFT JOIN roles r ON r.id = mr.role_id
        WHERE m.organization_id = $1
        GROUP BY m.id, u.id, u.email, u.display_name, m.status
        ORDER BY m.created_at ASC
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
    path = "/api/v1/organizations/{id}/members",
    params(("id" = Uuid, Path, description = "Organization ID")),
    request_body = InviteMemberRequest,
    responses((status = 201, body = MemberDto)),
    tag = "Tenant & Auth"
)]
pub async fn add_member<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<InviteMemberRequest>,
) -> Result<(axum::http::StatusCode, Json<MemberDto>), ApiError> {
    auth.require(Permission::OrgManage).map_err(ApiError)?;
    if id != auth.organization_id.0 {
        return Err(ApiError(AppError::Forbidden(
            "organization path mismatch".into(),
        )));
    }
    let email_clean = req.user_email.trim().to_lowercase();
    let role_code = req.role_code.trim().to_string();
    if email_clean.is_empty() || !email_clean.contains('@') || role_code.is_empty() {
        return Err(ApiError(AppError::Validation(
            "valid user_email and role_code are required".into(),
        )));
    }

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    enforce_org_quota(&mut tx, auth.organization_id, QuotaResource::Users)
        .await
        .map_err(ApiError)?;

    let role_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM roles WHERE (organization_id IS NULL OR organization_id = $1) AND code = $2",
    )
    .bind(auth.organization_id.0)
    .bind(&role_code)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(role_id) = role_id else {
        return Err(ApiError(AppError::Validation(format!(
            "unknown role_code '{role_code}'"
        ))));
    };

    let existing_user: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT id, email, display_name, status FROM users WHERE email = $1 FOR UPDATE",
    )
    .bind(&email_clean)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let target_user = if let Some((uid, email, display_name, status)) = existing_user {
        if status == "suspended" || status == "deleted" {
            return Err(ApiError(AppError::Validation(
                "cannot invite a suspended or deleted user account".into(),
            )));
        }
        (uid, email, display_name)
    } else {
        let fallback_name = email_clean
            .split('@')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("member");
        let clean_name = req
            .display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(fallback_name);

        sqlx::query_as(
            r#"
            INSERT INTO users (email, display_name, password_hash, status)
            VALUES ($1, $2, NULL, 'invited')
            RETURNING id, email, display_name
            "#,
        )
        .bind(&email_clean)
        .bind(clean_name)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?
    };

    let existing_member: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, status FROM organization_members WHERE organization_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(auth.organization_id.0)
    .bind(target_user.0)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let member_id: Uuid = match existing_member {
        Some((mid, status)) => {
            if status == "active" {
                return Err(ApiError(AppError::Conflict(
                    "user is already an active member of this organization".into(),
                )));
            }
            if status == "suspended" {
                return Err(ApiError(AppError::Forbidden(
                    "member is suspended in this organization".into(),
                )));
            }
            sqlx::query(
                r#"
                UPDATE organization_members
                SET status = 'invited', invited_by = $3, updated_by = $3
                WHERE organization_id = $1 AND id = $2
                "#,
            )
            .bind(auth.organization_id.0)
            .bind(mid)
            .bind(auth.user_id.0)
            .execute(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
            mid
        }
        None => sqlx::query_scalar(
            r#"
            INSERT INTO organization_members (organization_id, user_id, status, invited_by, joined_at, created_by)
            VALUES ($1, $2, 'invited', $3, NULL, $3)
            RETURNING id
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(target_user.0)
        .bind(auth.user_id.0)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?,
    };

    sqlx::query(
        r#"
        INSERT INTO member_roles (organization_id, member_id, role_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (member_id, role_id) DO NOTHING
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(member_id)
    .bind(role_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let raw_token = format!(
        "inv_{}_{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let expires_at = Utc::now() + Duration::days(7);

    sqlx::query(
        r#"
        INSERT INTO organization_invitations (
            organization_id, member_id, user_id, role_code, token_hash, expires_at
        )
        VALUES ($1, $2, $3, $4, encode(sha256(convert_to($5, 'UTF8')), 'hex'), $6)
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(member_id)
    .bind(target_user.0)
    .bind(&role_code)
    .bind(&raw_token)
    .bind(expires_at)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::json!({
        "member_id": member_id,
        "user_id": target_user.0,
        "email": target_user.1,
        "role_code": role_code,
        "status": "invited",
    });

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "member.invited",
        "organization_members",
        Some(member_id),
        None,
        Some(payload.clone()),
    )
    .await
    .map_err(ApiError)?;

    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "organization_members",
        member_id,
        "organization_members.invited",
        payload,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    Ok((
        axum::http::StatusCode::CREATED,
        Json(MemberDto {
            id: member_id,
            user_id: target_user.0,
            email: target_user.1,
            display_name: target_user.2,
            status: "invited".into(),
            role_codes: vec![role_code],
            invitation_token: Some(raw_token),
            invitation_expires_at: Some(expires_at),
        }),
    ))
}

#[utoipa::path(
    get,
    path = "/api/v1/farms",
    responses((status = 200, body = [FarmDto])),
    tag = "Tenant & Auth"
)]
pub async fn list_farms<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<FarmDto>>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let farms: Vec<FarmDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, address, latitude, longitude, status, version,
               created_at, created_by, updated_at, updated_by
        FROM farms
        WHERE organization_id = $1
        ORDER BY created_at DESC
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(farms))
}

#[utoipa::path(
    post,
    path = "/api/v1/farms",
    request_body = CreateFarmRequest,
    responses((status = 201, body = FarmDto)),
    tag = "Tenant & Auth"
)]
pub async fn create_farm<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateFarmRequest>,
) -> Result<(axum::http::StatusCode, Json<FarmDto>), ApiError> {
    auth.require(Permission::FarmManage).map_err(ApiError)?;
    if req.code.trim().is_empty() || req.name.trim().is_empty() {
        return Err(ApiError(AppError::Validation(
            "farm code and name must not be empty".into(),
        )));
    }
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    enforce_org_quota(&mut tx, auth.organization_id, QuotaResource::Farms)
        .await
        .map_err(ApiError)?;

    let farm: FarmDto = sqlx::query_as(
        r#"
        INSERT INTO farms (organization_id, code, name, address, latitude, longitude, created_by)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id, organization_id, code, name, address, latitude, longitude, status, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(req.code.trim())
    .bind(req.name.trim())
    .bind(&req.address)
    .bind(req.latitude)
    .bind(req.longitude)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let snapshot = serde_json::to_value(&farm).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "farm.created",
        "farms",
        Some(farm.id),
        None,
        Some(snapshot.clone()),
    )
    .await
    .map_err(ApiError)?;

    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "farms",
        farm.id,
        "farms.created",
        snapshot,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((axum::http::StatusCode::CREATED, Json(farm)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/farms/{id}",
    params(("id" = Uuid, Path, description = "Farm ID")),
    request_body = UpdateFarmRequest,
    responses((status = 200, body = FarmDto)),
    tag = "Tenant & Auth"
)]
pub async fn update_farm<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateFarmRequest>,
) -> Result<Json<FarmDto>, ApiError> {
    auth.require(Permission::FarmManage).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let before: FarmDto = sqlx::query_as(
        r#"
        SELECT id, organization_id, code, name, address, latitude, longitude, status, version,
               created_at, created_by, updated_at, updated_by
        FROM farms WHERE organization_id = $1 AND id = $2 FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after: FarmDto = sqlx::query_as(
        r#"
        UPDATE farms
        SET name = COALESCE($3, name),
            address = COALESCE($4, address),
            latitude = COALESCE($5, latitude),
            longitude = COALESCE($6, longitude),
            status = COALESCE($7, status),
            version = version + 1,
            updated_by = $8
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, code, name, address, latitude, longitude, status, version,
                  created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(id)
    .bind(req.name.as_deref().map(str::trim))
    .bind(&req.address)
    .bind(req.latitude)
    .bind(req.longitude)
    .bind(&req.status)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let after_val = serde_json::to_value(&after).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "farm.updated",
        "farms",
        Some(id),
        Some(serde_json::to_value(&before).unwrap_or_default()),
        Some(after_val.clone()),
    )
    .await
    .map_err(ApiError)?;

    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "farms",
        after.id,
        "farms.updated",
        after_val,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(after))
}

#[utoipa::path(
    get,
    path = "/api/v1/audit-logs",
    responses((status = 200, body = [AuditLogDto])),
    tag = "Tenant & Auth"
)]
pub async fn list_audit_logs<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(q): Query<AuditLogQuery>,
) -> Result<Json<Vec<AuditLogDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let rows = AuditLogger::list_for_org(
        &mut tx,
        auth.organization_id,
        q.entity_type.as_deref(),
        q.entity_id,
        q.limit.unwrap_or(50),
    )
    .await
    .map_err(ApiError)?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows.into_iter().map(AuditLogDto::from).collect()))
}

#[utoipa::path(
    get,
    path = "/api/v1/plans",
    responses((status = 200, body = [PlanDto])),
    tag = "Tenant & Auth"
)]
pub async fn list_plans<S: AppBackendState>(
    State(state): State<S>,
    _user: AuthenticatedUser,
) -> Result<Json<Vec<PlanDto>>, ApiError> {
    let plans: Vec<PlanDto> = sqlx::query_as(
        r#"
        SELECT id, code, name, limits, features, is_active, created_at
        FROM plans
        ORDER BY created_at ASC, code ASC
        "#,
    )
    .fetch_all(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(plans))
}

#[utoipa::path(
    get,
    path = "/api/v1/subscriptions/current",
    responses((status = 200, body = SubscriptionDto)),
    tag = "Tenant & Auth"
)]
pub async fn get_current_subscription<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<SubscriptionDto>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let active: Option<SubscriptionDto> = sqlx::query_as(
        r#"
        SELECT s.id, s.organization_id, s.plan_id, p.code AS plan_code, p.name AS plan_name,
               p.limits, p.features, s.status, s.starts_at, s.ends_at,
               s.external_customer_ref, s.external_subscription_ref, s.created_at, s.updated_at
        FROM subscriptions s
        JOIN plans p ON p.id = s.plan_id
        WHERE s.organization_id = $1
          AND s.status IN ('active', 'trialing')
          AND (s.ends_at IS NULL OR s.ends_at > now())
        ORDER BY s.starts_at DESC, s.created_at DESC
        LIMIT 1
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    if let Some(sub) = active {
        tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
        return Ok(Json(sub));
    }

    let free_plan: Option<PlanDto> = sqlx::query_as(
        "SELECT id, code, name, limits, features, is_active, created_at FROM plans WHERE code = 'FREE' LIMIT 1",
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(plan) = free_plan else {
        return Err(ApiError(AppError::NotFound(
            "no active subscription or default FREE plan configured".into(),
        )));
    };

    Ok(Json(SubscriptionDto {
        id: Uuid::nil(),
        organization_id: auth.organization_id.0,
        plan_id: plan.id,
        plan_code: plan.code,
        plan_name: plan.name,
        limits: plan.limits,
        features: plan.features,
        status: "active".into(),
        starts_at: plan.created_at,
        ends_at: None,
        external_customer_ref: None,
        external_subscription_ref: None,
        created_at: plan.created_at,
        updated_at: plan.created_at,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/plans",
    request_body = UpsertPlanRequest,
    responses((status = 200, body = PlanDto), (status = 403, body = ErrorEnvelope)),
    tag = "Platform Admin"
)]
pub async fn admin_upsert_plan<S: AppBackendState>(
    State(state): State<S>,
    _admin: PlatformAdmin,
    Json(req): Json<UpsertPlanRequest>,
) -> Result<Json<PlanDto>, ApiError> {
    let code = req.code.trim().to_uppercase();
    let name = req.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError(AppError::Validation(
            "plan code and name must not be empty".into(),
        )));
    }
    if !req.limits.is_object() || !req.features.is_object() {
        return Err(ApiError(AppError::Validation(
            "limits and features must be JSON objects".into(),
        )));
    }

    let plan: PlanDto = sqlx::query_as(
        r#"
        INSERT INTO plans (code, name, limits, features, is_active)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (code) DO UPDATE
        SET name = EXCLUDED.name,
            limits = EXCLUDED.limits,
            features = EXCLUDED.features,
            is_active = EXCLUDED.is_active
        RETURNING id, code, name, limits, features, is_active, created_at
        "#,
    )
    .bind(code)
    .bind(name)
    .bind(&req.limits)
    .bind(&req.features)
    .bind(req.is_active.unwrap_or(true))
    .fetch_one(state.pool())
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    Ok(Json(plan))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/subscriptions",
    responses((status = 200, body = [SubscriptionDto]), (status = 403, body = ErrorEnvelope)),
    tag = "Platform Admin"
)]
pub async fn admin_list_subscriptions<S: AppBackendState>(
    State(state): State<S>,
    admin: PlatformAdmin,
    Query(q): Query<SubscriptionQuery>,
) -> Result<Json<Vec<SubscriptionDto>>, ApiError> {
    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_user(&mut *tx, admin.user_id)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let rows: Vec<SubscriptionDto> = sqlx::query_as(
        r#"
        SELECT s.id, s.organization_id, s.plan_id, p.code AS plan_code, p.name AS plan_name,
               p.limits, p.features, s.status, s.starts_at, s.ends_at,
               s.external_customer_ref, s.external_subscription_ref, s.created_at, s.updated_at
        FROM subscriptions s
        JOIN plans p ON p.id = s.plan_id
        WHERE ($1::uuid IS NULL OR s.organization_id = $1)
        ORDER BY s.created_at DESC
        "#,
    )
    .bind(q.organization_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/organizations/{id}/subscription",
    params(("id" = Uuid, Path, description = "Organization ID")),
    request_body = AssignSubscriptionRequest,
    responses((status = 200, body = SubscriptionDto), (status = 403, body = ErrorEnvelope)),
    tag = "Platform Admin"
)]
pub async fn admin_assign_subscription<S: AppBackendState>(
    State(state): State<S>,
    admin: PlatformAdmin,
    Path(org_id): Path<Uuid>,
    Json(req): Json<AssignSubscriptionRequest>,
) -> Result<Json<SubscriptionDto>, ApiError> {
    let plan_code = req.plan_code.trim().to_uppercase();
    let status = req
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("active")
        .to_string();
    if !matches!(
        status.as_str(),
        "trialing" | "active" | "past_due" | "cancelled" | "expired"
    ) {
        return Err(ApiError(AppError::Validation(
            "subscription status must be one of trialing, active, past_due, cancelled, expired"
                .into(),
        )));
    }
    let starts_at = Utc::now();
    if let Some(ends_at) = req.ends_at {
        if ends_at <= starts_at {
            return Err(ApiError(AppError::Validation(
                "ends_at must be in the future".into(),
            )));
        }
    }

    let mut tx = state
        .pool()
        .begin()
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_user(&mut *tx, admin.user_id)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;
    with_organization(&mut *tx, OrganizationId(org_id))
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let org_exists: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM organizations WHERE id = $1 FOR UPDATE")
            .bind(org_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| ApiError(map_sqlx_err(e)))?;
    if org_exists.is_none() {
        return Err(ApiError(AppError::NotFound(
            "organization not found".into(),
        )));
    }

    let plan: Option<PlanDto> = sqlx::query_as(
        "SELECT id, code, name, limits, features, is_active, created_at FROM plans WHERE code = $1 AND is_active = true",
    )
    .bind(&plan_code)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let Some(plan) = plan else {
        return Err(ApiError(AppError::NotFound(format!(
            "active plan '{plan_code}' not found"
        ))));
    };

    sqlx::query(
        r#"
        UPDATE subscriptions
        SET status = 'cancelled',
            ends_at = COALESCE(ends_at, GREATEST(now(), starts_at + interval '1 millisecond')),
            updated_by = $2
        WHERE organization_id = $1 AND status IN ('active', 'trialing')
        "#,
    )
    .bind(org_id)
    .bind(admin.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let sub_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO subscriptions (
            organization_id, plan_id, status, starts_at, ends_at,
            external_customer_ref, external_subscription_ref, created_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id
        "#,
    )
    .bind(org_id)
    .bind(plan.id)
    .bind(&status)
    .bind(starts_at)
    .bind(req.ends_at)
    .bind(&req.external_customer_ref)
    .bind(&req.external_subscription_ref)
    .bind(admin.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let dto = sqlx::query_as::<_, SubscriptionDto>(
        r#"
        SELECT s.id, s.organization_id, s.plan_id, p.code AS plan_code, p.name AS plan_name,
               p.limits, p.features, s.status, s.starts_at, s.ends_at,
               s.external_customer_ref, s.external_subscription_ref, s.created_at, s.updated_at
        FROM subscriptions s
        JOIN plans p ON p.id = s.plan_id
        WHERE s.organization_id = $1 AND s.id = $2
        "#,
    )
    .bind(org_id)
    .bind(sub_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let snapshot = serde_json::to_value(&dto).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        OrganizationId(org_id),
        Some(admin.user_id),
        "subscription.assigned",
        "subscriptions",
        Some(dto.id),
        None,
        Some(snapshot),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(dto))
}

pub mod sync_applier;
pub use sync_applier::apply_sync;

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route("/api/v1/auth/register", post(register::<S>))
        .route("/api/v1/auth/login", post(login::<S>))
        .route("/api/v1/auth/logout", post(logout::<S>))
        .route("/api/v1/auth/refresh", post(refresh_token::<S>))
        .route("/api/v1/auth/accept-invite", post(accept_invite::<S>))
        .route(
            "/api/v1/organizations",
            get(list_organizations::<S>).post(create_organization::<S>),
        )
        .route(
            "/api/v1/organizations/{id}/members",
            get(list_members::<S>).post(add_member::<S>),
        )
        .route("/api/v1/farms", get(list_farms::<S>).post(create_farm::<S>))
        .route("/api/v1/farms/{id}", patch(update_farm::<S>))
        .route("/api/v1/audit-logs", get(list_audit_logs::<S>))
        .route("/api/v1/plans", get(list_plans::<S>))
        .route(
            "/api/v1/subscriptions/current",
            get(get_current_subscription::<S>),
        )
        .route("/api/v1/admin/plans", post(admin_upsert_plan::<S>))
        .route(
            "/api/v1/admin/subscriptions",
            get(admin_list_subscriptions::<S>),
        )
        .route(
            "/api/v1/admin/organizations/{id}/subscription",
            put(admin_assign_subscription::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        register,
        login,
        logout,
        refresh_token,
        accept_invite,
        list_organizations,
        create_organization,
        list_members,
        add_member,
        list_farms,
        create_farm,
        update_farm,
        list_audit_logs,
        list_plans,
        get_current_subscription,
        admin_upsert_plan,
        admin_list_subscriptions,
        admin_assign_subscription
    ),
    components(schemas(
        RegisterRequest,
        LoginRequest,
        LogoutRequest,
        LogoutResponse,
        RefreshTokenRequest,
        AcceptInviteRequest,
        AuthTokenResponse,
        CreateOrganizationRequest,
        OrganizationDto,
        InviteMemberRequest,
        MemberDto,
        PlanDto,
        UpsertPlanRequest,
        SubscriptionDto,
        AssignSubscriptionRequest,
        CreateFarmRequest,
        UpdateFarmRequest,
        FarmDto,
        AuditLogDto
    ))
)]
pub struct TenantApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_argon2id_hash_and_verify_roundtrip() {
        let hash1 = hash_password_sync("RahasiaTernak!2026").unwrap();
        let hash2 = hash_password_sync("RahasiaTernak!2026").unwrap();

        assert!(hash1.starts_with("$argon2id$"));
        assert_ne!(hash1, hash2, "random salt should produce unique hashes");
        assert!(verify_password_sync("RahasiaTernak!2026", &hash1));
        assert!(verify_password_sync("RahasiaTernak!2026", &hash2));
        assert!(!verify_password_sync("SalahPassword!2026", &hash1));
    }

    #[test]
    fn test_legacy_placeholder_and_malformed_hashes_rejected() {
        assert!(!verify_password_sync(
            "secret123",
            "plain_placeholder:secret123"
        ));
        assert!(!verify_password_sync("secret123", ""));
        assert!(!verify_password_sync("secret123", "not-a-valid-phc-hash"));
    }
}
