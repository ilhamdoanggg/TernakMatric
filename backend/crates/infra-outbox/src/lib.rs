use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_kernel::{AppError, OrganizationId};
use sqlx::PgConnection;
use uuid::Uuid;

fn map_outbox_sqlx_err(err: sqlx::Error) -> AppError {
    if let Some(db_err) = err.as_database_error() {
        let code = db_err.code().map(|c| c.to_string()).unwrap_or_default();
        return match code.as_str() {
            "23505" => AppError::Conflict(db_err.message().to_string()),
            "23503" | "23514" => AppError::Validation(db_err.message().to_string()),
            _ => AppError::Database(db_err.message().to_string()),
        };
    }
    match err {
        sqlx::Error::RowNotFound => AppError::NotFound("record not found".into()),
        other => AppError::Database(other.to_string()),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct OutboxEventRow {
    pub id: i64,
    pub organization_id: Uuid,
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub event_type: String,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
}

pub struct OutboxWriter;

impl OutboxWriter {
    pub async fn append(
        conn: &mut PgConnection,
        organization_id: OrganizationId,
        aggregate_type: &str,
        aggregate_id: Uuid,
        event_type: &str,
        payload: Value,
    ) -> Result<i64, AppError> {
        let id: i64 = sqlx::query_scalar(
            r#"
            INSERT INTO outbox_events (organization_id, aggregate_type, aggregate_id, event_type, payload)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING id
            "#,
        )
        .bind(organization_id.0)
        .bind(aggregate_type)
        .bind(aggregate_id)
        .bind(event_type)
        .bind(payload)
        .fetch_one(conn)
        .await
        .map_err(map_outbox_sqlx_err)?;
        Ok(id)
    }

    /// Inserts an outbox event with a per-organization deduplication key, returning `Some(id)`
    /// if inserted or `None` if an identical `dedup_key` already exists for the organization.
    pub async fn append_dedup(
        conn: &mut PgConnection,
        organization_id: OrganizationId,
        aggregate_type: &str,
        aggregate_id: Uuid,
        event_type: &str,
        payload: Value,
        dedup_key: &str,
    ) -> Result<Option<i64>, AppError> {
        let id: Option<i64> = sqlx::query_scalar(
            r#"
            INSERT INTO outbox_events (
                organization_id, aggregate_type, aggregate_id, event_type, payload, dedup_key
            )
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (organization_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING
            RETURNING id
            "#,
        )
        .bind(organization_id.0)
        .bind(aggregate_type)
        .bind(aggregate_id)
        .bind(event_type)
        .bind(payload)
        .bind(dedup_key)
        .fetch_optional(conn)
        .await
        .map_err(map_outbox_sqlx_err)?;
        Ok(id)
    }
}
