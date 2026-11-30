mod alerts;
mod outbox;
mod reconciliation;
mod snapshots;
mod sync_worker;

use infra_db::{
    resolve_custom_log_dir, sync_daily_logs_to_db, DailyLogAppender, RealtimeLogBroadcaster,
};
use shared_kernel::AppError;
use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;
use std::path::Path;
use std::time::Duration;
use tokio::time::{interval, MissedTickBehavior};

async fn run_daily_log_archive(pool: &PgPool, log_dir: &Path) -> Result<usize, AppError> {
    let synced = sync_daily_logs_to_db(pool, log_dir, "worker", None).await?;
    Ok(synced.len())
}

fn read_interval_secs(env_key: &str, default_secs: u64) -> Duration {
    let secs = std::env::var(env_key)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|v| *v >= 5)
        .unwrap_or(default_secs);
    Duration::from_secs(secs)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    infra_db::load_env_files();

    let log_dir = resolve_custom_log_dir();
    let broadcaster = RealtimeLogBroadcaster::new(100);
    let appender = DailyLogAppender::new(&log_dir, broadcaster);

    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "worker=info".into()))
        .with_writer(std::sync::Mutex::new(appender))
        .init();

    let db_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://ternakmatric:ternakmatric@localhost:5432/ternakmatric".into()
    });
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .connect_lazy(&db_url)?;

    let read_opt_env = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let alert_cfg = alerts::AlertConfig::from_env();
    let outbox_cfg = outbox::OutboxChannelsConfig {
        webhook_url: read_opt_env("NOTIFICATION_WEBHOOK_URL"),
        email_webhook_url: read_opt_env("WORKER_EMAIL_WEBHOOK_URL"),
        push_webhook_url: read_opt_env("WORKER_PUSH_WEBHOOK_URL"),
        whatsapp_webhook_url: read_opt_env("WORKER_WHATSAPP_WEBHOOK_URL"),
    };

    let alert_period = read_interval_secs("WORKER_ALERT_INTERVAL_SECS", 300);
    let sync_period = read_interval_secs("WORKER_SYNC_INTERVAL_SECS", 60);
    let outbox_period = read_interval_secs("WORKER_OUTBOX_INTERVAL_SECS", 30);
    let reconcile_period = read_interval_secs("WORKER_RECONCILE_INTERVAL_SECS", 900);
    let snapshot_period = read_interval_secs("WORKER_SNAPSHOT_INTERVAL_SECS", 3600);

    let mut alert_tick = interval(alert_period);
    alert_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut sync_tick = interval(sync_period);
    sync_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut outbox_tick = interval(outbox_period);
    outbox_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut reconcile_tick = interval(reconcile_period);
    reconcile_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let mut snapshot_tick = interval(snapshot_period);
    snapshot_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    tracing::info!(
        alert_secs = alert_period.as_secs(),
        sync_secs = sync_period.as_secs(),
        outbox_secs = outbox_period.as_secs(),
        reconcile_secs = reconcile_period.as_secs(),
        snapshot_secs = snapshot_period.as_secs(),
        webhook_configured = outbox_cfg.webhook_url.is_some(),
        email_gateway_configured = outbox_cfg.email_webhook_url.is_some(),
        push_gateway_configured = outbox_cfg.push_webhook_url.is_some(),
        whatsapp_gateway_configured = outbox_cfg.whatsapp_webhook_url.is_some(),
        "TernakMatric background worker started"
    );

    loop {
        tokio::select! {
            _ = alert_tick.tick() => {
                match alerts::run_vaccination_reminders_and_alerts(&pool, &alert_cfg).await {
                    Ok(rep) => tracing::info!(?rep, "alert & vaccination reminder cycle finished"),
                    Err(err) => tracing::warn!(error = %err, "alert & vaccination reminder cycle failed"),
                }
            }
            _ = sync_tick.tick() => {
                match sync_worker::run_sync_queue(&pool).await {
                    Ok(rep) => {
                        if rep.applied + rep.conflicts + rep.rejected > 0 {
                            tracing::info!(?rep, "pending sync queue cycle finished");
                        }
                    }
                    Err(err) => tracing::warn!(error = %err, "pending sync queue cycle failed"),
                }
            }
            _ = outbox_tick.tick() => {
                match outbox::run_outbox_dispatcher(&pool, &outbox_cfg).await {
                    Ok(rep) => {
                        if rep.published + rep.failed + rep.notifications_created > 0 {
                            tracing::info!(?rep, "outbox dispatcher cycle finished");
                        }
                    }
                    Err(err) => tracing::warn!(error = %err, "outbox dispatcher cycle failed"),
                }
            }
            _ = reconcile_tick.tick() => {
                match reconciliation::run_ledger_reconciliation(&pool).await {
                    Ok(rep) => {
                        if rep.population_repaired + rep.inventory_repaired + rep.population_negative_anomalies + rep.inventory_negative_anomalies > 0 {
                            tracing::warn!(?rep, "ledger reconciliation repaired or flagged drift");
                        }
                    }
                    Err(err) => tracing::warn!(error = %err, "ledger reconciliation cycle failed"),
                }
            }
            _ = snapshot_tick.tick() => {
                match snapshots::run_daily_snapshots(&pool).await {
                    Ok(written) => tracing::info!(snapshots_written = written, "daily snapshot cycle finished"),
                    Err(err) => tracing::warn!(error = %err, "daily snapshot cycle failed"),
                }
                if let Err(err) = run_daily_log_archive(&pool, &log_dir).await {
                    tracing::warn!(error = %err, "daily log archive sync cycle failed");
                }
            }
        }
    }
}
