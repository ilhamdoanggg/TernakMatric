use chrono::{DateTime, NaiveDate, Utc};
use infra_db::{with_organization, OutboxWriter};
use mod_calculation::{
    compute_feed_stock_projection, evaluate_environment_reading, evaluate_mortality_spike,
    extract_profile_decimal, FeedStockProjectionInput, MortalitySpikeInput,
};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use shared_kernel::{convert_mass_to_kg, OrganizationId};
use sqlx::{PgConnection, PgPool};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Debug, Default, Clone, Copy)]
pub struct AlertCycleReport {
    pub vaccination_overdue: usize,
    pub vaccination_h1: usize,
    pub vaccination_h3: usize,
    pub vaccination_today: usize,
    pub mortality_spikes: usize,
    pub environment_breaches: usize,
    pub low_stock: usize,
    pub expiring_lots: usize,
}

#[derive(Debug, Clone)]
pub struct AlertConfig {
    pub default_spike_multiplier: Decimal,
    pub default_low_stock_cover_days: Decimal,
    pub expiry_warning_days: i32,
}

impl AlertConfig {
    pub fn from_env() -> Self {
        let default_spike_multiplier = std::env::var("WORKER_MORTALITY_SPIKE_MULTIPLIER")
            .ok()
            .and_then(|v| v.parse::<Decimal>().ok())
            .filter(|v| *v > Decimal::ZERO)
            .unwrap_or_else(|| dec!(2.5));

        let default_low_stock_cover_days = std::env::var("WORKER_LOW_STOCK_COVER_DAYS")
            .ok()
            .and_then(|v| v.parse::<Decimal>().ok())
            .filter(|v| *v > Decimal::ZERO)
            .unwrap_or_else(|| dec!(3));

        let expiry_warning_days = std::env::var("WORKER_EXPIRY_WARNING_DAYS")
            .ok()
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|v| *v >= 1)
            .unwrap_or(14);

        Self {
            default_spike_multiplier,
            default_low_stock_cover_days,
            expiry_warning_days,
        }
    }
}

pub async fn run_vaccination_reminders_and_alerts(
    pool: &PgPool,
    cfg: &AlertConfig,
) -> Result<AlertCycleReport, sqlx::Error> {
    let org_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM organizations WHERE status = 'active'")
            .fetch_all(pool)
            .await?;

    let mut total = AlertCycleReport::default();
    let now = Utc::now();

    for org_id in org_ids {
        let mut tx = pool.begin().await?;
        let org = OrganizationId(org_id);
        with_organization(&mut *tx, org).await?;

        total.vaccination_overdue += process_overdue_vaccinations(&mut tx, org).await?;
        let (h0, h1, h3) = process_upcoming_vaccinations(&mut tx, org).await?;
        total.vaccination_today += h0;
        total.vaccination_h1 += h1;
        total.vaccination_h3 += h3;

        total.mortality_spikes += process_mortality_spikes(&mut tx, org, cfg, now).await?;
        total.environment_breaches += process_environment_alerts(&mut tx, org, now).await?;
        total.low_stock += process_low_stock_alerts(&mut tx, org, cfg, now).await?;
        total.expiring_lots += process_expiring_stock_alerts(&mut tx, org, cfg).await?;

        tx.commit().await?;
    }

    Ok(total)
}

async fn append_alert_dedup(
    conn: &mut PgConnection,
    org: OrganizationId,
    aggregate_type: &str,
    aggregate_id: Uuid,
    event_type: &str,
    payload: serde_json::Value,
    dedup_key: &str,
) -> Result<bool, sqlx::Error> {
    let inserted = OutboxWriter::append_dedup(
        conn,
        org,
        aggregate_type,
        aggregate_id,
        event_type,
        payload,
        dedup_key,
    )
    .await
    .map_err(|err| sqlx::Error::Protocol(err.to_string()))?;
    Ok(inserted.is_some())
}

