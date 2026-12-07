use axum::extract::{Path, Query, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use infra_auth::{ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{map_sqlx_err, AuditLogger, OutboxWriter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::AppError;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

const VALID_CHANNELS: &[&str] = &["in_app", "webhook", "email", "push", "whatsapp"];
const VALID_SEVERITIES: &[&str] = &["info", "warning", "critical"];

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct NotificationDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub outbox_event_id: i64,
    pub channel: String,
    pub severity: String,
    pub event_type: String,
    pub title: String,
    pub message: String,
    pub payload: Value,
    pub status: String,
    pub target_address: Option<String>,
    pub delivered_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct NotificationsQuery {
    pub channel: Option<String>,
    pub severity: Option<String>,
    pub unread_only: Option<bool>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct NotificationListResponse {
    pub items: Vec<NotificationDto>,
    pub unread_count: i64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MarkNotificationReadResponse {
    pub id: Uuid,
    pub read_at: DateTime<Utc>,
}

#[derive(Debug, Default, Serialize, Deserialize, ToSchema)]
pub struct MarkAllNotificationsReadRequest {
    pub channel: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct MarkAllNotificationsReadResponse {
    pub marked_count: i64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct NotificationPreferenceDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub user_id: Option<Uuid>,
    pub channel: String,
    pub destination: Option<String>,
    pub enabled: bool,
    pub min_severity: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UpsertNotificationPreferenceRequest {
    pub channel: String,
    pub destination: Option<String>,
    pub enabled: bool,
    pub min_severity: Option<String>,
    /// `"user"` (default, per current user) or `"organization"` (org-wide default, requires `org.manage`).
    pub scope: Option<String>,
}

fn normalize_channel(raw: &str) -> Result<String, AppError> {
    let ch = raw.trim().to_ascii_lowercase();
    if VALID_CHANNELS.contains(&ch.as_str()) {
        Ok(ch)
    } else {
        Err(AppError::Validation(format!(
            "unsupported notification channel '{raw}'"
        )))
    }
}

fn normalize_severity(raw: &str) -> Result<String, AppError> {
    let sev = raw.trim().to_ascii_lowercase();
    if VALID_SEVERITIES.contains(&sev.as_str()) {
        Ok(sev)
    } else {
        Err(AppError::Validation(format!(
            "unsupported notification severity '{raw}'"
        )))
    }
}

fn validate_preference_destination(
    channel: &str,
    enabled: bool,
    destination: Option<&str>,
) -> Result<Option<String>, AppError> {
    let clean = destination
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    if enabled && matches!(channel, "email" | "push" | "whatsapp") && clean.is_none() {
        return Err(AppError::Validation(format!(
            "destination is required when enabling channel '{channel}'"
        )));
    }

    if let Some(ref dest) = clean {
        match channel {
            "email" if !dest.contains('@') || dest.len() < 5 => {
                return Err(AppError::Validation(
                    "email destination must be a valid email address".into(),
                ));
            }
            "webhook" if !dest.starts_with("http://") && !dest.starts_with("https://") => {
                return Err(AppError::Validation(
                    "webhook destination must start with http:// or https://".into(),
                ));
            }
            "whatsapp" if dest.chars().filter(|c| c.is_ascii_digit()).count() < 7 => {
                return Err(AppError::Validation(
                    "whatsapp destination must be a valid phone number".into(),
                ));
            }
            _ => {}
        }
    }

    Ok(clean)
}

#[utoipa::path(
    get,
    path = "/api/v1/notifications",
    params(
        ("channel" = Option<String>, Query, description = "Filter by channel (in_app, webhook, email, push, whatsapp)"),
        ("severity" = Option<String>, Query, description = "Filter by severity (info, warning, critical)"),
        ("unread_only" = Option<bool>, Query, description = "Only return unread notifications"),
        ("limit" = Option<i64>, Query, description = "Max rows (1..200)")
    ),
    responses((status = 200, body = NotificationListResponse)),
    tag = "Notifications"
)]
pub async fn list_notifications<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<NotificationsQuery>,
) -> Result<Json<NotificationListResponse>, ApiError> {
    if let Some(ref ch) = query.channel {
        let ch_norm = ch.trim().to_ascii_lowercase();
        if !VALID_CHANNELS.contains(&ch_norm.as_str()) && ch_norm != "log" {
            return Err(ApiError(AppError::Validation(format!(
                "unsupported notification channel '{ch}'"
            ))));
        }
    }
    if let Some(ref sev) = query.severity {
        normalize_severity(sev).map_err(ApiError)?;
    }

    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let unread_only = query.unread_only.unwrap_or(false);
    let ch_filter = query
        .channel
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());
    let sev_filter = query
        .severity
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let items: Vec<NotificationDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, outbox_event_id, channel, severity,
               event_type, title, message, payload, status,
               target_address, delivered_at, last_error, read_at, created_at
        FROM notifications
        WHERE organization_id = $1
          AND ($2::text IS NULL OR channel = $2)
          AND ($3::text IS NULL OR severity = $3)
          AND ($4::boolean = false OR read_at IS NULL)
        ORDER BY created_at DESC
        LIMIT $5
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(ch_filter)
    .bind(sev_filter)
    .bind(unread_only)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let unread_count: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM notifications
        WHERE organization_id = $1
          AND channel = 'in_app'
          AND read_at IS NULL
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(NotificationListResponse {
        items,
        unread_count,
    }))
}

#[utoipa::path(
    patch,
    path = "/api/v1/notifications/{id}/read",
    params(("id" = Uuid, Path, description = "Notification ID")),
    responses(
        (status = 200, body = MarkNotificationReadResponse),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Notifications"
)]
pub async fn mark_notification_read<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(notification_id): Path<Uuid>,
) -> Result<Json<MarkNotificationReadResponse>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let row: Option<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        r#"
        UPDATE notifications
        SET read_at = COALESCE(read_at, now()),
            updated_at = now(),
            updated_by = $3
        WHERE organization_id = $1 AND id = $2
        RETURNING id, read_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(notification_id)
    .bind(auth.user_id.0)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((id, read_at)) = row else {
        return Err(ApiError(AppError::NotFound(
            "notification not found".into(),
        )));
    };

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(MarkNotificationReadResponse { id, read_at }))
}

