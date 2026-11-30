use chrono::{DateTime, Utc};
use infra_db::with_organization;
use serde_json::Value;
use shared_kernel::OrganizationId;
use sqlx::{PgConnection, PgPool};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

#[derive(Debug, Default, Clone, Copy)]
pub struct OutboxDispatchReport {
    pub published: usize,
    pub notifications_created: usize,
    pub failed: usize,
}

#[derive(Debug, Clone, Default)]
pub struct OutboxChannelsConfig {
    pub webhook_url: Option<String>,
    pub email_webhook_url: Option<String>,
    pub push_webhook_url: Option<String>,
    pub whatsapp_webhook_url: Option<String>,
}

#[derive(sqlx::FromRow)]
struct UnpublishedOutboxRow {
    id: i64,
    aggregate_type: String,
    aggregate_id: Uuid,
    event_type: String,
    payload: Value,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct NotificationPrefRow {
    channel: String,
    destination: Option<String>,
    min_severity: String,
}

fn severity_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "critical" => 3,
        "warning" => 2,
        _ => 1,
    }
}

fn severity_meets(actual: &str, minimum: &str) -> bool {
    severity_rank(actual) >= severity_rank(minimum)
}

pub async fn run_outbox_dispatcher(
    pool: &PgPool,
    cfg: &OutboxChannelsConfig,
) -> Result<OutboxDispatchReport, sqlx::Error> {
    let org_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM organizations WHERE status = 'active'")
            .fetch_all(pool)
            .await?;

    let mut report = OutboxDispatchReport::default();

    for org_id in org_ids {
        let mut tx = pool.begin().await?;
        let org = OrganizationId(org_id);
        with_organization(&mut *tx, org).await?;

        let prefs: Vec<NotificationPrefRow> = sqlx::query_as(
            r#"
            SELECT channel, destination, min_severity
            FROM notification_preferences
            WHERE organization_id = $1 AND enabled = true
            "#,
        )
        .bind(org_id)
        .fetch_all(&mut *tx)
        .await?;

        let events: Vec<UnpublishedOutboxRow> = sqlx::query_as(
            r#"
            SELECT id, aggregate_type, aggregate_id, event_type, payload, created_at
            FROM outbox_events
            WHERE organization_id = $1 AND published_at IS NULL
            ORDER BY id ASC
            LIMIT 100
            FOR UPDATE SKIP LOCKED
            "#,
        )
        .bind(org_id)
        .fetch_all(&mut *tx)
        .await?;

        for ev in events {
            let summary =
                build_notification_summary(&ev.event_type, &ev.aggregate_type, &ev.payload);

            if let Some((ref severity, ref title, ref message)) = summary {
                let in_app_allowed = {
                    let in_app_prefs: Vec<&NotificationPrefRow> =
                        prefs.iter().filter(|p| p.channel == "in_app").collect();
                    in_app_prefs.is_empty()
                        || in_app_prefs
                            .iter()
                            .any(|p| severity_meets(severity, &p.min_severity))
                };

                if in_app_allowed {
                    let inserted: Option<Uuid> = sqlx::query_scalar(
                        r#"
                        INSERT INTO notifications (
                            organization_id, outbox_event_id, channel, severity,
                            event_type, title, message, payload, status, delivered_at
                        )
                        VALUES ($1, $2, 'in_app', $3, $4, $5, $6, $7, 'sent', now())
                        ON CONFLICT (organization_id, outbox_event_id, channel) DO NOTHING
                        RETURNING id
                        "#,
                    )
                    .bind(org_id)
                    .bind(ev.id)
                    .bind(severity)
                    .bind(&ev.event_type)
                    .bind(title)
                    .bind(message)
                    .bind(&ev.payload)
                    .fetch_optional(&mut *tx)
                    .await?;

                    if inserted.is_some() {
                        report.notifications_created += 1;
                    }

                    let notify_payload = serde_json::json!({
                        "organization_id": org_id,
                        "outbox_event_id": ev.id,
                        "event_type": ev.event_type,
                        "severity": severity,
                        "title": title,
                        "message": message,
                    });
                    sqlx::query("SELECT pg_notify('ternakmatric_notifications', $1)")
                        .bind(notify_payload.to_string())
                        .execute(&mut *tx)
                        .await?;
                }

                // Dispatch to email / push / whatsapp notification preferences
                for ch in ["email", "push", "whatsapp"] {
                    let matching: Vec<&NotificationPrefRow> = prefs
                        .iter()
                        .filter(|p| p.channel == ch && severity_meets(severity, &p.min_severity))
                        .collect();
                    if matching.is_empty() {
                        continue;
                    }
                    let gateway_url = match ch {
                        "email" => cfg.email_webhook_url.as_deref(),
                        "push" => cfg.push_webhook_url.as_deref(),
                        "whatsapp" => cfg.whatsapp_webhook_url.as_deref(),
                        _ => None,
                    };
                    let targets: Vec<String> = matching
                        .iter()
                        .filter_map(|p| {
                            p.destination
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(ToString::to_string)
                        })
                        .collect();
                    let target_joined = (!targets.is_empty()).then(|| targets.join(", "));

                    let (status, delivered, last_error) = match gateway_url {
                        Some(gw_url) if !targets.is_empty() => {
                            let mut err_acc: Option<String> = None;
                            for dest in &targets {
                                let ext_payload = serde_json::json!({
                                    "channel": ch,
                                    "organization_id": org_id,
                                    "outbox_event_id": ev.id,
                                    "severity": severity,
                                    "title": title,
                                    "message": message,
                                    "target_address": dest,
                                    "payload": ev.payload,
                                    "created_at": ev.created_at,
                                });
                                if let Err(err) = dispatch_http_webhook(gw_url, &ext_payload).await
                                {
                                    err_acc = Some(err);
                                }
                            }
                            if let Some(err) = err_acc {
                                ("failed", false, Some(err))
                            } else {
                                ("sent", true, None)
                            }
                        }
                        Some(_) => (
                            "failed",
                            false,
                            Some("notification preference has no target destination".to_string()),
                        ),
                        None => (
                            "pending",
                            false,
                            Some(format!("channel '{ch}' gateway webhook URL not configured")),
                        ),
                    };

                    record_channel_notification(
                        &mut tx,
                        org,
                        &ev,
                        ch,
                        severity,
                        title,
                        message,
                        status,
                        target_joined.as_deref(),
                        delivered,
                        last_error.as_deref(),
                    )
                    .await?;
                }
            }

            let primary_webhook = cfg.webhook_url.as_deref().or_else(|| {
                summary.as_ref().and_then(|(sev, _, _)| {
                    prefs
                        .iter()
                        .find(|p| p.channel == "webhook" && severity_meets(sev, &p.min_severity))
                        .and_then(|p| p.destination.as_deref())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                })
            });

            if let Some(url) = primary_webhook {
                let envelope = serde_json::json!({
                    "id": ev.id,
                    "organization_id": org_id,
                    "aggregate_type": ev.aggregate_type,
                    "aggregate_id": ev.aggregate_id,
                    "event_type": ev.event_type,
                    "payload": ev.payload,
                    "created_at": ev.created_at,
                });

                match dispatch_http_webhook(url, &envelope).await {
                    Ok(()) => {
                        record_webhook_notification(&mut tx, org, &ev, Some(url)).await?;
                        mark_event_published(&mut tx, org, ev.id).await?;
                        report.published += 1;
                    }
                    Err(err) => {
                        sqlx::query(
                            r#"
                            UPDATE outbox_events
                            SET publish_attempts = publish_attempts + 1,
                                last_error = $3
                            WHERE organization_id = $1 AND id = $2
                            "#,
                        )
                        .bind(org_id)
                        .bind(ev.id)
                        .bind(&err)
                        .execute(&mut *tx)
                        .await?;
                        tracing::warn!(
                            organization_id = %org_id,
                            outbox_event_id = ev.id,
                            error = %err,
                            "outbox webhook delivery failed; will retry on next tick"
                        );
                        report.failed += 1;
                    }
                }
            } else {
                mark_event_published(&mut tx, org, ev.id).await?;
                report.published += 1;
            }
        }

        tx.commit().await?;
    }

    Ok(report)
}

