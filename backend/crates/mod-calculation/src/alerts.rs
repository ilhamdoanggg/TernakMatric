use crate::version::{CalculationError, CalculationResult};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlertSeverity {
    Info,
    Warning,
    Critical,
}

impl AlertSeverity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MetricRange {
    pub min: Option<Decimal>,
    pub max: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EnvironmentAlertEvaluation {
    pub metric_code: String,
    pub measured_value: Decimal,
    pub min_bound: Option<Decimal>,
    pub max_bound: Option<Decimal>,
    pub is_breach: bool,
    pub near_boundary: bool,
    pub breach_direction: Option<String>,
    pub severity: AlertSeverity,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MortalitySpikeInput {
    pub daily_mortality: i64,
    pub start_of_day_population: i64,
    pub trailing_avg_daily_mortality: Decimal,
    pub cumulative_mortality: i64,
    pub total_stocked: i64,
    pub max_daily_mortality_percent: Option<Decimal>,
    pub max_cumulative_mortality_percent: Option<Decimal>,
    pub spike_multiplier: Option<Decimal>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct MortalitySpikeEvaluation {
    pub is_spike: bool,
    pub severity: AlertSeverity,
    pub daily_mortality: i64,
    pub daily_mortality_rate_percent: Decimal,
    pub cumulative_mortality_rate_percent: Decimal,
    pub reasons: Vec<String>,
}

/// Parses a JSON number or numeric string cleanly into `Decimal`.
pub fn parse_json_decimal(value: &Value) -> Option<Decimal> {
    match value {
        Value::String(s) => s.trim().parse::<Decimal>().ok(),
        Value::Number(n) => n.to_string().parse::<Decimal>().ok(),
        _ => None,
    }
}

/// Extracts the first matching `Decimal` parameter from versioned `species_production_profiles.parameters`.
pub fn extract_profile_decimal(parameters: &Value, keys: &[&str]) -> Option<Decimal> {
    let map = parameters.as_object()?;
    for key in keys {
        if let Some(val) = map.get(*key).and_then(parse_json_decimal) {
            return Some(val);
        }
    }
    None
}

/// Extracts the first matching integer parameter from versioned `species_production_profiles.parameters`.
pub fn extract_profile_i64(parameters: &Value, keys: &[&str]) -> Option<i64> {
    let map = parameters.as_object()?;
    for key in keys {
        if let Some(v) = map.get(*key) {
            if let Some(n) = v.as_i64() {
                return Some(n);
            }
            if let Some(s) = v.as_str() {
                if let Ok(n) = s.trim().parse::<i64>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

fn find_metric_object<'a>(container: &'a Value, metric_code: &str) -> Option<&'a Value> {
    let obj = container.as_object()?;
    let target_upper = metric_code.trim().to_ascii_uppercase();
    obj.iter()
        .find(|(k, _)| k.to_ascii_uppercase() == target_upper)
        .map(|(_, v)| v)
}

fn parse_range_object(v: &Value) -> Option<MetricRange> {
    let obj = v.as_object()?;
    let min = obj
        .get("min")
        .or_else(|| obj.get("min_value"))
        .and_then(parse_json_decimal);
    let max = obj
        .get("max")
        .or_else(|| obj.get("max_value"))
        .and_then(parse_json_decimal);
    if min.is_none() && max.is_none() {
        return None;
    }
    Some(MetricRange { min, max })
}

/// Resolves safe min/max environment thresholds for `metric_code` from profile `parameters`.
/// Supports nested maps (`environment_bounds.<CODE>`, `environment.<CODE>`, `<code_lower>`)
/// and flat keys (`min_<code_lower>`, `max_<code_lower>`, `<code_lower>_min`, `<code_lower>_max`).
pub fn extract_environment_bounds(parameters: &Value, metric_code: &str) -> Option<MetricRange> {
    for container_key in ["environment_bounds", "environment", "env_bounds"] {
        if let Some(container) = parameters.get(container_key) {
            if let Some(metric_obj) = find_metric_object(container, metric_code) {
                if let Some(range) = parse_range_object(metric_obj) {
                    return Some(range);
                }
            }
        }
    }

    if let Some(direct_obj) = find_metric_object(parameters, metric_code) {
        if let Some(range) = parse_range_object(direct_obj) {
            return Some(range);
        }
    }

    let code_lower = metric_code.trim().to_ascii_lowercase();
    let min = extract_profile_decimal(
        parameters,
        &[&format!("min_{code_lower}"), &format!("{code_lower}_min")],
    );
    let max = extract_profile_decimal(
        parameters,
        &[&format!("max_{code_lower}"), &format!("{code_lower}_max")],
    );
    if min.is_some() || max.is_some() {
        Some(MetricRange { min, max })
    } else {
        None
    }
}

/// Evaluates an environment reading against the batch's versioned species profile bounds.
/// Optional `warning_margin_percent` inside `parameters` triggers `AlertSeverity::Warning`
/// with `near_boundary = true` when a reading approaches profile min/max bounds.
/// Returns `None` if the species profile defines no thresholds for `metric_code`.
pub fn evaluate_environment_reading(
    metric_code: &str,
    measured_value: Decimal,
    parameters: &Value,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Option<CalculationResult<EnvironmentAlertEvaluation>> {
    let range = extract_environment_bounds(parameters, metric_code)?;
    let below_min = range.min.is_some_and(|min_v| measured_value < min_v);
    let above_max = range.max.is_some_and(|max_v| measured_value > max_v);

    let margin_pct = extract_profile_decimal(
        parameters,
        &["warning_margin_percent", "env_warning_margin_percent"],
    )
    .filter(|m| *m > Decimal::ZERO && *m < dec!(50));

    let span = match (range.min, range.max) {
        (Some(lo), Some(hi)) if hi > lo => Some(hi - lo),
        _ => None,
    };

    let near_min = margin_pct.is_some_and(|pct| {
        range.min.is_some_and(|min_v| {
            let cushion = match span {
                Some(s) => (s * pct) / dec!(100),
                None => (min_v.abs() * pct) / dec!(100),
            };
            !below_min && cushion > Decimal::ZERO && measured_value <= min_v + cushion
        })
    });
    let near_max = margin_pct.is_some_and(|pct| {
        range.max.is_some_and(|max_v| {
            let cushion = match span {
                Some(s) => (s * pct) / dec!(100),
                None => (max_v.abs() * pct) / dec!(100),
            };
            !above_max && cushion > Decimal::ZERO && measured_value >= max_v - cushion
        })
    });

    let (is_breach, near_boundary, breach_direction, severity, message) = if below_min {
        (
            true,
            false,
            Some("below_min".to_string()),
            AlertSeverity::Critical,
            format!(
                "{metric_code} reading {measured_value} is below profile minimum {:?}",
                range.min
            ),
        )
    } else if above_max {
        (
            true,
            false,
            Some("above_max".to_string()),
            AlertSeverity::Critical,
            format!(
                "{metric_code} reading {measured_value} exceeds profile maximum {:?}",
                range.max
            ),
        )
    } else if near_min || near_max {
        (
            false,
            true,
            Some(if near_min { "near_min" } else { "near_max" }.to_string()),
            AlertSeverity::Warning,
            format!(
                "{metric_code} reading {measured_value} is approaching configured profile boundary"
            ),
        )
    } else {
        (
            false,
            false,
            None,
            AlertSeverity::Info,
            format!("{metric_code} reading {measured_value} is within profile range"),
        )
    };

    Some(CalculationResult::exact(
        EnvironmentAlertEvaluation {
            metric_code: metric_code.to_string(),
            measured_value,
            min_bound: range.min,
            max_bound: range.max,
            is_breach,
            near_boundary,
            breach_direction,
            severity,
            message,
        },
        "threshold",
        "ENVIRONMENT_PROFILE_CHECK",
        1,
        parameter_version,
        calculated_at,
    ))
}

/// Computes Daily Mortality Rate (%): `(daily_mortality / start_of_day_population) * 100`.
pub fn compute_daily_mortality_rate_percent(
    daily_mortality: i64,
    start_of_day_population: i64,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<Decimal>, CalculationError> {
    if daily_mortality < 0 {
        return Err(CalculationError::InvalidInput {
            field: "daily_mortality",
            reason: "daily_mortality must be >= 0".into(),
        });
    }
    if start_of_day_population <= 0 {
        return Err(CalculationError::DivisionByZero {
            context: "daily_mortality_rate (start_of_day_population <= 0)",
        });
    }
    let rate = ((Decimal::from(daily_mortality) / Decimal::from(start_of_day_population))
        * dec!(100))
    .round_dp(2);
    Ok(CalculationResult::exact(
        rate,
        "percent",
        "DAILY_MORTALITY_RATE",
        1,
        parameter_version,
        calculated_at,
    ))
}

/// Evaluates acute mortality spike and cumulative mortality against versioned profile thresholds
/// and/or trailing baseline multiplier without universal species constants.
pub fn evaluate_mortality_spike(
    input: &MortalitySpikeInput,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<MortalitySpikeEvaluation>, CalculationError> {
    if input.daily_mortality < 0 || input.cumulative_mortality < 0 {
        return Err(CalculationError::InvalidInput {
            field: "mortality",
            reason: "mortality counts must be >= 0".into(),
        });
    }
    if input.start_of_day_population <= 0 || input.total_stocked <= 0 {
        return Err(CalculationError::DivisionByZero {
            context: "mortality_spike (population <= 0)",
        });
    }

    let daily_rate = ((Decimal::from(input.daily_mortality)
        / Decimal::from(input.start_of_day_population))
        * dec!(100))
    .round_dp(2);
    let cumulative_rate = ((Decimal::from(input.cumulative_mortality)
        / Decimal::from(input.total_stocked))
        * dec!(100))
    .round_dp(2);

    let mut reasons = Vec::new();
    let mut critical = false;

    if let Some(max_daily) = input.max_daily_mortality_percent {
        if daily_rate > max_daily {
            if daily_rate >= max_daily * dec!(2) {
                critical = true;
            }
            reasons.push(format!(
                "daily mortality rate {daily_rate}% exceeds profile limit {max_daily}%"
            ));
        }
    }

    if let Some(max_cum) = input.max_cumulative_mortality_percent {
        if cumulative_rate > max_cum {
            critical = true;
            reasons.push(format!(
                "cumulative mortality rate {cumulative_rate}% exceeds profile limit {max_cum}%"
            ));
        }
    }

    if let Some(mult) = input.spike_multiplier {
        if input.trailing_avg_daily_mortality > Decimal::ZERO
            && mult > Decimal::ZERO
            && Decimal::from(input.daily_mortality) >= input.trailing_avg_daily_mortality * mult
        {
            if Decimal::from(input.daily_mortality)
                >= input.trailing_avg_daily_mortality * (mult + dec!(1))
            {
                critical = true;
            }
            reasons.push(format!(
                "daily deaths {} exceeded {mult}x 7-day average ({})",
                input.daily_mortality,
                input.trailing_avg_daily_mortality.round_dp(2)
            ));
        }
    }

    let is_spike = !reasons.is_empty();
    let severity = if !is_spike {
        AlertSeverity::Info
    } else if critical {
        AlertSeverity::Critical
    } else {
        AlertSeverity::Warning
    };

    Ok(CalculationResult::exact(
        MortalitySpikeEvaluation {
            is_spike,
            severity,
            daily_mortality: input.daily_mortality,
            daily_mortality_rate_percent: daily_rate,
            cumulative_mortality_rate_percent: cumulative_rate,
            reasons,
        },
        "percent",
        "MORTALITY_SPIKE_CHECK",
        1,
        parameter_version,
        calculated_at,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EscalationLevel {
    Normal,
    Waspada,
    Krisis,
    GagalSiklus,
}

impl EscalationLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Waspada => "waspada",
            Self::Krisis => "krisis",
            Self::GagalSiklus => "gagal_siklus",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct EscalationInput {
    pub daily_mortality_rate_percent: Decimal,
    pub cumulative_mortality_rate_percent: Decimal,
    pub mortality_spike_detected: bool,
    pub mortality_spike_critical: bool,
    pub env_warning_count: usize,
    pub env_critical_breach_count: usize,
    pub feeding_variance_percent: Option<Decimal>,
    pub negative_feeding_warning_threshold_percent: Option<Decimal>,
    pub growth_slowdown_detected: bool,
    pub disease_suspected: bool,
    pub overdue_vaccinations: usize,
    pub failure_cumulative_mortality_percent: Option<Decimal>,
    pub cycle_failure_declared: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct EscalationEvaluation {
    pub level: EscalationLevel,
    pub reasons: Vec<String>,
    pub recommended_actions: Vec<String>,
}

/// Evaluates the 4-level mortality & cycle failure prevention escalation matrix (`DOC-11`):
/// `Normal` -> `Waspada` -> `Krisis` -> `GagalSiklus` based on profile-driven thresholds and signals.
pub fn evaluate_escalation_status(
    input: &EscalationInput,
    parameter_version: Option<i32>,
    calculated_at: DateTime<Utc>,
) -> Result<CalculationResult<EscalationEvaluation>, CalculationError> {
    if input.daily_mortality_rate_percent < Decimal::ZERO
        || input.cumulative_mortality_rate_percent < Decimal::ZERO
    {
        return Err(CalculationError::InvalidInput {
            field: "mortality_rate_percent",
            reason: "mortality rates must be >= 0".into(),
        });
    }

    let mut level = EscalationLevel::Normal;
    let mut reasons = Vec::new();

    if input.cycle_failure_declared {
        level = EscalationLevel::GagalSiklus;
        reasons.push("cycle status is cancelled / cycle failure declared".into());
    }
    if let Some(fail_cum) = input.failure_cumulative_mortality_percent {
        if input.cumulative_mortality_rate_percent > fail_cum {
            level = EscalationLevel::GagalSiklus;
            reasons.push(format!(
                "cumulative mortality {}% exceeds biological viability limit {}%",
                input.cumulative_mortality_rate_percent, fail_cum
            ));
        }
    }

    if input.mortality_spike_critical {
        if level < EscalationLevel::Krisis {
            level = EscalationLevel::Krisis;
        }
        reasons.push("critical acute mortality spike detected".into());
    }
    if input.env_critical_breach_count > 0 {
        if level < EscalationLevel::Krisis {
            level = EscalationLevel::Krisis;
        }
        reasons.push(format!(
            "{} critical environment threshold breach(es) active",
            input.env_critical_breach_count
        ));
    }
    if input.disease_suspected {
        if level < EscalationLevel::Krisis {
            level = EscalationLevel::Krisis;
        }
        reasons.push("infectious/clinical disease suspected in recent health records".into());
    }

    if input.mortality_spike_detected && !input.mortality_spike_critical {
        if level < EscalationLevel::Waspada {
            level = EscalationLevel::Waspada;
        }
        reasons.push("elevated daily mortality above baseline".into());
    }
    if input.env_warning_count > 0 {
        if level < EscalationLevel::Waspada {
            level = EscalationLevel::Waspada;
        }
        reasons.push(format!(
            "{} environment parameter(s) approaching profile limits",
            input.env_warning_count
        ));
    }
    if let Some(var_pct) = input.feeding_variance_percent {
        let warn_limit = input.negative_feeding_warning_threshold_percent.map(|v| {
            if v > Decimal::ZERO {
                -v
            } else {
                v
            }
        });
        if warn_limit.is_some_and(|limit| var_pct <= limit) {
            if level < EscalationLevel::Waspada {
                level = EscalationLevel::Waspada;
            }
            reasons.push(format!(
                "negative feeding intake variance ({var_pct}%) below appetite threshold"
            ));
        }
    }
    if input.growth_slowdown_detected {
        if level < EscalationLevel::Waspada {
            level = EscalationLevel::Waspada;
        }
        reasons
            .push("ADG/SGR slowdown detected relative to prior samples or profile target".into());
    }
    if input.overdue_vaccinations > 0 {
        if level < EscalationLevel::Waspada {
            level = EscalationLevel::Waspada;
        }
        reasons.push(format!(
            "{} overdue vaccination schedule(s) require attention",
            input.overdue_vaccinations
        ));
    }

    let recommended_actions = match level {
        EscalationLevel::Normal => vec![
            "Continue routine daily feeding logs, periodic growth sampling, and biosecurity checks."
                .into(),
        ],
        EscalationLevel::Waspada => vec![
            "Re-measure critical environment parameters (DO, ammonia, temperature, NH3).".into(),
            "Adjust aeration/water exchange/ventilation or litter management.".into(),
            "Log an observation health record and review daily feed ration variance.".into(),
        ],
        EscalationLevel::Krisis => vec![
            "Quarantine affected enclosure via biosecurity logs and restrict cross-unit movement."
                .into(),
            "Suspend or reduce feeding temporarily per species recovery protocol.".into(),
            "Record disease_suspected investigation / veterinary inspection sample.".into(),
            "Evaluate emergency_harvest if biomass is marketable and drug withdrawal period is clear."
                .into(),
        ],
        EscalationLevel::GagalSiklus => vec![
            "Terminate cycle safely, record remaining mortality/cull outputs and biosecure disposal."
                .into(),
            "Release enclosure assignments, perform full disinfection + down-time before restocking."
                .into(),
            "Cancel batch and complete post-mortem review across environment, feed, and seed inputs."
                .into(),
        ],
    };

    Ok(CalculationResult::exact(
        EscalationEvaluation {
            level,
            reasons,
            recommended_actions,
        },
        "escalation_level",
        "ESCALATION_STATUS",
        1,
        parameter_version,
        calculated_at,
    ))
}