#[utoipa::path(
    post,
    path = "/api/v1/notifications/read-all",
    request_body = MarkAllNotificationsReadRequest,
    responses((status = 200, body = MarkAllNotificationsReadResponse)),
    tag = "Notifications"
)]
pub async fn mark_all_notifications_read<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<MarkAllNotificationsReadRequest>,
) -> Result<Json<MarkAllNotificationsReadResponse>, ApiError> {
    let channel = match req.channel.as_deref() {
        Some(ch) => Some(normalize_channel(ch).map_err(ApiError)?),
        None => None,
    };

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let result = sqlx::query(
        r#"
        UPDATE notifications
        SET read_at = now(),
            updated_at = now(),
            updated_by = $3
        WHERE organization_id = $1
          AND read_at IS NULL
          AND ($2::text IS NULL OR channel = $2)
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(&channel)
    .bind(auth.user_id.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let marked_count = i64::try_from(result.rows_affected()).unwrap_or(i64::MAX);

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "notifications.marked_all_read",
        "notifications",
        None,
        None,
        Some(serde_json::json!({
            "channel": channel,
            "marked_count": marked_count,
        })),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(MarkAllNotificationsReadResponse { marked_count }))
}

#[utoipa::path(
    get,
    path = "/api/v1/notifications/preferences",
    responses((status = 200, body = [NotificationPreferenceDto])),
    tag = "Notifications"
)]
pub async fn list_notification_preferences<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<Vec<NotificationPreferenceDto>>, ApiError> {
    let can_manage_org = auth.require(Permission::OrgManage).is_ok();
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let rows: Vec<NotificationPreferenceDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, user_id, channel, destination, enabled,
               min_severity, created_at, updated_at
        FROM notification_preferences
        WHERE organization_id = $1
          AND ($2::boolean = true OR user_id IS NULL OR user_id = $3)
        ORDER BY user_id NULLS FIRST, channel ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(can_manage_org)
    .bind(auth.user_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    put,
    path = "/api/v1/notifications/preferences",
    request_body = UpsertNotificationPreferenceRequest,
    responses(
        (status = 200, body = NotificationPreferenceDto),
        (status = 400, body = ErrorEnvelope),
        (status = 403, body = ErrorEnvelope)
    ),
    tag = "Notifications"
)]
pub async fn upsert_notification_preference<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<UpsertNotificationPreferenceRequest>,
) -> Result<Json<NotificationPreferenceDto>, ApiError> {
    let channel = normalize_channel(&req.channel).map_err(ApiError)?;
    let min_severity = match req.min_severity.as_deref() {
        Some(s) => normalize_severity(s).map_err(ApiError)?,
        None => "info".to_string(),
    };
    let clean_dest =
        validate_preference_destination(&channel, req.enabled, req.destination.as_deref())
            .map_err(ApiError)?;

    let scope = req
        .scope
        .as_deref()
        .unwrap_or("user")
        .trim()
        .to_ascii_lowercase();
    let target_user_id = match scope.as_str() {
        "user" => Some(auth.user_id.0),
        "organization" => {
            auth.require(Permission::OrgManage).map_err(ApiError)?;
            None
        }
        other => {
            return Err(ApiError(AppError::Validation(format!(
                "unsupported preference scope '{other}'; expected 'user' or 'organization'"
            ))));
        }
    };

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let row: NotificationPreferenceDto = sqlx::query_as(
        r#"
        INSERT INTO notification_preferences (
            organization_id, user_id, channel, destination, enabled,
            min_severity, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $7)
        ON CONFLICT (organization_id, user_id, channel) DO UPDATE
          SET destination = EXCLUDED.destination,
              enabled = EXCLUDED.enabled,
              min_severity = EXCLUDED.min_severity,
              updated_at = now(),
              updated_by = EXCLUDED.updated_by
        RETURNING id, organization_id, user_id, channel, destination, enabled,
                  min_severity, created_at, updated_at
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(target_user_id)
    .bind(&channel)
    .bind(&clean_dest)
    .bind(req.enabled)
    .bind(&min_severity)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "notification_preferences",
        row.id,
        "notification_preferences.upserted",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "notification_preference.upserted",
        "notification_preferences",
        Some(row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(row))
}

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route("/api/v1/notifications", get(list_notifications::<S>))
        .route(
            "/api/v1/notifications/{id}/read",
            patch(mark_notification_read::<S>),
        )
        .route(
            "/api/v1/notifications/read-all",
            post(mark_all_notifications_read::<S>),
        )
        .route(
            "/api/v1/notifications/preferences",
            get(list_notification_preferences::<S>).put(upsert_notification_preference::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_notifications,
        mark_notification_read,
        mark_all_notifications_read,
        list_notification_preferences,
        upsert_notification_preference,
    ),
    components(schemas(
        NotificationDto,
        NotificationListResponse,
        MarkNotificationReadResponse,
        MarkAllNotificationsReadRequest,
        MarkAllNotificationsReadResponse,
        NotificationPreferenceDto,
        UpsertNotificationPreferenceRequest,
    ))
)]
pub struct NotificationsApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_channel_and_destination_validation() {
        assert_eq!(normalize_channel("WhatsApp").unwrap(), "whatsapp");
        assert!(normalize_channel("sms").is_err());
        assert_eq!(normalize_severity("Critical").unwrap(), "critical");
        assert!(normalize_severity("urgent").is_err());

        assert!(validate_preference_destination("email", true, None).is_err());
        assert!(validate_preference_destination("email", true, Some("bad-email")).is_err());
        assert_eq!(
            validate_preference_destination("email", true, Some(" ops@farm.id ")).unwrap(),
            Some("ops@farm.id".to_string())
        );
        assert!(validate_preference_destination("webhook", true, Some("ftp://bad")).is_err());
        assert!(validate_preference_destination("whatsapp", true, Some("123")).is_err());
        assert!(validate_preference_destination("whatsapp", true, Some("+628123456789")).is_ok());
    }
}