#[allow(clippy::too_many_arguments)]
async fn record_channel_notification(
    conn: &mut PgConnection,
    org: OrganizationId,
    ev: &UnpublishedOutboxRow,
    channel: &str,
    severity: &str,
    title: &str,
    message: &str,
    status: &str,
    target_address: Option<&str>,
    delivered: bool,
    last_error: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        INSERT INTO notifications (
            organization_id, outbox_event_id, channel, severity,
            event_type, title, message, payload, status,
            target_address, delivered_at, last_error
        )
        VALUES (
            $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
            CASE WHEN $11 THEN now() ELSE NULL END, $12
        )
        ON CONFLICT (organization_id, outbox_event_id, channel) DO UPDATE
          SET status = EXCLUDED.status,
              target_address = EXCLUDED.target_address,
              delivered_at = EXCLUDED.delivered_at,
              last_error = EXCLUDED.last_error
        "#,
    )
    .bind(org.0)
    .bind(ev.id)
    .bind(channel)
    .bind(severity)
    .bind(&ev.event_type)
    .bind(title)
    .bind(message)
    .bind(&ev.payload)
    .bind(status)
    .bind(target_address)
    .bind(delivered)
    .bind(last_error)
    .execute(conn)
    .await?;
    Ok(())
}

async fn record_webhook_notification(
    conn: &mut PgConnection,
    org: OrganizationId,
    ev: &UnpublishedOutboxRow,
    target_address: Option<&str>,
) -> Result<(), sqlx::Error> {
    if let Some((severity, title, message)) =
        build_notification_summary(&ev.event_type, &ev.aggregate_type, &ev.payload)
    {
        record_channel_notification(
            conn,
            org,
            ev,
            "webhook",
            &severity,
            &title,
            &message,
            "sent",
            target_address,
            true,
            None,
        )
        .await?;
    }
    Ok(())
}

