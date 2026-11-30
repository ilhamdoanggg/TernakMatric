use crate::version::{CalculationError, CalculationResult};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use shared_kernel::MovementType;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct StockLedgerEntry {
    pub movement_type: MovementType,
    pub quantity_delta: i64,
    #[serde(default)]
    pub reversed_movement_type: Option<MovementType>,
}

impl StockLedgerEntry {
    pub fn new(movement_type: MovementType, quantity_delta: i64) -> Self {
        Self {
            movement_type,
            quantity_delta,
            reversed_movement_type: None,
        }
    }

    pub fn reversal(quantity_delta: i64, reversed_movement_type: Option<MovementType>) -> Self {
        Self {
            movement_type: MovementType::Reversal,
            quantity_delta,
            reversed_movement_type,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct PopulationSummary {
    pub total_stocked: i64,
    pub total_mortality: i64,
    pub total_culled: i64,
    pub total_harvested_or_sold: i64,
    pub total_transferred_out: i64,
    pub current_alive: i64,
}

#[derive(Default)]
struct BucketTotals {
    stocked: i64,
    mortality: i64,
    culled: i64,
    harvested: i64,
    transferred_out: i64,
    balance: i64,
}

impl BucketTotals {
    fn apply(&mut self, entry: &StockLedgerEntry) {
        if !entry.movement_type.affects_live_headcount() {
            return;
        }
        self.balance += entry.quantity_delta;
        match entry.movement_type {
            MovementType::InitialStock
            | MovementType::AdditionalStock
            | MovementType::Birth
            | MovementType::Purchase
            | MovementType::TransferIn => self.stocked += entry.quantity_delta.max(0),
            MovementType::Mortality => self.mortality += (-entry.quantity_delta).max(0),
            MovementType::Cull => self.culled += (-entry.quantity_delta).max(0),
            MovementType::Harvest | MovementType::Sale => {
                self.harvested += (-entry.quantity_delta).max(0)
            }
            MovementType::TransferOut => self.transferred_out += (-entry.quantity_delta).max(0),
            MovementType::Adjustment => {
                if entry.quantity_delta > 0 {
                    self.stocked += entry.quantity_delta;
                }
            }
            MovementType::Reversal => {
                if let Some(orig_mt) = entry.reversed_movement_type {
                    if orig_mt.affects_live_headcount() {
                        match orig_mt {
                            MovementType::InitialStock
                            | MovementType::AdditionalStock
                            | MovementType::Birth
                            | MovementType::Purchase
                            | MovementType::TransferIn
                            | MovementType::Adjustment => self.stocked += entry.quantity_delta,
                            MovementType::Mortality => self.mortality -= entry.quantity_delta,
                            MovementType::Cull => self.culled -= entry.quantity_delta,
                            MovementType::Harvest | MovementType::Sale => {
                                self.harvested -= entry.quantity_delta
                            }
                            MovementType::TransferOut => {
                                self.transferred_out -= entry.quantity_delta
                            }
                            MovementType::Reversal
                            | MovementType::EggCollection
                            | MovementType::MilkCollection => {}
                        }
                    }
                }
            }
            MovementType::EggCollection | MovementType::MilkCollection => {}
        }
    }
}

/// Computes current population and component totals from append-only `stock_movements`.
/// Reversals referencing an original movement type adjust the corresponding bucket aggregate;
/// `EggCollection` and `MilkCollection` do not affect live animal headcount.
pub fn compute_population_balance(
    entries: &[StockLedgerEntry],
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<PopulationSummary>, CalculationError> {
    let mut totals = BucketTotals::default();
    for entry in entries {
        totals.apply(entry);
    }

    if totals.balance < 0 {
        return Err(CalculationError::NegativePopulation {
            balance: totals.balance,
        });
    }

    Ok(CalculationResult::exact(
        PopulationSummary {
            total_stocked: totals.stocked.max(0),
            total_mortality: totals.mortality.max(0),
            total_culled: totals.culled.max(0),
            total_harvested_or_sold: totals.harvested.max(0),
            total_transferred_out: totals.transferred_out.max(0),
            current_alive: totals.balance,
        },
        "head",
        "POPULATION_BALANCE",
        1,
        None,
        calculated_at,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum SurvivalMode {
    /// Accounts for harvested & transferred-out stock as survived: (alive + harvested + transfer_out) / total_stocked * 100
    CumulativeAccounted,
    /// Remaining alive over net active denominator: alive / (total_stocked - harvested - transfer_out) * 100
    NetRemainingStock,
}

pub fn compute_survival_rate(
    summary: &PopulationSummary,
    mode: SurvivalMode,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    if summary.total_stocked <= 0 {
        return Err(CalculationError::DivisionByZero {
            context: "survival_rate (total_stocked <= 0)",
        });
    }

    let (num, den) = match mode {
        SurvivalMode::CumulativeAccounted => (
            summary.current_alive + summary.total_harvested_or_sold + summary.total_transferred_out,
            summary.total_stocked,
        ),
        SurvivalMode::NetRemainingStock => {
            let d = summary.total_stocked
                - summary.total_harvested_or_sold
                - summary.total_transferred_out;
            if d <= 0 {
                return Err(CalculationError::DivisionByZero {
                    context: "survival_rate net denominator <= 0",
                });
            }
            (summary.current_alive, d)
        }
    };

    let sr = ((Decimal::from(num) / Decimal::from(den)) * dec!(100)).round_dp(2);
    Ok(CalculationResult::exact(
        sr,
        "percent",
        "SURVIVAL_RATE",
        1,
        parameter_version,
        calculated_at,
    ))
}

pub fn compute_mortality_rate(
    summary: &PopulationSummary,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    if summary.total_stocked <= 0 {
        return Err(CalculationError::DivisionByZero {
            context: "mortality_rate (total_stocked <= 0)",
        });
    }
    let mr = ((Decimal::from(summary.total_mortality) / Decimal::from(summary.total_stocked))
        * dec!(100))
    .round_dp(2);
    Ok(CalculationResult::exact(
        mr,
        "percent",
        "MORTALITY_RATE",
        1,
        parameter_version,
        calculated_at,
    ))
}
