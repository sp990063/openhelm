use crate::CoreError;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

pub fn validate_time_entry_hours(hours: f64, ongoing: bool) -> Result<(), CoreError> {
    if !hours.is_finite() {
        return Err(CoreError::validation("Hours must be a finite number"));
    }
    if ongoing {
        if hours < 0.0 || hours > 1000.0 {
            return Err(CoreError::validation(
                "Hours must be between 0 and 1000 for ongoing timer",
            ));
        }
    } else if hours <= 0.0 || hours > 1000.0 {
        return Err(CoreError::validation(
            "Hours must be greater than 0 and at most 1000",
        ));
    }
    Ok(())
}

pub fn validate_cost_units(units: f64) -> Result<(), CoreError> {
    if !units.is_finite() || units <= 0.0 || units > 1_000_000.0 {
        return Err(CoreError::validation(
            "Units must be greater than 0 and at most 1,000,000",
        ));
    }
    Ok(())
}

pub fn validate_rate(rate: f64) -> Result<(), CoreError> {
    if !rate.is_finite() || rate < 0.0 {
        return Err(CoreError::validation("Rate must be non-negative"));
    }
    Ok(())
}

pub fn validate_currency(currency: &str) -> Result<String, CoreError> {
    let trimmed = currency.trim().to_ascii_uppercase();
    if !(3..=8).contains(&trimmed.len()) || !trimmed.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(CoreError::validation(
            "Currency must be a 3-8 letter ISO/currency code",
        ));
    }
    Ok(trimmed)
}

pub fn compute_timer_hours(start_time: DateTime<Utc>, end_time: DateTime<Utc>) -> Result<f64, CoreError> {
    if end_time < start_time {
        return Err(CoreError::validation(
            "Timer stop time cannot precede start time",
        ));
    }
    let secs = (end_time - start_time).num_seconds().max(0) as f64;
    let raw = secs / 3600.0;
    let rounded = (raw * 100.0).round() / 100.0;
    Ok(rounded.clamp(0.01, 1000.0))
}

pub fn round_currency_4(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    (value * 10_000.0).round() / 10_000.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum RateScope {
    UserProject,
    UserDefault,
    ProjectDefault,
    Global,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlyRateCandidate {
    pub id: i64,
    pub user_id: Option<i64>,
    pub project_id: Option<i64>,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostRateCandidate {
    pub id: i64,
    pub cost_type_id: i64,
    pub valid_from: NaiveDate,
    pub rate: f64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedRate {
    pub rate_id: i64,
    pub rate: f64,
    pub currency: String,
    pub scope: RateScope,
}

/// Resolve the effective hourly rate for `(user_id, project_id)` on `spent_on`
/// using strict 4-tier precedence:
/// 1. `user_id = U AND project_id = P`
/// 2. `user_id = U AND project_id IS NULL`
/// 3. `user_id IS NULL AND project_id = P`
/// 4. `user_id IS NULL AND project_id IS NULL`
///
/// Within each tier, picks the most recent `valid_from <= spent_on` (tie-break `id DESC`).
pub fn resolve_effective_hourly_rate(
    candidates: &[HourlyRateCandidate],
    user_id: i64,
    project_id: i64,
    spent_on: NaiveDate,
) -> Option<ResolvedRate> {
    let mut best: Option<(u8, NaiveDate, i64, &HourlyRateCandidate, RateScope)> = None;

    for c in candidates {
        if c.valid_from > spent_on {
            continue;
        }
        let tier = match (c.user_id, c.project_id) {
            (Some(u), Some(p)) if u == user_id && p == project_id => Some((1u8, RateScope::UserProject)),
            (Some(u), None) if u == user_id => Some((2u8, RateScope::UserDefault)),
            (None, Some(p)) if p == project_id => Some((3u8, RateScope::ProjectDefault)),
            (None, None) => Some((4u8, RateScope::Global)),
            _ => None,
        };
        let Some((tier_rank, scope)) = tier else {
            continue;
        };

        let replace = match best {
            None => true,
            Some((b_tier, b_date, b_id, _, _)) => {
                tier_rank < b_tier
                    || (tier_rank == b_tier
                        && (c.valid_from > b_date || (c.valid_from == b_date && c.id > b_id)))
            }
        };
        if replace {
            best = Some((tier_rank, c.valid_from, c.id, c, scope));
        }
    }

    best.map(|(_, _, _, c, scope)| ResolvedRate {
        rate_id: c.id,
        rate: c.rate,
        currency: c.currency.clone(),
        scope,
    })
}

pub fn resolve_effective_cost_rate(
    candidates: &[CostRateCandidate],
    cost_type_id: i64,
    spent_on: NaiveDate,
) -> Option<ResolvedRate> {
    candidates
        .iter()
        .filter(|c| c.cost_type_id == cost_type_id && c.valid_from <= spent_on)
        .max_by(|a, b| a.valid_from.cmp(&b.valid_from).then_with(|| a.id.cmp(&b.id)))
        .map(|c| ResolvedRate {
            rate_id: c.id,
            rate: c.rate,
            currency: c.currency.clone(),
            scope: RateScope::Global,
        })
}