async fn mark_event_published(
    conn: &mut PgConnection,
    org: OrganizationId,
    event_id: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        UPDATE outbox_events
        SET published_at = now(),
            publish_attempts = publish_attempts + 1,
            last_error = NULL
        WHERE organization_id = $1 AND id = $2
        "#,
    )
    .bind(org.0)
    .bind(event_id)
    .execute(conn)
    .await?;
    Ok(())
}

fn build_notification_summary(
    event_type: &str,
    aggregate_type: &str,
    payload: &Value,
) -> Option<(String, String, String)> {
    if !event_type.starts_with("alert.") && event_type != "sync_conflicts.resolved" {
        return None;
    }

    let severity = payload
        .get("severity")
        .and_then(Value::as_str)
        .unwrap_or(match event_type {
            "alert.vaccination_overdue"
            | "alert.inventory_expired"
            | "alert.reconciliation_population_mismatch"
            | "alert.reconciliation_inventory_mismatch"
            | "alert.environment_out_of_range" => "critical",
            "sync_conflicts.resolved" | "alert.vaccination_due_h3" => "info",
            _ => "warning",
        })
        .to_string();

    let (title, message) = match event_type {
        "alert.vaccination_overdue" => (
            "Vaksinasi Terlambat".to_string(),
            format!(
                "Jadwal vaksinasi '{}' telah melewati tanggal jatuh tempo.",
                payload
                    .get("vaccine_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Vaksin")
            ),
        ),
        "alert.vaccination_due_h1" => (
            "Pengingat Vaksinasi Besok (H-1)".to_string(),
            format!(
                "Vaksinasi '{}' dijadwalkan besok ({}).",
                payload
                    .get("vaccine_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Vaksin"),
                payload
                    .get("scheduled_date")
                    .and_then(Value::as_str)
                    .unwrap_or("-")
            ),
        ),
        "alert.vaccination_due_h3" => (
            "Pengingat Vaksinasi H-3".to_string(),
            format!(
                "Vaksinasi '{}' akan jatuh tempo pada {}.",
                payload
                    .get("vaccine_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Vaksin"),
                payload
                    .get("scheduled_date")
                    .and_then(Value::as_str)
                    .unwrap_or("-")
            ),
        ),
        "alert.vaccination_due_today" => (
            "Jadwal Vaksinasi Hari Ini".to_string(),
            format!(
                "Vaksinasi '{}' jatuh tempo hari ini.",
                payload
                    .get("vaccine_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Vaksin")
            ),
        ),
        "alert.mortality_spike" => (
            "Lonjakan Mortalitas Terdeteksi".to_string(),
            format!(
                "Batch {} mencatat lonjakan kematian harian {}%.",
                payload
                    .get("batch_code")
                    .and_then(Value::as_str)
                    .unwrap_or("-"),
                payload
                    .get("daily_mortality_rate_percent")
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            ),
        ),
        "alert.environment_out_of_range" => (
            "Parameter Lingkungan Di Luar Rentang Profil".to_string(),
            payload
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Pembacaan parameter lingkungan melewati ambang profil spesies.")
                .to_string(),
        ),
        "alert.inventory_low_stock" => (
            "Stok Pakan / Perlengkapan Menipis".to_string(),
            format!(
                "{} di {} tersisa {} kg.",
                payload
                    .get("product_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Produk"),
                payload
                    .get("warehouse_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Gudang"),
                payload
                    .get("available_kg")
                    .map(|v| v.to_string())
                    .unwrap_or_default()
            ),
        ),
        "alert.inventory_expired" | "alert.inventory_expiring_soon" => (
            if event_type == "alert.inventory_expired" {
                "Lot Inventory Kedaluwarsa".to_string()
            } else {
                "Lot Inventory Mendekati Kedaluwarsa".to_string()
            },
            format!(
                "{} (lot {}) berstatus kedaluwarsa pada {}.",
                payload
                    .get("product_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Produk"),
                payload
                    .get("lot_code")
                    .and_then(Value::as_str)
                    .unwrap_or("DEFAULT"),
                payload
                    .get("expiry_date")
                    .and_then(Value::as_str)
                    .unwrap_or("-")
            ),
        ),
        "alert.reconciliation_population_repaired"
        | "alert.reconciliation_inventory_repaired"
        | "alert.reconciliation_population_mismatch"
        | "alert.reconciliation_inventory_mismatch" => (
            "Rekonsiliasi Ledger & Saldo".to_string(),
            format!("Peristiwa rekonsiliasi terdeteksi pada {aggregate_type} ({event_type})."),
        ),
        other => (
            format!("Notifikasi: {other}"),
            format!("Event {other} pada {aggregate_type} siap ditinjau."),
        ),
    };

    Some((severity, title, message))
}

