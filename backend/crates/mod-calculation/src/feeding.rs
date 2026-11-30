use crate::version::{CalculationError, CalculationResult};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FeedingRateBasis {
    PercentBiomass,
    PercentBodyWeight,
    GramPerHeadDay,
    KgPerHeadDay,
}

impl FeedingRateBasis {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PercentBiomass => "percent_biomass",
            Self::PercentBodyWeight => "percent_body_weight",
            Self::GramPerHeadDay => "gram_per_head_day",
            Self::KgPerHeadDay => "kg_per_head_day",
        }
    }

    pub fn from_db_str(s: &str) -> Result<Self, CalculationError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "percent_biomass" => Ok(Self::PercentBiomass),
            "percent_body_weight" => Ok(Self::PercentBodyWeight),
            "gram_per_head_day" => Ok(Self::GramPerHeadDay),
            "kg_per_head_day" => Ok(Self::KgPerHeadDay),
            other => Err(CalculationError::InvalidInput {
                field: "feeding_rate_basis",
                reason: format!("unsupported feeding_rate_basis '{other}'"),
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RationInput {
    pub active_population: i64,
    pub average_body_weight_g: Option<Decimal>,
    pub feeding_rate_value: Decimal,
    pub feeding_rate_basis: FeedingRateBasis,
    pub meals_per_day: Option<i32>,
    pub growth_stage_name: Option<String>,
    pub last_sample_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct RationRequirement {
    pub daily_feed_kg: Decimal,
    pub feed_per_meal_kg: Option<Decimal>,
    pub projected_7d_feed_kg: Decimal,
    pub standing_biomass_kg: Option<Decimal>,
    pub feeding_rate_basis: FeedingRateBasis,
    pub feeding_rate_value: Decimal,
    pub growth_stage_name: Option<String>,
}

/// Computes recommended daily feed ration (kg/day), per-meal portion, and 7-day projection
/// from active cohort headcount/ABW and versioned `feeding_guidelines`.
/// Does not hardcode universal feeding rates.
pub fn compute_ration_requirement(
    input: &RationInput,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<RationRequirement>, CalculationError> {
    if input.active_population < 0 {
        return Err(CalculationError::InvalidInput {
            field: "active_population",
            reason: "active_population must be >= 0".into(),
        });
    }
    if input.feeding_rate_value < Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "feeding_rate_value",
            reason: "feeding_rate_value must be >= 0".into(),
        });
    }
    if let Some(meals) = input.meals_per_day {
        if meals <= 0 {
            return Err(CalculationError::InvalidInput {
                field: "meals_per_day",
                reason: "meals_per_day must be > 0".into(),
            });
        }
    }

    let standing_biomass_kg = match input.average_body_weight_g {
        Some(abw_g) => {
            if abw_g < Decimal::ZERO {
                return Err(CalculationError::InvalidInput {
                    field: "average_body_weight_g",
                    reason: "average_body_weight_g must be >= 0".into(),
                });
            }
            Some(((Decimal::from(input.active_population) * abw_g) / dec!(1000)).round_dp(3))
        }
        None => None,
    };

    let daily_feed_kg = match input.feeding_rate_basis {
        FeedingRateBasis::PercentBiomass | FeedingRateBasis::PercentBodyWeight => {
            let biomass_kg = standing_biomass_kg.ok_or_else(|| CalculationError::InvalidInput {
                field: "average_body_weight_g",
                reason:
                    "average_body_weight_g is required for biomass/body-weight ration percentage"
                        .into(),
            })?;
            (biomass_kg * (input.feeding_rate_value / dec!(100))).round_dp(3)
        }
        FeedingRateBasis::GramPerHeadDay => {
            ((Decimal::from(input.active_population) * input.feeding_rate_value) / dec!(1000))
                .round_dp(3)
        }
        FeedingRateBasis::KgPerHeadDay => {
            (Decimal::from(input.active_population) * input.feeding_rate_value).round_dp(3)
        }
    };

    let feed_per_meal_kg = input
        .meals_per_day
        .map(|meals| (daily_feed_kg / Decimal::from(meals)).round_dp(3));
    let projected_7d_feed_kg = (daily_feed_kg * dec!(7)).round_dp(3);

    Ok(CalculationResult::estimate(
        RationRequirement {
            daily_feed_kg,
            feed_per_meal_kg,
            projected_7d_feed_kg,
            standing_biomass_kg,
            feeding_rate_basis: input.feeding_rate_basis,
            feeding_rate_value: input.feeding_rate_value,
            growth_stage_name: input.growth_stage_name.clone(),
        },
        "kg/day",
        "RATION_REQUIREMENT",
        1,
        parameter_version,
        calculated_at,
        input.last_sample_at,
        vec![format!(
            "Calculated from {} basis (rate {}) across {} active head.",
            input.feeding_rate_basis.as_str(),
            input.feeding_rate_value,
            input.active_population
        )],
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FeedStockProjectionInput {
    pub available_kg: Decimal,
    pub trailing_7d_consumed_kg: Decimal,
    pub next_phase_daily_need_kg: Option<Decimal>,
    pub lead_time_days: i64,
    pub safety_stock_days: i64,
    pub configured_min_stock_kg: Option<Decimal>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FeedStockProjection {
    pub available_kg: Decimal,
    pub trailing_avg_daily_kg: Decimal,
    pub effective_daily_need_kg: Decimal,
    pub projected_7d_need_kg: Decimal,
    pub days_of_supply: Option<Decimal>,
    pub reorder_point_kg: Decimal,
    pub reorder_recommended: bool,
    pub recommended_order_kg: Decimal,
}

/// Projects 7-day feed requirement and dynamic reorder point (`DOC-12`) from trailing 7-day
/// consumption, next-phase guideline requirement, delivery lead time, and safety stock days.
pub fn compute_feed_stock_projection(
    input: &FeedStockProjectionInput,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<FeedStockProjection>, CalculationError> {
    if input.available_kg < Decimal::ZERO
        || input.trailing_7d_consumed_kg < Decimal::ZERO
        || input.lead_time_days < 0
        || input.safety_stock_days < 0
    {
        return Err(CalculationError::InvalidInput {
            field: "feed_stock_projection",
            reason: "quantities and lead/safety days must be >= 0".into(),
        });
    }
    if let Some(next_daily) = input.next_phase_daily_need_kg {
        if next_daily < Decimal::ZERO {
            return Err(CalculationError::InvalidInput {
                field: "next_phase_daily_need_kg",
                reason: "next_phase_daily_need_kg must be >= 0".into(),
            });
        }
    }
    if let Some(min_kg) = input.configured_min_stock_kg {
        if min_kg < Decimal::ZERO {
            return Err(CalculationError::InvalidInput {
                field: "configured_min_stock_kg",
                reason: "configured_min_stock_kg must be >= 0".into(),
            });
        }
    }

    let trailing_avg = (input.trailing_7d_consumed_kg / dec!(7)).round_dp(3);
    let effective_daily = match input.next_phase_daily_need_kg {
        Some(next_daily) if next_daily > trailing_avg => next_daily.round_dp(3),
        _ => trailing_avg,
    };
    let projected_7d = (effective_daily * dec!(7)).round_dp(3);
    let days_of_supply = if effective_daily > Decimal::ZERO {
        Some((input.available_kg / effective_daily).round_dp(1))
    } else {
        None
    };

    let cover_days = Decimal::from(input.lead_time_days + input.safety_stock_days);
    let dynamic_rop = (effective_daily * cover_days).round_dp(3);
    let reorder_point_kg = match input.configured_min_stock_kg {
        Some(min_kg) if min_kg > dynamic_rop => min_kg.round_dp(3),
        _ => dynamic_rop,
    };

    let reorder_recommended = input.available_kg <= reorder_point_kg;
    let recommended_order_kg = if reorder_recommended {
        let target_buffer = (reorder_point_kg + projected_7d).round_dp(3);
        (target_buffer - input.available_kg)
            .max(Decimal::ZERO)
            .round_dp(3)
    } else {
        Decimal::ZERO
    };

    Ok(CalculationResult::estimate(
        FeedStockProjection {
            available_kg: input.available_kg.round_dp(3),
            trailing_avg_daily_kg: trailing_avg,
            effective_daily_need_kg: effective_daily,
            projected_7d_need_kg: projected_7d,
            days_of_supply,
            reorder_point_kg,
            reorder_recommended,
            recommended_order_kg,
        },
        "kg",
        "FEED_STOCK_PROJECTION",
        1,
        parameter_version,
        calculated_at,
        None,
        vec![format!(
            "Reorder point covers {} lead + {} safety days at {} kg/day effective burn.",
            input.lead_time_days, input.safety_stock_days, effective_daily
        )],
    ))
}
