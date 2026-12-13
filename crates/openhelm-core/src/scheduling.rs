use crate::{CoreError, ValidationFieldError};
use chrono::{DateTime, Datelike, Duration, FixedOffset, Months, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

/// PostgreSQL 17 `DATE` lower bound: `4714-11-24 BC` (astronomical `-4713-11-24`).
pub fn pg_date_min() -> NaiveDate {
    NaiveDate::from_ymd_opt(-4713, 11, 24).expect("PG17 min date -4713-11-24 is valid")
}

/// PostgreSQL 17 `TIMESTAMPTZ` lower bound: `4714-11-24 00:00:00+00 BC` (`-4713-11-24T00:00:00Z`).
pub fn pg_timestamptz_min() -> DateTime<Utc> {
    let dt = pg_date_min()
        .and_hms_opt(0, 0, 0)
        .expect("00:00:00 is valid");
    Utc.from_utc_datetime(&dt)
}

/// Validates that a `NaiveDate` is within PostgreSQL 17's `DATE` range (`>= -4713-11-24`).
/// PostgreSQL's upper bound (`5874897-12-31`) exceeds `chrono::NaiveDate::MAX` (`+262143-12-31`).
pub fn validate_pg_date(date: NaiveDate, field: &str) -> Result<(), CoreError> {
    if date < pg_date_min() {
        return Err(CoreError::validation_with_details(
            format!("{field} is out of PostgreSQL DATE range (minimum -4713-11-24)"),
            vec![ValidationFieldError {
                field: field.to_string(),
                message: "Date must be on or after -4713-11-24 (4714-11-24 BC)".to_string(),
            }],
        ));
    }
    Ok(())
}

/// Validates that a `DateTime<Utc>` is within PostgreSQL 17's `TIMESTAMPTZ` range (`>= -4713-11-24T00:00:00Z`).
/// PostgreSQL's upper bound (`294276-12-31`) exceeds `chrono::NaiveDate::MAX` (`+262143-12-31`).
pub fn validate_pg_timestamptz(ts: DateTime<Utc>, field: &str) -> Result<(), CoreError> {
    if ts < pg_timestamptz_min() {
        return Err(CoreError::validation_with_details(
            format!("{field} is out of PostgreSQL TIMESTAMPTZ range (minimum -4713-11-24T00:00:00Z)"),
            vec![ValidationFieldError {
                field: field.to_string(),
                message: "Timestamp must be on or after -4713-11-24T00:00:00Z (4714-11-24 BC)".to_string(),
            }],
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct WorkingDaysConfig {
    pub monday: bool,
    pub tuesday: bool,
    pub wednesday: bool,
    pub thursday: bool,
    pub friday: bool,
    pub saturday: bool,
    pub sunday: bool,
}

impl Default for WorkingDaysConfig {
    fn default() -> Self {
        Self {
            monday: true,
            tuesday: true,
            wednesday: true,
            thursday: true,
            friday: true,
            saturday: false,
            sunday: false,
        }
    }
}

impl WorkingDaysConfig {
    pub fn from_iso_weekdays(days: &[u8]) -> Result<Self, CoreError> {
        let mut cfg = Self {
            monday: false,
            tuesday: false,
            wednesday: false,
            thursday: false,
            friday: false,
            saturday: false,
            sunday: false,
        };
        let mut any = false;
        for &d in days {
            any = true;
            match d {
                1 => cfg.monday = true,
                2 => cfg.tuesday = true,
                3 => cfg.wednesday = true,
                4 => cfg.thursday = true,
                5 => cfg.friday = true,
                6 => cfg.saturday = true,
                7 => cfg.sunday = true,
                _ => {
                    return Err(CoreError::validation(
                        "Weekday must be between 1 (Monday) and 7 (Sunday)",
                    ));
                }
            }
        }
        if !any {
            return Err(CoreError::validation(
                "At least one working day is required",
            ));
        }
        Ok(cfg)
    }

    pub fn to_iso_weekdays(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(7);
        if self.monday {
            out.push(1);
        }
        if self.tuesday {
            out.push(2);
        }
        if self.wednesday {
            out.push(3);
        }
        if self.thursday {
            out.push(4);
        }
        if self.friday {
            out.push(5);
        }
        if self.saturday {
            out.push(6);
        }
        if self.sunday {
            out.push(7);
        }
        out
    }

    pub fn weekday_array(&self) -> [bool; 7] {
        [
            self.monday,
            self.tuesday,
            self.wednesday,
            self.thursday,
            self.friday,
            self.saturday,
            self.sunday,
        ]
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        if self.weekday_array().iter().all(|w| !*w) {
            return Err(CoreError::validation(
                "At least one working day is required",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingCalendar {
    weekdays: [bool; 7],
    holidays: BTreeSet<NaiveDate>,
}

impl WorkingCalendar {
    pub fn default_mon_fri() -> Self {
        Self {
            weekdays: [true, true, true, true, true, false, false],
            holidays: BTreeSet::new(),
        }
    }

    pub fn new(
        config: &WorkingDaysConfig,
        holidays: impl IntoIterator<Item = NaiveDate>,
    ) -> Result<Self, CoreError> {
        config.validate()?;
        Ok(Self {
            weekdays: config.weekday_array(),
            holidays: holidays.into_iter().collect(),
        })
    }

    pub fn weekdays(&self) -> [bool; 7] {
        self.weekdays
    }

    pub fn holidays(&self) -> &BTreeSet<NaiveDate> {
        &self.holidays
    }

    pub fn is_working_weekday(&self, date: NaiveDate) -> bool {
        let idx = date.weekday().num_days_from_monday() as usize;
        self.weekdays[idx]
    }

    pub fn is_working_day(&self, date: NaiveDate, ignore_non_working_days: bool) -> bool {
        if ignore_non_working_days {
            return true;
        }
        self.is_working_weekday(date) && !self.holidays.contains(&date)
    }

    pub fn snap_forward(
        &self,
        date: NaiveDate,
        ignore_non_working_days: bool,
    ) -> Result<NaiveDate, CoreError> {
        validate_pg_date(date, "date")?;
        if ignore_non_working_days {
            return Ok(date);
        }
        let mut cur = date;
        for _ in 0..40_000 {
            if self.is_working_day(cur, false) {
                return Ok(cur);
            }
            cur = cur
                .succ_opt()
                .ok_or_else(|| CoreError::validation("Date overflow while snapping forward"))?;
        }
        Err(CoreError::validation(
            "Unable to locate a working day within range",
        ))
    }

    pub fn snap_backward(
        &self,
        date: NaiveDate,
        ignore_non_working_days: bool,
    ) -> Result<NaiveDate, CoreError> {
        validate_pg_date(date, "date")?;
        if ignore_non_working_days {
            return Ok(date);
        }
        let mut cur = date;
        for _ in 0..40_000 {
            if self.is_working_day(cur, false) {
                return Ok(cur);
            }
            cur = cur
                .pred_opt()
                .ok_or_else(|| CoreError::validation("Date underflow while snapping backward"))?;
            validate_pg_date(cur, "date")?;
        }
        Err(CoreError::validation(
            "Unable to locate a working day within range",
        ))
    }

    pub fn step_working_days(
        &self,
        start: NaiveDate,
        delta: i32,
        ignore_non_working_days: bool,
    ) -> Result<NaiveDate, CoreError> {
        validate_pg_date(start, "date")?;
        if delta == 0 {
            return Ok(start);
        }
        if ignore_non_working_days {
            let days_delta = Duration::try_days(delta as i64)
                .ok_or_else(|| CoreError::validation("Date arithmetic overflow"))?;
            let target = start
                .checked_add_signed(days_delta)
                .ok_or_else(|| CoreError::validation("Date arithmetic overflow"))?;
            validate_pg_date(target, "date")?;
            return Ok(target);
        }
        let mut cur = start;
        let mut remaining = delta.unsigned_abs();
        let forward = delta > 0;
        let mut guard = 0usize;
        while remaining > 0 {
            guard += 1;
            if guard > 100_000 {
                return Err(CoreError::validation(
                    "Unable to compute target working date within bounds",
                ));
            }
            cur = if forward {
                cur.succ_opt()
                    .ok_or_else(|| CoreError::validation("Date overflow"))?
            } else {
                let prev = cur
                    .pred_opt()
                    .ok_or_else(|| CoreError::validation("Date underflow"))?;
                validate_pg_date(prev, "date")?;
                prev
            };
            if self.is_working_day(cur, false) {
                remaining -= 1;
            }
        }
        Ok(cur)
    }

    pub fn count_working_days_inclusive(
        &self,
        start: NaiveDate,
        due: NaiveDate,
        ignore_non_working_days: bool,
    ) -> i32 {
        if due < start {
            return 0;
        }
        let total_days = (due - start).num_days() + 1;
        if ignore_non_working_days {
            return total_days.clamp(0, i32::MAX as i64) as i32;
        }

        let weekly_working: i64 = self.weekdays.iter().filter(|&&w| w).count() as i64;
        let full_weeks = total_days / 7;
        let rem = total_days % 7;

        let mut count = full_weeks * weekly_working;
        let start_wd = start.weekday().num_days_from_monday() as usize;
        for offset in 0..rem as usize {
            if self.weekdays[(start_wd + offset) % 7] {
                count += 1;
            }
        }

        let holiday_hits = self
            .holidays
            .range(start..=due)
            .filter(|d| self.is_working_weekday(**d))
            .count() as i64;

        (count - holiday_hits).max(0).min(i32::MAX as i64) as i32
    }

    pub fn due_date_from_start_and_duration(
        &self,
        start: NaiveDate,
        duration: i32,
        ignore_non_working_days: bool,
    ) -> Result<NaiveDate, CoreError> {
        validate_pg_date(start, "start_date")?;
        if duration < 0 {
            return Err(CoreError::validation("duration must be >= 0"));
        }
        if duration == 0 {
            return Ok(start);
        }
        let snapped = self.snap_forward(start, ignore_non_working_days)?;
        self.step_working_days(snapped, duration - 1, ignore_non_working_days)
    }

    pub fn start_date_from_due_and_duration(
        &self,
        due: NaiveDate,
        duration: i32,
        ignore_non_working_days: bool,
    ) -> Result<NaiveDate, CoreError> {
        validate_pg_date(due, "due_date")?;
        if duration < 0 {
            return Err(CoreError::validation("duration must be >= 0"));
        }
        if duration == 0 {
            return Ok(due);
        }
        let snapped = self.snap_backward(due, ignore_non_working_days)?;
        let start = self.step_working_days(snapped, -(duration - 1), ignore_non_working_days)?;
        validate_pg_date(start, "start_date")?;
        Ok(start)
    }

    pub fn successor_soonest_start(
        &self,
        pred_start: Option<NaiveDate>,
        pred_due: Option<NaiveDate>,
        lag: i32,
        succ_ignore_non_working_days: bool,
    ) -> Result<Option<NaiveDate>, CoreError> {
        let Some(anchor) = pred_due.or(pred_start) else {
            return Ok(None);
        };
        let target = if lag >= 0 {
            let next_cal = anchor
                .succ_opt()
                .ok_or_else(|| CoreError::validation("Date overflow"))?;
            let first = self.snap_forward(next_cal, succ_ignore_non_working_days)?;
            self.step_working_days(first, lag, succ_ignore_non_working_days)?
        } else {
            let base = self.snap_backward(anchor, succ_ignore_non_working_days)?;
            self.step_working_days(base, lag + 1, succ_ignore_non_working_days)?
        };
        Ok(Some(target))
    }
}

#[derive(Debug, Clone)]
pub struct ScheduleFieldInput {
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub start_date_changed: bool,
    pub due_date_changed: bool,
    pub duration_changed: bool,
    pub ignore_nwd: bool,
    pub ignore_nwd_changed: bool,
    pub is_milestone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedScheduleFields {
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
}

pub fn normalize_wp_schedule_fields(
    cal: &WorkingCalendar,
    input: ScheduleFieldInput,
) -> Result<NormalizedScheduleFields, CoreError> {
    if let Some(dur) = input.duration {
        if dur < 0 {
            return Err(CoreError::validation("duration must be >= 0"));
        }
    }

    let mut start = input.start_date;
    let mut due = input.due_date;
    let mut duration = input.duration;

    if let Some(s) = start {
        validate_pg_date(s, "start_date")?;
    }
    if let Some(d) = due {
        validate_pg_date(d, "due_date")?;
    }

    if input.is_milestone {
        if input.start_date_changed && !input.due_date_changed {
            due = start;
        } else if input.due_date_changed && !input.start_date_changed {
            start = due;
        } else if start.is_some() && due.is_none() {
            due = start;
        } else if due.is_some() && start.is_none() {
            start = due;
        }

        if let (Some(s), Some(d)) = (start, due) {
            if d < s {
                return Err(CoreError::validation(
                    "due_date must be on or after start_date",
                ));
            }
            if !input.duration_changed {
                duration = Some(
                    cal.count_working_days_inclusive(s, d, input.ignore_nwd)
                        .max(1),
                );
            }
        } else if start.is_none() && due.is_none() && !input.duration_changed {
            duration = None;
        }
        return Ok(NormalizedScheduleFields {
            start_date: start,
            due_date: due,
            duration,
        });
    }

    let dates_or_flag_changed =
        input.start_date_changed || input.due_date_changed || input.ignore_nwd_changed;

    if dates_or_flag_changed {
        let cleared_due = input.due_date_changed && due.is_none() && !input.duration_changed;
        let cleared_start = input.start_date_changed && start.is_none() && !input.duration_changed;
        if cleared_due || cleared_start {
            duration = None;
        } else {
            match (start, due, duration) {
                (Some(s), Some(_d), Some(dur))
                    if input.duration_changed && !input.due_date_changed =>
                {
                    due = Some(cal.due_date_from_start_and_duration(s, dur, input.ignore_nwd)?);
                }
                (Some(_s), Some(d), Some(dur))
                    if input.duration_changed && !input.start_date_changed =>
                {
                    start = Some(cal.start_date_from_due_and_duration(d, dur, input.ignore_nwd)?);
                }
                (Some(s), Some(d), _) => {
                    if d < s {
                        return Err(CoreError::validation(
                            "due_date must be on or after start_date",
                        ));
                    }
                    if !input.duration_changed {
                        duration = Some(cal.count_working_days_inclusive(s, d, input.ignore_nwd));
                    }
                }
                (Some(s), None, Some(dur)) => {
                    due = Some(cal.due_date_from_start_and_duration(s, dur, input.ignore_nwd)?);
                }
                (None, Some(d), Some(dur)) => {
                    start = Some(cal.start_date_from_due_and_duration(d, dur, input.ignore_nwd)?);
                }
                (None, None, _) if !input.duration_changed => {
                    duration = None;
                }
                _ => {}
            }
        }
    } else if input.duration_changed {
        if let Some(dur) = duration {
            if let Some(s) = start {
                due = Some(cal.due_date_from_start_and_duration(s, dur, input.ignore_nwd)?);
            } else if let Some(d) = due {
                start = Some(cal.start_date_from_due_and_duration(d, dur, input.ignore_nwd)?);
            }
        }
    } else if let (Some(s), Some(d)) = (start, due) {
        if d < s {
            return Err(CoreError::validation(
                "due_date must be on or after start_date",
            ));
        }
        if duration.is_none() {
            duration = Some(cal.count_working_days_inclusive(s, d, input.ignore_nwd));
        }
    }

    if let Some(s) = start {
        validate_pg_date(s, "start_date")?;
    }
    if let Some(d) = due {
        validate_pg_date(d, "due_date")?;
    }

    Ok(NormalizedScheduleFields {
        start_date: start,
        due_date: due,
        duration,
    })
}

#[derive(Debug, Clone)]
pub struct SchedNode {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
    pub schedule_manually: bool,
    pub ignore_non_working_days: bool,
    pub is_milestone: bool,
    pub status_is_readonly: bool,
    pub has_children: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct SchedEdge {
    pub predecessor_id: i64,
    pub successor_id: i64,
    pub lag: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchedUpdate {
    pub id: i64,
    pub start_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub duration: Option<i32>,
}

pub fn solve_schedule_component(
    nodes: &[SchedNode],
    edges: &[SchedEdge],
    cal: &WorkingCalendar,
) -> Result<Vec<SchedUpdate>, CoreError> {
    if nodes.is_empty() {
        return Ok(Vec::new());
    }

    type DateDurTuple = (Option<NaiveDate>, Option<NaiveDate>, Option<i32>);
    let mut node_map: HashMap<i64, SchedNode> = nodes.iter().map(|n| (n.id, n.clone())).collect();
    let initial_map: HashMap<i64, DateDurTuple> = nodes
        .iter()
        .map(|n| (n.id, (n.start_date, n.due_date, n.duration)))
        .collect();

    let mut children_by_parent: HashMap<i64, Vec<i64>> = HashMap::new();
    for n in nodes {
        if let Some(pid) = n.parent_id {
            if node_map.contains_key(&pid) {
                children_by_parent.entry(pid).or_default().push(n.id);
            }
        }
    }

    // Recompute has_children accurately based on component & existing flag
    for (id, children) in &children_by_parent {
        if !children.is_empty() {
            if let Some(n) = node_map.get_mut(id) {
                n.has_children = true;
            }
        }
    }

    // Collect leaf descendants for any node in the component
    fn collect_leaf_descendants(
        id: i64,
        children_by_parent: &HashMap<i64, Vec<i64>>,
        node_map: &HashMap<i64, SchedNode>,
        out: &mut Vec<i64>,
        visiting: &mut HashSet<i64>,
    ) -> Result<(), CoreError> {
        if !visiting.insert(id) {
            return Err(CoreError::validation(
                "Hierarchy cycle detected during scheduling",
            ));
        }
        if let Some(children) = children_by_parent.get(&id) {
            if children.is_empty() {
                if !node_map.get(&id).is_some_and(|n| n.has_children) {
                    out.push(id);
                }
            } else {
                for &cid in children {
                    collect_leaf_descendants(cid, children_by_parent, node_map, out, visiting)?;
                }
            }
        } else if !node_map.get(&id).is_some_and(|n| n.has_children) {
            out.push(id);
        }
        visiting.remove(&id);
        Ok(())
    }

    let mut adj: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut in_degree: HashMap<i64, usize> = node_map.keys().map(|&id| (id, 0)).collect();
    let mut incoming_preds: HashMap<i64, Vec<(i64, i32)>> = HashMap::new();
    let mut unique_topo_edges: HashSet<(i64, i64)> = HashSet::new();

    let mut add_topo_edge = |u: i64, v: i64| {
        if u != v && node_map.contains_key(&u) && node_map.contains_key(&v) && unique_topo_edges.insert((u, v)) {
            adj.entry(u).or_default().push(v);
            *in_degree.entry(v).or_insert(0) += 1;
        }
    };

    for e in edges {
        if !node_map.contains_key(&e.predecessor_id) || !node_map.contains_key(&e.successor_id) {
            continue;
        }
        if e.predecessor_id == e.successor_id {
            return Err(CoreError::validation(
                "Self-referential scheduling dependency detected",
            ));
        }
        add_topo_edge(e.predecessor_id, e.successor_id);
        incoming_preds
            .entry(e.successor_id)
            .or_default()
            .push((e.predecessor_id, e.lag));

        if node_map
            .get(&e.successor_id)
            .is_some_and(|n| n.has_children)
        {
            let mut leaves = Vec::new();
            let mut visiting = HashSet::new();
            collect_leaf_descendants(
                e.successor_id,
                &children_by_parent,
                &node_map,
                &mut leaves,
                &mut visiting,
            )?;
            for leaf_id in leaves {
                if leaf_id == e.predecessor_id {
                    return Err(CoreError::validation(
                        "Scheduling cycle detected across dependencies and parent-child hierarchy",
                    ));
                }
                add_topo_edge(e.predecessor_id, leaf_id);
                incoming_preds
                    .entry(leaf_id)
                    .or_default()
                    .push((e.predecessor_id, e.lag));
            }
        }
    }

    // Rollup edges: child -> parent
    for n in nodes {
        if let Some(pid) = n.parent_id {
            if node_map.contains_key(&pid) {
                add_topo_edge(n.id, pid);
            }
        }
    }

    // Deterministic Kahn's topological sort
    let mut queue: VecDeque<i64> = {
        let mut ready: Vec<i64> = in_degree
            .iter()
            .filter_map(|(&id, &deg)| (deg == 0).then_some(id))
            .collect();
        ready.sort_unstable();
        ready.into_iter().collect()
    };

    let mut topo_order: Vec<i64> = Vec::with_capacity(node_map.len());
    while let Some(u) = queue.pop_front() {
        topo_order.push(u);
        if let Some(neighbors) = adj.get(&u) {
            let mut next_ready = Vec::new();
            for &v in neighbors {
                if let Some(deg) = in_degree.get_mut(&v) {
                    *deg -= 1;
                    if *deg == 0 {
                        next_ready.push(v);
                    }
                }
            }
            next_ready.sort_unstable();
            for v in next_ready {
                queue.push_back(v);
            }
        }
    }

    if topo_order.len() < node_map.len() {
        return Err(CoreError::validation(
            "Scheduling cycle detected across dependencies and parent-child hierarchy",
        ));
    }

    // Evaluate each node in topological order
    for id in topo_order {
        let cur = match node_map.get(&id) {
            Some(n) => n.clone(),
            None => continue,
        };
        if cur.schedule_manually || cur.status_is_readonly {
            continue;
        }

        if cur.has_children {
            let child_ids = children_by_parent.get(&id).cloned().unwrap_or_default();
            let mut min_start: Option<NaiveDate> = None;
            let mut max_due: Option<NaiveDate> = None;
            for cid in child_ids {
                if let Some(ch) = node_map.get(&cid) {
                    if let Some(cs) = ch.start_date.or(ch.due_date) {
                        min_start = Some(min_start.map_or(cs, |m| m.min(cs)));
                    }
                    if let Some(cd) = ch.due_date.or(ch.start_date) {
                        max_due = Some(max_due.map_or(cd, |m| m.max(cd)));
                    }
                }
            }
            let new_dur = match (min_start, max_due) {
                (Some(s), Some(d)) => {
                    let count = cal.count_working_days_inclusive(s, d, cur.ignore_non_working_days);
                    Some(if cur.is_milestone { count.max(1) } else { count })
                }
                _ => None,
            };
            if let Some(n) = node_map.get_mut(&id) {
                n.start_date = min_start;
                n.due_date = max_due;
                n.duration = new_dur;
            }
        } else {
            let mut soonest_start: Option<NaiveDate> = None;
            if let Some(preds) = incoming_preds.get(&id) {
                for &(pred_id, lag) in preds {
                    if let Some(pred) = node_map.get(&pred_id) {
                        if let Some(candidate) = cal.successor_soonest_start(
                            pred.start_date,
                            pred.due_date,
                            lag,
                            cur.ignore_non_working_days,
                        )? {
                            soonest_start = Some(soonest_start.map_or(candidate, |m| m.max(candidate)));
                        }
                    }
                }
            }

            let target_start = match soonest_start {
                Some(s) => Some(s),
                None => match cur.start_date {
                    Some(s) => Some(cal.snap_forward(s, cur.ignore_non_working_days)?),
                    None => None,
                },
            };

            if let Some(start) = target_start {
                let dur = cur
                    .duration
                    .filter(|&d| d > 0)
                    .or_else(|| match (cur.start_date, cur.due_date) {
                        (Some(s), Some(d)) => Some(
                            cal.count_working_days_inclusive(s, d, cur.ignore_non_working_days)
                                .max(1),
                        ),
                        _ => None,
                    })
                    .unwrap_or(1);

                let (final_start, final_due, final_dur) = if cur.is_milestone {
                    (Some(start), Some(start), Some(1))
                } else {
                    let due = cal.due_date_from_start_and_duration(
                        start,
                        dur,
                        cur.ignore_non_working_days,
                    )?;
                    (Some(start), Some(due), Some(dur))
                };

                if let Some(n) = node_map.get_mut(&id) {
                    n.start_date = final_start;
                    n.due_date = final_due;
                    n.duration = final_dur;
                }
            } else if let Some(d) = cur.due_date {
                let snapped_due = cal.snap_backward(d, cur.ignore_non_working_days)?;
                let final_dur = cur.duration.or(Some(1));
                if let Some(n) = node_map.get_mut(&id) {
                    n.due_date = Some(snapped_due);
                    n.duration = final_dur;
                }
            }
        }
    }

    let mut updates = Vec::new();
    let mut ids: Vec<i64> = node_map.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        if let (Some(cur), Some(&orig)) = (node_map.get(&id), initial_map.get(&id)) {
            let next = (cur.start_date, cur.due_date, cur.duration);
            if next != orig {
                updates.push(SchedUpdate {
                    id,
                    start_date: cur.start_date,
                    due_date: cur.due_date,
                    duration: cur.duration,
                });
            }
        }
    }

    Ok(updates)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelativeKeywordKind {
    OneDayAgo,
    LastWorkingDay,
    OneWeekAgo,
    OneMonthAgo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RelativeDurationSpec {
    pub years: i32,
    pub months: i32,
    pub weeks: i32,
    pub days: i32,
    pub seconds: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BaselineTimestampSpec {
    Exact(DateTime<Utc>),
    RelativeDuration(RelativeDurationSpec),
    RelativeKeyword {
        kind: RelativeKeywordKind,
        hour: u32,
        minute: u32,
        offset_seconds: i32,
    },
}

pub fn parse_baseline_timestamp_token(raw: &str) -> Result<BaselineTimestampSpec, CoreError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::validation("Empty baseline timestamp token"));
    }
    if !trimmed.is_ascii() {
        return Err(CoreError::validation(format!(
            "Invalid baseline timestamp token: {trimmed}"
        )));
    }

    if trimmed.eq_ignore_ascii_case("now") || trimmed.eq_ignore_ascii_case("PT0S") {
        return Ok(BaselineTimestampSpec::RelativeDuration(
            RelativeDurationSpec::default(),
        ));
    }

    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(BaselineTimestampSpec::Exact(dt.with_timezone(&Utc)));
    }

    if trimmed.len() == 10 {
        if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
            let dt = d
                .and_hms_opt(0, 0, 0)
                .ok_or_else(|| CoreError::validation("Invalid date"))?;
            return Ok(BaselineTimestampSpec::Exact(Utc.from_utc_datetime(&dt)));
        }
    }

    if let Some(spec) = parse_keyword_token(trimmed)? {
        return Ok(spec);
    }

    if let Some(dur) = parse_iso_or_short_duration(trimmed)? {
        return Ok(BaselineTimestampSpec::RelativeDuration(dur));
    }

    Err(CoreError::validation(format!(
        "Invalid baseline timestamp token: {trimmed}"
    )))
}

fn parse_keyword_token(raw: &str) -> Result<Option<BaselineTimestampSpec>, CoreError> {
    let (kw_part, time_part) = match raw.split_once('@') {
        Some((k, t)) => (k.trim(), Some(t.trim())),
        None => (raw.trim(), None),
    };

    let kind = match kw_part {
        "oneDayAgo" => RelativeKeywordKind::OneDayAgo,
        "lastWorkingDay" => RelativeKeywordKind::LastWorkingDay,
        "oneWeekAgo" => RelativeKeywordKind::OneWeekAgo,
        "oneMonthAgo" => RelativeKeywordKind::OneMonthAgo,
        _ => return Ok(None),
    };

    let (hour, minute, offset_seconds) = match time_part {
        None => (0, 0, 0),
        Some(tp) => parse_time_with_offset(tp)?,
    };

    Ok(Some(BaselineTimestampSpec::RelativeKeyword {
        kind,
        hour,
        minute,
        offset_seconds,
    }))
}

fn parse_time_with_offset(tp: &str) -> Result<(u32, u32, i32), CoreError> {
    if !tp.is_ascii() || tp.len() < 5 {
        return Err(CoreError::validation(format!(
            "Invalid time/offset suffix in baseline token: @{tp}"
        )));
    }
    let hhmm = &tp[..5];
    let rest = &tp[5..];
    let time = NaiveTime::parse_from_str(hhmm, "%H:%M").map_err(|_| {
        CoreError::validation(format!("Invalid HH:MM in baseline token: @{tp}"))
    })?;

    let offset_seconds = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else {
        let sign = match rest.as_bytes()[0] {
            b'+' => 1,
            b'-' => -1,
            _ => {
                return Err(CoreError::validation(format!(
                    "Invalid UTC offset in baseline token: @{tp}"
                )));
            }
        };
        let off_body = &rest[1..];
        let (oh, om) = if let Some((h, m)) = off_body.split_once(':') {
            (h, m)
        } else if off_body.len() == 4 {
            (&off_body[..2], &off_body[2..])
        } else {
            return Err(CoreError::validation(format!(
                "Invalid UTC offset in baseline token: @{tp}"
            )));
        };
        let oh_num: i32 = oh.parse().map_err(|_| {
            CoreError::validation(format!("Invalid offset hour in baseline token: @{tp}"))
        })?;
        let om_num: i32 = om.parse().map_err(|_| {
            CoreError::validation(format!("Invalid offset minute in baseline token: @{tp}"))
        })?;
        if !(0..=23).contains(&oh_num) || !(0..=59).contains(&om_num) {
            return Err(CoreError::validation(format!(
                "Offset out of range in baseline token: @{tp}"
            )));
        }
        sign * (oh_num * 3600 + om_num * 60)
    };

    use chrono::Timelike;
    Ok((time.hour(), time.minute(), offset_seconds))
}

fn parse_iso_or_short_duration(raw: &str) -> Result<Option<RelativeDurationSpec>, CoreError> {
    if !raw.is_ascii() {
        return Ok(None);
    }
    let lower = raw.to_ascii_lowercase();
    // Short form like -1d, -2w, -1m, -1y, -24h
    if let Some(rest) = lower.strip_prefix('-') {
        if !rest.starts_with('p') && rest.len() >= 2 {
            let (num_str, unit) = rest.split_at(rest.len() - 1);
            if num_str.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(n) = num_str.parse::<i32>() {
                    let neg_n = n.checked_neg().ok_or_else(|| {
                        CoreError::validation("Baseline duration token out of range")
                    })?;
                    let mut spec = RelativeDurationSpec::default();
                    match unit {
                        "d" => spec.days = neg_n,
                        "w" => spec.weeks = neg_n,
                        "m" => spec.months = neg_n,
                        "y" => spec.years = neg_n,
                        "h" => {
                            spec.seconds =
                                (neg_n as i64).checked_mul(3600).ok_or_else(|| {
                                    CoreError::validation("Baseline duration token out of range")
                                })?;
                        }
                        _ => return Ok(None),
                    }
                    return Ok(Some(spec));
                }
            }
        }
    }

    let (global_sign, p_rest) = if let Some(s) = raw.strip_prefix("-P") {
        (-1i32, s)
    } else if let Some(s) = raw.strip_prefix('P') {
        (1i32, s)
    } else if let Some(s) = raw.strip_prefix("-p") {
        (-1i32, s)
    } else if let Some(s) = raw.strip_prefix('p') {
        (1i32, s)
    } else {
        return Ok(None);
    };

    if p_rest.is_empty() {
        return Err(CoreError::validation(format!(
            "Invalid ISO duration token: {raw}"
        )));
    }

    let (date_part, time_part) = match p_rest.split_once(['T', 't']) {
        Some((d, t)) => (d, Some(t)),
        None => (p_rest, None),
    };

    let mut spec = RelativeDurationSpec::default();
    let mut parsed_any = false;

    if !date_part.is_empty() {
        let mut buf = String::new();
        for ch in date_part.chars() {
            if ch.is_ascii_digit() || ch == '-' || ch == '+' {
                buf.push(ch);
            } else {
                let val: i32 = buf.parse().map_err(|_| {
                    CoreError::validation(format!("Invalid ISO duration token: {raw}"))
                })?;
                buf.clear();
                parsed_any = true;
                let signed = val.checked_mul(global_sign).ok_or_else(|| {
                    CoreError::validation("Baseline duration token out of range")
                })?;
                match ch.to_ascii_uppercase() {
                    'Y' => {
                        spec.years = spec.years.checked_add(signed).ok_or_else(|| {
                            CoreError::validation("Baseline duration token out of range")
                        })?;
                    }
                    'M' => {
                        spec.months = spec.months.checked_add(signed).ok_or_else(|| {
                            CoreError::validation("Baseline duration token out of range")
                        })?;
                    }
                    'W' => {
                        spec.weeks = spec.weeks.checked_add(signed).ok_or_else(|| {
                            CoreError::validation("Baseline duration token out of range")
                        })?;
                    }
                    'D' => {
                        spec.days = spec.days.checked_add(signed).ok_or_else(|| {
                            CoreError::validation("Baseline duration token out of range")
                        })?;
                    }
                    _ => {
                        return Err(CoreError::validation(format!(
                            "Invalid ISO duration unit in {raw}"
                        )));
                    }
                }
            }
        }
        if !buf.is_empty() {
            return Err(CoreError::validation(format!(
                "Trailing digits in ISO duration token: {raw}"
            )));
        }
    }

    if let Some(tp) = time_part {
        if tp.is_empty() {
            return Err(CoreError::validation(format!(
                "Empty time part in ISO duration token: {raw}"
            )));
        }
        let mut buf = String::new();
        for ch in tp.chars() {
            if ch.is_ascii_digit() || ch == '-' || ch == '+' {
                buf.push(ch);
            } else {
                let val: i64 = buf.parse().map_err(|_| {
                    CoreError::validation(format!("Invalid ISO duration token: {raw}"))
                })?;
                buf.clear();
                parsed_any = true;
                let signed = val.checked_mul(global_sign as i64).ok_or_else(|| {
                    CoreError::validation("Baseline duration token out of range")
                })?;
                let delta_secs = match ch.to_ascii_uppercase() {
                    'H' => signed.checked_mul(3600).ok_or_else(|| {
                        CoreError::validation("Baseline duration token out of range")
                    })?,
                    'M' => signed.checked_mul(60).ok_or_else(|| {
                        CoreError::validation("Baseline duration token out of range")
                    })?,
                    'S' => signed,
                    _ => {
                        return Err(CoreError::validation(format!(
                            "Invalid ISO time duration unit in {raw}"
                        )));
                    }
                };
                spec.seconds = spec
                    .seconds
                    .checked_add(delta_secs)
                    .ok_or_else(|| CoreError::validation("Baseline duration token out of range"))?;
            }
        }
        if !buf.is_empty() {
            return Err(CoreError::validation(format!(
                "Trailing digits in ISO duration token: {raw}"
            )));
        }
    }

    if !parsed_any {
        return Err(CoreError::validation(format!(
            "Invalid ISO duration token: {raw}"
        )));
    }
    Ok(Some(spec))
}

pub fn resolve_baseline_timestamp(
    spec: &BaselineTimestampSpec,
    now: DateTime<Utc>,
    calendar: &WorkingCalendar,
) -> Result<DateTime<Utc>, CoreError> {
    let resolved = match *spec {
        BaselineTimestampSpec::Exact(dt) => dt,
        BaselineTimestampSpec::RelativeDuration(d) => {
            let mut dt = now;
            let total_months = d
                .years
                .checked_mul(12)
                .and_then(|ym| ym.checked_add(d.months))
                .ok_or_else(|| CoreError::validation("Baseline timestamp out of range"))?;
            if total_months != 0 {
                dt = shift_utc_months(dt, total_months)?;
            }
            let week_secs = (d.weeks as i64)
                .checked_mul(7)
                .and_then(|w| w.checked_mul(86_400))
                .ok_or_else(|| CoreError::validation("Baseline timestamp out of range"))?;
            let day_secs = (d.days as i64)
                .checked_mul(86_400)
                .ok_or_else(|| CoreError::validation("Baseline timestamp out of range"))?;
            let total_secs = week_secs
                .checked_add(day_secs)
                .and_then(|s| s.checked_add(d.seconds))
                .ok_or_else(|| CoreError::validation("Baseline timestamp out of range"))?;
            let delta = Duration::try_seconds(total_secs)
                .ok_or_else(|| CoreError::validation("Baseline timestamp out of range"))?;
            dt = dt
                .checked_add_signed(delta)
                .ok_or_else(|| CoreError::validation("Baseline timestamp out of range"))?;
            dt
        }
        BaselineTimestampSpec::RelativeKeyword {
            kind,
            hour,
            minute,
            offset_seconds,
        } => {
            let fixed = FixedOffset::east_opt(offset_seconds)
                .ok_or_else(|| CoreError::validation("Invalid timezone offset"))?;
            let local_now = now.with_timezone(&fixed);
            let base_date = local_now.date_naive();
            let target_date = match kind {
                RelativeKeywordKind::OneDayAgo => base_date
                    .pred_opt()
                    .ok_or_else(|| CoreError::validation("Date underflow"))?,
                RelativeKeywordKind::OneWeekAgo => base_date
                    .checked_sub_signed(Duration::days(7))
                    .ok_or_else(|| CoreError::validation("Date underflow"))?,
                RelativeKeywordKind::OneMonthAgo => base_date
                    .checked_sub_months(Months::new(1))
                    .ok_or_else(|| CoreError::validation("Date underflow"))?,
                RelativeKeywordKind::LastWorkingDay => {
                    let yday = base_date
                        .pred_opt()
                        .ok_or_else(|| CoreError::validation("Date underflow"))?;
                    calendar.snap_backward(yday, false)?
                }
            };
            let naive_dt = target_date
                .and_hms_opt(hour, minute, 0)
                .ok_or_else(|| CoreError::validation("Invalid hour/minute"))?;
            let local_dt = fixed
                .from_local_datetime(&naive_dt)
                .single()
                .ok_or_else(|| CoreError::validation("Ambiguous local datetime"))?;
            local_dt.with_timezone(&Utc)
        }
    };

    // Enforce PostgreSQL 17 TIMESTAMPTZ lower bound: 4714-11-24 00:00:00+00 BC
    // (astronomical date -4713-11-24T00:00:00Z).
    validate_pg_timestamptz(resolved, "timestamps")?;

    Ok(resolved)
}

fn shift_utc_months(dt: DateTime<Utc>, months: i32) -> Result<DateTime<Utc>, CoreError> {
    let naive = dt.naive_utc();
    let shifted_date = if months >= 0 {
        naive
            .date()
            .checked_add_months(Months::new(months as u32))
            .ok_or_else(|| CoreError::validation("Date overflow"))?
    } else {
        naive
            .date()
            .checked_sub_months(Months::new(months.unsigned_abs()))
            .ok_or_else(|| CoreError::validation("Date underflow"))?
    };
    Ok(Utc.from_utc_datetime(&shifted_date.and_time(naive.time())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn working_days_config_validation_and_roundtrip() {
        assert!(WorkingDaysConfig::from_iso_weekdays(&[]).is_err());
        assert!(WorkingDaysConfig::from_iso_weekdays(&[0]).is_err());
        assert!(WorkingDaysConfig::from_iso_weekdays(&[8]).is_err());

        let cfg = WorkingDaysConfig::from_iso_weekdays(&[5, 1, 3, 1]).unwrap();
        assert_eq!(cfg.to_iso_weekdays(), vec![1, 3, 5]);
    }

    #[test]
    fn calendar_arithmetic_skips_weekends_and_holidays() {
        let cfg = WorkingDaysConfig::default(); // Mon-Fri
        // 2026-12-08 is Tuesday
        let cal = WorkingCalendar::new(&cfg, [d(2026, 12, 8)]).unwrap();

        // Fri 2026-12-04 -> Mon 2026-12-07..Thu 2026-12-10
        assert!(!cal.is_working_day(d(2026, 12, 5), false)); // Sat
        assert!(!cal.is_working_day(d(2026, 12, 8), false)); // Holiday Tue
        assert!(cal.is_working_day(d(2026, 12, 8), true)); // ignore_nwd

        assert_eq!(cal.snap_forward(d(2026, 12, 5), false).unwrap(), d(2026, 12, 7));
        assert_eq!(cal.snap_backward(d(2026, 12, 6), false).unwrap(), d(2026, 12, 4));

        // 3 working days starting Mon Dec 7 (with Tue Dec 8 holiday) -> Mon 7, Wed 9, Thu 10
        assert_eq!(
            cal.due_date_from_start_and_duration(d(2026, 12, 7), 3, false)
                .unwrap(),
            d(2026, 12, 10)
        );
        assert_eq!(
            cal.count_working_days_inclusive(d(2026, 12, 7), d(2026, 12, 10), false),
            3
        );
        assert_eq!(
            cal.count_working_days_inclusive(d(2026, 12, 7), d(2026, 12, 10), true),
            4
        );

        // Reverse: due Thu Dec 10 with duration 3 -> Mon Dec 7
        assert_eq!(
            cal.start_date_from_due_and_duration(d(2026, 12, 10), 3, false)
                .unwrap(),
            d(2026, 12, 7)
        );
    }

    #[test]
    fn successor_soonest_start_respects_lag_and_nwd() {
        let cfg = WorkingDaysConfig::default();
        let cal = WorkingCalendar::new(&cfg, [d(2026, 12, 8)]).unwrap();

        // Pred ends Fri Dec 4, lag 0 -> Mon Dec 7
        assert_eq!(
            cal.successor_soonest_start(None, Some(d(2026, 12, 4)), 0, false)
                .unwrap(),
            Some(d(2026, 12, 7))
        );
        // Pred ends Fri Dec 4, lag 1 (Tue Dec 8 is holiday!) -> Wed Dec 9
        assert_eq!(
            cal.successor_soonest_start(None, Some(d(2026, 12, 4)), 1, false)
                .unwrap(),
            Some(d(2026, 12, 9))
        );
        // ignore_nwd = true: Fri Dec 4, lag 0 -> Sat Dec 5; lag 2 -> Mon Dec 7
        assert_eq!(
            cal.successor_soonest_start(None, Some(d(2026, 12, 4)), 0, true)
                .unwrap(),
            Some(d(2026, 12, 5))
        );
        assert_eq!(
            cal.successor_soonest_start(None, Some(d(2026, 12, 4)), 2, true)
                .unwrap(),
            Some(d(2026, 12, 7))
        );
        // Negative lag -1 -> anchor snapped forward
        assert_eq!(
            cal.successor_soonest_start(None, Some(d(2026, 12, 7)), -1, false)
                .unwrap(),
            Some(d(2026, 12, 7))
        );
    }

    #[test]
    fn solve_schedule_cascades_chain_and_parent_rollup() {
        let cal = WorkingCalendar::default_mon_fri();
        // Parent 1 has children 2 (manual anchor) and 3 (auto, follows 2 with lag 2) -> 4 (auto, follows 3 lag 0)
        let nodes = vec![
            SchedNode {
                id: 1,
                parent_id: None,
                start_date: None,
                due_date: None,
                duration: None,
                schedule_manually: false,
                ignore_non_working_days: false,
                is_milestone: false,
                status_is_readonly: false,
                has_children: true,
            },
            SchedNode {
                id: 2,
                parent_id: Some(1),
                start_date: Some(d(2026, 12, 4)), // Fri
                due_date: Some(d(2026, 12, 4)),   // Fri
                duration: Some(1),
                schedule_manually: true,
                ignore_non_working_days: false,
                is_milestone: false,
                status_is_readonly: false,
                has_children: false,
            },
            SchedNode {
                id: 3,
                parent_id: Some(1),
                start_date: Some(d(2026, 12, 1)),
                due_date: Some(d(2026, 12, 2)),
                duration: Some(2),
                schedule_manually: false,
                ignore_non_working_days: false,
                is_milestone: false,
                status_is_readonly: false,
                has_children: false,
            },
            SchedNode {
                id: 4,
                parent_id: Some(1),
                start_date: None,
                due_date: None,
                duration: Some(2),
                schedule_manually: false,
                ignore_non_working_days: false,
                is_milestone: false,
                status_is_readonly: false,
                has_children: false,
            },
        ];
        let edges = vec![
            SchedEdge {
                predecessor_id: 2,
                successor_id: 3,
                lag: 2,
            },
            SchedEdge {
                predecessor_id: 3,
                successor_id: 4,
                lag: 0,
            },
        ];

        let updates = solve_schedule_component(&nodes, &edges, &cal).unwrap();
        let by_id: HashMap<i64, SchedUpdate> = updates.into_iter().map(|u| (u.id, u)).collect();

        // #2 is manual -> unchanged
        assert!(!by_id.contains_key(&2));
        // #3 starts Fri Dec 4 + lag 2 -> Mon(0), Tue(1), Wed Dec 9 (2), dur 2 -> Wed Dec 9..Thu Dec 10
        assert_eq!(by_id[&3].start_date, Some(d(2026, 12, 9)));
        assert_eq!(by_id[&3].due_date, Some(d(2026, 12, 10)));
        assert_eq!(by_id[&3].duration, Some(2));

        // #4 starts Fri Dec 11, dur 2 -> Fri Dec 11..Mon Dec 14
        assert_eq!(by_id[&4].start_date, Some(d(2026, 12, 11)));
        assert_eq!(by_id[&4].due_date, Some(d(2026, 12, 14)));

        // #1 parent rolls up Fri Dec 4 .. Mon Dec 14 (7 working days: Dec 4,7,8,9,10,11,14)
        assert_eq!(by_id[&1].start_date, Some(d(2026, 12, 4)));
        assert_eq!(by_id[&1].due_date, Some(d(2026, 12, 14)));
        assert_eq!(by_id[&1].duration, Some(7));
    }

    #[test]
    fn solve_schedule_rejects_combined_hierarchy_relation_cycle() {
        let cal = WorkingCalendar::default_mon_fri();
        // Child 2 has parent 1; edge 1 -> 2 combined with rollup 2 -> 1 forms cycle
        let nodes = vec![
            SchedNode {
                id: 1,
                parent_id: None,
                start_date: None,
                due_date: None,
                duration: None,
                schedule_manually: false,
                ignore_non_working_days: false,
                is_milestone: false,
                status_is_readonly: false,
                has_children: true,
            },
            SchedNode {
                id: 2,
                parent_id: Some(1),
                start_date: Some(d(2026, 12, 7)),
                due_date: Some(d(2026, 12, 7)),
                duration: Some(1),
                schedule_manually: false,
                ignore_non_working_days: false,
                is_milestone: false,
                status_is_readonly: false,
                has_children: false,
            },
        ];
        let edges = vec![SchedEdge {
            predecessor_id: 1,
            successor_id: 2,
            lag: 0,
        }];
        assert!(solve_schedule_component(&nodes, &edges, &cal).is_err());
    }

    #[test]
    fn baseline_timestamp_tokens_parse_and_resolve() {
        let cal = WorkingCalendar::default_mon_fri();
        // Sunday 2026-12-06T12:00:00Z
        let now = Utc.with_ymd_and_hms(2026, 12, 6, 12, 0, 0).unwrap();

        let s1 = parse_baseline_timestamp_token("lastWorkingDay@09:30+00:00").unwrap();
        assert_eq!(
            resolve_baseline_timestamp(&s1, now, &cal).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 4, 9, 30, 0).unwrap()
        );

        let s2 = parse_baseline_timestamp_token("oneWeekAgo").unwrap();
        assert_eq!(
            resolve_baseline_timestamp(&s2, now, &cal).unwrap(),
            Utc.with_ymd_and_hms(2026, 11, 29, 0, 0, 0).unwrap()
        );

        let s3 = parse_baseline_timestamp_token("PT-24H").unwrap();
        assert_eq!(
            resolve_baseline_timestamp(&s3, now, &cal).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 5, 12, 0, 0).unwrap()
        );

        let s4 = parse_baseline_timestamp_token("2026-12-01").unwrap();
        assert_eq!(
            resolve_baseline_timestamp(&s4, now, &cal).unwrap(),
            Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap()
        );

        let s5 = parse_baseline_timestamp_token("-1w").unwrap();
        assert_eq!(
            resolve_baseline_timestamp(&s5, now, &cal).unwrap(),
            Utc.with_ymd_and_hms(2026, 11, 29, 12, 0, 0).unwrap()
        );
    }

    #[test]
    fn baseline_timestamp_rejects_multibyte_utf8_without_panicking() {
        for bad in [
            "oneWeekAgo@漢漢",
            "oneWeekAgo@00:00+漢a",
            "-1漢",
            "P1漢",
            "PT1漢",
            "漢漢漢漢漢漢漢漢漢漢",
        ] {
            assert!(
                parse_baseline_timestamp_token(bad).is_err(),
                "expected Err for {bad}"
            );
        }
        assert!(parse_time_with_offset("漢漢").is_err());
        assert!(parse_time_with_offset("00:00+漢a").is_err());
        assert_eq!(parse_iso_or_short_duration("-1漢").unwrap(), None);
    }

    #[test]
    fn successor_soonest_start_negative_lag_aligns_on_non_working_anchor() {
        let cal = WorkingCalendar::default_mon_fri();
        // Saturday 2026-12-05
        let sat = d(2026, 12, 5);
        assert_eq!(
            cal.successor_soonest_start(None, Some(sat), 0, false)
                .unwrap(),
            Some(d(2026, 12, 7)) // Monday
        );
        assert_eq!(
            cal.successor_soonest_start(None, Some(sat), -1, false)
                .unwrap(),
            Some(d(2026, 12, 4)) // Friday
        );
        assert_eq!(
            cal.successor_soonest_start(None, Some(sat), -2, false)
                .unwrap(),
            Some(d(2026, 12, 3)) // Thursday
        );
    }

    #[test]
    fn normalize_pairwise_start_or_due_with_duration_overrides_stale_other_date() {
        let cal = WorkingCalendar::default_mon_fri();
        // Existing: 2026-12-07..2026-12-09 (dur 3); PATCH start_date=2026-12-10, duration=3 (due omitted)
        let res1 = normalize_wp_schedule_fields(
            &cal,
            ScheduleFieldInput {
                start_date: Some(d(2026, 12, 10)),
                due_date: Some(d(2026, 12, 9)),
                duration: Some(3),
                start_date_changed: true,
                due_date_changed: false,
                duration_changed: true,
                ignore_nwd: false,
                ignore_nwd_changed: false,
                is_milestone: false,
            },
        )
        .unwrap();
        assert_eq!(res1.start_date, Some(d(2026, 12, 10)));
        assert_eq!(res1.due_date, Some(d(2026, 12, 14)));
        assert_eq!(res1.duration, Some(3));

        // Symmetric: PATCH due_date=2026-12-08, duration=3 (start omitted, stale start=2026-12-10)
        let res2 = normalize_wp_schedule_fields(
            &cal,
            ScheduleFieldInput {
                start_date: Some(d(2026, 12, 10)),
                due_date: Some(d(2026, 12, 8)),
                duration: Some(3),
                start_date_changed: false,
                due_date_changed: true,
                duration_changed: true,
                ignore_nwd: false,
                ignore_nwd_changed: false,
                is_milestone: false,
            },
        )
        .unwrap();
        assert_eq!(res2.start_date, Some(d(2026, 12, 4)));
        assert_eq!(res2.due_date, Some(d(2026, 12, 8)));
        assert_eq!(res2.duration, Some(3));
    }

    #[test]
    fn baseline_duration_overflow_returns_validation_error_without_panicking() {
        let cal = WorkingCalendar::default_mon_fri();
        let now = Utc.with_ymd_and_hms(2026, 12, 6, 12, 0, 0).unwrap();

        for tok in [
            "PT99999999999999999H",
            "PT99999999999999999M",
            "P200000000Y",
            "-PT-9223372036854775808S",
            "PT-9223372036854775808S",
            "PT9223372036854775807S",
            "PT9223372036854775807S1S",
            "P2147483647Y1Y",
            "P-2147483648Y",
            "-P-2147483648Y",
            "P1DT9223372036854775807S",
            "P2000000000W",
            "--2147483648d",
            "-2147483648d",
        ] {
            let resolved = parse_baseline_timestamp_token(tok)
                .and_then(|spec| resolve_baseline_timestamp(&spec, now, &cal));
            assert!(
                matches!(resolved, Err(CoreError::Validation { .. })),
                "expected CoreError::Validation for {tok}, got {resolved:?}"
            );
        }

        // Also ensure step_working_days with i32::MIN never panics
        assert!(matches!(
            cal.step_working_days(d(2026, 12, 7), i32::MIN, false),
            Err(CoreError::Validation { .. })
        ));
        assert!(matches!(
            cal.step_working_days(d(2026, 12, 7), i32::MIN, true),
            Err(CoreError::Validation { .. })
        ));
    }

    #[test]
    fn baseline_timestamp_enforces_pg17_timestamptz_bounds() {
        let cal = WorkingCalendar::default_mon_fri();
        let now = Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap();
        let pg_min = Utc.from_utc_datetime(
            &NaiveDate::from_ymd_opt(-4713, 11, 24)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap(),
        );
        let pg_before_min = pg_min - Duration::seconds(1); // -4713-11-23T23:59:59Z

        // Exact boundary checks
        assert_eq!(
            resolve_baseline_timestamp(&BaselineTimestampSpec::Exact(pg_min), now, &cal).unwrap(),
            pg_min
        );
        assert!(matches!(
            resolve_baseline_timestamp(&BaselineTimestampSpec::Exact(pg_before_min), now, &cal),
            Err(CoreError::Validation { .. })
        ));

        // RelativeDuration boundary checks (landing exactly on pg_min vs 1s before)
        let exact_secs_to_min = (now - pg_min).num_seconds();
        let spec_at_min = parse_baseline_timestamp_token(&format!("-PT{exact_secs_to_min}S")).unwrap();
        assert_eq!(
            resolve_baseline_timestamp(&spec_at_min, now, &cal).unwrap(),
            pg_min
        );
        let spec_before_min =
            parse_baseline_timestamp_token(&format!("-PT{}S", exact_secs_to_min + 1)).unwrap();
        assert!(matches!(
            resolve_baseline_timestamp(&spec_before_min, now, &cal),
            Err(CoreError::Validation { .. })
        ));

        // RelativeKeyword arm when target date falls below pg_min
        let kw_spec = parse_baseline_timestamp_token("oneDayAgo").unwrap();
        assert!(matches!(
            resolve_baseline_timestamp(&kw_spec, pg_min, &cal),
            Err(CoreError::Validation { .. })
        ));

        // Out-of-range relative tokens and negative-year RFC3339 rejected as Validation
        for bad_tok in [
            "-2147483647h",
            "P-6741Y",
            "P-10000Y",
            "-10000y",
            "-3000000d",
            "-PT100000000H",
            "-4713-11-23T23:59:59Z",
        ] {
            let res = parse_baseline_timestamp_token(bad_tok)
                .and_then(|spec| resolve_baseline_timestamp(&spec, now, &cal));
            assert!(
                matches!(res, Err(CoreError::Validation { .. })),
                "expected CoreError::Validation for {bad_tok}, got {res:?}"
            );
        }

        // Valid extreme relative tokens within PG17 TIMESTAMPTZ range
        for good_tok in ["P-5000Y", "P250000Y"] {
            let res = parse_baseline_timestamp_token(good_tok)
                .and_then(|spec| resolve_baseline_timestamp(&spec, now, &cal))
                .unwrap_or_else(|e| panic!("expected Ok for {good_tok}, got {e:?}"));
            assert!(res >= pg_min, "expected {res} >= {pg_min} for {good_tok}");
        }
    }

    #[test]
    fn pg_date_min_and_timestamptz_min_validation() {
        let min_d = pg_date_min();
        assert_eq!(min_d, d(-4713, 11, 24));
        assert!(validate_pg_date(min_d, "start_date").is_ok());
        assert!(validate_pg_date(d(-4712, 1, 1), "year").is_ok());
        assert!(matches!(
            validate_pg_date(d(-4713, 11, 23), "start_date"),
            Err(CoreError::Validation { .. })
        ));
        assert!(matches!(
            validate_pg_date(d(-5000, 1, 1), "start_date"),
            Err(CoreError::Validation { .. })
        ));

        let min_ts = pg_timestamptz_min();
        assert_eq!(
            min_ts,
            Utc.from_utc_datetime(&min_d.and_hms_opt(0, 0, 0).unwrap())
        );
        assert!(validate_pg_timestamptz(min_ts, "valid_from").is_ok());
        assert!(matches!(
            validate_pg_timestamptz(min_ts - Duration::seconds(1), "valid_from"),
            Err(CoreError::Validation { .. })
        ));
        assert!(matches!(
            validate_pg_timestamptz(
                Utc.from_utc_datetime(&d(-5000, 1, 1).and_hms_opt(0, 0, 0).unwrap()),
                "valid_from"
            ),
            Err(CoreError::Validation { .. })
        ));
    }

    #[test]
    fn backward_shift_below_pg_date_min_returns_validation_error() {
        let cal = WorkingCalendar::default_mon_fri();
        let min_d = pg_date_min(); // -4713-11-24

        // duration = 1 at -4713-11-24 stays on -4713-11-24 (valid)
        let ok_res = normalize_wp_schedule_fields(
            &cal,
            ScheduleFieldInput {
                start_date: None,
                due_date: Some(min_d),
                duration: Some(1),
                start_date_changed: false,
                due_date_changed: true,
                duration_changed: true,
                ignore_nwd: false,
                ignore_nwd_changed: false,
                is_milestone: false,
            },
        )
        .unwrap();
        assert_eq!(ok_res.start_date, Some(min_d));
        assert_eq!(ok_res.due_date, Some(min_d));

        // duration = 5 at -4713-11-24 would shift backward below -4713-11-24 -> Validation error
        for ignore_nwd in [false, true] {
            let err = normalize_wp_schedule_fields(
                &cal,
                ScheduleFieldInput {
                    start_date: None,
                    due_date: Some(min_d),
                    duration: Some(5),
                    start_date_changed: false,
                    due_date_changed: true,
                    duration_changed: true,
                    ignore_nwd,
                    ignore_nwd_changed: false,
                    is_milestone: false,
                },
            );
            assert!(
                matches!(err, Err(CoreError::Validation { .. })),
                "expected Validation error for ignore_nwd={ignore_nwd}, got {err:?}"
            );
            assert!(matches!(
                cal.step_working_days(min_d, -1, ignore_nwd),
                Err(CoreError::Validation { .. })
            ));
        }
    }
}
