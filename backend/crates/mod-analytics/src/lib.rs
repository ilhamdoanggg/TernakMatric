use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use infra_auth::{ApiError, AppBackendState, AuthPrincipal, Permission};
use infra_db::map_sqlx_err;
use mod_calculation::{
    compute_adg_g_per_day, compute_batch_pnl, compute_biomass_kg, compute_break_even_price,
    compute_daily_mortality_rate_percent, compute_egg_rate_percent, compute_fcr,
    compute_feed_stock_projection, compute_feeding_variance_percent,
    compute_harvest_confidence_and_grade, compute_harvest_schedule_window, compute_hpp_per_kg_live,
    compute_milk_yield_per_head_day, compute_mortality_rate, compute_population_balance,
    compute_ration_requirement, compute_sgr_percent_per_day, compute_survival_rate,
    evaluate_environment_reading, evaluate_escalation_status, evaluate_mortality_spike,
    extract_profile_decimal, extract_profile_i64, forecast_meat_harvest, AlertSeverity,
    BatchPnlSummary, BreakEvenInput, BreakEvenSimulation, CalculationResult, CohortBiomassInput,
    CostBreakdown, EscalationEvaluation, EscalationInput, FcrInput, FcrMode, FcrSummary,
    FeedStockProjection, FeedStockProjectionInput, FeedingRateBasis, HarvestConfidenceBand,
    HarvestConfidenceInput, HarvestScheduleWindow, HppBasis, MeatHarvestForecastInput,
    MortalitySpikeInput, PopulationSummary, RationInput, RationRequirement, StockLedgerEntry,
    SurvivalMode,
};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use shared_kernel::error::ErrorEnvelope;
use shared_kernel::{convert_mass_to_kg, convert_volume_to_liters, AppError, MovementType};
use std::collections::HashMap;
use utoipa::{OpenApi, ToSchema};
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct OrganizationOverviewDto {
    pub active_farms: i64,
    pub active_enclosures: i64,
    pub active_batches: i64,
    pub total_alive_population: i64,
    pub total_estimated_biomass_kg: Decimal,
    pub total_inventory_kg: Decimal,
    pub unread_notifications: i64,
    pub unresolved_sync_conflicts: i64,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BatchAnalyticsResponse {
    pub batch_id: Uuid,
    pub batch_code: String,
    pub status: String,
    pub parameter_version: Option<i32>,
    pub population: Option<CalculationResult<PopulationSummary>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub survival_cumulative: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub survival_net: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub mortality_rate: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub daily_mortality_rate: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub biomass: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub adg_g_per_day: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub sgr_percent_per_day: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub egg_rate: Option<CalculationResult<Decimal>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub milk_yield: Option<CalculationResult<Decimal>>,
    pub ration: Option<CalculationResult<RationRequirement>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub feeding_variance: Option<CalculationResult<Decimal>>,
    pub fcr_economic: Option<CalculationResult<FcrSummary>>,
    pub fcr_biological: Option<CalculationResult<FcrSummary>>,
    #[schema(value_type = Option<CalculationResult<String>>)]
    pub hpp_live_weight: Option<CalculationResult<Decimal>>,
    pub pnl: Option<CalculationResult<BatchPnlSummary>>,
    pub break_even: Option<CalculationResult<BreakEvenSimulation>>,
    pub escalation: Option<CalculationResult<EscalationEvaluation>>,
    pub harvest_schedule: Option<HarvestScheduleWindow>,
    pub harvest_confidence: Option<HarvestConfidenceBand>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct SimulateBreakEvenRequest {
    pub projected_additional_cost: Option<Decimal>,
    pub sellable_quantity_override: Option<Decimal>,
    pub unit_label: Option<String>,
    pub target_margin_percents: Option<Vec<Decimal>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RationPlanRequest {
    pub warehouse_id: Option<Uuid>,
    pub feed_product_id: Option<Uuid>,
    pub lead_time_days: Option<i64>,
    pub safety_stock_days: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct RationPlanResponse {
    pub batch_id: Uuid,
    pub ration: CalculationResult<RationRequirement>,
    pub stock_projection: Option<CalculationResult<FeedStockProjection>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FeedStockProjectionItemDto {
    pub warehouse_id: Uuid,
    pub warehouse_name: String,
    pub feed_product_id: Uuid,
    pub product_sku: String,
    pub product_name: String,
    pub projection: CalculationResult<FeedStockProjection>,
}

#[derive(Debug, Deserialize)]
pub struct FeedProjectionQuery {
    pub lead_time_days: Option<i64>,
    pub safety_stock_days: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BatchComparisonItemDto {
    pub batch_id: Uuid,
    pub batch_code: String,
    pub status: String,
    pub farm_id: Option<Uuid>,
    pub farm_name: Option<String>,
    pub unit_id: Option<Uuid>,
    pub enclosure_name: Option<String>,
    pub current_population: i64,
    pub estimated_biomass_kg: Option<Decimal>,
    pub survival_rate_percent: Option<Decimal>,
    pub mortality_rate_percent: Option<Decimal>,
    pub economic_fcr: Option<Decimal>,
    pub hpp_per_kg_live: Option<Decimal>,
    pub net_profit: Option<Decimal>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct FarmComparisonDto {
    pub farm_id: Uuid,
    pub farm_name: String,
    pub active_batches: i64,
    pub active_population: i64,
    pub total_estimated_biomass_kg: Decimal,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct EnclosureComparisonDto {
    pub unit_id: Uuid,
    pub enclosure_name: String,
    pub farm_id: Uuid,
    pub capacity_value: Option<Decimal>,
    pub capacity_unit: Option<String>,
    pub active_batches: i64,
    pub active_population: i64,
    pub total_estimated_biomass_kg: Decimal,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct AnalyticsComparisonsDto {
    pub batches: Vec<BatchComparisonItemDto>,
    pub by_farm: Vec<FarmComparisonDto>,
    pub by_enclosure: Vec<EnclosureComparisonDto>,
}

#[derive(Debug, Deserialize)]
pub struct CalculationRunsQuery {
    pub batch_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    pub calculation_type: Option<String>,
    pub snapshot_date: Option<NaiveDate>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
pub struct CalculationRunDto {
    pub id: Uuid,
    pub organization_id: Uuid,
    pub batch_id: Option<Uuid>,
    pub unit_id: Option<Uuid>,
    pub calculation_version_id: Uuid,
    pub formula_code: String,
    pub calculation_type: String,
    pub formula_version: i32,
    pub parameter_version: Option<i32>,
    pub input_snapshot: Value,
    pub result_snapshot: Value,
    pub assumptions: Value,
    pub sample_at: Option<DateTime<Utc>>,
    pub snapshot_date: Option<NaiveDate>,
    pub calculated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct PersistBatchSnapshotResponse {
    pub batch_id: Uuid,
    pub snapshot_date: NaiveDate,
    pub inserted_runs: usize,
}

#[derive(sqlx::FromRow)]
struct AnalyticsBatchRow {
    id: Uuid,
    batch_code: String,
    status: String,
    start_date: NaiveDate,
    target_end_date: Option<NaiveDate>,
    initial_count: i32,
    initial_avg_weight_g: Option<Decimal>,
    production_profile_id: Option<Uuid>,
    profile_version: Option<i32>,
    profile_parameters: Option<Value>,
    current_balance: i32,
}

#[derive(sqlx::FromRow)]
struct SampleRow {
    sampled_at: DateTime<Utc>,
    average_weight_g: Option<Decimal>,
    sample_count: i32,
}

#[derive(sqlx::FromRow)]
struct GuidelineRow {
    stage_name: String,
    min_weight_g: Option<Decimal>,
    max_weight_g: Option<Decimal>,
    min_age_days: Option<i32>,
    max_age_days: Option<i32>,
    feeding_rate_value: Decimal,
    feeding_rate_basis: String,
    meals_per_day: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct FeedRecordWithConv {
    fed_at: DateTime<Utc>,
    quantity: Decimal,
    unit: String,
    unit_cost: Option<Decimal>,
    factor: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct MovementBiomassRow {
    movement_type: String,
    reversed_movement_type: Option<String>,
    quantity_delta: i32,
    abw_at_event_g: Option<Decimal>,
}

fn classify_expense_bucket(costs: &mut CostBreakdown, category_code: Option<&str>, total: Decimal) {
    let normalized = category_code.unwrap_or("OTHER").trim().to_ascii_uppercase();
    match normalized.as_str() {
        "BREEDING_STOCK" | "STOCK" | "SEED" | "FINGERLING" | "DOC" => costs.stock_cost += total,
        "FEED" => costs.feed_cost += total,
        "MEDICINE" | "VACCINE" | "HEALTH" => costs.health_and_vaccine_cost += total,
        _ => costs.operational_cost += total,
    }
}

async fn load_batch_costs_and_revenue(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    batch_id: Uuid,
    batch_start_date: NaiveDate,
    feed_rows: &[FeedRecordWithConv],
) -> Result<(CostBreakdown, Decimal, Decimal), AppError> {
    let mut costs = CostBreakdown {
        stock_cost: Decimal::ZERO,
        feed_cost: Decimal::ZERO,
        health_and_vaccine_cost: Decimal::ZERO,
        operational_cost: Decimal::ZERO,
    };

    for r in feed_rows {
        if let Some(uc) = r.unit_cost {
            let kg = convert_mass_to_kg(r.quantity, &r.unit, r.factor)?;
            costs.feed_cost += (kg * uc).round_dp(2);
        }
    }

    let direct_expenses: Vec<(Option<String>, Decimal)> = sqlx::query_as(
        r#"
        SELECT ec.code, e.total_amount
        FROM expenses e
        LEFT JOIN expense_categories ec ON ec.id = e.category_id
        WHERE e.organization_id = $1 AND e.batch_id = $2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    for (cat, amt) in direct_expenses {
        classify_expense_bucket(&mut costs, cat.as_deref(), amt);
    }

    let farm_ids: Vec<Uuid> = sqlx::query_scalar(
        r#"
        SELECT DISTINCT pu.farm_id
        FROM batch_unit_assignments bua
        JOIN production_units pu
          ON pu.organization_id = bua.organization_id AND pu.id = bua.unit_id
        WHERE bua.organization_id = $1 AND bua.batch_id = $2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    if !farm_ids.is_empty() {
        let farm_expenses: Vec<(Option<Uuid>, Option<String>, Decimal)> = sqlx::query_as(
            r#"
            SELECT e.farm_id, ec.code, e.total_amount
            FROM expenses e
            LEFT JOIN expense_categories ec ON ec.id = e.category_id
            WHERE e.organization_id = $1
              AND e.batch_id IS NULL
              AND e.farm_id = ANY($2)
              AND e.expense_date >= $3
            "#,
        )
        .bind(org_id)
        .bind(&farm_ids)
        .bind(batch_start_date)
        .fetch_all(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;

        for (fid_opt, cat_code, total_amt) in farm_expenses {
            let Some(fid) = fid_opt else { continue };
            let cohorts: Vec<(Uuid, i64)> = sqlx::query_as(
                r#"
                SELECT DISTINCT b.id, COALESCE(pb.quantity, b.initial_count)::bigint
                FROM production_batches b
                JOIN batch_unit_assignments bua
                  ON bua.organization_id = b.organization_id AND bua.batch_id = b.id
                JOIN production_units pu
                  ON pu.organization_id = bua.organization_id AND pu.id = bua.unit_id
                LEFT JOIN population_balances pb
                  ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
                WHERE b.organization_id = $1
                  AND pu.farm_id = $2
                  AND b.status IN ('planned','active','harvesting')
                "#,
            )
            .bind(org_id)
            .bind(fid)
            .fetch_all(&mut *conn)
            .await
            .map_err(map_sqlx_err)?;

            let weight_sum: i64 = cohorts.iter().map(|(_, w)| (*w).max(1)).sum();
            let this_weight = cohorts
                .iter()
                .find(|(id, _)| *id == batch_id)
                .map(|(_, w)| (*w).max(1))
                .unwrap_or(0);
            if weight_sum > 0 && this_weight > 0 {
                let share = ((total_amt * Decimal::from(this_weight)) / Decimal::from(weight_sum))
                    .round_dp(2);
                classify_expense_bucket(&mut costs, cat_code.as_deref(), share);
            }
        }
    }

    let total_revenue: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(si.line_total), 0)
        FROM sale_items si
        JOIN sales s ON s.organization_id = si.organization_id AND s.id = si.sale_id
        WHERE s.organization_id = $1 AND s.batch_id = $2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let harvested_live_kg: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(CASE WHEN unit = 'g' THEN quantity / 1000 ELSE quantity END), 0)
        FROM production_outputs
        WHERE organization_id = $1
          AND batch_id = $2
          AND output_type IN ('meat','fry','cull')
          AND unit IN ('kg','g')
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    Ok((costs, total_revenue, harvested_live_kg))
}

async fn build_batch_analytics(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    batch_id: Uuid,
    now: DateTime<Utc>,
) -> Result<BatchAnalyticsResponse, AppError> {
    let batch_opt: Option<AnalyticsBatchRow> = sqlx::query_as(
        r#"
        SELECT b.id, b.batch_code, b.status, b.start_date, b.target_end_date,
               b.initial_count, b.initial_avg_weight_g, b.production_profile_id,
               spp.version AS profile_version, spp.parameters AS profile_parameters,
               COALESCE(pb.quantity, b.initial_count) AS current_balance
        FROM production_batches b
        LEFT JOIN species_production_profiles spp
          ON spp.id = b.production_profile_id AND spp.organization_id = b.organization_id
        LEFT JOIN population_balances pb
          ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
        WHERE b.organization_id = $1 AND b.id = $2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let Some(batch) = batch_opt else {
        return Err(AppError::NotFound("batch not found".into()));
    };

    let param_ver = batch.profile_version;
    let params = batch
        .profile_parameters
        .clone()
        .unwrap_or_else(|| serde_json::json!({}));

    let raw_movements: Vec<(String, i32, Option<String>)> = sqlx::query_as(
        r#"
        SELECT sm.movement_type, sm.quantity_delta, orig.movement_type AS reversed_movement_type
        FROM stock_movements sm
        LEFT JOIN stock_movements orig
          ON orig.organization_id = sm.organization_id AND orig.id = sm.reversal_of
        WHERE sm.organization_id = $1 AND sm.batch_id = $2
        ORDER BY sm.occurred_at ASC
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut ledger_entries = Vec::with_capacity(raw_movements.len());
    for (mt_str, delta, orig_str) in raw_movements {
        if let Ok(mt) = MovementType::from_db_str(&mt_str) {
            let orig_mt = orig_str
                .as_deref()
                .and_then(|s| MovementType::from_db_str(s).ok());
            ledger_entries.push(StockLedgerEntry {
                movement_type: mt,
                quantity_delta: i64::from(delta),
                reversed_movement_type: orig_mt,
            });
        }
    }

    let population = compute_population_balance(&ledger_entries, now).ok();
    let survival_cumulative = population.as_ref().and_then(|p| {
        compute_survival_rate(&p.value, SurvivalMode::CumulativeAccounted, param_ver, now).ok()
    });
    let survival_net = population.as_ref().and_then(|p| {
        compute_survival_rate(&p.value, SurvivalMode::NetRemainingStock, param_ver, now).ok()
    });
    let mortality_rate = population
        .as_ref()
        .and_then(|p| compute_mortality_rate(&p.value, param_ver, now).ok());

    let alive_pop = population
        .as_ref()
        .map(|p| p.value.current_alive)
        .unwrap_or_else(|| i64::from(batch.current_balance));
    let total_stocked = population
        .as_ref()
        .map(|p| p.value.total_stocked)
        .unwrap_or_else(|| i64::from(batch.initial_count));
    let cumulative_mort = population
        .as_ref()
        .map(|p| p.value.total_mortality)
        .unwrap_or(0);

    let today_utc = now.date_naive();
    let today_mort: i64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(quantity), 0)::bigint
        FROM mortality_records
        WHERE organization_id = $1 AND batch_id = $2
          AND (occurred_at AT TIME ZONE 'UTC')::date = $3
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(today_utc)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let prev_7d_mort: i64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(quantity), 0)::bigint
        FROM mortality_records
        WHERE organization_id = $1 AND batch_id = $2
          AND (occurred_at AT TIME ZONE 'UTC')::date >= ($3 - 7)
          AND (occurred_at AT TIME ZONE 'UTC')::date < $3
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(today_utc)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let start_of_day_pop = (alive_pop + today_mort).max(1);
    let daily_mortality_rate =
        compute_daily_mortality_rate_percent(today_mort, start_of_day_pop, param_ver, now).ok();

    let samples: Vec<SampleRow> = sqlx::query_as(
        r#"
        SELECT sampled_at, average_weight_g, sample_count
        FROM growth_samples
        WHERE organization_id = $1 AND batch_id = $2
        ORDER BY sampled_at DESC, created_at DESC
        LIMIT 2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let latest_sample = samples.first();
    let latest_sample_at = latest_sample.map(|s| s.sampled_at);
    let effective_abw_g = latest_sample
        .and_then(|s| s.average_weight_g)
        .or(batch.initial_avg_weight_g);

    let biomass = effective_abw_g.and_then(|abw| {
        compute_biomass_kg(
            &CohortBiomassInput {
                estimated_population: alive_pop,
                average_body_weight_g: abw,
                sampled_at: latest_sample_at,
            },
            param_ver,
            now,
        )
        .ok()
    });

    let growth_pair = if samples.len() >= 2 {
        match (samples[0].average_weight_g, samples[1].average_weight_g) {
            (Some(cur_abw), Some(prev_abw)) => {
                let secs = (samples[0].sampled_at - samples[1].sampled_at).num_seconds();
                (secs > 0).then(|| (prev_abw, cur_abw, Decimal::from(secs) / dec!(86400)))
            }
            _ => None,
        }
    } else if let (Some(s0), Some(init_abw)) = (latest_sample, batch.initial_avg_weight_g) {
        s0.average_weight_g.and_then(|cur_abw| {
            let start_dt = batch.start_date.and_time(NaiveTime::MIN).and_utc();
            let secs = (s0.sampled_at - start_dt).num_seconds();
            (secs > 0).then(|| (init_abw, cur_abw, Decimal::from(secs) / dec!(86400)))
        })
    } else {
        None
    };

    let adg_g_per_day = growth_pair.and_then(|(init_w, cur_w, days)| {
        compute_adg_g_per_day(init_w, cur_w, days, param_ver, now).ok()
    });
    let sgr_percent_per_day = growth_pair.and_then(|(init_w, cur_w, days)| {
        compute_sgr_percent_per_day(init_w, cur_w, days, param_ver, now).ok()
    });

    let elapsed_days = Decimal::from((today_utc - batch.start_date).num_days().max(1));
    let eggs_total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(quantity), 0) FROM production_outputs WHERE organization_id = $1 AND batch_id = $2 AND output_type = 'egg' AND unit = 'egg'",
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;
    let egg_rate = if eggs_total > Decimal::ZERO && alive_pop > 0 {
        let count_i64: i64 = eggs_total.to_string().parse().unwrap_or(0);
        compute_egg_rate_percent(count_i64, alive_pop, elapsed_days, param_ver, now).ok()
    } else {
        None
    };

    let milk_rows: Vec<(Decimal, String)> = sqlx::query_as(
        "SELECT quantity, unit FROM production_outputs WHERE organization_id = $1 AND batch_id = $2 AND output_type = 'milk'",
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;
    let mut milk_liters = Decimal::ZERO;
    for (q, u) in milk_rows {
        if let Ok(lit) = convert_volume_to_liters(q, &u) {
            milk_liters += lit;
        }
    }
    let milk_yield = if milk_liters > Decimal::ZERO && alive_pop > 0 {
        compute_milk_yield_per_head_day(milk_liters, alive_pop, elapsed_days, param_ver, now).ok()
    } else {
        None
    };

    let feed_rows: Vec<FeedRecordWithConv> = sqlx::query_as(
        r#"
        SELECT fr.fed_at, fr.quantity, fr.unit, fr.unit_cost, fuc.factor
        FROM feeding_records fr
        LEFT JOIN feed_unit_conversions fuc
          ON fuc.organization_id = fr.organization_id
         AND fuc.feed_product_id = fr.feed_product_id
         AND fuc.from_unit = fr.unit
         AND fuc.to_unit = 'kg'
        WHERE fr.organization_id = $1 AND fr.batch_id = $2
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut total_feed_kg = Decimal::ZERO;
    let mut today_feed_kg = Decimal::ZERO;
    for fr in &feed_rows {
        let kg = convert_mass_to_kg(fr.quantity, &fr.unit, fr.factor)?;
        total_feed_kg += kg;
        if fr.fed_at.date_naive() == today_utc {
            today_feed_kg += kg;
        }
    }

    let ration = if let Some(pid) = batch.production_profile_id {
        let guidelines: Vec<GuidelineRow> = sqlx::query_as(
            r#"
            SELECT gs.name AS stage_name, gs.min_weight_g, gs.max_weight_g, gs.min_age_days, gs.max_age_days,
                   fg.feeding_rate_value, fg.feeding_rate_basis, fg.meals_per_day
            FROM growth_stages gs
            JOIN feeding_guidelines fg
              ON fg.organization_id = gs.organization_id AND fg.growth_stage_id = gs.id AND fg.is_active = true
            WHERE gs.organization_id = $1 AND gs.production_profile_id = $2
            ORDER BY gs.sort_order ASC, fg.version DESC
            "#,
        )
        .bind(org_id)
        .bind(pid)
        .fetch_all(&mut *conn)
        .await
        .map_err(map_sqlx_err)?;
        let age_days = (today_utc - batch.start_date).num_days().max(0);
        guidelines
            .iter()
            .find(|g| {
                let w_ok = match effective_abw_g {
                    Some(w) => {
                        g.min_weight_g.is_none_or(|lo| w >= lo)
                            && g.max_weight_g.is_none_or(|hi| w <= hi)
                    }
                    None => g.min_weight_g.is_none() && g.max_weight_g.is_none(),
                };
                let a_ok = g.min_age_days.is_none_or(|lo| age_days >= i64::from(lo))
                    && g.max_age_days.is_none_or(|hi| age_days <= i64::from(hi));
                w_ok && a_ok
            })
            .or_else(|| guidelines.first())
            .and_then(|g| {
                FeedingRateBasis::from_db_str(&g.feeding_rate_basis)
                    .ok()
                    .and_then(|basis| {
                        compute_ration_requirement(
                            &RationInput {
                                active_population: alive_pop,
                                average_body_weight_g: effective_abw_g,
                                feeding_rate_value: g.feeding_rate_value,
                                feeding_rate_basis: basis,
                                meals_per_day: g.meals_per_day,
                                growth_stage_name: Some(g.stage_name.clone()),
                                last_sample_at: latest_sample_at,
                            },
                            param_ver,
                            now,
                        )
                        .ok()
                    })
            })
    } else {
        None
    };

    let feeding_variance = ration.as_ref().and_then(|r| {
        compute_feeding_variance_percent(today_feed_kg, r.value.daily_feed_kg, param_ver, now).ok()
    });

    let (costs, total_revenue, harvested_live_kg) =
        load_batch_costs_and_revenue(conn, org_id, batch_id, batch.start_date, &feed_rows).await?;

    let fallback_abw = batch.initial_avg_weight_g.unwrap_or(Decimal::ZERO);
    let movement_rows: Vec<MovementBiomassRow> = sqlx::query_as(
        r#"
        SELECT sm.movement_type, orig.movement_type AS reversed_movement_type, sm.quantity_delta,
               COALESCE(
                   (SELECT gs.average_weight_g
                    FROM growth_samples gs
                    WHERE gs.organization_id = sm.organization_id
                      AND gs.batch_id = sm.batch_id
                      AND gs.sampled_at <= sm.occurred_at
                    ORDER BY gs.sampled_at DESC, gs.created_at DESC
                    LIMIT 1),
                   $3
               ) AS abw_at_event_g
        FROM stock_movements sm
        LEFT JOIN stock_movements orig
          ON orig.organization_id = sm.organization_id AND orig.id = sm.reversal_of
        WHERE sm.organization_id = $1 AND sm.batch_id = $2
          AND (
              sm.movement_type IN ('additional_stock','birth','purchase','transfer_in','mortality','cull')
              OR (sm.movement_type = 'reversal' AND orig.movement_type IN ('additional_stock','birth','purchase','transfer_in','mortality','cull'))
          )
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(fallback_abw)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let thousand = Decimal::from(1000);
    let mut added_stock_bio = Decimal::ZERO;
    let mut mort_cull_bio = Decimal::ZERO;
    for mv in movement_rows {
        let etype = mv
            .reversed_movement_type
            .as_deref()
            .unwrap_or(mv.movement_type.as_str());
        let abw = mv.abw_at_event_g.unwrap_or(fallback_abw);
        match etype {
            "additional_stock" | "birth" | "purchase" | "transfer_in" => {
                added_stock_bio += (Decimal::from(mv.quantity_delta) * abw) / thousand;
            }
            "mortality" | "cull" => {
                mort_cull_bio += (Decimal::from(-mv.quantity_delta) * abw) / thousand;
            }
            _ => {}
        }
    }

    let initial_biomass_kg = (Decimal::from(batch.initial_count)
        * batch.initial_avg_weight_g.unwrap_or(Decimal::ZERO))
        / thousand;
    let standing_kg = biomass.as_ref().map(|b| b.value).unwrap_or(Decimal::ZERO);

    let fcr_input_econ = FcrInput {
        total_feed_kg,
        initial_biomass_kg,
        added_stock_biomass_kg: added_stock_bio.max(Decimal::ZERO).round_dp(3),
        current_standing_biomass_kg: standing_kg,
        harvested_biomass_kg: harvested_live_kg,
        mortality_and_cull_biomass_kg: mort_cull_bio.max(Decimal::ZERO).round_dp(3),
        mode: FcrMode::Economic,
        last_sample_at: latest_sample_at,
    };
    let fcr_economic = compute_fcr(&fcr_input_econ, param_ver, now).ok();
    let fcr_biological = compute_fcr(
        &FcrInput {
            mode: FcrMode::Biological,
            ..fcr_input_econ
        },
        param_ver,
        now,
    )
    .ok();

    let hpp_live_weight = compute_hpp_per_kg_live(
        &costs,
        harvested_live_kg,
        standing_kg,
        if harvested_live_kg > Decimal::ZERO && standing_kg == Decimal::ZERO {
            HppBasis::RealizedHarvestOnly
        } else {
            HppBasis::RealizedPlusStandingBiomass
        },
        now,
    )
    .ok();
    let pnl = compute_batch_pnl(&costs, total_revenue, now).ok();

    let total_live_kg = harvested_live_kg + standing_kg;
    let break_even = if total_live_kg > Decimal::ZERO {
        compute_break_even_price(
            &BreakEvenInput {
                costs: costs.clone(),
                projected_additional_cost: Decimal::ZERO,
                sellable_quantity: total_live_kg,
                unit_label: "kg".into(),
                target_margin_percents: vec![dec!(10), dec!(20), dec!(30)],
            },
            now,
        )
        .ok()
    } else {
        None
    };

    // Environment & health risk signals for escalation matrix
    let env_rows: Vec<(String, Decimal)> = sqlx::query_as(
        r#"
        SELECT DISTINCT ON (em.code) em.code, er.metric_value
        FROM environment_readings er
        JOIN environment_metrics em ON em.id = er.metric_id
        LEFT JOIN batch_unit_assignments bua
          ON bua.organization_id = er.organization_id
         AND bua.unit_id = er.unit_id
         AND bua.released_at IS NULL
        WHERE er.organization_id = $1
          AND (er.batch_id = $2 OR bua.batch_id = $2)
          AND er.measured_at >= ($3 - interval '48 hours')
        ORDER BY em.code ASC, er.measured_at DESC
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(now)
    .fetch_all(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let mut env_warning_count = 0usize;
    let mut env_critical_breach_count = 0usize;
    for (code, val) in env_rows {
        if let Some(ev) = evaluate_environment_reading(&code, val, &params, param_ver, now) {
            if ev.value.is_breach {
                env_critical_breach_count += 1;
            } else if ev.value.near_boundary {
                env_warning_count += 1;
            }
        }
    }

    let disease_suspected: bool = sqlx::query_scalar(
        r#"
        SELECT EXISTS(
            SELECT 1 FROM health_records
            WHERE organization_id = $1 AND batch_id = $2
              AND category = 'disease_suspected'
              AND observed_at >= ($3 - interval '7 days')
        )
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let overdue_vaccinations: i64 = sqlx::query_scalar(
        r#"
        SELECT COUNT(*)
        FROM vaccination_schedules
        WHERE organization_id = $1 AND batch_id = $2
          AND status = 'overdue'
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;

    let spike_eval = evaluate_mortality_spike(
        &MortalitySpikeInput {
            daily_mortality: today_mort,
            start_of_day_population: start_of_day_pop,
            trailing_avg_daily_mortality: Decimal::from(prev_7d_mort) / dec!(7),
            cumulative_mortality: cumulative_mort,
            total_stocked: total_stocked.max(1),
            max_daily_mortality_percent: extract_profile_decimal(
                &params,
                &[
                    "max_daily_mortality_percent",
                    "daily_mortality_alert_percent",
                ],
            ),
            max_cumulative_mortality_percent: extract_profile_decimal(
                &params,
                &[
                    "max_cumulative_mortality_percent",
                    "cumulative_mortality_alert_percent",
                ],
            ),
            spike_multiplier: extract_profile_decimal(
                &params,
                &["mortality_spike_multiplier", "spike_multiplier"],
            ),
        },
        param_ver,
        now,
    )
    .ok();

    let adg_target =
        extract_profile_decimal(&params, &["expected_adg_g_per_day", "target_adg_g_per_day"]);
    let growth_slowdown_detected = match (adg_g_per_day.as_ref(), adg_target) {
        (Some(actual), Some(target)) if target > Decimal::ZERO => {
            actual.value < target * dec!(0.75)
        }
        _ => false,
    };

    let daily_mr_val = daily_mortality_rate
        .as_ref()
        .map(|d| d.value)
        .unwrap_or(Decimal::ZERO);
    let cum_mr_val = mortality_rate
        .as_ref()
        .map(|m| m.value)
        .unwrap_or(Decimal::ZERO);

    let escalation = evaluate_escalation_status(
        &EscalationInput {
            daily_mortality_rate_percent: daily_mr_val,
            cumulative_mortality_rate_percent: cum_mr_val,
            mortality_spike_detected: spike_eval.as_ref().is_some_and(|s| s.value.is_spike),
            mortality_spike_critical: spike_eval
                .as_ref()
                .is_some_and(|s| s.value.is_spike && s.value.severity == AlertSeverity::Critical),
            env_warning_count,
            env_critical_breach_count,
            feeding_variance_percent: feeding_variance.as_ref().map(|v| v.value),
            negative_feeding_warning_threshold_percent: extract_profile_decimal(
                &params,
                &[
                    "negative_feeding_warning_percent",
                    "appetite_warning_percent",
                ],
            ),
            growth_slowdown_detected,
            disease_suspected,
            overdue_vaccinations: usize::try_from(overdue_vaccinations.max(0))
                .unwrap_or(usize::MAX),
            failure_cumulative_mortality_percent: extract_profile_decimal(
                &params,
                &[
                    "failure_cumulative_mortality_percent",
                    "max_cumulative_mortality_percent",
                ],
            ),
            cycle_failure_declared: batch.status == "cancelled",
        },
        param_ver,
        now,
    )
    .ok();

    let profile_cycle_days = extract_profile_i64(
        &params,
        &["cycle_days", "harvest_cycle_days", "target_cycle_days"],
    );
    let target_harvest_weight_g =
        extract_profile_decimal(&params, &["target_harvest_weight_g", "harvest_weight_g"]);
    let expected_adg = adg_g_per_day.as_ref().map(|a| a.value).or(adg_target);

    let harvest_schedule = compute_harvest_schedule_window(
        batch.start_date,
        batch.target_end_date,
        None,
        profile_cycle_days,
        effective_abw_g,
        target_harvest_weight_g,
        expected_adg,
        today_utc,
    )
    .ok();

    let harvest_confidence = match (harvest_schedule.as_ref(), effective_abw_g, expected_adg) {
        (Some(sched), Some(abw), Some(adg)) => {
            let assumed_sr = extract_profile_decimal(
                &params,
                &[
                    "assumed_survival_rate_percent",
                    "target_survival_rate_percent",
                ],
            )
            .or_else(|| survival_cumulative.as_ref().map(|s| s.value))
            .unwrap_or(dec!(100));
            forecast_meat_harvest(
                &MeatHarvestForecastInput {
                    current_alive_population: alive_pop,
                    current_abw_g: abw,
                    expected_adg_g_per_day: adg,
                    days_until_harvest: sched.days_until_harvest,
                    assumed_survival_rate_percent: assumed_sr.clamp(dec!(1), dec!(100)),
                    last_sample_at: latest_sample_at,
                },
                param_ver,
                now,
            )
            .ok()
            .and_then(|mf| {
                let days_since = latest_sample_at.map(|at| (now - at).num_days().max(0));
                compute_harvest_confidence_and_grade(
                    &HarvestConfidenceInput {
                        projected_population: mf.value.projected_population,
                        projected_abw_g: mf.value.projected_abw_g,
                        sample_count_last_weigh: latest_sample.map(|s| i64::from(s.sample_count)),
                        days_since_last_sample: days_since,
                        observed_sample_cv_percent: None,
                        profile_abw_spread_percent: None,
                        size_grades: Vec::new(),
                    },
                    Some(&params),
                )
                .ok()
            })
        }
        _ => None,
    };

    Ok(BatchAnalyticsResponse {
        batch_id: batch.id,
        batch_code: batch.batch_code,
        status: batch.status,
        parameter_version: param_ver,
        population,
        survival_cumulative,
        survival_net,
        mortality_rate,
        daily_mortality_rate,
        biomass,
        adg_g_per_day,
        sgr_percent_per_day,
        egg_rate,
        milk_yield,
        ration,
        feeding_variance,
        fcr_economic,
        fcr_biological,
        hpp_live_weight,
        pnl,
        break_even,
        escalation,
        harvest_schedule,
        harvest_confidence,
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/analytics/overview",
    responses((status = 200, body = OrganizationOverviewDto)),
    tag = "Analytics"
)]
pub async fn get_analytics_overview<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<OrganizationOverviewDto>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let active_farms: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM farms WHERE organization_id = $1 AND status = 'active'",
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let active_enclosures: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM production_units WHERE organization_id = $1 AND status = 'active'",
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let active_batches: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM production_batches WHERE organization_id = $1 AND status IN ('active','harvesting')",
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let batch_bio_rows: Vec<(i32, Option<Decimal>)> = sqlx::query_as(
        r#"
        SELECT COALESCE(pb.quantity, b.initial_count),
               COALESCE(
                   (SELECT gs.average_weight_g FROM growth_samples gs
                    WHERE gs.organization_id = b.organization_id AND gs.batch_id = b.id
                    ORDER BY gs.sampled_at DESC LIMIT 1),
                   b.initial_avg_weight_g
               )
        FROM production_batches b
        LEFT JOIN population_balances pb
          ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
        WHERE b.organization_id = $1 AND b.status IN ('active','harvesting')
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let now = Utc::now();
    let mut total_alive_population = 0i64;
    let mut total_estimated_biomass_kg = Decimal::ZERO;
    for (pop, abw_opt) in batch_bio_rows {
        let p = i64::from(pop);
        total_alive_population += p;
        if let Some(abw) = abw_opt {
            if let Ok(bio) = compute_biomass_kg(
                &CohortBiomassInput {
                    estimated_population: p,
                    average_body_weight_g: abw,
                    sampled_at: None,
                },
                None,
                now,
            ) {
                total_estimated_biomass_kg += bio.value;
            }
        }
    }

    let total_inventory_kg: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(SUM(quantity), 0) FROM inventory_balances WHERE organization_id = $1",
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let unread_notifications: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE organization_id = $1 AND channel = 'in_app' AND read_at IS NULL",
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let unresolved_sync_conflicts: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sync_conflicts WHERE organization_id = $1 AND resolved_at IS NULL",
    )
    .bind(auth.organization_id.0)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    Ok(Json(OrganizationOverviewDto {
        active_farms,
        active_enclosures,
        active_batches,
        total_alive_population,
        total_estimated_biomass_kg: total_estimated_biomass_kg.round_dp(3),
        total_inventory_kg: total_inventory_kg.round_dp(3),
        unread_notifications,
        unresolved_sync_conflicts,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/batches/{id}/analytics",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = BatchAnalyticsResponse), (status = 404, body = ErrorEnvelope)),
    tag = "Analytics"
)]
pub async fn get_batch_analytics<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
) -> Result<Json<BatchAnalyticsResponse>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;
    let dto = build_batch_analytics(&mut tx, auth.organization_id.0, batch_id, Utc::now())
        .await
        .map_err(ApiError)?;
    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(dto))
}

#[utoipa::path(
    post,
    path = "/api/v1/batches/{id}/break-even-simulation",
    params(("id" = Uuid, Path, description = "Batch ID")),
    request_body = SimulateBreakEvenRequest,
    responses(
        (status = 200, body = CalculationResult<BreakEvenSimulation>),
        (status = 400, body = ErrorEnvelope),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Analytics"
)]
pub async fn simulate_batch_break_even<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Json(req): Json<SimulateBreakEvenRequest>,
) -> Result<Json<CalculationResult<BreakEvenSimulation>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let now = Utc::now();
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let analytics = build_batch_analytics(&mut tx, auth.organization_id.0, batch_id, now)
        .await
        .map_err(ApiError)?;

    let batch_start: NaiveDate = sqlx::query_scalar(
        "SELECT start_date FROM production_batches WHERE organization_id = $1 AND id = $2",
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let feed_rows: Vec<FeedRecordWithConv> = sqlx::query_as(
        r#"
        SELECT fr.fed_at, fr.quantity, fr.unit, fr.unit_cost, fuc.factor
        FROM feeding_records fr
        LEFT JOIN feed_unit_conversions fuc
          ON fuc.organization_id = fr.organization_id
         AND fuc.feed_product_id = fr.feed_product_id
         AND fuc.from_unit = fr.unit
         AND fuc.to_unit = 'kg'
        WHERE fr.organization_id = $1 AND fr.batch_id = $2
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(batch_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let (costs, _rev, harvested_live_kg) = load_batch_costs_and_revenue(
        &mut tx,
        auth.organization_id.0,
        batch_id,
        batch_start,
        &feed_rows,
    )
    .await
    .map_err(ApiError)?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let standing_kg = analytics
        .biomass
        .as_ref()
        .map(|b| b.value)
        .unwrap_or(Decimal::ZERO);
    let qty = req
        .sellable_quantity_override
        .unwrap_or(harvested_live_kg + standing_kg);
    let sim = compute_break_even_price(
        &BreakEvenInput {
            costs,
            projected_additional_cost: req.projected_additional_cost.unwrap_or(Decimal::ZERO),
            sellable_quantity: qty,
            unit_label: req.unit_label.unwrap_or_else(|| "kg".into()),
            target_margin_percents: req
                .target_margin_percents
                .unwrap_or_else(|| vec![dec!(10), dec!(20), dec!(30)]),
        },
        now,
    )
    .map_err(|e| ApiError(AppError::Validation(e.to_string())))?;

    Ok(Json(sim))
}

#[utoipa::path(
    post,
    path = "/api/v1/batches/{id}/ration-plan",
    params(("id" = Uuid, Path, description = "Batch ID")),
    request_body = RationPlanRequest,
    responses(
        (status = 200, body = RationPlanResponse),
        (status = 404, body = ErrorEnvelope)
    ),
    tag = "Analytics"
)]
pub async fn compute_batch_ration_plan<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
    Json(req): Json<RationPlanRequest>,
) -> Result<Json<RationPlanResponse>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let now = Utc::now();
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let analytics = build_batch_analytics(&mut tx, auth.organization_id.0, batch_id, now)
        .await
        .map_err(ApiError)?;

    let ration = analytics.ration.ok_or_else(|| {
        ApiError(AppError::NotFound(
            "no active growth stage / feeding guideline found on batch profile".into(),
        ))
    })?;

    let stock_projection = if let (Some(wh_id), Some(fp_id)) =
        (req.warehouse_id, req.feed_product_id)
    {
        let available_kg: Decimal = sqlx::query_scalar(
            "SELECT COALESCE(SUM(quantity), 0) FROM inventory_balances WHERE organization_id = $1 AND warehouse_id = $2 AND feed_product_id = $3",
        )
        .bind(auth.organization_id.0)
        .bind(wh_id)
        .bind(fp_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        let min_stock_kg: Option<Decimal> = sqlx::query_scalar(
            "SELECT min_stock_kg FROM feed_products WHERE organization_id = $1 AND id = $2",
        )
        .bind(auth.organization_id.0)
        .bind(fp_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?
        .flatten();

        let recent_rows: Vec<(Decimal, String, Option<Decimal>)> = sqlx::query_as(
            r#"
            SELECT fr.quantity, fr.unit, fuc.factor
            FROM feeding_records fr
            LEFT JOIN feed_unit_conversions fuc
              ON fuc.organization_id = fr.organization_id
             AND fuc.feed_product_id = fr.feed_product_id
             AND fuc.from_unit = fr.unit
             AND fuc.to_unit = 'kg'
            WHERE fr.organization_id = $1 AND fr.warehouse_id = $2 AND fr.feed_product_id = $3
              AND fr.fed_at >= ($4 - interval '7 days')
            "#,
        )
        .bind(auth.organization_id.0)
        .bind(wh_id)
        .bind(fp_id)
        .bind(now)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| ApiError(map_sqlx_err(e)))?;

        let mut trailing_7d_consumed_kg = Decimal::ZERO;
        for (q, u, factor) in recent_rows {
            trailing_7d_consumed_kg += convert_mass_to_kg(q, &u, factor).map_err(ApiError)?;
        }

        Some(
            compute_feed_stock_projection(
                &FeedStockProjectionInput {
                    available_kg,
                    trailing_7d_consumed_kg,
                    next_phase_daily_need_kg: Some(ration.value.daily_feed_kg),
                    lead_time_days: req.lead_time_days.unwrap_or(3),
                    safety_stock_days: req.safety_stock_days.unwrap_or(2),
                    configured_min_stock_kg: min_stock_kg,
                },
                analytics.parameter_version,
                now,
            )
            .map_err(|e| ApiError(AppError::Validation(e.to_string())))?,
        )
    } else {
        None
    };

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    Ok(Json(RationPlanResponse {
        batch_id,
        ration,
        stock_projection,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/analytics/feed-stock-projections",
    responses((status = 200, body = [FeedStockProjectionItemDto])),
    tag = "Analytics"
)]
pub async fn list_feed_stock_projections<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<FeedProjectionQuery>,
) -> Result<Json<Vec<FeedStockProjectionItemDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let now = Utc::now();
    let lead_days = query.lead_time_days.unwrap_or(3).max(0);
    let safety_days = query.safety_stock_days.unwrap_or(2).max(0);

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    #[derive(sqlx::FromRow)]
    struct StockBalAgg {
        warehouse_id: Uuid,
        warehouse_name: String,
        feed_product_id: Uuid,
        product_sku: String,
        product_name: String,
        min_stock_kg: Option<Decimal>,
        available_kg: Decimal,
    }

    let balances: Vec<StockBalAgg> = sqlx::query_as(
        r#"
        SELECT ib.warehouse_id, w.name AS warehouse_name,
               ib.feed_product_id, fp.sku AS product_sku, fp.name AS product_name,
               fp.min_stock_kg, COALESCE(SUM(ib.quantity), 0) AS available_kg
        FROM inventory_balances ib
        JOIN warehouses w ON w.id = ib.warehouse_id AND w.organization_id = ib.organization_id
        JOIN feed_products fp ON fp.id = ib.feed_product_id AND fp.organization_id = ib.organization_id
        WHERE ib.organization_id = $1 AND fp.is_active = true
        GROUP BY ib.warehouse_id, w.name, ib.feed_product_id, fp.sku, fp.name, fp.min_stock_kg
        ORDER BY w.name ASC, fp.name ASC
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    #[derive(sqlx::FromRow)]
    struct RecentUse {
        warehouse_id: Uuid,
        feed_product_id: Uuid,
        quantity: Decimal,
        unit: String,
        factor: Option<Decimal>,
    }

    let recent_uses: Vec<RecentUse> = sqlx::query_as(
        r#"
        SELECT fr.warehouse_id, fr.feed_product_id, fr.quantity, fr.unit, fuc.factor
        FROM feeding_records fr
        LEFT JOIN feed_unit_conversions fuc
          ON fuc.organization_id = fr.organization_id
         AND fuc.feed_product_id = fr.feed_product_id
         AND fuc.from_unit = fr.unit
         AND fuc.to_unit = 'kg'
        WHERE fr.organization_id = $1
          AND fr.warehouse_id IS NOT NULL
          AND fr.fed_at >= ($2 - interval '7 days')
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(now)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut use_by_wh_prod: HashMap<(Uuid, Uuid), Decimal> = HashMap::new();
    for ru in recent_uses {
        if let Ok(kg) = convert_mass_to_kg(ru.quantity, &ru.unit, ru.factor) {
            *use_by_wh_prod
                .entry((ru.warehouse_id, ru.feed_product_id))
                .or_insert(Decimal::ZERO) += kg;
        }
    }

    let mut items = Vec::with_capacity(balances.len());
    for bal in balances {
        let trailing_7d = use_by_wh_prod
            .get(&(bal.warehouse_id, bal.feed_product_id))
            .copied()
            .unwrap_or(Decimal::ZERO);
        if let Ok(proj) = compute_feed_stock_projection(
            &FeedStockProjectionInput {
                available_kg: bal.available_kg,
                trailing_7d_consumed_kg: trailing_7d,
                next_phase_daily_need_kg: None,
                lead_time_days: lead_days,
                safety_stock_days: safety_days,
                configured_min_stock_kg: bal.min_stock_kg,
            },
            None,
            now,
        ) {
            items.push(FeedStockProjectionItemDto {
                warehouse_id: bal.warehouse_id,
                warehouse_name: bal.warehouse_name,
                feed_product_id: bal.feed_product_id,
                product_sku: bal.product_sku,
                product_name: bal.product_name,
                projection: proj,
            });
        }
    }

    Ok(Json(items))
}

#[utoipa::path(
    get,
    path = "/api/v1/analytics/comparisons",
    responses((status = 200, body = AnalyticsComparisonsDto)),
    tag = "Analytics"
)]
pub async fn get_analytics_comparisons<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
) -> Result<Json<AnalyticsComparisonsDto>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let now = Utc::now();
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    #[derive(sqlx::FromRow)]
    struct BatchCtxRow {
        batch_id: Uuid,
        farm_id: Option<Uuid>,
        farm_name: Option<String>,
        unit_id: Option<Uuid>,
        enclosure_name: Option<String>,
    }

    let batch_rows: Vec<BatchCtxRow> = sqlx::query_as(
        r#"
        SELECT b.id AS batch_id,
               pu.farm_id,
               f.name AS farm_name,
               pu.id AS unit_id,
               pu.name AS enclosure_name
        FROM production_batches b
        LEFT JOIN batch_unit_assignments bua
          ON bua.organization_id = b.organization_id
         AND bua.batch_id = b.id
         AND bua.released_at IS NULL
        LEFT JOIN production_units pu
          ON pu.organization_id = bua.organization_id AND pu.id = bua.unit_id
        LEFT JOIN farms f
          ON f.organization_id = pu.organization_id AND f.id = pu.farm_id
        WHERE b.organization_id = $1
        ORDER BY b.created_at DESC
        LIMIT 50
        "#,
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut batch_items = Vec::with_capacity(batch_rows.len());
    for row in batch_rows {
        let a = build_batch_analytics(&mut tx, auth.organization_id.0, row.batch_id, now)
            .await
            .map_err(ApiError)?;
        batch_items.push(BatchComparisonItemDto {
            batch_id: a.batch_id,
            batch_code: a.batch_code,
            status: a.status,
            farm_id: row.farm_id,
            farm_name: row.farm_name,
            unit_id: row.unit_id,
            enclosure_name: row.enclosure_name,
            current_population: a
                .population
                .as_ref()
                .map(|p| p.value.current_alive)
                .unwrap_or(0),
            estimated_biomass_kg: a.biomass.as_ref().map(|b| b.value),
            survival_rate_percent: a.survival_cumulative.as_ref().map(|s| s.value),
            mortality_rate_percent: a.mortality_rate.as_ref().map(|m| m.value),
            economic_fcr: a.fcr_economic.as_ref().map(|f| f.value.fcr),
            hpp_per_kg_live: a.hpp_live_weight.as_ref().map(|h| h.value),
            net_profit: a.pnl.as_ref().map(|p| p.value.net_profit),
        });
    }

    #[derive(sqlx::FromRow)]
    struct EncMeta {
        id: Uuid,
        name: String,
        farm_id: Uuid,
        capacity_value: Option<Decimal>,
        capacity_unit: Option<String>,
    }

    let enclosures: Vec<EncMeta> = sqlx::query_as(
        "SELECT id, name, farm_id, capacity_value, capacity_unit FROM production_units WHERE organization_id = $1 AND status = 'active'",
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    let farms: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM farms WHERE organization_id = $1 AND status = 'active'",
    )
    .bind(auth.organization_id.0)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;

    let mut by_farm = Vec::with_capacity(farms.len());
    for (fid, fname) in farms {
        let mut active_cnt = 0i64;
        let mut pop_sum = 0i64;
        let mut bio_sum = Decimal::ZERO;
        for b in batch_items.iter().filter(|b| {
            b.farm_id == Some(fid) && matches!(b.status.as_str(), "active" | "harvesting")
        }) {
            active_cnt += 1;
            pop_sum += b.current_population;
            bio_sum += b.estimated_biomass_kg.unwrap_or(Decimal::ZERO);
        }
        by_farm.push(FarmComparisonDto {
            farm_id: fid,
            farm_name: fname,
            active_batches: active_cnt,
            active_population: pop_sum,
            total_estimated_biomass_kg: bio_sum.round_dp(3),
        });
    }

    let mut by_enclosure = Vec::with_capacity(enclosures.len());
    for enc in enclosures {
        let mut active_cnt = 0i64;
        let mut pop_sum = 0i64;
        let mut bio_sum = Decimal::ZERO;
        for b in batch_items.iter().filter(|b| {
            b.unit_id == Some(enc.id) && matches!(b.status.as_str(), "active" | "harvesting")
        }) {
            active_cnt += 1;
            pop_sum += b.current_population;
            bio_sum += b.estimated_biomass_kg.unwrap_or(Decimal::ZERO);
        }
        by_enclosure.push(EnclosureComparisonDto {
            unit_id: enc.id,
            enclosure_name: enc.name,
            farm_id: enc.farm_id,
            capacity_value: enc.capacity_value,
            capacity_unit: enc.capacity_unit,
            active_batches: active_cnt,
            active_population: pop_sum,
            total_estimated_biomass_kg: bio_sum.round_dp(3),
        });
    }

    Ok(Json(AnalyticsComparisonsDto {
        batches: batch_items,
        by_farm,
        by_enclosure,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/analytics/calculation-runs",
    responses((status = 200, body = [CalculationRunDto])),
    tag = "Analytics"
)]
pub async fn list_calculation_runs<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Query(query): Query<CalculationRunsQuery>,
) -> Result<Json<Vec<CalculationRunDto>>, ApiError> {
    auth.require(Permission::AnalyticsRead).map_err(ApiError)?;
    let limit = query.limit.unwrap_or(100).clamp(1, 200);
    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let rows: Vec<CalculationRunDto> = sqlx::query_as(
        r#"
        SELECT cr.id, cr.organization_id, cr.batch_id, cr.unit_id, cr.calculation_version_id,
               cv.code AS formula_code, cr.calculation_type, cr.formula_version,
               cr.parameter_version, cr.input_snapshot, cr.result_snapshot, cr.assumptions,
               cr.sample_at, cr.snapshot_date, cr.calculated_at
        FROM calculation_runs cr
        JOIN calculation_versions cv ON cv.id = cr.calculation_version_id
        WHERE cr.organization_id = $1
          AND ($2::uuid IS NULL OR cr.batch_id = $2)
          AND ($3::uuid IS NULL OR cr.unit_id = $3)
          AND ($4::text IS NULL OR cr.calculation_type = $4)
          AND ($5::date IS NULL OR cr.snapshot_date = $5)
        ORDER BY cr.calculated_at DESC
        LIMIT $6
        "#,
    )
    .bind(auth.organization_id.0)
    .bind(query.batch_id)
    .bind(query.unit_id)
    .bind(query.calculation_type.as_deref())
    .bind(query.snapshot_date)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(rows))
}

async fn insert_batch_snapshot_run<T: Serialize>(
    conn: &mut sqlx::PgConnection,
    org_id: Uuid,
    batch_id: Uuid,
    versions: &HashMap<String, Uuid>,
    calc_type: &str,
    calc: &CalculationResult<T>,
    snapshot_date: NaiveDate,
) -> Result<bool, AppError> {
    let Some(&version_id) = versions.get(&calc.formula_code) else {
        return Ok(false);
    };
    let res = sqlx::query(
        r#"
        INSERT INTO calculation_runs (
            organization_id, batch_id, calculation_version_id, calculation_type,
            formula_version, parameter_version, input_snapshot, result_snapshot,
            assumptions, sample_at, snapshot_date, calculated_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        ON CONFLICT (organization_id, batch_id, calculation_version_id, calculation_type, snapshot_date)
          WHERE batch_id IS NOT NULL AND snapshot_date IS NOT NULL
        DO NOTHING
        "#,
    )
    .bind(org_id)
    .bind(batch_id)
    .bind(version_id)
    .bind(calc_type)
    .bind(calc.formula_version)
    .bind(calc.parameter_version)
    .bind(serde_json::json!({ "source": "on_demand_snapshot" }))
    .bind(serde_json::json!({ "value": calc.value, "unit": calc.unit }))
    .bind(serde_json::to_value(&calc.assumptions).unwrap_or_default())
    .bind(calc.assumptions.last_sample_at)
    .bind(snapshot_date)
    .bind(calc.calculated_at)
    .execute(&mut *conn)
    .await
    .map_err(map_sqlx_err)?;
    Ok(res.rows_affected() > 0)
}

#[utoipa::path(
    post,
    path = "/api/v1/analytics/batches/{id}/snapshot",
    params(("id" = Uuid, Path, description = "Batch ID")),
    responses((status = 200, body = PersistBatchSnapshotResponse)),
    tag = "Analytics"
)]
pub async fn persist_batch_snapshot<S: AppBackendState>(
    State(state): State<S>,
    auth: AuthPrincipal,
    Path(batch_id): Path<Uuid>,
) -> Result<Json<PersistBatchSnapshotResponse>, ApiError> {
    auth.require(Permission::ProductionWrite)
        .map_err(ApiError)?;
    let now = Utc::now();
    let snapshot_date = now.date_naive();

    let mut tx = auth
        .context()
        .begin_tx(state.pool())
        .await
        .map_err(ApiError)?;

    let ver_rows: Vec<(String, Uuid)> = sqlx::query_as(
        r#"
        SELECT DISTINCT ON (code) code, id
        FROM calculation_versions
        WHERE effective_until IS NULL OR effective_until > now()
        ORDER BY code ASC, version DESC
        "#,
    )
    .fetch_all(&mut *tx)
    .await
    .map_err(|e| ApiError(map_sqlx_err(e)))?;
    let versions: HashMap<String, Uuid> = ver_rows.into_iter().collect();

    let analytics = build_batch_analytics(&mut tx, auth.organization_id.0, batch_id, now)
        .await
        .map_err(ApiError)?;

    let mut inserted_runs = 0usize;
    if let Some(ref c) = analytics.population {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "population",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.survival_cumulative {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "survival_rate",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.mortality_rate {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "mortality_rate",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.daily_mortality_rate {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "daily_mortality_rate",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.biomass {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "biomass",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.adg_g_per_day {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "weight_gain",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.sgr_percent_per_day {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "sgr",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.ration {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "ration_requirement",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.feeding_variance {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "feeding_variance",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.fcr_economic {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "fcr",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.hpp_live_weight {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "hpp",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.pnl {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "profitability",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.break_even {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "break_even_price",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }
    if let Some(ref c) = analytics.escalation {
        if insert_batch_snapshot_run(
            &mut tx,
            auth.organization_id.0,
            batch_id,
            &versions,
            "escalation_status",
            c,
            snapshot_date,
        )
        .await
        .map_err(ApiError)?
        {
            inserted_runs += 1;
        }
    }

    tx.commit().await.map_err(|e| ApiError(map_sqlx_err(e)))?;
    Ok(Json(PersistBatchSnapshotResponse {
        batch_id,
        snapshot_date,
        inserted_runs,
    }))
}

pub fn router<S: AppBackendState>() -> Router<S> {
    Router::new()
        .route(
            "/api/v1/analytics/overview",
            get(get_analytics_overview::<S>),
        )
        .route(
            "/api/v1/batches/{id}/analytics",
            get(get_batch_analytics::<S>),
        )
        .route(
            "/api/v1/batches/{id}/break-even-simulation",
            post(simulate_batch_break_even::<S>),
        )
        .route(
            "/api/v1/batches/{id}/ration-plan",
            post(compute_batch_ration_plan::<S>),
        )
        .route(
            "/api/v1/analytics/feed-stock-projections",
            get(list_feed_stock_projections::<S>),
        )
        .route(
            "/api/v1/analytics/comparisons",
            get(get_analytics_comparisons::<S>),
        )
        .route(
            "/api/v1/analytics/calculation-runs",
            get(list_calculation_runs::<S>),
        )
        .route(
            "/api/v1/analytics/batches/{id}/snapshot",
            post(persist_batch_snapshot::<S>),
        )
}

#[derive(OpenApi)]
#[openapi(
    paths(
        get_analytics_overview,
        get_batch_analytics,
        simulate_batch_break_even,
        compute_batch_ration_plan,
        list_feed_stock_projections,
        get_analytics_comparisons,
        list_calculation_runs,
        persist_batch_snapshot
    ),
    components(schemas(
        OrganizationOverviewDto,
        BatchAnalyticsResponse,
        SimulateBreakEvenRequest,
        RationPlanRequest,
        RationPlanResponse,
        FeedStockProjectionItemDto,
        FeedStockProjection,
        BatchComparisonItemDto,
        FarmComparisonDto,
        EnclosureComparisonDto,
        AnalyticsComparisonsDto,
        CalculationRunDto,
        PersistBatchSnapshotResponse,
        RationRequirement,
        FeedingRateBasis,
        BreakEvenSimulation,
        mod_calculation::MarginTargetPrice,
        EscalationEvaluation,
        mod_calculation::EscalationLevel,
        HarvestConfidenceBand,
        mod_calculation::ConfidenceLevel,
        HarvestScheduleWindow,
        PopulationSummary,
        FcrSummary,
        BatchPnlSummary,
        CalculationResult<String>,
        CalculationResult<PopulationSummary>,
        CalculationResult<RationRequirement>,
        CalculationResult<FeedStockProjection>,
        CalculationResult<FcrSummary>,
        CalculationResult<BatchPnlSummary>,
        CalculationResult<BreakEvenSimulation>,
        CalculationResult<EscalationEvaluation>,
        ErrorEnvelope
    ))
)]
pub struct AnalyticsApi;
