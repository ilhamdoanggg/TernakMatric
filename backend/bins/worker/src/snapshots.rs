use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use infra_db::with_organization;
use mod_calculation::{
    compute_adg_g_per_day, compute_batch_pnl, compute_biomass_kg, compute_break_even_price,
    compute_daily_mortality_rate_percent, compute_egg_rate_percent,
    compute_enclosure_total_biomass_kg, compute_fcr, compute_feeding_variance_percent,
    compute_harvest_schedule_window, compute_hpp_per_kg_live, compute_hpp_per_output_unit,
    compute_milk_yield_per_head_day, compute_mortality_rate, compute_population_balance,
    compute_ration_requirement, compute_sgr_percent_per_day, compute_survival_rate,
    evaluate_environment_reading, evaluate_escalation_status, evaluate_mortality_spike,
    evaluate_multi_batch_enclosure_capacity, extract_profile_decimal, extract_profile_i64,
    forecast_egg_output, forecast_meat_harvest, forecast_milk_output, AlertSeverity,
    BreakEvenInput, CalculationResult, CohortBiomassInput, CostBreakdown,
    EnclosureCohortOccupancyInput, EscalationInput, FcrInput, FcrMode, FeedingRateBasis, HppBasis,
    MeatHarvestForecastInput, MortalitySpikeInput, PopulationSummary, RationInput,
    StockLedgerEntry, SurvivalMode, UnitCapacitySpec,
};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::Serialize;
use serde_json::Value;
use shared_kernel::{convert_mass_to_kg, convert_volume_to_liters, MovementType, OrganizationId};
use sqlx::{PgConnection, PgPool};
use std::collections::HashMap;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct ActiveBatchSnapshotRow {
    id: Uuid,
    status: String,
    production_profile_id: Option<Uuid>,
    start_date: NaiveDate,
    target_end_date: Option<NaiveDate>,
    initial_count: i32,
    initial_avg_weight_g: Option<Decimal>,
    profile_version: Option<i32>,
    profile_parameters: Option<Value>,
    projected_pop: i32,
}

