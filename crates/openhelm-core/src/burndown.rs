use crate::models::agile::SprintStatus;
use crate::scheduling::WorkingCalendar;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BurndownUnit {
    StoryPoints,
    EstimatedHours,
    WorkPackageCount,
}

impl BurndownUnit {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StoryPoints => "story_points",
            Self::EstimatedHours => "estimated_hours",
            Self::WorkPackageCount => "work_package_count",
        }
    }

    pub fn from_opt(raw: Option<&str>) -> Option<Self> {
        match raw.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("story_points" | "points") => Some(Self::StoryPoints),
            Some("estimated_hours" | "hours") => Some(Self::EstimatedHours),
            Some("work_package_count" | "count") => Some(Self::WorkPackageCount),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum BurndownStep {
    Hour,
    Day,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct BurndownPoint {
    pub at: DateTime<Utc>,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct NonWorkingInterval {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

#[derive(Debug, Clone)]
pub struct SprintWindowInput {
    pub status: SprintStatus,
    pub start_date: Option<NaiveDate>,
    pub finish_date: Option<NaiveDate>,
    pub started_at: Option<DateTime<Utc>>,
    pub completed_at: Option<DateTime<Utc>>,
    pub now: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct BurndownWindow {
    pub charted_from: DateTime<Utc>,
    pub charted_until: DateTime<Utc>,
    pub measured_until: DateTime<Utc>,
    pub planned_finish: DateTime<Utc>,
    pub step: BurndownStep,
    pub remaining_ticks: Vec<DateTime<Utc>>,
    pub guideline_ticks: Vec<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SprintBurndownData {
    pub unit: BurndownUnit,
    pub step: BurndownStep,
    pub charted_from: DateTime<Utc>,
    pub charted_until: DateTime<Utc>,
    pub measured_until: DateTime<Utc>,
    pub planned_finish: DateTime<Utc>,
    pub initial_value: f64,
    pub remaining_value: f64,
    pub completed_value: f64,
    pub remaining: Vec<BurndownPoint>,
    pub guideline: Vec<BurndownPoint>,
    pub projection: Vec<BurndownPoint>,
    pub non_working_intervals: Vec<NonWorkingInterval>,
}

fn date_start_utc(d: NaiveDate) -> DateTime<Utc> {
    DateTime::from_naive_utc_and_offset(d.and_time(NaiveTime::MIN), Utc)
}

fn date_end_utc(d: NaiveDate) -> DateTime<Utc> {
    let time = NaiveTime::from_hms_opt(23, 59, 59).unwrap_or(NaiveTime::MIN);
    DateTime::from_naive_utc_and_offset(d.and_time(time), Utc)
}

pub fn build_chart_window(input: &SprintWindowInput) -> BurndownWindow {
    let planned_start = input.start_date.map(date_start_utc);
    let raw_planned_finish_opt = input.finish_date.map(date_end_utc);

    let charted_from = match (input.started_at, planned_start, input.finish_date) {
        // Overdue start: if started_at is on a UTC date strictly after finish_date,
        // anchor to planned start_date so the planned schedule & non-working intervals
        // do not collapse to a 1-day fallback window.
        (Some(sa), Some(ps), Some(fd)) if sa.date_naive() > fd => ps.min(sa),
        (Some(sa), _, _) => sa,
        (None, Some(ps), _) => ps,
        (None, None, _) => input.now - Duration::days(14),
    };

    let raw_planned_finish =
        raw_planned_finish_opt.unwrap_or_else(|| charted_from + Duration::days(14));
    let planned_finish = if raw_planned_finish < charted_from {
        charted_from + Duration::days(1)
    } else {
        raw_planned_finish
    };

    let raw_measured_until = match input.status {
        SprintStatus::Completed => input.completed_at.unwrap_or(input.now),
        SprintStatus::Planned | SprintStatus::Active => input.now,
    };
    let measured_until = if raw_measured_until < charted_from {
        charted_from
    } else {
        raw_measured_until
    };

    let max_span = Duration::days(366);
    let uncapped_until = planned_finish.max(measured_until);
    let charted_until = if uncapped_until - charted_from > max_span {
        charted_from + max_span
    } else {
        uncapped_until
    };
    let effective_measured = measured_until.min(charted_until);
    let effective_planned = planned_finish.min(charted_until);

    let total_span = charted_until - charted_from;
    let step = if total_span <= Duration::days(31) {
        BurndownStep::Hour
    } else {
        BurndownStep::Day
    };
    let step_dur = match step {
        BurndownStep::Hour => Duration::hours(1),
        BurndownStep::Day => Duration::days(1),
    };

    let remaining_ticks = generate_ticks(charted_from, effective_measured, step_dur);
    let guideline_ticks = generate_ticks(charted_from, effective_planned, step_dur);

    BurndownWindow {
        charted_from,
        charted_until,
        measured_until: effective_measured,
        planned_finish: effective_planned,
        step,
        remaining_ticks,
        guideline_ticks,
    }
}

fn generate_ticks(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    step: Duration,
) -> Vec<DateTime<Utc>> {
    let mut ticks = Vec::new();
    let mut cur = start;
    while cur < end {
        ticks.push(cur);
        cur += step;
    }
    if ticks.last().copied() != Some(end) {
        ticks.push(end);
    }
    ticks
}

/// Computes cumulative working-day progress (in seconds) between `start` and each timestamp in `ticks`.
/// Non-working days (weekends + holidays) contribute 0 working seconds so lines remain flat across them.
fn compute_working_seconds_series(
    start: DateTime<Utc>,
    ticks: &[DateTime<Utc>],
    cal: &WorkingCalendar,
) -> Vec<f64> {
    if ticks.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(ticks.len());
    let mut prev = start;
    let mut accum = 0.0_f64;

    for &t in ticks {
        if t > prev {
            accum += working_seconds_between(prev, t, cal);
            prev = t;
        }
        out.push(accum);
    }
    out
}

fn working_seconds_between(
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    cal: &WorkingCalendar,
) -> f64 {
    if to <= from {
        return 0.0;
    }
    let mut cur = from;
    let mut total = 0.0_f64;
    while cur < to {
        let day = cur.date_naive();
        let next_midnight = date_start_utc(day + Duration::days(1));
        let seg_end = to.min(next_midnight);
        if cal.is_working_day(day, false) {
            let secs = (seg_end - cur).num_milliseconds() as f64 / 1000.0;
            if secs > 0.0 {
                total += secs;
            }
        }
        cur = seg_end;
    }
    total
}

fn build_linear_working_line(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    start_val: f64,
    ticks: &[DateTime<Utc>],
    cal: &WorkingCalendar,
) -> Vec<BurndownPoint> {
    if ticks.is_empty() || end <= start {
        return vec![BurndownPoint {
            at: start,
            value: round2(start_val),
        }];
    }
    let total_working = working_seconds_between(start, end, cal);
    let working_cum = compute_working_seconds_series(start, ticks, cal);
    let total_wall = (end - start).num_milliseconds() as f64 / 1000.0;

    ticks
        .iter()
        .zip(working_cum.iter())
        .map(|(&at, &w)| {
            let frac = if total_working > 0.0 {
                (w / total_working).clamp(0.0, 1.0)
            } else if total_wall > 0.0 {
                (((at - start).num_milliseconds() as f64 / 1000.0) / total_wall).clamp(0.0, 1.0)
            } else {
                1.0
            };
            BurndownPoint {
                at,
                value: round2((start_val * (1.0 - frac)).max(0.0)),
            }
        })
        .collect()
}

pub fn compute_non_working_intervals(
    from: NaiveDate,
    to: NaiveDate,
    cal: &WorkingCalendar,
) -> Vec<NonWorkingInterval> {
    if to < from {
        return Vec::new();
    }
    let mut intervals = Vec::new();
    let mut cur_start: Option<NaiveDate> = None;
    let mut d = from;
    while d <= to {
        if !cal.is_working_day(d, false) {
            if cur_start.is_none() {
                cur_start = Some(d);
            }
        } else if let Some(s) = cur_start.take() {
            if let Some(prev) = d.pred_opt() {
                intervals.push(NonWorkingInterval { start: s, end: prev });
            }
        }
        match d.succ_opt() {
            Some(next) => d = next,
            None => break,
        }
    }
    if let Some(s) = cur_start {
        intervals.push(NonWorkingInterval { start: s, end: to });
    }
    intervals
}

pub fn compute_burndown_series(
    status: SprintStatus,
    unit: BurndownUnit,
    window: &BurndownWindow,
    remaining_values: Vec<f64>,
    cal: &WorkingCalendar,
) -> SprintBurndownData {
    let remaining: Vec<BurndownPoint> = window
        .remaining_ticks
        .iter()
        .zip(remaining_values.iter())
        .map(|(&at, &val)| BurndownPoint {
            at,
            value: round2(val.max(0.0)),
        })
        .collect();

    let raw_initial = remaining.first().map(|p| p.value).unwrap_or(0.0);
    let initial_value = if raw_initial > 0.0 {
        raw_initial
    } else {
        remaining
            .iter()
            .find(|p| p.value > 0.0)
            .map(|p| p.value)
            .unwrap_or(0.0)
    };
    let remaining_value = remaining.last().map(|p| p.value).unwrap_or(0.0);
    let completed_value = round2((initial_value - remaining_value).max(0.0));

    let guideline = build_linear_working_line(
        window.charted_from,
        window.planned_finish,
        initial_value,
        &window.guideline_ticks,
        cal,
    );

    let projection = if status == SprintStatus::Active {
        if let Some(last_rem) = remaining.last() {
            if last_rem.at < window.planned_finish {
                let step_dur = match window.step {
                    BurndownStep::Hour => Duration::hours(1),
                    BurndownStep::Day => Duration::days(1),
                };
                let proj_ticks = generate_ticks(last_rem.at, window.planned_finish, step_dur);
                build_linear_working_line(
                    last_rem.at,
                    window.planned_finish,
                    last_rem.value,
                    &proj_ticks,
                    cal,
                )
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    let non_working_intervals = compute_non_working_intervals(
        window.charted_from.date_naive(),
        window.charted_until.date_naive(),
        cal,
    );

    SprintBurndownData {
        unit,
        step: window.step,
        charted_from: window.charted_from,
        charted_until: window.charted_until,
        measured_until: window.measured_until,
        planned_finish: window.planned_finish,
        initial_value,
        remaining_value,
        completed_value,
        remaining,
        guideline,
        projection,
        non_working_intervals,
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
