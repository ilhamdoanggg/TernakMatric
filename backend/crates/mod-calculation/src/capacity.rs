use crate::alerts::extract_profile_decimal;
use crate::version::{CalculationError, CalculationResult};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum EnclosureGeometry {
    Rectangle {
        length_m: Decimal,
        width_m: Decimal,
        average_depth_m: Option<Decimal>,
    },
    Circle {
        diameter_m: Decimal,
        average_depth_m: Option<Decimal>,
    },
    AreaOnly {
        area_m2: Decimal,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct GeometryMetrics {
    pub area_m2: Decimal,
    pub volume_m3: Option<Decimal>,
}

/// Computes `area_m2` and optional `volume_m3` from enclosure dimensions.
pub fn compute_enclosure_geometry(
    geometry: &EnclosureGeometry,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<GeometryMetrics>, CalculationError> {
    let pi = dec!(3.14159265358979323846);
    match geometry {
        EnclosureGeometry::Rectangle {
            length_m,
            width_m,
            average_depth_m,
        } => {
            if *length_m <= Decimal::ZERO || *width_m <= Decimal::ZERO {
                return Err(CalculationError::InvalidInput {
                    field: "dimensions",
                    reason: "length_m and width_m must be > 0".into(),
                });
            }
            let area = (*length_m * *width_m).round_dp(3);
            let volume = match average_depth_m {
                Some(d) if *d <= Decimal::ZERO => {
                    return Err(CalculationError::InvalidInput {
                        field: "average_depth_m",
                        reason: "depth must be > 0".into(),
                    });
                }
                Some(d) => Some((area * *d).round_dp(3)),
                None => None,
            };
            Ok(CalculationResult::exact(
                GeometryMetrics {
                    area_m2: area,
                    volume_m3: volume,
                },
                "m2/m3",
                "VOLUME_RECTANGLE",
                1,
                None,
                calculated_at,
            ))
        }
        EnclosureGeometry::Circle {
            diameter_m,
            average_depth_m,
        } => {
            if *diameter_m <= Decimal::ZERO {
                return Err(CalculationError::InvalidInput {
                    field: "diameter_m",
                    reason: "diameter_m must be > 0".into(),
                });
            }
            let radius = *diameter_m / dec!(2);
            let area = (pi * radius * radius).round_dp(3);
            let volume = match average_depth_m {
                Some(d) if *d <= Decimal::ZERO => {
                    return Err(CalculationError::InvalidInput {
                        field: "average_depth_m",
                        reason: "depth must be > 0".into(),
                    });
                }
                Some(d) => Some((area * *d).round_dp(3)),
                None => None,
            };
            Ok(CalculationResult::exact(
                GeometryMetrics {
                    area_m2: area,
                    volume_m3: volume,
                },
                "m2/m3",
                "VOLUME_CIRCLE",
                1,
                None,
                calculated_at,
            ))
        }
        EnclosureGeometry::AreaOnly { area_m2 } => {
            if *area_m2 <= Decimal::ZERO {
                return Err(CalculationError::InvalidInput {
                    field: "area_m2",
                    reason: "area_m2 must be > 0".into(),
                });
            }
            Ok(CalculationResult::exact(
                GeometryMetrics {
                    area_m2: area_m2.round_dp(3),
                    volume_m3: None,
                },
                "m2",
                "AREA_ONLY",
                1,
                None,
                calculated_at,
            ))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CapacityEvaluation {
    pub max_capacity: Decimal,
    pub current_occupancy: Decimal,
    pub requested_addition: Decimal,
    pub projected_occupancy: Decimal,
    pub utilization_percent: Decimal,
    pub fits: bool,
}

/// Evaluates whether adding a cohort/batch fits within an enclosure's capacity
/// alongside all existing active batches (`multi-batch per enclosure`).
pub fn evaluate_enclosure_capacity(
    max_capacity: Decimal,
    existing_active_occupancy: Decimal,
    requested_addition: Decimal,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<CapacityEvaluation>, CalculationError> {
    if max_capacity <= Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "max_capacity",
            reason: "max_capacity must be > 0".into(),
        });
    }
    if existing_active_occupancy < Decimal::ZERO || requested_addition < Decimal::ZERO {
        return Err(CalculationError::InvalidInput {
            field: "occupancy",
            reason: "occupancy values must be >= 0".into(),
        });
    }
    let projected = existing_active_occupancy + requested_addition;
    let utilization = ((projected / max_capacity) * dec!(100)).round_dp(2);
    let fits = projected <= max_capacity;

    Ok(CalculationResult::exact(
        CapacityEvaluation {
            max_capacity,
            current_occupancy: existing_active_occupancy,
            requested_addition,
            projected_occupancy: projected,
            utilization_percent: utilization,
            fits,
        },
        "percent",
        "CAPACITY_UTILIZATION",
        1,
        parameter_version,
        calculated_at,
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EnclosureCohortOccupancyInput {
    pub population_head: i64,
    pub average_body_weight_g: Option<Decimal>,
    pub allocated_units: Option<Decimal>,
    pub profile_parameters: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UnitCapacitySpec {
    pub capacity_value: Option<Decimal>,
    pub capacity_unit: Option<String>,
    pub area_m2: Option<Decimal>,
    pub volume_m3: Option<Decimal>,
    pub target_profile_parameters: Option<Value>,
    pub target_profile_version: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MultiUnitCapacityDetails {
    pub capacity_unit: String,
    pub evaluation: CalculationResult<CapacityEvaluation>,
}

const HEAD_M3_KEYS: &[&str] = &[
    "max_density_head_m3",
    "max_density_head_per_m3",
    "max_stocking_density_head_per_m3",
    "max_head_per_m3",
];
const KG_M3_KEYS: &[&str] = &[
    "max_density_kg_m3",
    "max_density_kg_per_m3",
    "max_stocking_density_kg_per_m3",
    "max_kg_per_m3",
];
const HEAD_M2_KEYS: &[&str] = &[
    "max_density_head_m2",
    "max_density_head_per_m2",
    "max_stocking_density_head_per_m2",
    "max_head_per_m2",
];
const KG_M2_KEYS: &[&str] = &[
    "max_density_kg_m2",
    "max_density_kg_per_m2",
    "max_stocking_density_kg_per_m2",
    "max_kg_per_m2",
];

fn derive_profile_cap_for_unit(
    params: &Value,
    target_unit: &str,
    area_m2: Option<Decimal>,
    volume_m3: Option<Decimal>,
) -> Option<Decimal> {
    match target_unit {
        "head" => {
            let v_cap = volume_m3.and_then(|vol| {
                extract_profile_decimal(params, HEAD_M3_KEYS)
                    .filter(|d| *d > Decimal::ZERO)
                    .map(|d| (vol * d).round_dp(3))
            });
            let a_cap = area_m2.and_then(|area| {
                extract_profile_decimal(params, HEAD_M2_KEYS)
                    .filter(|d| *d > Decimal::ZERO)
                    .map(|d| (area * d).round_dp(3))
            });
            match (v_cap, a_cap) {
                (Some(v), Some(a)) => Some(v.min(a)),
                (Some(v), None) => Some(v),
                (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        }
        "kg" => {
            let v_cap = volume_m3.and_then(|vol| {
                extract_profile_decimal(params, KG_M3_KEYS)
                    .filter(|d| *d > Decimal::ZERO)
                    .map(|d| (vol * d).round_dp(3))
            });
            let a_cap = area_m2.and_then(|area| {
                extract_profile_decimal(params, KG_M2_KEYS)
                    .filter(|d| *d > Decimal::ZERO)
                    .map(|d| (area * d).round_dp(3))
            });
            match (v_cap, a_cap) {
                (Some(v), Some(a)) => Some(v.min(a)),
                (Some(v), None) => Some(v),
                (None, Some(a)) => Some(a),
                (None, None) => None,
            }
        }
        _ => None,
    }
}

/// Resolves effective `(max_capacity, capacity_unit, parameter_version)` from enclosure config
/// and optional versioned `species_production_profiles.parameters`.
pub fn resolve_unit_max_capacity(
    spec: &UnitCapacitySpec,
) -> Result<(Decimal, String, Option<i32>), CalculationError> {
    if let (Some(max_val), Some(unit)) = (spec.capacity_value, spec.capacity_unit.as_deref()) {
        if max_val <= Decimal::ZERO {
            return Err(CalculationError::InvalidInput {
                field: "max_capacity",
                reason: "enclosure capacity_value must be > 0".into(),
            });
        }
        let tightest = spec
            .target_profile_parameters
            .as_ref()
            .and_then(|p| derive_profile_cap_for_unit(p, unit, spec.area_m2, spec.volume_m3))
            .map(|p_cap| max_val.min(p_cap))
            .unwrap_or(max_val);
        return Ok((
            tightest.round_dp(3),
            unit.to_string(),
            spec.target_profile_version,
        ));
    }

    if let Some(unit) = spec.capacity_unit.as_deref() {
        if unit == "m3" {
            if let Some(vol) = spec.volume_m3.filter(|v| *v > Decimal::ZERO) {
                return Ok((vol.round_dp(3), "m3".into(), spec.target_profile_version));
            }
        }
        if unit == "m2" {
            if let Some(area) = spec.area_m2.filter(|a| *a > Decimal::ZERO) {
                return Ok((area.round_dp(3), "m2".into(), spec.target_profile_version));
            }
        }
    }

    if let Some(params) = &spec.target_profile_parameters {
        if let Some(vol) = spec.volume_m3.filter(|v| *v > Decimal::ZERO) {
            if let Some(d_kg) =
                extract_profile_decimal(params, KG_M3_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                return Ok((
                    (vol * d_kg).round_dp(3),
                    "kg".into(),
                    spec.target_profile_version,
                ));
            }
            if let Some(d_head) =
                extract_profile_decimal(params, HEAD_M3_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                return Ok((
                    (vol * d_head).round_dp(3),
                    "head".into(),
                    spec.target_profile_version,
                ));
            }
        }
        if let Some(area) = spec.area_m2.filter(|a| *a > Decimal::ZERO) {
            if let Some(d_kg) =
                extract_profile_decimal(params, KG_M2_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                return Ok((
                    (area * d_kg).round_dp(3),
                    "kg".into(),
                    spec.target_profile_version,
                ));
            }
            if let Some(d_head) =
                extract_profile_decimal(params, HEAD_M2_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                return Ok((
                    (area * d_head).round_dp(3),
                    "head".into(),
                    spec.target_profile_version,
                ));
            }
        }
    }

    Err(CalculationError::InvalidInput {
        field: "max_capacity",
        reason: "enclosure has no configured capacity_value and no derivable species profile density + geometry".into(),
    })
}

/// Computes a single batch/cohort's occupancy footprint in `capacity_unit` (`head`, `kg`, `m3`, `m2`, `tray`, `crate`, `colony`, `hive`).
pub fn compute_cohort_footprint_in_unit(
    cohort: &EnclosureCohortOccupancyInput,
    capacity_unit: &str,
) -> Result<Decimal, CalculationError> {
    if cohort.population_head < 0 {
        return Err(CalculationError::NegativePopulation {
            balance: cohort.population_head,
        });
    }
    let pop_dec = Decimal::from(cohort.population_head);
    match capacity_unit {
        "head" => Ok(pop_dec),
        "kg" => {
            let abw_g = cohort
                .average_body_weight_g
                .ok_or(CalculationError::InvalidInput {
                field: "average_body_weight_g",
                reason:
                    "cohort average weight (g) is required to evaluate kg-based enclosure capacity"
                        .into(),
            })?;
            if abw_g < Decimal::ZERO {
                return Err(CalculationError::InvalidInput {
                    field: "average_body_weight_g",
                    reason: "average_body_weight_g must be >= 0".into(),
                });
            }
            Ok(((pop_dec * abw_g) / dec!(1000)).round_dp(3))
        }
        "m3" => {
            if let Some(alloc) = cohort.allocated_units.filter(|v| *v > Decimal::ZERO) {
                return Ok(alloc.round_dp(3));
            }
            let params = cohort.profile_parameters.as_ref().ok_or(CalculationError::InvalidInput {
                field: "species_production_profiles.parameters",
                reason: "versioned species profile density per m3 is required for m3-based enclosure capacity".into(),
            })?;
            if let Some(d_head) =
                extract_profile_decimal(params, HEAD_M3_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                return Ok((pop_dec / d_head).round_dp(3));
            }
            if let Some(d_kg) =
                extract_profile_decimal(params, KG_M3_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                let abw_g = cohort
                    .average_body_weight_g
                    .ok_or(CalculationError::InvalidInput {
                        field: "average_body_weight_g",
                        reason: "cohort average weight (g) is required for kg/m3 stocking density"
                            .into(),
                    })?;
                let biomass = (pop_dec * abw_g) / dec!(1000);
                return Ok((biomass / d_kg).round_dp(3));
            }
            if let Some(vol_per_head) =
                extract_profile_decimal(params, &["volume_per_head_m3", "min_volume_per_head_m3"])
                    .filter(|d| *d > Decimal::ZERO)
            {
                return Ok((pop_dec * vol_per_head).round_dp(3));
            }
            Err(CalculationError::InvalidInput {
                field: "species_production_profiles.parameters",
                reason: "profile lacks m3 density parameter (e.g. max_density_kg_m3 or max_density_head_m3)".into(),
            })
        }
        "m2" => {
            if let Some(alloc) = cohort.allocated_units.filter(|v| *v > Decimal::ZERO) {
                return Ok(alloc.round_dp(3));
            }
            let params = cohort.profile_parameters.as_ref().ok_or(CalculationError::InvalidInput {
                field: "species_production_profiles.parameters",
                reason: "versioned species profile density per m2 is required for m2-based enclosure capacity".into(),
            })?;
            if let Some(d_head) =
                extract_profile_decimal(params, HEAD_M2_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                return Ok((pop_dec / d_head).round_dp(3));
            }
            if let Some(d_kg) =
                extract_profile_decimal(params, KG_M2_KEYS).filter(|d| *d > Decimal::ZERO)
            {
                let abw_g = cohort
                    .average_body_weight_g
                    .ok_or(CalculationError::InvalidInput {
                        field: "average_body_weight_g",
                        reason: "cohort average weight (g) is required for kg/m2 stocking density"
                            .into(),
                    })?;
                let biomass = (pop_dec * abw_g) / dec!(1000);
                return Ok((biomass / d_kg).round_dp(3));
            }
            if let Some(area_per_head) =
                extract_profile_decimal(params, &["area_per_head_m2", "min_area_per_head_m2"])
                    .filter(|d| *d > Decimal::ZERO)
            {
                return Ok((pop_dec * area_per_head).round_dp(3));
            }
            Err(CalculationError::InvalidInput {
                field: "species_production_profiles.parameters",
                reason: "profile lacks m2 density parameter (e.g. max_density_kg_m2 or max_density_head_m2)".into(),
            })
        }
        "tray" | "crate" | "colony" | "hive" => {
            if let Some(alloc) = cohort.allocated_units.filter(|v| *v > Decimal::ZERO) {
                return Ok(alloc.round_dp(3));
            }
            if let Some(params) = &cohort.profile_parameters {
                let head_key_a = format!("max_head_per_{capacity_unit}");
                let head_key_b = format!("max_density_head_{capacity_unit}");
                if let Some(d_head) = extract_profile_decimal(params, &[&head_key_a, &head_key_b])
                    .filter(|d| *d > Decimal::ZERO)
                {
                    return Ok((pop_dec / d_head).round_dp(3));
                }
                let kg_key_a = format!("max_kg_per_{capacity_unit}");
                let kg_key_b = format!("max_density_kg_{capacity_unit}");
                if let Some(d_kg) = extract_profile_decimal(params, &[&kg_key_a, &kg_key_b])
                    .filter(|d| *d > Decimal::ZERO)
                {
                    let abw_g = cohort.average_body_weight_g.ok_or(CalculationError::InvalidInput {
                        field: "average_body_weight_g",
                        reason: "cohort average weight (g) is required for kg-per-container stocking density".into(),
                    })?;
                    let biomass = (pop_dec * abw_g) / dec!(1000);
                    return Ok((biomass / d_kg).round_dp(3));
                }
            }
            if matches!(capacity_unit, "colony" | "hive") {
                return Ok(dec!(1));
            }
            Err(CalculationError::InvalidInput {
                field: "species_production_profiles.parameters",
                reason: format!(
                    "allocated_units or profile capacity parameter (e.g. max_head_per_{capacity_unit} or max_kg_per_{capacity_unit}) is required for '{capacity_unit}' capacity"
                ),
            })
        }
        other => Err(CalculationError::InvalidInput {
            field: "capacity_unit",
            reason: format!("unsupported enclosure capacity_unit '{other}'"),
        }),
    }
}

/// Evaluates multi-batch occupancy and utilization across all active cohorts in an enclosure.
pub fn evaluate_multi_batch_enclosure_capacity(
    spec: &UnitCapacitySpec,
    existing_cohorts: &[EnclosureCohortOccupancyInput],
    incoming_cohort: Option<&EnclosureCohortOccupancyInput>,
    requested_addition_override: Option<Decimal>,
    calculated_at: DateTime<Utc>,
) -> Result<MultiUnitCapacityDetails, CalculationError> {
    let (max_capacity, capacity_unit, param_ver) = resolve_unit_max_capacity(spec)?;

    let mut existing_occupancy = Decimal::ZERO;
    for cohort in existing_cohorts {
        existing_occupancy += compute_cohort_footprint_in_unit(cohort, &capacity_unit)?;
    }
    existing_occupancy = existing_occupancy.round_dp(3);

    let requested_addition = match (requested_addition_override, incoming_cohort) {
        (Some(req_val), _) => req_val.round_dp(3),
        (None, Some(inc)) => compute_cohort_footprint_in_unit(inc, &capacity_unit)?,
        (None, None) => Decimal::ZERO,
    };

    let mut evaluation = evaluate_enclosure_capacity(
        max_capacity,
        existing_occupancy,
        requested_addition,
        param_ver,
        calculated_at,
    )?;
    evaluation.formula_code = match capacity_unit.as_str() {
        "head" => "CAPACITY_BY_HEAD".to_string(),
        "kg" => "CAPACITY_BY_BIOMASS".to_string(),
        _ => "CAPACITY_UTILIZATION".to_string(),
    };
    evaluation.unit = capacity_unit.clone();
    Ok(MultiUnitCapacityDetails {
        capacity_unit,
        evaluation,
    })
}