#[derive(sqlx::FromRow)]
struct SnapshotGuidelineRow {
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
struct SnapshotFeedRow {
    feed_product_id: Uuid,
    fed_at: DateTime<Utc>,
    quantity: Decimal,
    unit: String,
    unit_cost: Option<Decimal>,
}

struct BatchCohortSummary {
    alive_pop: i64,
    effective_abw_g: Option<Decimal>,
    latest_sample_at: Option<DateTime<Utc>>,
    param_version: Option<i32>,
    profile_parameters: Option<Value>,
}

#[derive(sqlx::FromRow)]
struct ActiveUnitRow {
    unit_id: Uuid,
    capacity_value: Option<Decimal>,
    capacity_unit: Option<String>,
    area_m2: Option<Decimal>,
    volume_m3: Option<Decimal>,
}

pub async fn run_daily_snapshots(pool: &PgPool) -> Result<usize, sqlx::Error> {
    let org_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM organizations WHERE status = 'active'")
            .fetch_all(pool)
            .await?;

    let version_rows: Vec<(String, Uuid)> = sqlx::query_as(
        r#"
        SELECT DISTINCT ON (code) code, id
        FROM calculation_versions
        WHERE effective_until IS NULL OR effective_until > now()
        ORDER BY code ASC, version DESC
        "#,
    )
    .fetch_all(pool)
    .await?;

    let versions: HashMap<String, Uuid> = version_rows.into_iter().collect();
    if versions.is_empty() {
        return Ok(0);
    }

    let now = Utc::now();
    let snapshot_date = now.date_naive();
    let mut snapshots_written = 0usize;

    for org_id in org_ids {
        let mut tx = pool.begin().await?;
        let org = OrganizationId(org_id);
        with_organization(&mut *tx, org).await?;

        let conv_rows: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
            r#"
            SELECT feed_product_id, from_unit, factor
            FROM feed_unit_conversions
            WHERE organization_id = $1 AND to_unit = 'kg'
            "#,
        )
        .bind(org_id)
        .fetch_all(&mut *tx)
        .await?;
        let mut conv_map: HashMap<(Uuid, String), Decimal> = HashMap::new();
        for (fp_id, unit, factor) in conv_rows {
            conv_map.insert((fp_id, unit.to_ascii_lowercase()), factor);
        }

        let batches: Vec<ActiveBatchSnapshotRow> = sqlx::query_as(
            r#"
            SELECT b.id, b.status, b.production_profile_id, b.start_date, b.target_end_date,
                   b.initial_count, b.initial_avg_weight_g,
                   spp.version AS profile_version,
                   spp.parameters AS profile_parameters,
                   COALESCE(pb.quantity, b.initial_count) AS projected_pop
            FROM production_batches b
            LEFT JOIN species_production_profiles spp
              ON spp.id = b.production_profile_id AND spp.organization_id = b.organization_id
            LEFT JOIN population_balances pb
              ON pb.organization_id = b.organization_id AND pb.batch_id = b.id
            WHERE b.organization_id = $1 AND b.status IN ('active', 'harvesting')
            "#,
        )
        .bind(org_id)
        .fetch_all(&mut *tx)
        .await?;

        let mut latest_abw_by_batch: HashMap<Uuid, BatchCohortSummary> = HashMap::new();

        for batch in batches {
            let param_ver = batch.profile_version;
            let params = batch
                .profile_parameters
                .unwrap_or_else(|| serde_json::json!({}));

            // 1. Population, Survival Rate, Mortality Rate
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
            .bind(batch.id)
            .fetch_all(&mut *tx)
            .await?;

            let mut entries = Vec::with_capacity(raw_movements.len());
            for (mt_str, delta, orig_mt_str) in raw_movements {
                if let Ok(mt) = MovementType::from_db_str(&mt_str) {
                    let orig_mt = orig_mt_str
                        .as_deref()
                        .and_then(|s| MovementType::from_db_str(s).ok());
                    entries.push(StockLedgerEntry {
                        movement_type: mt,
                        quantity_delta: i64::from(delta),
                        reversed_movement_type: orig_mt,
                    });
                }
            }

            let pop_summary: Option<PopulationSummary> = if entries.is_empty() {
                None
            } else if let Ok(pop_res) = compute_population_balance(&entries, now) {
                if save_batch_calc_result(
                    &mut tx,
                    org,
                    batch.id,
                    &versions,
                    "population",
                    serde_json::json!({ "movements_count": entries.len() }),
                    &pop_res,
                    None,
                    snapshot_date,
                )
                .await?
                {
                    snapshots_written += 1;
                }

                if let Ok(sr_cum) = compute_survival_rate(
                    &pop_res.value,
                    SurvivalMode::CumulativeAccounted,
                    param_ver,
                    now,
                ) {
                    let sr_net = compute_survival_rate(
                        &pop_res.value,
                        SurvivalMode::NetRemainingStock,
                        param_ver,
                        now,
                    )
                    .ok()
                    .map(|r| r.value);
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "survival_rate",
                        serde_json::json!({
                            "total_stocked": pop_res.value.total_stocked,
                            "current_alive": pop_res.value.current_alive,
                            "harvested_or_sold": pop_res.value.total_harvested_or_sold,
                            "transferred_out": pop_res.value.total_transferred_out,
                            "net_remaining_stock_percent": sr_net,
                        }),
                        &sr_cum,
                        None,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }

                if let Ok(mr_res) = compute_mortality_rate(&pop_res.value, param_ver, now) {
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "mortality_rate",
                        serde_json::json!({
                            "total_mortality": pop_res.value.total_mortality,
                            "total_stocked": pop_res.value.total_stocked,
                        }),
                        &mr_res,
                        None,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }

                Some(pop_res.value)
            } else {
                None
            };

            let alive_pop = pop_summary
                .as_ref()
                .map(|p| p.current_alive)
                .unwrap_or_else(|| i64::from(batch.projected_pop));

            // 2. Growth samples -> BIOMASS_ESTIMATE, WEIGHT_GAIN (ADG), SGR
            let samples: Vec<(DateTime<Utc>, Option<Decimal>)> = sqlx::query_as(
                r#"
                SELECT sampled_at, average_weight_g
                FROM growth_samples
                WHERE organization_id = $1 AND batch_id = $2
                ORDER BY sampled_at DESC, created_at DESC
                LIMIT 2
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .fetch_all(&mut *tx)
            .await?;

            let latest_sample_at = samples.first().map(|(at, _)| *at);
            let effective_abw_g = samples
                .first()
                .and_then(|(_, w)| *w)
                .or(batch.initial_avg_weight_g);

            latest_abw_by_batch.insert(
                batch.id,
                BatchCohortSummary {
                    alive_pop,
                    effective_abw_g,
                    latest_sample_at,
                    param_version: param_ver,
                    profile_parameters: Some(params.clone()),
                },
            );

            if let Some(abw_g) = effective_abw_g {
                if let Ok(bio_res) = compute_biomass_kg(
                    &CohortBiomassInput {
                        estimated_population: alive_pop,
                        average_body_weight_g: abw_g,
                        sampled_at: latest_sample_at,
                    },
                    param_ver,
                    now,
                ) {
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "biomass",
                        serde_json::json!({
                            "population": alive_pop,
                            "abw_g": abw_g,
                            "from_initial_weight": latest_sample_at.is_none(),
                        }),
                        &bio_res,
                        latest_sample_at,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
            }

            let mut observed_adg: Option<Decimal> = None;
            if let Some((prev_abw, cur_abw, days, prev_at)) =
                resolve_growth_pair(&samples, batch.initial_avg_weight_g, batch.start_date)
            {
                if let Ok(adg_res) = compute_adg_g_per_day(prev_abw, cur_abw, days, param_ver, now)
                {
                    observed_adg = Some(adg_res.value);
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "weight_gain",
                        serde_json::json!({
                            "initial_abw_g": prev_abw,
                            "final_abw_g": cur_abw,
                            "days": days.round_dp(3),
                            "previous_at": prev_at,
                        }),
                        &adg_res,
                        latest_sample_at,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
                if let Ok(sgr_res) =
                    compute_sgr_percent_per_day(prev_abw, cur_abw, days, param_ver, now)
                {
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "sgr",
                        serde_json::json!({
                            "initial_abw_g": prev_abw,
                            "final_abw_g": cur_abw,
                            "days": days.round_dp(3),
                            "previous_at": prev_at,
                        }),
                        &sgr_res,
                        latest_sample_at,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
            }

            // 3. Feed conversion + Ration & Variance + Daily Mortality & Escalation + Costs + Outputs + HPP + P&L + Forecasts
            let feed_rows: Vec<SnapshotFeedRow> = sqlx::query_as(
                r#"
                SELECT feed_product_id, fed_at, quantity, unit, unit_cost
                FROM feeding_records
                WHERE organization_id = $1 AND batch_id = $2
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .fetch_all(&mut *tx)
            .await?;

            let mut total_feed_kg = Decimal::ZERO;
            let mut today_feed_kg = Decimal::ZERO;
            let mut feed_record_cost = Decimal::ZERO;
            for fr in feed_rows {
                let factor = conv_map
                    .get(&(fr.feed_product_id, fr.unit.to_ascii_lowercase()))
                    .copied();
                if let Ok(kg) = convert_mass_to_kg(fr.quantity, &fr.unit, factor) {
                    total_feed_kg += kg;
                    if fr.fed_at.date_naive() == snapshot_date {
                        today_feed_kg += kg;
                    }
                    if let Some(uc) = fr.unit_cost {
                        feed_record_cost += kg * uc;
                    }
                } else if let Some(uc) = fr.unit_cost {
                    feed_record_cost += fr.quantity * uc;
                }
            }

            let output_rows: Vec<(String, Decimal, String)> = sqlx::query_as(
                r#"
                SELECT output_type, quantity, unit
                FROM production_outputs
                WHERE organization_id = $1 AND batch_id = $2
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .fetch_all(&mut *tx)
            .await?;

            let mut harvested_meat_kg = Decimal::ZERO;
            let mut eggs_collected = Decimal::ZERO;
            let mut has_egg_output = false;
            let mut milk_liters = Decimal::ZERO;
            let mut has_milk_output = false;

            for (out_type, qty, unit) in output_rows {
                match out_type.as_str() {
                    "meat" | "fry" | "cull" => {
                        let factor = match unit.as_str() {
                            "kg" => Some(Decimal::ONE),
                            "g" => Some(dec!(0.001)),
                            _ => None,
                        };
                        if let Some(f) = factor {
                            harvested_meat_kg += qty * f;
                        }
                    }
                    "egg" => {
                        has_egg_output = true;
                        if unit == "egg" {
                            eggs_collected += qty;
                        }
                    }
                    "milk" => {
                        has_milk_output = true;
                        if let Ok(liters) = convert_volume_to_liters(qty, &unit) {
                            milk_liters += liters;
                        }
                    }
                    _ => {}
                }
            }

            let standing_biomass_kg = effective_abw_g
                .map(|abw| (Decimal::from(alive_pop) * abw) / dec!(1000))
                .unwrap_or(Decimal::ZERO);
            let initial_biomass_kg = (Decimal::from(batch.initial_count)
                * batch.initial_avg_weight_g.unwrap_or(Decimal::ZERO))
                / dec!(1000);
            let mortality_and_cull_head = pop_summary
                .as_ref()
                .map(|p| p.total_mortality + p.total_culled)
                .unwrap_or(0);
            let mortality_and_cull_biomass_kg = effective_abw_g
                .map(|abw| (Decimal::from(mortality_and_cull_head) * abw) / dec!(1000))
                .unwrap_or(Decimal::ZERO);

            if total_feed_kg > Decimal::ZERO || harvested_meat_kg > Decimal::ZERO {
                if let Ok(fcr_econ) = compute_fcr(
                    &FcrInput {
                        total_feed_kg,
                        initial_biomass_kg,
                        added_stock_biomass_kg: Decimal::ZERO,
                        current_standing_biomass_kg: standing_biomass_kg,
                        harvested_biomass_kg: harvested_meat_kg,
                        mortality_and_cull_biomass_kg,
                        mode: FcrMode::Economic,
                        last_sample_at: latest_sample_at,
                    },
                    param_ver,
                    now,
                ) {
                    let fcr_bio = compute_fcr(
                        &FcrInput {
                            total_feed_kg,
                            initial_biomass_kg,
                            added_stock_biomass_kg: Decimal::ZERO,
                            current_standing_biomass_kg: standing_biomass_kg,
                            harvested_biomass_kg: harvested_meat_kg,
                            mortality_and_cull_biomass_kg,
                            mode: FcrMode::Biological,
                            last_sample_at: latest_sample_at,
                        },
                        param_ver,
                        now,
                    )
                    .ok()
                    .map(|r| r.value.fcr);

                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "fcr",
                        serde_json::json!({
                            "total_feed_kg": total_feed_kg.round_dp(3),
                            "standing_biomass_kg": standing_biomass_kg.round_dp(3),
                            "harvested_biomass_kg": harvested_meat_kg.round_dp(3),
                            "initial_biomass_kg": initial_biomass_kg.round_dp(3),
                            "biological_fcr": fcr_bio,
                        }),
                        &fcr_econ,
                        latest_sample_at,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
            }

            let elapsed_cycle_days =
                Decimal::from((snapshot_date - batch.start_date).num_days().max(1));
            let mut observed_egg_rate: Option<Decimal> = None;
            if has_egg_output && alive_pop > 0 {
                let eggs_i64: i64 = eggs_collected.round_dp(0).to_string().parse().unwrap_or(0);
                if let Ok(egg_res) = compute_egg_rate_percent(
                    eggs_i64,
                    alive_pop,
                    elapsed_cycle_days,
                    param_ver,
                    now,
                ) {
                    observed_egg_rate = Some(egg_res.value);
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "egg_rate",
                        serde_json::json!({
                            "eggs_collected": eggs_i64,
                            "laying_population": alive_pop,
                            "days": elapsed_cycle_days,
                        }),
                        &egg_res,
                        None,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
            }

            let mut observed_milk_yield: Option<Decimal> = None;
            if has_milk_output && alive_pop > 0 {
                if let Ok(milk_res) = compute_milk_yield_per_head_day(
                    milk_liters,
                    alive_pop,
                    elapsed_cycle_days,
                    param_ver,
                    now,
                ) {
                    observed_milk_yield = Some(milk_res.value);
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "milk_yield",
                        serde_json::json!({
                            "milk_liters": milk_liters,
                            "lactating_population": alive_pop,
                            "days": elapsed_cycle_days,
                        }),
                        &milk_res,
                        None,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
            }

            // 3.5 Ration requirement, feeding variance, daily mortality rate, and 4-level escalation status
            let mut feeding_var_pct: Option<Decimal> = None;
            if let Some(pid) = batch.production_profile_id {
                let guidelines: Vec<SnapshotGuidelineRow> = sqlx::query_as(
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
                .fetch_all(&mut *tx)
                .await?;
                let age_days = (snapshot_date - batch.start_date).num_days().max(0);
                if let Some(g) = guidelines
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
                {
                    if let Ok(basis) = FeedingRateBasis::from_db_str(&g.feeding_rate_basis) {
                        if let Ok(ration_res) = compute_ration_requirement(
                            &RationInput {
                                active_population: alive_pop.max(0),
                                average_body_weight_g: effective_abw_g,
                                feeding_rate_value: g.feeding_rate_value,
                                feeding_rate_basis: basis,
                                meals_per_day: g.meals_per_day,
                                growth_stage_name: Some(g.stage_name.clone()),
                                last_sample_at: latest_sample_at,
                            },
                            param_ver,
                            now,
                        ) {
                            if save_batch_calc_result(
                                &mut tx,
                                org,
                                batch.id,
                                &versions,
                                "ration_requirement",
                                serde_json::json!({
                                    "active_population": alive_pop,
                                    "abw_g": effective_abw_g,
                                    "stage": g.stage_name,
                                    "rate_basis": g.feeding_rate_basis,
                                    "rate_value": g.feeding_rate_value,
                                }),
                                &ration_res,
                                latest_sample_at,
                                snapshot_date,
                            )
                            .await?
                            {
                                snapshots_written += 1;
                            }

                            if ration_res.value.daily_feed_kg > Decimal::ZERO {
                                if let Ok(var_res) = compute_feeding_variance_percent(
                                    today_feed_kg,
                                    ration_res.value.daily_feed_kg,
                                    param_ver,
                                    now,
                                ) {
                                    feeding_var_pct = Some(var_res.value);
                                    if save_batch_calc_result(
                                        &mut tx,
                                        org,
                                        batch.id,
                                        &versions,
                                        "feeding_variance",
                                        serde_json::json!({
                                            "actual_feed_today_kg": today_feed_kg.round_dp(3),
                                            "recommended_daily_feed_kg": ration_res.value.daily_feed_kg,
                                        }),
                                        &var_res,
                                        None,
                                        snapshot_date,
                                    )
                                    .await?
                                    {
                                        snapshots_written += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let today_mort: i64 = sqlx::query_scalar(
                r#"
                SELECT COALESCE(SUM(quantity), 0)::bigint
                FROM mortality_records
                WHERE organization_id = $1 AND batch_id = $2
                  AND (occurred_at AT TIME ZONE 'UTC')::date = $3
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .bind(snapshot_date)
            .fetch_one(&mut *tx)
            .await?;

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
            .bind(batch.id)
            .bind(snapshot_date)
            .fetch_one(&mut *tx)
            .await?;

            let start_of_day_pop = (alive_pop + today_mort).max(1);
            let daily_mr_res =
                compute_daily_mortality_rate_percent(today_mort, start_of_day_pop, param_ver, now)
                    .ok();
            if let Some(ref dmr) = daily_mr_res {
                if save_batch_calc_result(
                    &mut tx,
                    org,
                    batch.id,
                    &versions,
                    "daily_mortality_rate",
                    serde_json::json!({
                        "daily_mortality": today_mort,
                        "start_of_day_population": start_of_day_pop,
                    }),
                    dmr,
                    None,
                    snapshot_date,
                )
                .await?
                {
                    snapshots_written += 1;
                }
            }

            let total_stocked_val = pop_summary
                .as_ref()
                .map(|p| p.total_stocked)
                .unwrap_or_else(|| i64::from(batch.initial_count))
                .max(1);
            let cum_mort_val = pop_summary
                .as_ref()
                .map(|p| p.total_mortality)
                .unwrap_or(0)
                .max(0);
            let cum_mr_val = pop_summary
                .as_ref()
                .and_then(|p| compute_mortality_rate(p, param_ver, now).ok())
                .map(|r| r.value)
                .unwrap_or(Decimal::ZERO);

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
                  AND (er.recorded_at AT TIME ZONE 'UTC')::date = $3
                ORDER BY em.code ASC, er.recorded_at DESC
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .bind(snapshot_date)
            .fetch_all(&mut *tx)
            .await?;

            let mut env_warning_count = 0usize;
            let mut env_critical_breach_count = 0usize;
            for (metric_code, metric_val) in env_rows {
                if let Some(ev) =
                    evaluate_environment_reading(&metric_code, metric_val, &params, param_ver, now)
                {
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
            .bind(batch.id)
            .bind(now)
            .fetch_one(&mut *tx)
            .await?;

            let overdue_vaccinations: i64 = sqlx::query_scalar(
                r#"
                SELECT COUNT(*)
                FROM vaccination_schedules
                WHERE organization_id = $1 AND batch_id = $2
                  AND status = 'overdue'
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .fetch_one(&mut *tx)
            .await?;

            let spike_eval = evaluate_mortality_spike(
                &MortalitySpikeInput {
                    daily_mortality: today_mort,
                    start_of_day_population: start_of_day_pop,
                    trailing_avg_daily_mortality: Decimal::from(prev_7d_mort) / dec!(7),
                    cumulative_mortality: cum_mort_val,
                    total_stocked: total_stocked_val,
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

            let adg_target = extract_profile_decimal(
                &params,
                &["expected_adg_g_per_day", "target_adg_g_per_day"],
            );
            let growth_slowdown_detected = match (observed_adg, adg_target) {
                (Some(actual), Some(target)) if target > Decimal::ZERO => {
                    actual < target * dec!(0.75)
                }
                _ => false,
            };

            if let Ok(esc_res) = evaluate_escalation_status(
                &EscalationInput {
                    daily_mortality_rate_percent: daily_mr_res
                        .as_ref()
                        .map(|r| r.value)
                        .unwrap_or(Decimal::ZERO),
                    cumulative_mortality_rate_percent: cum_mr_val,
                    mortality_spike_detected: spike_eval.as_ref().is_some_and(|s| s.value.is_spike),
                    mortality_spike_critical: spike_eval.as_ref().is_some_and(|s| {
                        s.value.is_spike && s.value.severity == AlertSeverity::Critical
                    }),
                    env_warning_count,
                    env_critical_breach_count,
                    feeding_variance_percent: feeding_var_pct,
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
            ) {
                if save_batch_calc_result(
                    &mut tx,
                    org,
                    batch.id,
                    &versions,
                    "escalation_status",
                    serde_json::json!({
                        "env_warning_count": env_warning_count,
                        "env_critical_breach_count": env_critical_breach_count,
                        "disease_suspected": disease_suspected,
                        "overdue_vaccinations": overdue_vaccinations,
                        "growth_slowdown_detected": growth_slowdown_detected,
                    }),
                    &esc_res,
                    None,
                    snapshot_date,
                )
                .await?
                {
                    snapshots_written += 1;
                }
            }

            // 4. Finance, HPP & Break-Even Price
            let expense_rows: Vec<(Option<String>, Decimal)> = sqlx::query_as(
                r#"
                SELECT ec.code, e.total_amount
                FROM expenses e
                LEFT JOIN expense_categories ec ON ec.id = e.category_id
                WHERE e.organization_id = $1 AND e.batch_id = $2
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .fetch_all(&mut *tx)
            .await?;

            let mut stock_cost = Decimal::ZERO;
            let mut feed_exp_cost = feed_record_cost;
            let mut health_cost = Decimal::ZERO;
            let mut operational_cost = Decimal::ZERO;
            let mut add_bucket = |cat_code: Option<&str>, amt: Decimal| {
                let norm = cat_code.unwrap_or("OTHER").trim().to_ascii_uppercase();
                match norm.as_str() {
                    "BREEDING_STOCK" | "STOCK" | "SEED" | "FINGERLING" | "DOC" => stock_cost += amt,
                    "FEED" => feed_exp_cost += amt,
                    "MEDICINE" | "VACCINE" | "HEALTH" => health_cost += amt,
                    _ => operational_cost += amt,
                }
            };
            for (cat_code, amt) in expense_rows {
                add_bucket(cat_code.as_deref(), amt);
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
            .bind(batch.id)
            .fetch_all(&mut *tx)
            .await?;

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
                .bind(batch.start_date)
                .fetch_all(&mut *tx)
                .await?;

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
                    .fetch_all(&mut *tx)
                    .await?;

                    let weight_sum: i64 = cohorts.iter().map(|(_, w)| (*w).max(1)).sum();
                    let this_weight = cohorts
                        .iter()
                        .find(|(id, _)| *id == batch.id)
                        .map(|(_, w)| (*w).max(1))
                        .unwrap_or(0);
                    if weight_sum > 0 && this_weight > 0 {
                        let share = ((total_amt * Decimal::from(this_weight))
                            / Decimal::from(weight_sum))
                        .round_dp(2);
                        add_bucket(cat_code.as_deref(), share);
                    }
                }
            }

            let costs = CostBreakdown {
                stock_cost: stock_cost.round_dp(2),
                feed_cost: feed_exp_cost.round_dp(2),
                health_and_vaccine_cost: health_cost.round_dp(2),
                operational_cost: operational_cost.round_dp(2),
            };

            let revenue: Decimal = sqlx::query_scalar(
                r#"
                SELECT COALESCE(SUM(si.line_total), 0)
                FROM sale_items si
                JOIN sales s ON s.id = si.sale_id AND s.organization_id = si.organization_id
                WHERE s.organization_id = $1 AND s.batch_id = $2
                "#,
            )
            .bind(org_id)
            .bind(batch.id)
            .fetch_one(&mut *tx)
            .await?;

            if costs.total() > Decimal::ZERO || revenue > Decimal::ZERO {
                if let Ok(mut pnl_res) = compute_batch_pnl(&costs, revenue, now) {
                    pnl_res.parameter_version = param_ver;
                    if save_batch_calc_result(
                        &mut tx,
                        org,
                        batch.id,
                        &versions,
                        "profitability",
                        serde_json::json!({ "costs": costs, "revenue": revenue }),
                        &pnl_res,
                        None,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }

                if costs.total() > Decimal::ZERO {
                    if harvested_meat_kg > Decimal::ZERO || standing_biomass_kg > Decimal::ZERO {
                        let basis = if harvested_meat_kg > Decimal::ZERO
                            && standing_biomass_kg == Decimal::ZERO
                        {
                            HppBasis::RealizedHarvestOnly
                        } else {
                            HppBasis::RealizedPlusStandingBiomass
                        };
                        if let Ok(mut hpp_res) = compute_hpp_per_kg_live(
                            &costs,
                            harvested_meat_kg,
                            standing_biomass_kg,
                            basis,
                            now,
                        ) {
                            hpp_res.parameter_version = param_ver;
                            if save_batch_calc_result(
                                &mut tx,
                                org,
                                batch.id,
                                &versions,
                                "hpp",
                                serde_json::json!({
                                    "costs": costs,
                                    "harvested_live_kg": harvested_meat_kg,
                                    "standing_biomass_kg": standing_biomass_kg,
                                }),
                                &hpp_res,
                                latest_sample_at,
                                snapshot_date,
                            )
                            .await?
                            {
                                snapshots_written += 1;
                            }
                        }
                    } else if eggs_collected > Decimal::ZERO || milk_liters > Decimal::ZERO {
                        let (qty, unit_label) = if milk_liters > Decimal::ZERO {
                            (milk_liters, "liter")
                        } else {
                            (eggs_collected, "egg")
                        };
                        if let Ok(mut hpp_res) =
                            compute_hpp_per_output_unit(&costs, qty, unit_label, now)
                        {
                            hpp_res.parameter_version = param_ver;
                            if save_batch_calc_result(
                                &mut tx,
                                org,
                                batch.id,
                                &versions,
                                "hpp",
                                serde_json::json!({
                                    "costs": costs,
                                    "output_quantity": qty,
                                    "unit": unit_label,
                                }),
                                &hpp_res,
                                None,
                                snapshot_date,
                            )
                            .await?
                            {
                                snapshots_written += 1;
                            }
                        }
                    }

                    let (sellable_qty, be_unit) = if harvested_meat_kg > Decimal::ZERO
                        || standing_biomass_kg > Decimal::ZERO
                    {
                        (harvested_meat_kg + standing_biomass_kg, "kg")
                    } else if milk_liters > Decimal::ZERO {
                        (milk_liters, "liter")
                    } else {
                        (eggs_collected, "egg")
                    };
                    if sellable_qty > Decimal::ZERO {
                        if let Ok(mut be_res) = compute_break_even_price(
                            &BreakEvenInput {
                                costs: costs.clone(),
                                projected_additional_cost: Decimal::ZERO,
                                sellable_quantity: sellable_qty,
                                unit_label: be_unit.into(),
                                target_margin_percents: vec![dec!(10), dec!(20), dec!(30)],
                            },
                            now,
                        ) {
                            be_res.parameter_version = param_ver;
                            if save_batch_calc_result(
                                &mut tx,
                                org,
                                batch.id,
                                &versions,
                                "break_even_price",
                                serde_json::json!({
                                    "costs": costs,
                                    "sellable_quantity": sellable_qty,
                                    "unit_label": be_unit,
                                }),
                                &be_res,
                                latest_sample_at,
                                snapshot_date,
                            )
                            .await?
                            {
                                snapshots_written += 1;
                            }
                        }
                    }
                }
            }

            // 5. Harvest / Egg / Milk Forecast (using compute_harvest_schedule_window)
            let profile_cycle_days =
                extract_profile_i64(&params, &["target_cycle_days", "cycle_days"]);
            let target_harvest_weight_g = extract_profile_decimal(
                &params,
                &[
                    "target_harvest_weight_g",
                    "target_weight_g",
                    "market_weight_g",
                ],
            );
            let profile_adg = extract_profile_decimal(
                &params,
                &["expected_adg_g_per_day", "target_adg_g_per_day"],
            )
            .or(observed_adg);

            if let Ok(window) = compute_harvest_schedule_window(
                batch.start_date,
                batch.target_end_date,
                None,
                profile_cycle_days,
                effective_abw_g,
                target_harvest_weight_g,
                profile_adg,
                snapshot_date,
            ) {
                let days_until_harvest = window.days_until_harvest;
                let profile_sr = extract_profile_decimal(
                    &params,
                    &[
                        "assumed_survival_rate_percent",
                        "target_survival_rate_percent",
                    ],
                )
                .or_else(|| {
                    pop_summary.as_ref().and_then(|p| {
                        compute_survival_rate(p, SurvivalMode::CumulativeAccounted, param_ver, now)
                            .ok()
                            .map(|r| r.value)
                    })
                });

                if let (Some(abw), Some(adg), Some(sr)) = (effective_abw_g, profile_adg, profile_sr)
                {
                    if let Ok(fc_res) = forecast_meat_harvest(
                        &MeatHarvestForecastInput {
                            current_alive_population: alive_pop,
                            current_abw_g: abw,
                            expected_adg_g_per_day: adg,
                            days_until_harvest,
                            assumed_survival_rate_percent: sr,
                            last_sample_at: latest_sample_at,
                        },
                        param_ver,
                        now,
                    ) {
                        if save_batch_calc_result(
                            &mut tx,
                            org,
                            batch.id,
                            &versions,
                            "harvest_forecast",
                            serde_json::json!({
                                "days_until_harvest": days_until_harvest,
                                "estimated_harvest_date": window.estimated_harvest_date,
                                "harvest_reminder_date": window.harvest_reminder_date,
                                "is_h14_window": window.is_h14_window,
                                "current_abw_g": abw,
                                "expected_adg_g_per_day": adg,
                                "assumed_survival_rate_percent": sr,
                            }),
                            &fc_res,
                            latest_sample_at,
                            snapshot_date,
                        )
                        .await?
                        {
                            snapshots_written += 1;
                        }
                    }
                } else if let Some(egg_rate) = extract_profile_decimal(
                    &params,
                    &["expected_egg_rate_percent", "target_egg_rate_percent"],
                )
                .or(observed_egg_rate)
                {
                    if let Ok(egg_fc) =
                        forecast_egg_output(alive_pop, egg_rate, days_until_harvest, param_ver, now)
                    {
                        if save_batch_calc_result(
                            &mut tx,
                            org,
                            batch.id,
                            &versions,
                            "harvest_forecast",
                            serde_json::json!({
                                "days_until_harvest": days_until_harvest,
                                "estimated_harvest_date": window.estimated_harvest_date,
                                "harvest_reminder_date": window.harvest_reminder_date,
                                "is_h14_window": window.is_h14_window,
                                "expected_egg_rate_percent": egg_rate,
                            }),
                            &egg_fc,
                            None,
                            snapshot_date,
                        )
                        .await?
                        {
                            snapshots_written += 1;
                        }
                    }
                } else if let Some(milk_yield) = extract_profile_decimal(
                    &params,
                    &[
                        "expected_milk_yield_liter_per_head_day",
                        "expected_milk_yield_per_head_day",
                        "milk_yield_liter_per_day",
                    ],
                )
                .or(observed_milk_yield)
                {
                    if let Ok(milk_fc) = forecast_milk_output(
                        alive_pop,
                        milk_yield,
                        days_until_harvest,
                        param_ver,
                        now,
                    ) {
                        if save_batch_calc_result(
                            &mut tx,
                            org,
                            batch.id,
                            &versions,
                            "harvest_forecast",
                            serde_json::json!({
                                "days_until_harvest": days_until_harvest,
                                "estimated_harvest_date": window.estimated_harvest_date,
                                "harvest_reminder_date": window.harvest_reminder_date,
                                "is_h14_window": window.is_h14_window,
                                "expected_milk_yield_liter_per_head_day": milk_yield,
                            }),
                            &milk_fc,
                            None,
                            snapshot_date,
                        )
                        .await?
                        {
                            snapshots_written += 1;
                        }
                    }
                }
            }
        }

        // 6. Enclosure multi-cohort biomass & capacity daily snapshots
        let active_units: Vec<ActiveUnitRow> = sqlx::query_as(
            r#"
            SELECT pu.id AS unit_id, pu.capacity_value, pu.capacity_unit, pu.area_m2, pu.volume_m3
            FROM production_units pu
            WHERE pu.organization_id = $1
              AND pu.status = 'active'
              AND EXISTS (
                  SELECT 1 FROM batch_unit_assignments bua
                  WHERE bua.organization_id = pu.organization_id
                    AND bua.unit_id = pu.id
                    AND bua.released_at IS NULL
              )
            "#,
        )
        .bind(org_id)
        .fetch_all(&mut *tx)
        .await?;

        for unit in active_units {
            let assigned_batches: Vec<Uuid> = sqlx::query_scalar(
                r#"
                SELECT batch_id FROM batch_unit_assignments
                WHERE organization_id = $1 AND unit_id = $2 AND released_at IS NULL
                "#,
            )
            .bind(org_id)
            .bind(unit.unit_id)
            .fetch_all(&mut *tx)
            .await?;

            let mut total_heads = 0i64;
            let mut cohorts = Vec::new();
            let mut occ_inputs = Vec::new();
            let mut unit_param_ver = None;

            for b_id in &assigned_batches {
                if let Some(summary) = latest_abw_by_batch.get(b_id) {
                    total_heads += summary.alive_pop;
                    if unit_param_ver.is_none() {
                        unit_param_ver = summary.param_version;
                    }
                    occ_inputs.push(EnclosureCohortOccupancyInput {
                        population_head: summary.alive_pop,
                        average_body_weight_g: summary.effective_abw_g,
                        allocated_units: None,
                        profile_parameters: summary.profile_parameters.clone(),
                    });
                    if let Some(abw) = summary.effective_abw_g {
                        cohorts.push(CohortBiomassInput {
                            estimated_population: summary.alive_pop,
                            average_body_weight_g: abw,
                            sampled_at: summary.latest_sample_at,
                        });
                    }
                }
            }

            if !cohorts.is_empty() {
                if let Ok(encl_bio) =
                    compute_enclosure_total_biomass_kg(&cohorts, unit_param_ver, now)
                {
                    if save_unit_calc_result(
                        &mut tx,
                        org,
                        unit.unit_id,
                        &versions,
                        "biomass",
                        serde_json::json!({ "active_cohorts": cohorts.len(), "total_heads": total_heads }),
                        &encl_bio,
                        encl_bio.assumptions.last_sample_at,
                        snapshot_date,
                    )
                    .await?
                    {
                        snapshots_written += 1;
                    }
                }
            }

            let spec = UnitCapacitySpec {
                capacity_value: unit.capacity_value,
                capacity_unit: unit.capacity_unit.clone(),
                area_m2: unit.area_m2,
                volume_m3: unit.volume_m3,
                target_profile_parameters: None,
                target_profile_version: unit_param_ver,
            };
            if let Ok(multi_cap) = evaluate_multi_batch_enclosure_capacity(
                &spec,
                &occ_inputs,
                None,
                Some(Decimal::ZERO),
                now,
            ) {
                if save_unit_calc_result(
                    &mut tx,
                    org,
                    unit.unit_id,
                    &versions,
                    "capacity",
                    serde_json::json!({
                        "max_capacity": multi_cap.evaluation.value.max_capacity,
                        "capacity_unit": multi_cap.capacity_unit,
                        "current_occupancy": multi_cap.evaluation.value.current_occupancy,
                        "utilization_percent": multi_cap.evaluation.value.utilization_percent,
                    }),
                    &multi_cap.evaluation,
                    None,
                    snapshot_date,
                )
                .await?
                {
                    snapshots_written += 1;
                }
            }
        }

        tx.commit().await?;
    }

    Ok(snapshots_written)
}

fn resolve_growth_pair(
    samples_desc: &[(DateTime<Utc>, Option<Decimal>)],
    initial_avg_weight_g: Option<Decimal>,
    start_date: NaiveDate,
) -> Option<(Decimal, Decimal, Decimal, DateTime<Utc>)> {
    if samples_desc.len() >= 2 {
        let (cur_at, Some(cur_abw)) = samples_desc[0] else {
            return None;
        };
        let (prev_at, Some(prev_abw)) = samples_desc[1] else {
            return None;
        };
        let secs = (cur_at - prev_at).num_seconds();
        if secs > 0 {
            let days = Decimal::from(secs) / dec!(86400);
            return Some((prev_abw, cur_abw, days, prev_at));
        }
    } else if let (Some((cur_at, Some(cur_abw))), Some(init_abw)) =
        (samples_desc.first().copied(), initial_avg_weight_g)
    {
        let start_dt = start_date.and_time(NaiveTime::MIN).and_utc();
        let secs = (cur_at - start_dt).num_seconds();
        if secs > 0 {
            let days = Decimal::from(secs) / dec!(86400);
            return Some((init_abw, cur_abw, days, start_dt));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
async fn save_batch_calc_result<T: Serialize>(
    conn: &mut PgConnection,
    org: OrganizationId,
    batch_id: Uuid,
    versions: &HashMap<String, Uuid>,
    calc_type: &str,
    input_snapshot: Value,
    res: &CalculationResult<T>,
    sample_at: Option<DateTime<Utc>>,
    snapshot_date: NaiveDate,
) -> Result<bool, sqlx::Error> {
    let Some(&version_id) = versions.get(&res.formula_code) else {
        tracing::warn!(formula_code = %res.formula_code, "calculation_version missing; skipping snapshot");
        return Ok(false);
    };
    let result_snapshot = serde_json::json!({
        "value": res.value,
        "unit": res.unit,
        "formula_code": res.formula_code,
    });
    let assumptions = serde_json::to_value(&res.assumptions).unwrap_or_default();

    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"
        INSERT INTO calculation_runs (
            organization_id, batch_id, calculation_version_id, calculation_type,
            formula_version, parameter_version, input_snapshot, result_snapshot,
            assumptions, sample_at, calculated_at, snapshot_date
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        ON CONFLICT (organization_id, batch_id, calculation_version_id, calculation_type, snapshot_date)
          WHERE batch_id IS NOT NULL AND snapshot_date IS NOT NULL
        DO NOTHING
        RETURNING id
        "#,
    )
    .bind(org.0)
    .bind(batch_id)
    .bind(version_id)
    .bind(calc_type)
    .bind(res.formula_version)
    .bind(res.parameter_version)
    .bind(input_snapshot)
    .bind(result_snapshot)
    .bind(assumptions)
    .bind(sample_at)
    .bind(res.calculated_at)
    .bind(snapshot_date)
    .fetch_optional(conn)
    .await?;

    Ok(inserted.is_some())
}

#[allow(clippy::too_many_arguments)]
async fn save_unit_calc_result<T: Serialize>(
    conn: &mut PgConnection,
    org: OrganizationId,
    unit_id: Uuid,
    versions: &HashMap<String, Uuid>,
    calc_type: &str,
    input_snapshot: Value,
    res: &CalculationResult<T>,
    sample_at: Option<DateTime<Utc>>,
    snapshot_date: NaiveDate,
) -> Result<bool, sqlx::Error> {
    let Some(&version_id) = versions.get(&res.formula_code) else {
        tracing::warn!(formula_code = %res.formula_code, "calculation_version missing; skipping unit snapshot");
        return Ok(false);
    };
    let result_snapshot = serde_json::json!({
        "value": res.value,
        "unit": res.unit,
        "formula_code": res.formula_code,
    });
    let assumptions = serde_json::to_value(&res.assumptions).unwrap_or_default();

    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"
        INSERT INTO calculation_runs (
            organization_id, unit_id, calculation_version_id, calculation_type,
            formula_version, parameter_version, input_snapshot, result_snapshot,
            assumptions, sample_at, calculated_at, snapshot_date
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
        ON CONFLICT (organization_id, unit_id, calculation_version_id, calculation_type, snapshot_date)
          WHERE unit_id IS NOT NULL AND snapshot_date IS NOT NULL
        DO NOTHING
        RETURNING id
        "#,
    )
    .bind(org.0)
    .bind(unit_id)
    .bind(version_id)
    .bind(calc_type)
    .bind(res.formula_version)
    .bind(res.parameter_version)
    .bind(input_snapshot)
    .bind(result_snapshot)
    .bind(assumptions)
    .bind(sample_at)
    .bind(res.calculated_at)
    .bind(snapshot_date)
    .fetch_optional(conn)
    .await?;

    Ok(inserted.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn test_resolve_growth_pair_from_samples_and_initial() {
        let t1 = Utc.with_ymd_and_hms(2026, 11, 10, 12, 0, 0).unwrap();
        let t2 = Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap();

        let pair = resolve_growth_pair(
            &[(t2, Some(dec!(250))), (t1, Some(dec!(100)))],
            Some(dec!(10)),
            NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(pair.0, dec!(100));
        assert_eq!(pair.1, dec!(250));
        assert_eq!(pair.2, dec!(10));

        let fallback = resolve_growth_pair(
            &[(t1, Some(dec!(100)))],
            Some(dec!(10)),
            NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
        )
        .unwrap();
        assert_eq!(fallback.0, dec!(10));
        assert_eq!(fallback.1, dec!(100));
        assert_eq!(fallback.2, dec!(9.5));
    }
}