async fn process_overdue_vaccinations(
    conn: &mut PgConnection,
    org: OrganizationId,
) -> Result<usize, sqlx::Error> {
    let overdue: Vec<(Uuid, Uuid, String, NaiveDate)> = sqlx::query_as(
        r#"
        UPDATE vaccination_schedules
        SET status = 'overdue'
        WHERE organization_id = $1 AND status = 'scheduled' AND scheduled_date < CURRENT_DATE
        RETURNING id, batch_id, vaccine_name, scheduled_date
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;

    let mut emitted = 0usize;
    for (sched_id, batch_id, vaccine_name, scheduled_date) in overdue {
        if append_alert_dedup(
            conn,
            org,
            "vaccination_schedules",
            sched_id,
            "alert.vaccination_overdue",
            serde_json::json!({
                "batch_id": batch_id,
                "vaccine_name": vaccine_name,
                "scheduled_date": scheduled_date,
                "severity": "critical",
            }),
            &format!("vax:overdue:{sched_id}"),
        )
        .await?
        {
            emitted += 1;
        }
    }
    Ok(emitted)
}

async fn process_upcoming_vaccinations(
    conn: &mut PgConnection,
    org: OrganizationId,
) -> Result<(usize, usize, usize), sqlx::Error> {
    let upcoming: Vec<(Uuid, Uuid, String, NaiveDate, i32)> = sqlx::query_as(
        r#"
        SELECT id, batch_id, vaccine_name, scheduled_date, (scheduled_date - CURRENT_DATE)::int AS days_until
        FROM vaccination_schedules
        WHERE organization_id = $1
          AND status = 'scheduled'
          AND scheduled_date BETWEEN CURRENT_DATE AND (CURRENT_DATE + 3)
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;

    let (mut h0, mut h1, mut h3) = (0usize, 0usize, 0usize);

    for (sched_id, batch_id, vaccine_name, scheduled_date, days_until) in upcoming {
        let (event_type, window_label, severity, counter) = match days_until {
            0 => ("alert.vaccination_due_today", "H-0", "warning", &mut h0),
            1 => ("alert.vaccination_due_h1", "H-1", "warning", &mut h1),
            2 | 3 => ("alert.vaccination_due_h3", "H-3", "info", &mut h3),
            _ => continue,
        };

        if append_alert_dedup(
            conn,
            org,
            "vaccination_schedules",
            sched_id,
            event_type,
            serde_json::json!({
                "batch_id": batch_id,
                "vaccine_name": vaccine_name,
                "scheduled_date": scheduled_date,
                "days_until": days_until,
                "reminder_window": window_label,
                "severity": severity,
            }),
            &format!("vax:{window_label}:{sched_id}:{scheduled_date}"),
        )
        .await?
        {
            *counter += 1;
        }
    }

    Ok((h0, h1, h3))
}

#[derive(sqlx::FromRow)]
struct BatchMortalityStatRow {
    batch_id: Uuid,
    batch_code: String,
    profile_version: Option<i32>,
    profile_parameters: Option<serde_json::Value>,
    current_alive: i32,
    today_mortality: i64,
    prev_7d_mortality: i64,
    cumulative_mortality: i64,
    total_stocked: i64,
}

async fn process_mortality_spikes(
    conn: &mut PgConnection,
    org: OrganizationId,
    cfg: &AlertConfig,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    let today_utc = now.date_naive();
    let rows: Vec<BatchMortalityStatRow> = sqlx::query_as(
        r#"
        SELECT b.id AS batch_id,
               b.batch_code,
               spp.version AS profile_version,
               spp.parameters AS profile_parameters,
               COALESCE(pb.quantity, b.initial_count) AS current_alive,
               COALESCE((
                   SELECT SUM(mr.quantity)
                   FROM mortality_records mr
                   WHERE mr.organization_id = b.organization_id
                     AND mr.batch_id = b.id
                     AND (mr.occurred_at AT TIME ZONE 'UTC')::date = $2
               ), 0)::bigint AS today_mortality,
               COALESCE((
                   SELECT SUM(mr.quantity)
                   FROM mortality_records mr
                   WHERE mr.organization_id = b.organization_id
                     AND mr.batch_id = b.id
                     AND (mr.occurred_at AT TIME ZONE 'UTC')::date >= ($2 - 7)
                     AND (mr.occurred_at AT TIME ZONE 'UTC')::date < $2
               ), 0)::bigint AS prev_7d_mortality,
               GREATEST(COALESCE((
                   SELECT SUM(
                       CASE
                           WHEN sm.movement_type = 'mortality' THEN -sm.quantity_delta
                           WHEN sm.movement_type = 'reversal' AND orig.movement_type = 'mortality'
                               THEN -sm.quantity_delta
                           ELSE 0
                       END
                   )
                   FROM stock_movements sm
                   LEFT JOIN stock_movements orig
                     ON orig.organization_id = sm.organization_id AND orig.id = sm.reversal_of
                   WHERE sm.organization_id = b.organization_id AND sm.batch_id = b.id
               ), 0), 0)::bigint AS cumulative_mortality,
               GREATEST(
                   COALESCE((
                       SELECT SUM(
                           CASE
                               WHEN sm.movement_type IN ('initial_stock','additional_stock','birth','purchase','transfer_in')
                                   THEN GREATEST(sm.quantity_delta, 0)
                               WHEN sm.movement_type = 'adjustment' AND sm.quantity_delta > 0
                                   THEN sm.quantity_delta
                               WHEN sm.movement_type = 'reversal'
                                    AND orig.movement_type IN ('initial_stock','additional_stock','birth','purchase','transfer_in')
                                   THEN sm.quantity_delta
                               ELSE 0
                           END
                       )
                       FROM stock_movements sm
                       LEFT JOIN stock_movements orig
                         ON orig.organization_id = sm.organization_id AND orig.id = sm.reversal_of
                       WHERE sm.organization_id = b.organization_id AND sm.batch_id = b.id
                   ), b.initial_count::bigint),
                   b.initial_count::bigint
               ) AS total_stocked
        FROM production_batches b
        LEFT JOIN species_production_profiles spp
          ON spp.id = b.production_profile_id AND spp.organization_id = b.organization_id
        LEFT JOIN population_balances pb
          ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
        WHERE b.organization_id = $1
          AND b.status IN ('active', 'harvesting')
        "#,
    )
    .bind(org.0)
    .bind(today_utc)
    .fetch_all(&mut *conn)
    .await?;

    let mut spikes = 0usize;

    for row in rows {
        if row.today_mortality <= 0 {
            continue;
        }
        let params = row
            .profile_parameters
            .unwrap_or_else(|| serde_json::json!({}));
        let max_daily = extract_profile_decimal(
            &params,
            &[
                "max_daily_mortality_percent",
                "mortality_alert_daily_percent",
            ],
        );
        let max_cumulative = extract_profile_decimal(
            &params,
            &[
                "max_cumulative_mortality_percent",
                "mortality_alert_cumulative_percent",
            ],
        );
        let spike_mult = extract_profile_decimal(&params, &["mortality_spike_multiplier"])
            .or(Some(cfg.default_spike_multiplier));

        let trailing_avg = Decimal::from(row.prev_7d_mortality) / dec!(7);
        let start_of_day_pop = (i64::from(row.current_alive) + row.today_mortality).max(1);

        if let Ok(eval) = evaluate_mortality_spike(
            &MortalitySpikeInput {
                daily_mortality: row.today_mortality,
                start_of_day_population: start_of_day_pop,
                trailing_avg_daily_mortality: trailing_avg,
                cumulative_mortality: row.cumulative_mortality,
                total_stocked: row.total_stocked.max(1),
                max_daily_mortality_percent: max_daily,
                max_cumulative_mortality_percent: max_cumulative,
                spike_multiplier: spike_mult,
            },
            row.profile_version,
            now,
        ) {
            if eval.value.is_spike {
                let dedup = format!(
                    "mortality:spike:{}:{}:{}",
                    row.batch_id, today_utc, row.today_mortality
                );
                if append_alert_dedup(
                    conn,
                    org,
                    "production_batches",
                    row.batch_id,
                    "alert.mortality_spike",
                    serde_json::json!({
                        "batch_id": row.batch_id,
                        "batch_code": row.batch_code,
                        "daily_mortality": eval.value.daily_mortality,
                        "daily_mortality_rate_percent": eval.value.daily_mortality_rate_percent,
                        "cumulative_mortality_rate_percent": eval.value.cumulative_mortality_rate_percent,
                        "reasons": eval.value.reasons,
                        "severity": eval.value.severity.as_str(),
                        "parameter_version": eval.parameter_version,
                    }),
                    &dedup,
                )
                .await?
                {
                    spikes += 1;
                }
            }
        }
    }

    Ok(spikes)
}

#[derive(sqlx::FromRow)]
struct LatestEnvReadingRow {
    reading_id: Uuid,
    unit_id: Uuid,
    batch_id: Uuid,
    batch_code: String,
    metric_code: String,
    metric_value: Decimal,
    unit: String,
    measured_at: DateTime<Utc>,
    profile_version: Option<i32>,
    profile_parameters: serde_json::Value,
}

async fn process_environment_alerts(
    conn: &mut PgConnection,
    org: OrganizationId,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    let rows: Vec<LatestEnvReadingRow> = sqlx::query_as(
        r#"
        WITH latest_per_unit_metric AS (
            SELECT DISTINCT ON (er.unit_id, er.metric_id)
                   er.id AS reading_id,
                   er.unit_id,
                   er.batch_id AS direct_batch_id,
                   em.code AS metric_code,
                   er.metric_value,
                   er.unit,
                   er.measured_at
            FROM environment_readings er
            JOIN environment_metrics em ON em.id = er.metric_id
            WHERE er.organization_id = $1
              AND er.measured_at >= ($2 - interval '24 hours')
            ORDER BY er.unit_id, er.metric_id, er.measured_at DESC
        )
        SELECT l.reading_id,
               l.unit_id,
               b.id AS batch_id,
               b.batch_code,
               l.metric_code,
               l.metric_value,
               l.unit,
               l.measured_at,
               spp.version AS profile_version,
               spp.parameters AS profile_parameters
        FROM latest_per_unit_metric l
        JOIN batch_unit_assignments bua
          ON bua.organization_id = $1
         AND bua.unit_id = l.unit_id
         AND bua.released_at IS NULL
        JOIN production_batches b
          ON b.organization_id = bua.organization_id
         AND b.id = COALESCE(l.direct_batch_id, bua.batch_id)
         AND b.status IN ('active', 'harvesting')
        JOIN species_production_profiles spp
          ON spp.id = b.production_profile_id
         AND spp.organization_id = b.organization_id
        "#,
    )
    .bind(org.0)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;

    let mut breached = 0usize;
    for row in rows {
        if let Some(eval) = evaluate_environment_reading(
            &row.metric_code,
            row.metric_value,
            &row.profile_parameters,
            row.profile_version,
            now,
        ) {
            if eval.value.is_breach {
                let dedup = format!("env:breach:{}:{}", row.reading_id, row.batch_id);
                if append_alert_dedup(
                    conn,
                    org,
                    "environment_readings",
                    row.reading_id,
                    "alert.environment_out_of_range",
                    serde_json::json!({
                        "reading_id": row.reading_id,
                        "unit_id": row.unit_id,
                        "batch_id": row.batch_id,
                        "batch_code": row.batch_code,
                        "metric_code": row.metric_code,
                        "measured_value": row.metric_value,
                        "unit": row.unit,
                        "measured_at": row.measured_at,
                        "min_bound": eval.value.min_bound,
                        "max_bound": eval.value.max_bound,
                        "breach_direction": eval.value.breach_direction,
                        "message": eval.value.message,
                        "severity": eval.value.severity.as_str(),
                        "parameter_version": eval.parameter_version,
                    }),
                    &dedup,
                )
                .await?
                {
                    breached += 1;
                }
            }
        }
    }

    Ok(breached)
}

#[derive(sqlx::FromRow)]
struct StockSummaryRow {
    warehouse_id: Uuid,
    warehouse_name: String,
    feed_product_id: Uuid,
    product_sku: String,
    product_name: String,
    min_stock_kg: Option<Decimal>,
    total_qty_kg: Decimal,
}

#[derive(sqlx::FromRow)]
struct RecentFeedUseRow {
    warehouse_id: Uuid,
    feed_product_id: Uuid,
    quantity: Decimal,
    unit: String,
}

async fn process_low_stock_alerts(
    conn: &mut PgConnection,
    org: OrganizationId,
    cfg: &AlertConfig,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    let today_utc = now.date_naive();
    let summaries: Vec<StockSummaryRow> = sqlx::query_as(
        r#"
        SELECT ib.warehouse_id,
               w.name AS warehouse_name,
               ib.feed_product_id,
               fp.sku AS product_sku,
               fp.name AS product_name,
               fp.min_stock_kg,
               COALESCE(SUM(ib.quantity), 0) AS total_qty_kg
        FROM inventory_balances ib
        JOIN warehouses w
          ON w.id = ib.warehouse_id AND w.organization_id = ib.organization_id
        JOIN feed_products fp
          ON fp.id = ib.feed_product_id AND fp.organization_id = ib.organization_id
        WHERE ib.organization_id = $1 AND fp.is_active = true
        GROUP BY ib.warehouse_id, w.name, ib.feed_product_id, fp.sku, fp.name, fp.min_stock_kg
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;

    let conv_rows: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
        r#"
        SELECT feed_product_id, from_unit, factor
        FROM feed_unit_conversions
        WHERE organization_id = $1 AND to_unit = 'kg'
        "#,
    )
    .bind(org.0)
    .fetch_all(&mut *conn)
    .await?;
    let mut conv_map: HashMap<(Uuid, String), Decimal> = HashMap::new();
    for (fp_id, unit, factor) in conv_rows {
        conv_map.insert((fp_id, unit.to_ascii_lowercase()), factor);
    }

    let recent_feed_rows: Vec<RecentFeedUseRow> = sqlx::query_as(
        r#"
        SELECT warehouse_id, feed_product_id, quantity, unit
        FROM feeding_records
        WHERE organization_id = $1
          AND warehouse_id IS NOT NULL
          AND fed_at >= ($2 - interval '7 days')
        "#,
    )
    .bind(org.0)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;

    let mut feed_7d_by_wh_product: HashMap<(Uuid, Uuid), Decimal> = HashMap::new();
    for fr in recent_feed_rows {
        let factor = conv_map
            .get(&(fr.feed_product_id, fr.unit.to_ascii_lowercase()))
            .copied();
        if let Ok(kg) = convert_mass_to_kg(fr.quantity, &fr.unit, factor) {
            *feed_7d_by_wh_product
                .entry((fr.warehouse_id, fr.feed_product_id))
                .or_insert(Decimal::ZERO) += kg;
        }
    }

    let mut alerted = 0usize;
    let safety_days = cfg
        .default_low_stock_cover_days
        .round_dp(0)
        .to_string()
        .parse::<i64>()
        .unwrap_or(3)
        .max(0);

    for row in summaries {
        let trailing_7d_consumed_kg = feed_7d_by_wh_product
            .get(&(row.warehouse_id, row.feed_product_id))
            .copied()
            .unwrap_or(Decimal::ZERO)
            .max(Decimal::ZERO);
        let avail_kg = row.total_qty_kg.max(Decimal::ZERO);

        let projection = compute_feed_stock_projection(
            &FeedStockProjectionInput {
                available_kg: avail_kg,
                trailing_7d_consumed_kg,
                next_phase_daily_need_kg: None,
                lead_time_days: 0,
                safety_stock_days: safety_days,
                configured_min_stock_kg: row.min_stock_kg.filter(|v| *v >= Decimal::ZERO),
            },
            None,
            now,
        )
        .ok();

        let should_alert = row.total_qty_kg <= Decimal::ZERO
            || projection
                .as_ref()
                .is_some_and(|p| p.value.reorder_recommended);

        if should_alert {
            let severity = if row.total_qty_kg <= Decimal::ZERO {
                "critical"
            } else {
                "warning"
            };
            let avg_daily_kg = projection
                .as_ref()
                .map(|p| p.value.trailing_avg_daily_kg)
                .unwrap_or_else(|| (trailing_7d_consumed_kg / dec!(7)).round_dp(3));
            let dedup = format!(
                "inv:low:{}:{}:{}",
                row.warehouse_id, row.feed_product_id, today_utc
            );
            if append_alert_dedup(
                conn,
                org,
                "feed_products",
                row.feed_product_id,
                "alert.inventory_low_stock",
                serde_json::json!({
                    "warehouse_id": row.warehouse_id,
                    "warehouse_name": row.warehouse_name,
                    "feed_product_id": row.feed_product_id,
                    "product_sku": row.product_sku,
                    "product_name": row.product_name,
                    "available_kg": row.total_qty_kg,
                    "configured_min_stock_kg": row.min_stock_kg,
                    "avg_daily_consumption_kg": avg_daily_kg,
                    "projected_7d_need_kg": projection.as_ref().map(|p| p.value.projected_7d_need_kg),
                    "days_of_supply": projection.as_ref().and_then(|p| p.value.days_of_supply),
                    "reorder_point_kg": projection.as_ref().map(|p| p.value.reorder_point_kg),
                    "recommended_order_kg": projection.as_ref().map(|p| p.value.recommended_order_kg),
                    "severity": severity,
                }),
                &dedup,
            )
            .await?
            {
                alerted += 1;
            }
        }
    }

    Ok(alerted)
}

#[derive(sqlx::FromRow)]
struct ExpiringLotRow {
    warehouse_id: Uuid,
    warehouse_name: String,
    feed_product_id: Uuid,
    product_sku: String,
    product_name: String,
    lot_code: String,
    quantity_kg: Decimal,
    earliest_expiry: NaiveDate,
    days_until_expiry: i32,
}

async fn process_expiring_stock_alerts(
    conn: &mut PgConnection,
    org: OrganizationId,
    cfg: &AlertConfig,
) -> Result<usize, sqlx::Error> {
    let rows: Vec<ExpiringLotRow> = sqlx::query_as(
        r#"
        SELECT ib.warehouse_id,
               w.name AS warehouse_name,
               ib.feed_product_id,
               fp.sku AS product_sku,
               fp.name AS product_name,
               ib.lot_code,
               ib.quantity AS quantity_kg,
               MIN(itl.expiry_date) AS earliest_expiry,
               (MIN(itl.expiry_date) - CURRENT_DATE)::int AS days_until_expiry
        FROM inventory_balances ib
        JOIN warehouses w
          ON w.id = ib.warehouse_id AND w.organization_id = ib.organization_id
        JOIN feed_products fp
          ON fp.id = ib.feed_product_id AND fp.organization_id = ib.organization_id
        JOIN inventory_transactions it
          ON it.organization_id = ib.organization_id
         AND it.warehouse_id = ib.warehouse_id
         AND it.status = 'posted'
         AND it.transaction_type IN ('receipt', 'return', 'adjustment')
        JOIN inventory_transaction_lines itl
          ON itl.organization_id = it.organization_id
         AND itl.transaction_id = it.id
         AND itl.feed_product_id = ib.feed_product_id
         AND COALESCE(itl.lot_code, 'DEFAULT') = ib.lot_code
         AND itl.expiry_date IS NOT NULL
        WHERE ib.organization_id = $1
          AND ib.quantity > 0
        GROUP BY ib.warehouse_id, w.name, ib.feed_product_id, fp.sku, fp.name, ib.lot_code, ib.quantity
        HAVING MIN(itl.expiry_date) <= (CURRENT_DATE + $2)
        "#,
    )
    .bind(org.0)
    .bind(cfg.expiry_warning_days)
    .fetch_all(&mut *conn)
    .await?;

    let mut alerted = 0usize;
    for row in rows {
        let (event_type, kind, severity) = if row.days_until_expiry <= 0 {
            ("alert.inventory_expired", "expired", "critical")
        } else {
            ("alert.inventory_expiring_soon", "expiring", "warning")
        };

        let dedup = format!(
            "inv:{}:{}:{}:{}:{}",
            kind, row.warehouse_id, row.feed_product_id, row.lot_code, row.earliest_expiry
        );
        if append_alert_dedup(
            conn,
            org,
            "inventory_balances",
            row.feed_product_id,
            event_type,
            serde_json::json!({
                "warehouse_id": row.warehouse_id,
                "warehouse_name": row.warehouse_name,
                "feed_product_id": row.feed_product_id,
                "product_sku": row.product_sku,
                "product_name": row.product_name,
                "lot_code": row.lot_code,
                "quantity_kg": row.quantity_kg,
                "expiry_date": row.earliest_expiry,
                "days_until_expiry": row.days_until_expiry,
                "severity": severity,
            }),
            &dedup,
        )
        .await?
        {
            alerted += 1;
        }
    }

    Ok(alerted)
}
