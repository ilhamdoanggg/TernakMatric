use crate::alerts::{extract_profile_decimal, parse_json_decimal};
use crate::version::{CalculationError, CalculationResult};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MeatHarvestForecastInput {
    pub current_alive_population: i64,
    pub current_abw_g: Decimal,
    pub expected_adg_g_per_day: Decimal,
    pub days_until_harvest: i64,
    pub assumed_survival_rate_percent: Decimal,
    pub last_sample_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MeatHarvestForecast {
    pub projected_population: i64,
    pub projected_abw_g: Decimal,
    pub projected_harvest_kg: Decimal,
}

pub fn forecast_meat_harvest(
    input: &MeatHarvestForecastInput,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<MeatHarvestForecast>, CalculationError> {
    if input.current_alive_population < 0
        || input.current_abw_g <= Decimal::ZERO
        || input.days_until_harvest < 0
    {
        return Err(CalculationError::InvalidInput {
            field: "harvest_forecast",
            reason: "population >= 0, abw > 0, and days >= 0 required".into(),
        });
    }
    if input.assumed_survival_rate_percent <= Decimal::ZERO
        || input.assumed_survival_rate_percent > dec!(100)
    {
        return Err(CalculationError::InvalidInput {
            field: "assumed_survival_rate_percent",
            reason: "assumed_survival_rate_percent must be within (0, 100]".into(),
        });
    }

    let projected_pop_dec = (Decimal::from(input.current_alive_population)
        * (input.assumed_survival_rate_percent / dec!(100)))
    .round_dp(0);
    let projected_population: i64 = projected_pop_dec.to_string().parse().unwrap_or(0);

    let projected_abw_g = (input.current_abw_g
        + input.expected_adg_g_per_day * Decimal::from(input.days_until_harvest))
    .round_dp(3);
    let projected_harvest_kg =
        ((Decimal::from(projected_population) * projected_abw_g) / dec!(1000)).round_dp(3);

    Ok(CalculationResult::estimate(
        MeatHarvestForecast {
            projected_population,
            projected_abw_g,
            projected_harvest_kg,
        },
        "kg",
        "HARVEST_FORECAST",
        1,
        parameter_version,
        calculated_at,
        input.last_sample_at,
        vec![format!(
            "Assumes {}% survival over remaining {} days and ADG {} g/day from species profile.",
            input.assumed_survival_rate_percent,
            input.days_until_harvest,
            input.expected_adg_g_per_day
        )],
    ))
}

pub fn forecast_egg_output(
    laying_population: i64,
    expected_egg_rate_percent: Decimal,
    days: i64,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    if laying_population < 0 || expected_egg_rate_percent < Decimal::ZERO || days < 0 {
        return Err(CalculationError::InvalidInput {
            field: "egg_forecast",
            reason: "population, rate, and days must be >= 0".into(),
        });
    }
    let total_eggs = (Decimal::from(laying_population)
        * (expected_egg_rate_percent / dec!(100))
        * Decimal::from(days))
    .round_dp(0);
    Ok(CalculationResult::estimate(
        total_eggs,
        "egg",
        "EGG_OUTPUT_FORECAST",
        1,
        parameter_version,
        calculated_at,
        None,
        vec![format!(
            "Forecast assumes {expected_egg_rate_percent}% hen-day rate over {days} days."
        )],
    ))
}

/// Forecasts total milk production in liters over `days` given lactating population and profile yield.
pub fn forecast_milk_output(
    lactating_population: i64,
    expected_milk_yield_liter_per_head_day: Decimal,
    days: i64,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    if lactating_population < 0
        || expected_milk_yield_liter_per_head_day < Decimal::ZERO
        || days < 0
    {
        return Err(CalculationError::InvalidInput {
            field: "milk_forecast",
            reason: "population, milk yield per head/day, and days must be >= 0".into(),
        });
    }
    let total_liters = (Decimal::from(lactating_population)
        * expected_milk_yield_liter_per_head_day
        * Decimal::from(days))
    .round_dp(3);
    Ok(CalculationResult::estimate(
        total_liters,
        "liter",
        "MILK_OUTPUT_FORECAST",
        1,
        parameter_version,
        calculated_at,
        None,
        vec![format!(
            "Forecast assumes {expected_milk_yield_liter_per_head_day} liter/head/day over {days} days."
        )],
    ))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct HarvestScheduleWindow {
    pub days_until_harvest: i64,
    pub estimated_harvest_date: NaiveDate,
    pub harvest_reminder_date: NaiveDate,
    pub is_h14_window: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn compute_harvest_schedule_window(
    start_date: NaiveDate,
    target_end_date: Option<NaiveDate>,
    days_until_harvest_override: Option<i64>,
    profile_cycle_days: Option<i64>,
    current_abw_g: Option<Decimal>,
    target_harvest_weight_g: Option<Decimal>,
    expected_adg_g_per_day: Option<Decimal>,
    today: NaiveDate,
) -> Result<HarvestScheduleWindow, CalculationError> {
    let (days_until_harvest, estimated_harvest_date) = if let Some(d) = days_until_harvest_override
    {
        if d < 0 {
            return Err(CalculationError::InvalidInput {
                field: "days_until_harvest",
                reason: "days_until_harvest must be >= 0".into(),
            });
        }
        (d, today + Duration::days(d))
    } else if let Some(target_date) = target_end_date {
        let days = (target_date - today).num_days().max(0);
        (days, target_date)
    } else if let (Some(cur_abw), Some(target_w), Some(adg)) = (
        current_abw_g,
        target_harvest_weight_g,
        expected_adg_g_per_day,
    ) {
        if adg <= Decimal::ZERO {
            return Err(CalculationError::InvalidInput {
                field: "expected_adg_g_per_day",
                reason: "expected_adg_g_per_day must be > 0 to derive target harvest date".into(),
            });
        }
        let remaining_g = (target_w - cur_abw).max(Decimal::ZERO);
        let days_dec = (remaining_g / adg).ceil();
        let days: i64 =
            days_dec
                .to_string()
                .parse()
                .map_err(|_| CalculationError::InvalidInput {
                    field: "days_until_harvest",
                    reason: "derived days_until_harvest out of range".into(),
                })?;
        (days, today + Duration::days(days))
    } else if let Some(cycle_days) = profile_cycle_days.filter(|d| *d > 0) {
        let target_date = start_date + Duration::days(cycle_days);
        let days = (target_date - today).num_days().max(0);
        (days, target_date)
    } else {
        return Err(CalculationError::InvalidInput {
            field: "days_until_harvest",
            reason: "days_until_harvest, batch target_end_date, or profile target_cycle_days/target_harvest_weight_g is required".into(),
        });
    };

    let harvest_reminder_date = estimated_harvest_date - Duration::days(14);
    let is_h14_window = days_until_harvest > 0 && days_until_harvest <= 14;

    Ok(HarvestScheduleWindow {
        days_until_harvest,
        estimated_harvest_date,
        harvest_reminder_date,
        is_h14_window,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct SizeGradeBand {
    pub label: String,
    pub min_weight_g: Decimal,
    pub max_weight_g: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HarvestConfidenceInput {
    pub projected_population: i64,
    pub projected_abw_g: Decimal,
    pub sample_count_last_weigh: Option<i64>,
    pub days_since_last_sample: Option<i64>,
    pub observed_sample_cv_percent: Option<Decimal>,
    pub profile_abw_spread_percent: Option<Decimal>,
    pub size_grades: Vec<SizeGradeBand>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HarvestConfidenceBand {
    pub confidence_level: ConfidenceLevel,
    pub spread_percent: Decimal,
    pub abw_low_g: Decimal,
    pub abw_mid_g: Decimal,
    pub abw_high_g: Decimal,
    pub harvest_low_kg: Decimal,
    pub harvest_mid_kg: Decimal,
    pub harvest_high_kg: Decimal,
    pub estimated_grade: String,
    pub basis_notes: Vec<String>,
}

/// Extracts optional species-specific size grade bands from `species_production_profiles.parameters`
/// (`size_grades` or `harvest_grades`: array of `{ "label": "...", "min_weight_g": ..., "max_weight_g": ... }`).
pub fn extract_size_grade_bands(parameters: &Value) -> Vec<SizeGradeBand> {
    let Some(arr) = parameters
        .get("size_grades")
        .or_else(|| parameters.get("harvest_grades"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut bands = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(label) = obj
            .get("label")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let min_weight_g = obj
            .get("min_weight_g")
            .or_else(|| obj.get("min_g"))
            .and_then(parse_json_decimal)
            .unwrap_or(Decimal::ZERO);
        let max_weight_g = obj
            .get("max_weight_g")
            .or_else(|| obj.get("max_g"))
            .and_then(parse_json_decimal);
        bands.push(SizeGradeBand {
            label: label.to_string(),
            min_weight_g,
            max_weight_g,
        });
    }
    bands
}

/// Computes harvest forecast confidence band (low/mid/high tonnage and ABW) and market size grade
/// (`DOC-12`, `note-2.md`) from sampling recency/count and versioned profile grade definitions.
pub fn compute_harvest_confidence_and_grade(
    input: &HarvestConfidenceInput,
    profile_parameters: Option<&Value>,
) -> Result<HarvestConfidenceBand, CalculationError> {
    if input.projected_population < 0 || input.projected_abw_g <= Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "harvest_confidence",
            reason: "projected_population must be >= 0 and projected_abw_g > 0".into(),
        });
    }

    let profile_spread = input.profile_abw_spread_percent.or_else(|| {
        profile_parameters.and_then(|p| {
            extract_profile_decimal(
                p,
                &[
                    "forecast_spread_percent",
                    "abw_spread_percent",
                    "expected_cv_percent",
                ],
            )
        })
    });

    let mut notes = Vec::new();
    let base_spread = match (input.observed_sample_cv_percent, profile_spread) {
        (Some(cv), _) if cv > Decimal::ZERO => {
            notes.push(format!("Spread derived from observed sampling CV {cv}%."));
            cv
        }
        (_, Some(prof)) if prof > Decimal::ZERO => {
            notes.push(format!(
                "Spread derived from species profile spread parameter {prof}%."
            ));
            prof
        }
        _ => match input.days_since_last_sample {
            Some(days) if days <= 7 => dec!(5),
            Some(days) if days <= 14 => dec!(10),
            _ => dec!(18),
        },
    };

    let staleness_penalty = match input.days_since_last_sample {
        Some(days) if days <= 7 => Decimal::ZERO,
        Some(days) if days <= 14 => dec!(3),
        Some(_) => dec!(7),
        None => {
            notes.push("No growth samples recorded yet; uncertainty band widened.".into());
            dec!(10)
        }
    };

    let sample_size_penalty = match input.sample_count_last_weigh {
        Some(n) if n >= 30 => Decimal::ZERO,
        Some(n) if n >= 10 => dec!(2),
        Some(_) => dec!(5),
        None => dec!(5),
    };

    let spread_percent = (base_spread + staleness_penalty + sample_size_penalty)
        .min(dec!(50))
        .round_dp(2);

    let confidence_level = if spread_percent <= dec!(8) {
        ConfidenceLevel::High
    } else if spread_percent <= dec!(15) {
        ConfidenceLevel::Medium
    } else {
        ConfidenceLevel::Low
    };

    let factor = spread_percent / dec!(100);
    let abw_mid_g = input.projected_abw_g.round_dp(3);
    let abw_low_g = (abw_mid_g * (Decimal::ONE - factor))
        .max(Decimal::ZERO)
        .round_dp(3);
    let abw_high_g = (abw_mid_g * (Decimal::ONE + factor)).round_dp(3);

    let pop = Decimal::from(input.projected_population);
    let harvest_mid_kg = ((pop * abw_mid_g) / dec!(1000)).round_dp(3);
    let harvest_low_kg = ((pop * abw_low_g) / dec!(1000)).round_dp(3);
    let harvest_high_kg = ((pop * abw_high_g) / dec!(1000)).round_dp(3);

    let grade_bands = if input.size_grades.is_empty() {
        profile_parameters
            .map(extract_size_grade_bands)
            .unwrap_or_default()
    } else {
        input.size_grades.clone()
    };

    let estimated_grade = grade_bands
        .iter()
        .find(|b| {
            abw_mid_g >= b.min_weight_g && b.max_weight_g.is_none_or(|max_w| abw_mid_g <= max_w)
        })
        .map(|b| b.label.clone())
        .unwrap_or_else(|| format!("ABW {} g/head", abw_mid_g.round_dp(1)));

    Ok(HarvestConfidenceBand {
        confidence_level,
        spread_percent,
        abw_low_g,
        abw_mid_g,
        abw_high_g,
        harvest_low_kg,
        harvest_mid_kg,
        harvest_high_kg,
        estimated_grade,
        basis_notes: notes,
    })
}