async fn dispatch_http_webhook(url: &str, payload: &Value) -> Result<(), String> {
    let trimmed = url.trim();
    if trimmed.starts_with("https://") {
        return Err(
            "https webhook URLs require a local HTTP sidecar proxy when TLS client is disabled"
                .into(),
        );
    }
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| "webhook URL must start with http://".to_string())?;
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };

    let body = payload.to_string();
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );

    let result = tokio::time::timeout(Duration::from_secs(5), async {
        let mut stream = TcpStream::connect(&addr)
            .await
            .map_err(|e| format!("tcp connect failed: {e}"))?;
        stream
            .write_all(req.as_bytes())
            .await
            .map_err(|e| format!("http write failed: {e}"))?;
        let mut buf = [0u8; 256];
        let n = stream
            .read(&mut buf)
            .await
            .map_err(|e| format!("http read failed: {e}"))?;
        let head = String::from_utf8_lossy(&buf[..n]);
        let status_code = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .unwrap_or(0);
        if !(200..300).contains(&status_code) {
            return Err(format!("webhook returned HTTP {status_code}"));
        }
        Ok(())
    })
    .await;

    match result {
        Ok(inner) => inner,
        Err(_) => Err("webhook request timed out after 5s".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_notification_summary_filters_and_formats_alerts() {
        assert!(
            build_notification_summary("farms.create", "farms", &serde_json::json!({})).is_none()
        );

        let (sev, title, msg) = build_notification_summary(
            "alert.vaccination_due_h3",
            "vaccination_schedules",
            &serde_json::json!({ "vaccine_name": "ND-IB", "scheduled_date": "2026-12-03" }),
        )
        .unwrap();
        assert_eq!(sev, "info");
        assert!(title.contains("H-3"));
        assert!(msg.contains("ND-IB"));

        let (sev_env, _, msg_env) = build_notification_summary(
            "alert.environment_out_of_range",
            "environment_readings",
            &serde_json::json!({ "message": "DO reading 2.5 is below profile minimum Some(4.0)" }),
        )
        .unwrap();
        assert_eq!(sev_env, "critical");
        assert!(msg_env.contains("DO reading"));

        let (sev_inv, _, msg_inv) = build_notification_summary(
            "alert.inventory_expired",
            "inventory_balances",
            &serde_json::json!({ "product_name": "Pelet A", "lot_code": "LOT-9", "expiry_date": "2026-11-29" }),
        )
        .unwrap();
        assert_eq!(sev_inv, "critical");
        assert!(msg_inv.contains("Pelet A"));
        assert!(msg_inv.contains("LOT-9"));

        assert!(severity_meets("critical", "info"));
        assert!(severity_meets("warning", "warning"));
        assert!(!severity_meets("info", "warning"));
        assert!(!severity_meets("warning", "critical"));
    }
}
