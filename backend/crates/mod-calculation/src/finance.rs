use crate::version::{CalculationError, CalculationResult};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CostBreakdown {
    pub stock_cost: Decimal,
    pub feed_cost: Decimal,
    pub health_and_vaccine_cost: Decimal,
    pub operational_cost: Decimal,
}

impl CostBreakdown {
    pub fn total(&self) -> Decimal {
        self.stock_cost + self.feed_cost + self.health_and_vaccine_cost + self.operational_cost
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum HppBasis {
    RealizedHarvestOnly,
    RealizedPlusStandingBiomass,
}

/// Computes HPP (Harga Pokok Produksi / Cost of Production) per kg live weight.
pub fn compute_hpp_per_kg_live(
    costs: &CostBreakdown,
    harvested_live_kg: Decimal,
    standing_biomass_kg: Decimal,
    basis: HppBasis,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    let total_cost = costs.total();
    if total_cost < Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "costs",
            reason: "total cost must be >= 0".into(),
        });
    }
    let denominator_kg = match basis {
        HppBasis::RealizedHarvestOnly => harvested_live_kg,
        HppBasis::RealizedPlusStandingBiomass => harvested_live_kg + standing_biomass_kg,
    };
    if denominator_kg <= Decimal::ZERO {
        return Err(CalculationError::DivisionByZero {
            context: "hpp_per_kg_live (live biomass <= 0)",
        });
    }
    let hpp = (total_cost / denominator_kg).round_dp(2);

    match basis {
        HppBasis::RealizedHarvestOnly => Ok(CalculationResult::exact(
            hpp,
            "currency/kg",
            "HPP_LIVE_WEIGHT",
            1,
            None,
            calculated_at,
        )),
        HppBasis::RealizedPlusStandingBiomass => Ok(CalculationResult::estimate(
            hpp,
            "currency/kg",
            "HPP_LIVE_WEIGHT",
            1,
            None,
            calculated_at,
            None,
            vec!["Includes estimated standing biomass alongside realized harvest weight.".into()],
        )),
    }
}

/// Computes HPP per non-meat output unit (e.g. per egg, per liter of milk, per fry).
pub fn compute_hpp_per_output_unit(
    costs: &CostBreakdown,
    output_quantity: Decimal,
    unit_label: &str,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    if output_quantity <= Decimal::ZERO {
        return Err(CalculationError::DivisionByZero {
            context: "hpp_per_output_unit (output_quantity <= 0)",
        });
    }
    let hpp = (costs.total() / output_quantity).round_dp(2);
    Ok(CalculationResult::exact(
        hpp,
        format!("currency/{unit_label}"),
        "HPP_OUTPUT_UNIT",
        1,
        None,
        calculated_at,
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BatchPnlSummary {
    pub total_cost: Decimal,
    pub total_revenue: Decimal,
    pub net_profit: Decimal,
    pub profit_margin_percent: Option<Decimal>,
}

pub fn compute_batch_pnl(
    costs: &CostBreakdown,
    total_revenue: Decimal,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<BatchPnlSummary>, CalculationError> {
    if total_revenue < Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "total_revenue",
            reason: "revenue must be >= 0".into(),
        });
    }
    let total_cost = costs.total().round_dp(2);
    let rev = total_revenue.round_dp(2);
    let net_profit = (rev - total_cost).round_dp(2);
    let profit_margin_percent = if rev > Decimal::ZERO {
        Some(((net_profit / rev) * dec!(100)).round_dp(2))
    } else {
        None
    };

    Ok(CalculationResult::exact(
        BatchPnlSummary {
            total_cost,
            total_revenue: rev,
            net_profit,
            profit_margin_percent,
        },
        "currency",
        "PROFITABILITY",
        1,
        None,
        calculated_at,
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BreakEvenInput {
    pub costs: CostBreakdown,
    pub projected_additional_cost: Decimal,
    pub sellable_quantity: Decimal,
    pub unit_label: String,
    pub target_margin_percents: Vec<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MarginTargetPrice {
    pub target_margin_percent: Decimal,
    pub selling_price_per_unit: Decimal,
    pub projected_revenue: Decimal,
    pub projected_profit: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct BreakEvenSimulation {
    pub total_cost_to_date: Decimal,
    pub total_projected_cost: Decimal,
    pub sellable_quantity: Decimal,
    pub current_break_even_price: Decimal,
    pub projected_break_even_price: Decimal,
    pub target_prices: Vec<MarginTargetPrice>,
}

/// Simulates break-even price floor (`HPP` / `harga impas`, `DOC-12`) including optional
/// remaining cycle feed/operational costs and target profit margin scenarios.
/// For margin $m\%$ (`profit / revenue`), selling price is `projected_break_even / (1 - m/100)`.
pub fn compute_break_even_price(
    input: &BreakEvenInput,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<BreakEvenSimulation>, CalculationError> {
    let total_cost_to_date = input.costs.total();
    if total_cost_to_date < Decimal::ZERO || input.projected_additional_cost < Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "costs",
            reason: "cost totals and projected_additional_cost must be >= 0".into(),
        });
    }
    if input.sellable_quantity <= Decimal::ZERO {
        return Err(CalculationError::DivisionByZero {
            context: "break_even_price (sellable_quantity <= 0)",
        });
    }

    let total_projected_cost = (total_cost_to_date + input.projected_additional_cost).round_dp(2);
    let current_break_even = (total_cost_to_date / input.sellable_quantity).round_dp(2);
    let projected_break_even = (total_projected_cost / input.sellable_quantity).round_dp(2);

    let mut target_prices = Vec::with_capacity(input.target_margin_percents.len());
    for margin in &input.target_margin_percents {
        if *margin < Decimal::ZERO || *margin >= dec!(100) {
            return Err(CalculationError::InvalidInput {
                field: "target_margin_percents",
                reason: "target profit margin must be within [0, 100)".into(),
            });
        }
        let denom = Decimal::ONE - (*margin / dec!(100));
        let price = ((total_projected_cost / input.sellable_quantity) / denom).round_dp(2);
        let projected_revenue = (price * input.sellable_quantity).round_dp(2);
        let projected_profit = (projected_revenue - total_projected_cost).round_dp(2);
        target_prices.push(MarginTargetPrice {
            target_margin_percent: *margin,
            selling_price_per_unit: price,
            projected_revenue,
            projected_profit,
        });
    }

    Ok(CalculationResult::estimate(
        BreakEvenSimulation {
            total_cost_to_date: total_cost_to_date.round_dp(2),
            total_projected_cost,
            sellable_quantity: input.sellable_quantity.round_dp(3),
            current_break_even_price: current_break_even,
            projected_break_even_price: projected_break_even,
            target_prices,
        },
        format!("currency/{}", input.unit_label.trim()),
        "BREAK_EVEN_PRICE",
        1,
        None,
        calculated_at,
        None,
        vec![format!(
            "Break-even price floor over {} {} including projected additional cost {}.",
            input.sellable_quantity.round_dp(3),
            input.unit_label.trim(),
            input.projected_additional_cost.round_dp(2)
        )],
    ))
}
