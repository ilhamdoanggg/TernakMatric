use axum::extract::{Path, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use bytes::Bytes;
use chrono::{DateTime, Utc};
use infra_auth::{ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::{map_sqlx_err, AuditLogger, OutboxWriter};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::AppError;
use std::path::PathBuf;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct AttachmentDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub file_name: String,
    pub content_type: String,
    pub byte_size: i64,
    pub storage_driver: String,
    pub storage_key: String,
    pub external_url: Option<String>,
    pub checksum_sha256: Option<String>,
    pub notes: Option<String>,
    pub created_at: DateTime<Utc>,
    pub created_by: Option<Uuid>,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<Uuid>,
}

#[derive(Debug, Deserialize)]
pub struct AttachmentQuery {
    pub entity_type: Option<String>,
    pub entity_id: Option<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateAttachmentRequest {
    pub entity_type: String,
    pub entity_id: Uuid,
    pub file_name: String,
    pub content_type: Option<String>,
    /// `"local"` (default) or `"external"`.
    pub storage_driver: Option<String>,
    pub external_url: Option<String>,
    pub storage_key: Option<String>,
    /// Base64 binary payload when `storage_driver = "local"`.
    pub content_base64: Option<String>,
    pub byte_size: Option<i64>,
    pub checksum_sha256: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct UploadAttachmentContentRequest {
    pub content_type: Option<String>,
    pub content_base64: String,
    pub checksum_sha256: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct DeleteAttachmentResponse {
    pub deleted_id: Uuid,
}

fn resolve_storage_root() -> PathBuf {
    std::env::var("ATTACHMENT_STORAGE_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("data/attachments"))
}

fn sanitize_file_name(raw: &str) -> Result<String, AppError> {
    let base = raw.trim().rsplit(['/', '\\']).next().unwrap_or("").trim();
    if base.is_empty() || base == "." || base == ".." || base.len() > 240 {
        return Err(AppError::Validation("invalid attachment file_name".into()));
    }
    Ok(base.to_string())
}

fn normalize_entity_type(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 80 {
        return Err(AppError::Validation(
            "entity_type must be between 1 and 80 characters".into(),
        ));
    }
    Ok(trimmed)
}

fn required_permission_for_entity(entity_type: &str) -> Permission {
    if entity_type.starts_with("health")
        || entity_type.starts_with("mortality")
        || entity_type.starts_with("vaccin")
    {
        Permission::HealthWrite
    } else if entity_type.starts_with("finance")
        || entity_type.starts_with("expense")
        || entity_type.starts_with("sale")
        || entity_type.starts_with("purchase_order")
        || entity_type.starts_with("harvest_listing")
        || entity_type.starts_with("offtake")
    {
        Permission::FinanceWrite
    } else if entity_type.starts_with("feed")
        || entity_type.starts_with("warehouse")
        || entity_type.starts_with("inventory")
    {
        Permission::FeedingWrite
    } else if entity_type.starts_with("env") {
        Permission::EnvironmentWrite
    } else if entity_type.starts_with("farm")
        || entity_type.starts_with("enclosure")
        || entity_type.starts_with("unit")
    {
        Permission::FarmManage
    } else if entity_type.starts_with("org")
        || entity_type.starts_with("supplier")
        || entity_type.starts_with("buyer")
    {
        Permission::OrgManage
    } else {
        Permission::ProductionWrite
    }
}

fn decode_and_hash_base64(
    encoded: &str,
    expected_sha256: Option<&str>,
) -> Result<(Vec<u8>, String), AppError> {
    let clean = encoded.trim();
    let bytes = STANDARD
        .decode(clean)
        .map_err(|e| AppError::Validation(format!("invalid base64 attachment payload: {e}")))?;
    if bytes.is_empty() {
        return Err(AppError::Validation(
            "attachment binary payload cannot be empty".into(),
        ));
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(AppError::Validation(format!(
            "attachment payload exceeds max limit ({MAX_ATTACHMENT_BYTES} bytes)"
        )));
    }
    let computed_sha = hex::encode(Sha256::digest(&bytes));
    if let Some(expected) = expected_sha256.map(str::trim).filter(|s| !s.is_empty()) {
        if !computed_sha.eq_ignore_ascii_case(expected) {
            return Err(AppError::Validation(
                "attachment checksum_sha256 mismatch".into(),
            ));
        }
    }
    Ok((bytes, computed_sha))
}

fn local_disk_path(org_id: Uuid, attachment_id: Uuid) -> PathBuf {
    resolve_storage_root()
        .join(org_id.to_string())
        .join(attachment_id.to_string())
}

async fn write_local_file(org_id: Uuid, attachment_id: Uuid, bytes: &[u8]) -> Result<(), AppError> {
    let path = local_disk_path(org_id, attachment_id);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| AppError::Internal(format!("failed to create attachment dir: {e}")))?;
    }
    tokio::fs::write(&path, bytes)
        .await
        .map_err(|e| AppError::Internal(format!("failed to write attachment file: {e}")))?;
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/v1/attachments",
    params(
        ("entity_type" = Option<String>, Query, description = "Filter by entity_type"),
        ("entity_id" = Option<Uuid>, Query, description = "Filter by entity_id"),
        ("limit" = Option<i64>, Query, description = "Max rows (1..200)")
    ),
    responses((status = 200, body = [AttachmentDto])),
    tag = "Attachments"
)]
pub async fn list_attachments<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<AttachmentQuery>,
) -> Result<Json<Vec<AttachmentDto>>, ApiError> {
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let entity_type = query
        .entity_type
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase());

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let rows: Vec<AttachmentDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, entity_type, entity_id, file_name, content_type,
               byte_size, storage_driver, storage_key, external_url, checksum_sha256,
               notes, created_at, created_by, updated_at, updated_by
        FROM attachments
        WHERE organization_id = $1
          AND ($2::text IS NULL OR entity_type = $2)
          AND ($3::uuid IS NULL OR entity_id = $3)
        ORDER BY created_at DESC
        LIMIT $4
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(entity_type)
    .bind(query.entity_id)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

#[utoipa::path(
    post,
    path = "/api/v1/attachments",
    request_body = CreateAttachmentRequest,
    responses(
        (status = 201, body = AttachmentDto),
        (status = 400, body = ErrorEnvelope),
        (status = 403, body = ErrorEnvelope)
    ),
    tag = "Attachments"
)]
pub async fn create_attachment<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Json(req): Json<CreateAttachmentRequest>,
) -> Result<(StatusCode, Json<AttachmentDto>), ApiError> {
    let entity_type = normalize_entity_type(&req.entity_type).map_err(ApiError)?;
    auth.require(required_permission_for_entity(&entity_type))
        .map_err(ApiError)?;

    let file_name = sanitize_file_name(&req.file_name).map_err(ApiError)?;
    let content_type = req
        .content_type
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("application/octet-stream")
        .to_string();

    let driver = req
        .storage_driver
        .as_deref()
        .unwrap_or("local")
        .trim()
        .to_ascii_lowercase();
    if driver != "local" && driver != "external" {
        return Err(ApiError(AppError::Validation(
            "storage_driver must be 'local' or 'external'".into(),
        )));
    }

    let attachment_id = Uuid::new_v4();
    let (byte_size, storage_key, external_url, checksum_sha256, local_bytes) = if driver == "local"
    {
        let (bytes, sha) = match req.content_base64.as_deref() {
            Some(b64) if !b64.trim().is_empty() => {
                let (b, s) = decode_and_hash_base64(b64, req.checksum_sha256.as_deref())
                    .map_err(ApiError)?;
                (Some(b), Some(s))
            }
            _ => (None, req.checksum_sha256.clone()),
        };
        let sz = match &bytes {
            Some(b) => i64::try_from(b.len()).unwrap_or(0),
            None => req.byte_size.unwrap_or(0).max(0),
        };
        let key = format!("{}/{}", auth.organization_id.0, attachment_id);
        (sz, key, None, checksum_sha256_opt(sha), bytes)
    } else {
        let url = req
            .external_url
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .ok_or_else(|| {
                ApiError(AppError::Validation(
                    "external_url starting with http:// or https:// is required for external storage_driver"
                        .into(),
                ))
            })?
            .to_string();
        let sz = req.byte_size.unwrap_or(0);
        if sz < 0 {
            return Err(ApiError(AppError::Validation(
                "byte_size must be >= 0".into(),
            )));
        }
        let key = req
            .storage_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("external/{}/{}", auth.organization_id.0, attachment_id));
        (sz, key, Some(url), req.checksum_sha256.clone(), None)
    };

    if let Some(ref bytes) = local_bytes {
        write_local_file(auth.organization_id.0, attachment_id, bytes)
            .await
            .map_err(ApiError)?;
    }

    let mut tx = match auth.context().begin_tx(state.pool()).await {
        Ok(tx) => tx,
        Err(err) => {
            if local_bytes.is_some() {
                let _ =
                    tokio::fs::remove_file(local_disk_path(auth.organization_id.0, attachment_id))
                        .await;
            }
            return Err(ApiError(err));
        }
    };

    let inserted = sqlx::query_as::<_, AttachmentDto>(
        r#"
        INSERT INTO attachments (
            id, organization_id, entity_type, entity_id, file_name, content_type,
            byte_size, storage_driver, storage_key, external_url, checksum_sha256,
            notes, created_by, updated_by
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $13)
        RETURNING id, organization_id, entity_type, entity_id, file_name, content_type,
                  byte_size, storage_driver, storage_key, external_url, checksum_sha256,
                  notes, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(attachment_id)
    .bind(auth.organization_id.0)
    .bind(&entity_type)
    .bind(req.entity_id)
    .bind(&file_name)
    .bind(&content_type)
    .bind(byte_size)
    .bind(&driver)
    .bind(&storage_key)
    .bind(&external_url)
    .bind(&checksum_sha256)
    .bind(req.notes.as_deref().map(str::trim))
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await;

    let row = match inserted {
        Ok(r) => r,
        Err(err) => {
            if local_bytes.is_some() {
                let _ =
                    tokio::fs::remove_file(local_disk_path(auth.organization_id.0, attachment_id))
                        .await;
            }
            return Err(ApiError(map_sqlx_err(err)));
        }
    };

    let payload = serde_json::to_value(&row).unwrap_or_default();
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "attachments",
        row.id,
        "attachments.created",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "attachment.created",
        "attachments",
        Some(row.id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok((StatusCode::CREATED, Json(row)))
}

fn checksum_sha256_opt(sha: Option<String>) -> Option<String> {
    sha.map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
}

#[utoipa::path(
    put,
    path = "/api/v1/attachments/{id}/content",
    params(("id" = Uuid, Path, description = "Attachment ID")),
    request_body = UploadAttachmentContentRequest,
    responses(
        (status = 200, body = AttachmentDto),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Attachments"
)]
pub async fn upload_attachment_content<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(attachment_id): Path<Uuid>,
    Json(req): Json<UploadAttachmentContentRequest>,
) -> Result<Json<AttachmentDto>, ApiError> {
    let (bytes, computed_sha) =
        decode_and_hash_base64(&req.content_base64, req.checksum_sha256.as_deref())
            .map_err(ApiError)?;
    let byte_size = i64::try_from(bytes.len()).unwrap_or(0);

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let existing: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT entity_type, storage_driver
        FROM attachments
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(attachment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((entity_type, driver)) = existing else {
        return Err(ApiError(AppError::NotFound("attachment not found".into())));
    };
    auth.require(required_permission_for_entity(&entity_type))
        .map_err(ApiError)?;

    if driver != "local" {
        return Err(ApiError(AppError::Validation(
            "binary upload is only supported for local storage_driver attachments".into(),
        )));
    }

    write_local_file(auth.organization_id.0, attachment_id, &bytes)
        .await
        .map_err(ApiError)?;

    let updated: AttachmentDto = sqlx::query_as(
        r#"
        UPDATE attachments
        SET content_type = COALESCE($3, content_type),
            byte_size = $4,
            checksum_sha256 = $5,
            updated_at = now(),
            updated_by = $6
        WHERE organization_id = $1 AND id = $2
        RETURNING id, organization_id, entity_type, entity_id, file_name, content_type,
                  byte_size, storage_driver, storage_key, external_url, checksum_sha256,
                  notes, created_at, created_by, updated_at, updated_by
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(attachment_id)
    .bind(
        req.content_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
    )
    .bind(byte_size)
    .bind(&computed_sha)
    .bind(auth.user_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::to_value(&updated).unwrap_or_default();
    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "attachment.content_uploaded",
        "attachments",
        Some(attachment_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(updated))
}

#[utoipa::path(
    get,
    path = "/api/v1/attachments/{id}/content",
    params(("id" = Uuid, Path, description = "Attachment ID")),
    responses(
        (status = 200, description = "Binary file bytes", content_type = "application/octet-stream"),
        (status = 307, description = "Redirect to external attachment URL"),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Attachments"
)]
pub async fn download_attachment_content<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(attachment_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let row: Option<AttachmentDto> = sqlx::query_as(
        r#"
        SELECT id, organization_id, entity_type, entity_id, file_name, content_type,
               byte_size, storage_driver, storage_key, external_url, checksum_sha256,
               notes, created_at, created_by, updated_at, updated_by
        FROM attachments
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(attachment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some(meta) = row else {
        return Err(ApiError(AppError::NotFound("attachment not found".into())));
    };

    if meta.storage_driver == "external" {
        let url = meta
            .external_url
            .ok_or_else(|| ApiError(AppError::NotFound("external URL missing".into())))?;
        return Ok(Redirect::temporary(&url).into_response());
    }

    let path = local_disk_path(auth.organization_id.0, attachment_id);
    let data = tokio::fs::read(&path).await.map_err(|_| {
        ApiError(AppError::NotFound(
            "attachment binary content has not been uploaded yet".into(),
        ))
    })?;

    let ct = HeaderValue::from_str(&meta.content_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let disp = HeaderValue::from_str(&format!(
        "inline; filename=\"{}\"",
        meta.file_name.replace('"', "_")
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("inline"));

    Ok((
        StatusCode::OK,
        [(CONTENT_TYPE, ct), (CONTENT_DISPOSITION, disp)],
        Bytes::from(data),
    )
        .into_response())
}

#[utoipa::path(
    delete,
    path = "/api/v1/attachments/{id}",
    params(("id" = Uuid, Path, description = "Attachment ID")),
    responses(
        (status = 200, body = DeleteAttachmentResponse),
        (status = 403, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Attachments"
)]
pub async fn delete_attachment<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(attachment_id): Path<Uuid>,
) -> Result<Json<DeleteAttachmentResponse>, ApiError> {
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let existing: Option<(String, String)> = sqlx::query_as(
        r#"
        SELECT entity_type, storage_driver
        FROM attachments
        WHERE organization_id = $1 AND id = $2
        FOR UPDATE
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(attachment_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let Some((entity_type, driver)) = existing else {
        return Err(ApiError(AppError::NotFound("attachment not found".into())));
    };
    auth.require(required_permission_for_entity(&entity_type))
        .map_err(ApiError)?;

    sqlx::query("DELETE FROM attachments WHERE organization_id = $1 AND id = $2")
        .bind(auth.organization_id.0)
        .bind(attachment_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let payload = serde_json::json!({
        "deleted_id": attachment_id,
        "entity_type": entity_type,
        "storage_driver": driver,
    });
    OutboxWriter::append(
        &mut tx,
        auth.organization_id,
        "attachments",
        attachment_id,
        "attachments.deleted",
        payload.clone(),
    )
    .await
    .map_err(ApiError)?;

    AuditLogger::record(
        &mut tx,
        auth.organization_id,
        Some(auth.user_id),
        "attachment.deleted",
        "attachments",
        Some(attachment_id),
        None,
        Some(payload),
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    if driver == "local" {
        let _ =
            tokio::fs::remove_file(local_disk_path(auth.organization_id.0, attachment_id)).await;
    }

    Ok(Json(DeleteAttachmentResponse {
        deleted_id: attachment_id,
    }))
}

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/attachments",
            get(list_attachments::<S>).post(create_attachment::<S>),
        )
        .route("/api/v1/attachments/{id}", delete(delete_attachment::<S>))
        .route(
            "/api/v1/attachments/{id}/content",
            get(download_attachment_content::<S>).put(upload_attachment_content::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        list_attachments,
        create_attachment,
        upload_attachment_content,
        download_attachment_content,
        delete_attachment,
    ),
    components(schemas(
        AttachmentDto,
        CreateAttachmentRequest,
        UploadAttachmentContentRequest,
        DeleteAttachmentResponse,
    ))
)]
pub struct AttachmentsApi;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_file_name_and_base64_sha256() {
        assert_eq!(
            sanitize_file_name("../photos/kolam1.jpg").unwrap(),
            "kolam1.jpg"
        );
        assert!(sanitize_file_name("..").is_err());
        assert!(sanitize_file_name("   ").is_err());

        let sample = STANDARD.encode(b"ternakmatric-attachment");
        let (bytes, sha) = decode_and_hash_base64(&sample, None).unwrap();
        assert_eq!(bytes, b"ternakmatric-attachment");
        assert!(decode_and_hash_base64(&sample, Some(&sha)).is_ok());
        assert!(decode_and_hash_base64(&sample, Some("deadbeef")).is_err());
    }
}
