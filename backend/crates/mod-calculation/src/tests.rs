use crate::*;
use chrono::{TimeZone, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use shared_kernel::MovementType;

fn fixed_time() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 24, 12, 0, 0).unwrap()
}

#[test]
fn test_enclosure_geometry_and_multi_batch_capacity() {
    let rect = compute_enclosure_geometry(
        &EnclosureGeometry::Rectangle {
            length_m: dec!(10),
            width_m: dec!(5),
            average_depth_m: Some(dec!(1.2)),
        },
        fixed_time(),
    )
    .unwrap();
    assert_eq!(rect.value.area_m2, dec!(50.000));
    assert_eq!(rect.value.volume_m3, Some(dec!(60.000)));

    let ok_cap =
        evaluate_enclosure_capacity(dec!(1500), dec!(1000), dec!(400), Some(1), fixed_time())
            .unwrap();
    assert!(ok_cap.value.fits);
    assert_eq!(ok_cap.value.utilization_percent, dec!(93.33));

    let overflow_cap =
        evaluate_enclosure_capacity(dec!(1500), dec!(1200), dec!(400), Some(1), fixed_time())
            .unwrap();
    assert!(!overflow_cap.value.fits);
}

#[test]
fn test_population_and_survival_across_partial_harvest_and_egg_collection() {
    let entries = vec![
        StockLedgerEntry::new(MovementType::InitialStock, 1000),
        StockLedgerEntry::new(MovementType::Mortality, -30),
        StockLedgerEntry::new(MovementType::Harvest, -200),
        StockLedgerEntry::new(MovementType::EggCollection, 800), // must NOT affect headcount
    ];
    let pop = compute_population_balance(&entries, fixed_time()).unwrap();
    assert_eq!(pop.value.current_alive, 770);
    assert_eq!(pop.value.total_stocked, 1000);
    assert_eq!(pop.value.total_harvested_or_sold, 200);

    let sr_cum = compute_survival_rate(
        &pop.value,
        SurvivalMode::CumulativeAccounted,
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert_eq!(sr_cum.value, dec!(97.00));

    let sr_net = compute_survival_rate(
        &pop.value,
        SurvivalMode::NetRemainingStock,
        Some(1),
        fixed_time(),
    )
    .unwrap();
    // 770 / (1000 - 200) * 100 = 96.25%
    assert_eq!(sr_net.value, dec!(96.25));

    let mr = compute_mortality_rate(&pop.value, Some(1), fixed_time()).unwrap();
    assert_eq!(mr.value, dec!(3.00));
}

#[test]
fn test_population_balance_reversals_and_adjustments() {
    let entries = vec![
        StockLedgerEntry::new(MovementType::InitialStock, 1000),
        StockLedgerEntry::new(MovementType::AdditionalStock, 200),
        StockLedgerEntry::reversal(-200, Some(MovementType::AdditionalStock)),
        StockLedgerEntry::new(MovementType::Mortality, -50),
        StockLedgerEntry::reversal(40, Some(MovementType::Mortality)),
        StockLedgerEntry::new(MovementType::Adjustment, 25),
    ];
    let pop = compute_population_balance(&entries, fixed_time()).unwrap();
    assert_eq!(pop.value.total_stocked, 1025);
    assert_eq!(pop.value.total_mortality, 10);
    assert_eq!(pop.value.current_alive, 1015);
    let sr = compute_survival_rate(
        &pop.value,
        SurvivalMode::CumulativeAccounted,
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert!(sr.value <= dec!(100.00));
}

#[test]
fn test_growth_adg_sgr_poultry_and_dairy() {
    let abw = compute_abw_g(dec!(5000), 50, fixed_time()).unwrap();
    assert_eq!(abw.value, dec!(100.000));

    let adg = compute_adg_g_per_day(dec!(42), dec!(1842), dec!(30), Some(1), fixed_time()).unwrap();
    assert_eq!(adg.value, dec!(60.000)); // broiler 60 g/day

    let sgr =
        compute_sgr_percent_per_day(dec!(5), dec!(100), dec!(60), Some(1), fixed_time()).unwrap();
    assert!(sgr.value > dec!(4.9) && sgr.value < dec!(5.1)); // ln(20)/60*100 ~= 4.9929

    let egg_rate = compute_egg_rate_percent(450, 500, dec!(1), Some(1), fixed_time()).unwrap();
    assert_eq!(egg_rate.value, dec!(90.00));

    let milk =
        compute_milk_yield_per_head_day(dec!(360), 20, dec!(1), Some(1), fixed_time()).unwrap();
    assert_eq!(milk.value, dec!(18.000));
}

#[test]
fn test_fcr_economic_vs_biological_and_zero_gain_guard() {
    let fcr_econ = compute_fcr(
        &FcrInput {
            total_feed_kg: dec!(180),
            initial_biomass_kg: dec!(10),
            added_stock_biomass_kg: dec!(0),
            current_standing_biomass_kg: dec!(90),
            harvested_biomass_kg: dec!(40),
            mortality_and_cull_biomass_kg: dec!(5),
            mode: FcrMode::Economic,
            last_sample_at: Some(fixed_time()),
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    // Gain = 90 + 40 - 10 = 120 kg -> FCR = 180 / 120 = 1.500
    assert_eq!(fcr_econ.value.fcr, dec!(1.500));

    let fcr_bio = compute_fcr(
        &FcrInput {
            total_feed_kg: dec!(180),
            initial_biomass_kg: dec!(10),
            added_stock_biomass_kg: dec!(0),
            current_standing_biomass_kg: dec!(90),
            harvested_biomass_kg: dec!(40),
            mortality_and_cull_biomass_kg: dec!(5),
            mode: FcrMode::Biological,
            last_sample_at: Some(fixed_time()),
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    // Gain = 125 kg -> FCR = 180 / 125 = 1.440
    assert_eq!(fcr_bio.value.fcr, dec!(1.440));

    let err = compute_fcr(
        &FcrInput {
            total_feed_kg: dec!(50),
            initial_biomass_kg: dec!(100),
            added_stock_biomass_kg: dec!(0),
            current_standing_biomass_kg: dec!(80),
            harvested_biomass_kg: dec!(0),
            mortality_and_cull_biomass_kg: dec!(0),
            mode: FcrMode::Economic,
            last_sample_at: None,
        },
        None,
        fixed_time(),
    )
    .unwrap_err();
    assert!(matches!(
        err,
        CalculationError::NonPositiveBiomassGain { .. }
    ));
}

#[test]
fn test_hpp_per_kg_live_and_batch_pnl() {
    let costs = CostBreakdown {
        stock_cost: dec!(5000000),
        feed_cost: dec!(12000000),
        health_and_vaccine_cost: dec!(1000000),
        operational_cost: dec!(2000000),
    };
    let hpp = compute_hpp_per_kg_live(
        &costs,
        dec!(1000),
        dec!(0),
        HppBasis::RealizedHarvestOnly,
        fixed_time(),
    )
    .unwrap();
    assert_eq!(hpp.value, dec!(20000.00)); // Rp 20.000/kg hidup

    let pnl = compute_batch_pnl(&costs, dec!(26000000), fixed_time()).unwrap();
    assert_eq!(pnl.value.net_profit, dec!(6000000.00));
    assert_eq!(pnl.value.profit_margin_percent, Some(dec!(23.08)));
}

#[test]
fn test_environment_profile_bounds_and_breach_detection() {
    let params = serde_json::json!({
        "environment_bounds": {
            "WATER_TEMP": { "min": "25.0", "max": 32.0 },
            "DO": { "min": 4.0 }
        },
        "max_nh3_air": "20"
    });

    let ok_temp =
        evaluate_environment_reading("WATER_TEMP", dec!(28.5), &params, Some(2), fixed_time())
            .unwrap();
    assert!(!ok_temp.value.is_breach);
    assert_eq!(ok_temp.parameter_version, Some(2));

    let low_do =
        evaluate_environment_reading("DO", dec!(2.8), &params, Some(2), fixed_time()).unwrap();
    assert!(low_do.value.is_breach);
    assert_eq!(low_do.value.breach_direction.as_deref(), Some("below_min"));
    assert_eq!(low_do.value.severity, AlertSeverity::Critical);

    let high_nh3 =
        evaluate_environment_reading("NH3_AIR", dec!(25), &params, Some(2), fixed_time()).unwrap();
    assert!(high_nh3.value.is_breach);
    assert_eq!(
        high_nh3.value.breach_direction.as_deref(),
        Some("above_max")
    );

    // Unconfigured metric yields None (no hardcoded fallback)
    assert!(
        evaluate_environment_reading("SALINITY", dec!(30), &params, Some(2), fixed_time())
            .is_none()
    );
}

#[test]
fn test_mortality_spike_evaluation() {
    let normal = evaluate_mortality_spike(
        &MortalitySpikeInput {
            daily_mortality: 2,
            start_of_day_population: 1000,
            trailing_avg_daily_mortality: dec!(2.0),
            cumulative_mortality: 20,
            total_stocked: 1050,
            max_daily_mortality_percent: Some(dec!(0.5)),
            max_cumulative_mortality_percent: Some(dec!(5.0)),
            spike_multiplier: Some(dec!(2.5)),
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert!(!normal.value.is_spike);
    assert_eq!(normal.value.daily_mortality_rate_percent, dec!(0.20));

    let spike = evaluate_mortality_spike(
        &MortalitySpikeInput {
            daily_mortality: 15,
            start_of_day_population: 1000,
            trailing_avg_daily_mortality: dec!(2.0),
            cumulative_mortality: 60,
            total_stocked: 1050,
            max_daily_mortality_percent: Some(dec!(0.5)),
            max_cumulative_mortality_percent: Some(dec!(5.0)),
            spike_multiplier: Some(dec!(2.5)),
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert!(spike.value.is_spike);
    assert_eq!(spike.value.severity, AlertSeverity::Critical);
    assert_eq!(spike.value.daily_mortality_rate_percent, dec!(1.50));
    assert_eq!(spike.value.reasons.len(), 3);
}

#[test]
fn test_milk_forecast_and_h14_harvest_window() {
    let milk = forecast_milk_output(25, dec!(16.5), 10, Some(3), fixed_time()).unwrap();
    assert_eq!(milk.formula_code, "MILK_OUTPUT_FORECAST");
    assert_eq!(milk.value, dec!(4125.000));
    assert_eq!(milk.unit, "liter");
    assert_eq!(milk.parameter_version, Some(3));

    let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 24).unwrap();
    let start = chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let w = compute_harvest_schedule_window(
        start,
        None,
        None,
        None,
        Some(dec!(350)),
        Some(dec!(500)),
        Some(dec!(12.5)),
        today,
    )
    .unwrap();
    // (500 - 350) / 12.5 = 12 days -> in H-14 window!
    assert_eq!(w.days_until_harvest, 12);
    assert!(w.is_h14_window);
    assert_eq!(
        w.estimated_harvest_date,
        chrono::NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()
    );
    assert_eq!(
        w.harvest_reminder_date,
        chrono::NaiveDate::from_ymd_opt(2026, 11, 22).unwrap()
    );
}

#[test]
fn test_multi_unit_capacity_with_species_profile() {
    let params = serde_json::json!({
        "max_density_kg_m3": 35
    });
    // Pond 20 m3 -> profile-derived cap 700 kg
    let spec = UnitCapacitySpec {
        capacity_value: None,
        capacity_unit: Some("kg".into()),
        area_m2: Some(dec!(20)),
        volume_m3: Some(dec!(20)),
        target_profile_parameters: Some(params.clone()),
        target_profile_version: Some(4),
    };
    let existing = vec![EnclosureCohortOccupancyInput {
        population_head: 2000,
        average_body_weight_g: Some(dec!(200)), // 400 kg
        allocated_units: None,
        profile_parameters: Some(params.clone()),
    }];
    let incoming = EnclosureCohortOccupancyInput {
        population_head: 1000,
        average_body_weight_g: Some(dec!(250)), // 250 kg
        allocated_units: None,
        profile_parameters: Some(params.clone()),
    };
    let res = evaluate_multi_batch_enclosure_capacity(
        &spec,
        &existing,
        Some(&incoming),
        None,
        fixed_time(),
    )
    .unwrap();
    assert_eq!(res.capacity_unit, "kg");
    assert_eq!(res.evaluation.parameter_version, Some(4));
    assert!(res.evaluation.value.fits);
    assert_eq!(res.evaluation.value.max_capacity, dec!(700.000));
    assert_eq!(res.evaluation.value.projected_occupancy, dec!(650.000));

    // Direct m3 unit also computes m3 footprint per cohort from profile density
    let m3_spec = UnitCapacitySpec {
        capacity_value: Some(dec!(20)),
        capacity_unit: Some("m3".into()),
        area_m2: Some(dec!(20)),
        volume_m3: Some(dec!(20)),
        target_profile_parameters: Some(params.clone()),
        target_profile_version: Some(4),
    };
    let m3_res = evaluate_multi_batch_enclosure_capacity(
        &m3_spec,
        &existing,
        Some(&incoming),
        None,
        fixed_time(),
    )
    .unwrap();
    assert_eq!(m3_res.capacity_unit, "m3");
    assert!(m3_res.evaluation.value.fits);
    // 400/35 = 11.429 m3, 250/35 = 7.143 m3 -> 18.572 <= 20
    assert_eq!(m3_res.evaluation.value.projected_occupancy, dec!(18.572));
    assert_eq!(m3_res.evaluation.formula_code, "CAPACITY_UTILIZATION");
}

#[test]
fn test_remaining_geometry_biomass_fcr_and_harvest_variants() {
    let circle = compute_enclosure_geometry(
        &EnclosureGeometry::Circle {
            diameter_m: dec!(4),
            average_depth_m: Some(dec!(1)),
        },
        fixed_time(),
    )
    .unwrap();
    assert_eq!(circle.formula_code, "VOLUME_CIRCLE");
    assert!(circle.value.area_m2 > dec!(12.5) && circle.value.area_m2 < dec!(12.6));
    assert_eq!(circle.value.volume_m3, Some(circle.value.area_m2));

    let area_only = compute_enclosure_geometry(
        &EnclosureGeometry::AreaOnly {
            area_m2: dec!(120.5),
        },
        fixed_time(),
    )
    .unwrap();
    assert_eq!(area_only.formula_code, "AREA_ONLY");
    assert_eq!(area_only.value.area_m2, dec!(120.500));
    assert_eq!(area_only.value.volume_m3, None);

    let enc_bio = compute_enclosure_total_biomass_kg(
        &[
            CohortBiomassInput {
                estimated_population: 500,
                average_body_weight_g: dec!(200),
                sampled_at: Some(fixed_time()),
            },
            CohortBiomassInput {
                estimated_population: 250,
                average_body_weight_g: dec!(400),
                sampled_at: None,
            },
        ],
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert_eq!(enc_bio.formula_code, "ENCLOSURE_BIOMASS_ESTIMATE");
    assert_eq!(enc_bio.value, dec!(200.000));

    let feed_var =
        compute_feeding_variance_percent(dec!(42.5), dec!(50), Some(1), fixed_time()).unwrap();
    assert_eq!(feed_var.formula_code, "FEEDING_VARIANCE");
    assert_eq!(feed_var.value, dec!(-15.00));

    let egg_fc = forecast_egg_output(500, dec!(88), 30, Some(1), fixed_time()).unwrap();
    assert_eq!(egg_fc.formula_code, "EGG_OUTPUT_FORECAST");
    assert_eq!(egg_fc.value, dec!(13200));

    let meat_fc = forecast_meat_harvest(
        &MeatHarvestForecastInput {
            current_alive_population: 1000,
            current_abw_g: dec!(250),
            expected_adg_g_per_day: dec!(5),
            days_until_harvest: 20,
            assumed_survival_rate_percent: dec!(95),
            last_sample_at: Some(fixed_time()),
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert_eq!(meat_fc.value.projected_population, 950);
    assert_eq!(meat_fc.value.projected_abw_g, dec!(350.000));
    assert_eq!(meat_fc.value.projected_harvest_kg, dec!(332.500));

    let hpp_est = compute_hpp_per_kg_live(
        &CostBreakdown {
            stock_cost: dec!(2000000),
            feed_cost: dec!(5000000),
            health_and_vaccine_cost: dec!(500000),
            operational_cost: dec!(500000),
        },
        dec!(100),
        dec!(300),
        HppBasis::RealizedPlusStandingBiomass,
        fixed_time(),
    )
    .unwrap();
    assert!(hpp_est.assumptions.is_estimate);
    assert_eq!(hpp_est.value, dec!(20000.00));

    let hpp_unit = compute_hpp_per_output_unit(
        &CostBreakdown {
            stock_cost: dec!(100000),
            feed_cost: dec!(200000),
            health_and_vaccine_cost: dec!(50000),
            operational_cost: dec!(50000),
        },
        dec!(200),
        "liter",
        fixed_time(),
    )
    .unwrap();
    assert_eq!(hpp_unit.formula_code, "HPP_OUTPUT_UNIT");
    assert_eq!(hpp_unit.value, dec!(2000.00));
}

#[test]
fn test_daily_mr_escalation_ration_feed_projection_confidence_and_breakeven() {
    let daily_mr = compute_daily_mortality_rate_percent(6, 1000, Some(1), fixed_time()).unwrap();
    assert_eq!(daily_mr.formula_code, "DAILY_MORTALITY_RATE");
    assert_eq!(daily_mr.value, dec!(0.60));

    let env_warn_params = serde_json::json!({
        "warning_margin_percent": 10,
        "environment_bounds": {
            "DO": { "min": 4.0, "max": 8.0 }
        }
    });
    let near_low =
        evaluate_environment_reading("DO", dec!(4.2), &env_warn_params, Some(1), fixed_time())
            .unwrap();
    assert!(!near_low.value.is_breach);
    assert!(near_low.value.near_boundary);
    assert_eq!(near_low.value.severity, AlertSeverity::Warning);

    let esc_waspada = evaluate_escalation_status(
        &EscalationInput {
            daily_mortality_rate_percent: dec!(0.30),
            cumulative_mortality_rate_percent: dec!(2.0),
            mortality_spike_detected: false,
            mortality_spike_critical: false,
            env_warning_count: 1,
            env_critical_breach_count: 0,
            feeding_variance_percent: Some(dec!(-18)),
            negative_feeding_warning_threshold_percent: Some(dec!(15)),
            growth_slowdown_detected: false,
            disease_suspected: false,
            overdue_vaccinations: 0,
            failure_cumulative_mortality_percent: Some(dec!(20)),
            cycle_failure_declared: false,
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert_eq!(esc_waspada.value.level, EscalationLevel::Waspada);
    assert_eq!(esc_waspada.value.reasons.len(), 2);

    let esc_fail = evaluate_escalation_status(
        &EscalationInput {
            daily_mortality_rate_percent: dec!(5.0),
            cumulative_mortality_rate_percent: dec!(25.0),
            mortality_spike_detected: true,
            mortality_spike_critical: true,
            env_warning_count: 0,
            env_critical_breach_count: 1,
            feeding_variance_percent: None,
            negative_feeding_warning_threshold_percent: None,
            growth_slowdown_detected: true,
            disease_suspected: true,
            overdue_vaccinations: 1,
            failure_cumulative_mortality_percent: Some(dec!(20)),
            cycle_failure_declared: false,
        },
        Some(1),
        fixed_time(),
    )
    .unwrap();
    assert_eq!(esc_fail.value.level, EscalationLevel::GagalSiklus);

    let ration = compute_ration_requirement(
        &RationInput {
            active_population: 2000,
            average_body_weight_g: Some(dec!(100)),
            feeding_rate_value: dec!(3.5),
            feeding_rate_basis: FeedingRateBasis::PercentBiomass,
            meals_per_day: Some(3),
            growth_stage_name: Some("Grower".into()),
            last_sample_at: Some(fixed_time()),
        },
        Some(2),
        fixed_time(),
    )
    .unwrap();
    // 2000 * 100g = 200 kg biomass * 3.5% = 7.000 kg/day
    assert_eq!(ration.formula_code, "RATION_REQUIREMENT");
    assert_eq!(ration.value.daily_feed_kg, dec!(7.000));
    assert_eq!(ration.value.projected_7d_feed_kg, dec!(49.000));

    let proj = compute_feed_stock_projection(
        &FeedStockProjectionInput {
            available_kg: dec!(40),
            trailing_7d_consumed_kg: dec!(70),
            next_phase_daily_need_kg: Some(dec!(12)),
            lead_time_days: 3,
            safety_stock_days: 2,
            configured_min_stock_kg: Some(dec!(25)),
        },
        Some(2),
        fixed_time(),
    )
    .unwrap();
    // Effective daily = 12 kg/d, ROP = 12 * 5 = 60 kg, available = 40 <= 60 -> reorder!
    assert_eq!(proj.formula_code, "FEED_STOCK_PROJECTION");
    assert_eq!(proj.value.effective_daily_need_kg, dec!(12.000));
    assert_eq!(proj.value.reorder_point_kg, dec!(60.000));
    assert!(proj.value.reorder_recommended);
    assert_eq!(proj.value.recommended_order_kg, dec!(104.000));

    let grade_params = serde_json::json!({
        "forecast_spread_percent": 6,
        "size_grades": [
            { "label": "Size M (300-500g)", "min_weight_g": 300, "max_weight_g": 500 },
            { "label": "Size L (>500g)", "min_weight_g": 501 }
        ]
    });
    let conf = compute_harvest_confidence_and_grade(
        &HarvestConfidenceInput {
            projected_population: 1000,
            projected_abw_g: dec!(400),
            sample_count_last_weigh: Some(30),
            days_since_last_sample: Some(5),
            observed_sample_cv_percent: None,
            profile_abw_spread_percent: None,
            size_grades: Vec::new(),
        },
        Some(&grade_params),
    )
    .unwrap();
    assert_eq!(conf.confidence_level, ConfidenceLevel::High);
    assert_eq!(conf.estimated_grade, "Size M (300-500g)");
    assert!(
        conf.harvest_low_kg < conf.harvest_mid_kg && conf.harvest_mid_kg < conf.harvest_high_kg
    );

    let bep = compute_break_even_price(
        &BreakEvenInput {
            costs: CostBreakdown {
                stock_cost: dec!(5000000),
                feed_cost: dec!(10000000),
                health_and_vaccine_cost: dec!(1000000),
                operational_cost: dec!(4000000),
            },
            projected_additional_cost: dec!(2000000),
            sellable_quantity: dec!(1000),
            unit_label: "kg".into(),
            target_margin_percents: vec![dec!(0), dec!(20)],
        },
        fixed_time(),
    )
    .unwrap();
    assert_eq!(bep.formula_code, "BREAK_EVEN_PRICE");
    assert_eq!(bep.value.current_break_even_price, dec!(20000.00));
    assert_eq!(bep.value.projected_break_even_price, dec!(22000.00));
    assert_eq!(
        bep.value.target_prices[0].selling_price_per_unit,
        dec!(22000.00)
    );
    assert_eq!(
        bep.value.target_prices[1].selling_price_per_unit,
        dec!(27500.00)
    );
}

/// Deterministic PRNG for offline property-based invariant verification.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn range_i64(&mut self, lo: i64, hi_inclusive: i64) -> i64 {
        let span = (hi_inclusive - lo + 1) as u64;
        lo + (self.next_u64() % span) as i64
    }
}

#[test]
fn prop_population_invariants_and_reversal_cancellation() {
    let mut rng = SplitMix64(20_261_130_001);
    for _ in 0..250 {
        let initial = rng.range_i64(100, 50_000);
        let added = rng.range_i64(0, 5_000);
        let mort = rng.range_i64(0, initial / 4);
        let harvest = rng.range_i64(0, initial / 4);
        let rev_mort = rng.range_i64(0, mort);

        let entries = vec![
            StockLedgerEntry::new(MovementType::InitialStock, initial),
            StockLedgerEntry::new(MovementType::AdditionalStock, added),
            StockLedgerEntry::new(MovementType::Mortality, -mort),
            StockLedgerEntry::new(MovementType::Harvest, -harvest),
            StockLedgerEntry::reversal(rev_mort, Some(MovementType::Mortality)),
            StockLedgerEntry::new(MovementType::EggCollection, rng.range_i64(1, 5000)),
        ];

        let pop = compute_population_balance(&entries, fixed_time()).unwrap();
        assert!(pop.value.current_alive >= 0);
        assert_eq!(pop.value.total_stocked, initial + added);
        assert_eq!(pop.value.total_mortality, mort - rev_mort);
        assert_eq!(
            pop.value.current_alive,
            initial + added - (mort - rev_mort) - harvest
        );

        let sr = compute_survival_rate(
            &pop.value,
            SurvivalMode::CumulativeAccounted,
            None,
            fixed_time(),
        )
        .unwrap();
        assert!(sr.value >= Decimal::ZERO && sr.value <= dec!(100.00));
    }
}

#[test]
fn prop_fcr_biological_leq_economic_when_mortality_positive() {
    let mut rng = SplitMix64(20_261_130_002);
    for _ in 0..250 {
        let init_kg = Decimal::from(rng.range_i64(10, 500));
        let cur_kg = init_kg + Decimal::from(rng.range_i64(50, 4000));
        let harv_kg = Decimal::from(rng.range_i64(0, 1500));
        let mort_kg = Decimal::from(rng.range_i64(1, 300));
        let feed_kg = Decimal::from(rng.range_i64(50, 8000));

        let econ = compute_fcr(
            &FcrInput {
                total_feed_kg: feed_kg,
                initial_biomass_kg: init_kg,
                added_stock_biomass_kg: Decimal::ZERO,
                current_standing_biomass_kg: cur_kg,
                harvested_biomass_kg: harv_kg,
                mortality_and_cull_biomass_kg: mort_kg,
                mode: FcrMode::Economic,
                last_sample_at: Some(fixed_time()),
            },
            None,
            fixed_time(),
        )
        .unwrap();

        let bio = compute_fcr(
            &FcrInput {
                total_feed_kg: feed_kg,
                initial_biomass_kg: init_kg,
                added_stock_biomass_kg: Decimal::ZERO,
                current_standing_biomass_kg: cur_kg,
                harvested_biomass_kg: harv_kg,
                mortality_and_cull_biomass_kg: mort_kg,
                mode: FcrMode::Biological,
                last_sample_at: Some(fixed_time()),
            },
            None,
            fixed_time(),
        )
        .unwrap();

        assert!(bio.value.fcr > Decimal::ZERO);
        assert!(bio.value.fcr <= econ.value.fcr);
    }
}

#[test]
fn prop_capacity_monotonicity_and_breakeven_identity() {
    let mut rng = SplitMix64(20_261_130_003);
    for _ in 0..250 {
        let cap = Decimal::from(rng.range_i64(100, 10_000));
        let occ = Decimal::from(rng.range_i64(0, 8_000));
        let req1 = Decimal::from(rng.range_i64(0, 1_000));
        let req2 = req1 + Decimal::from(rng.range_i64(1, 1_000));

        let c1 = evaluate_enclosure_capacity(cap, occ, req1, None, fixed_time()).unwrap();
        let c2 = evaluate_enclosure_capacity(cap, occ, req2, None, fixed_time()).unwrap();
        assert!(c2.value.utilization_percent >= c1.value.utilization_percent);
        if !c1.value.fits {
            assert!(!c2.value.fits);
        }

        let cost = CostBreakdown {
            stock_cost: Decimal::from(rng.range_i64(1_000, 50_000)),
            feed_cost: Decimal::from(rng.range_i64(1_000, 100_000)),
            health_and_vaccine_cost: Decimal::from(rng.range_i64(0, 10_000)),
            operational_cost: Decimal::from(rng.range_i64(0, 20_000)),
        };
        let qty = Decimal::from(rng.range_i64(100, 5_000));
        let bep = compute_break_even_price(
            &BreakEvenInput {
                costs: cost.clone(),
                projected_additional_cost: Decimal::ZERO,
                sellable_quantity: qty,
                unit_label: "kg".into(),
                target_margin_percents: vec![dec!(15)],
            },
            fixed_time(),
        )
        .unwrap();
        let zero_profit_rev = bep.value.current_break_even_price * qty;
        let diff = (zero_profit_rev - cost.total()).abs();
        assert!(diff <= qty * dec!(0.01));
        assert!(
            bep.value.target_prices[0].selling_price_per_unit >= bep.value.current_break_even_price
        );
    }
}
