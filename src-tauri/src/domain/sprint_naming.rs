//! Sprint-name convention parsing. Spilled issues carry their *entire* sprint
//! history in Jira's Sprint field, so the raw set of sprints referenced by an
//! increment's issues includes old sprints from previous increments. Teams
//! encode the increment in the sprint name as `<increment>:<sprint>` (e.g.
//! `Pegasus 25:2` = increment 25, sprint 2). We use that to keep only the
//! sprints that belong to the increment currently in view where we display
//! "the increment's sprints" — the spillover report still shows the old ones.
//!
//! The convention is the default but configurable (it differs company to
//! company): a regex with two capture groups (increment number, then sprint
//! number) plus the number of sprints per increment.

use chrono::{Duration, NaiveDate};
use regex::Regex;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Increment, Sprint, SprintState};

/// Default regex: two colon-separated numbers anywhere in the name. The first
/// is the increment, the second the sprint (e.g. `Pegasus 25:2`).
pub const DEFAULT_PATTERN: &str = r"(\d+)\s*:\s*(\d+)";
/// Default sprints per increment (a 3-month increment is ~6 × 2-week sprints).
pub const DEFAULT_SPRINTS_PER_INCREMENT: u32 = 6;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SprintNaming {
    /// Regex with two capture groups: increment number, then sprint number.
    pub pattern: String,
    /// Sprints per increment; the parsed sprint number must fall in 1..=this.
    pub sprints_per_increment: u32,
}

impl Default for SprintNaming {
    fn default() -> Self {
        Self {
            pattern: DEFAULT_PATTERN.to_string(),
            sprints_per_increment: DEFAULT_SPRINTS_PER_INCREMENT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedSprintName {
    pub increment: i64,
    pub sprint: i64,
}

impl SprintNaming {
    fn regex(&self) -> Option<Regex> {
        Regex::new(&self.pattern).ok()
    }

    /// Parse a sprint name into its `(increment, sprint)` numbers. Returns
    /// `None` when the name doesn't match the convention or the sprint number
    /// falls outside `1..=sprints_per_increment` (which guards against false
    /// matches like a year in a date).
    pub fn parse(&self, name: &str) -> Option<ParsedSprintName> {
        let caps = self.regex()?.captures(name)?;
        let increment = caps.get(1)?.as_str().parse::<i64>().ok()?;
        let sprint = caps.get(2)?.as_str().parse::<i64>().ok()?;
        let in_range = sprint >= 1 && sprint as u32 <= self.sprints_per_increment;
        in_range.then_some(ParsedSprintName { increment, sprint })
    }

    /// `name` with its sprint number replaced: "Pegasus 26:5" → "Pegasus 26:6".
    pub fn renumber(&self, name: &str, sprint: i64) -> Option<String> {
        let number = self.regex()?.captures(name)?.get(2)?;
        Some(format!("{}{sprint}{}", &name[..number.start()], &name[number.end()..]))
    }
}

/// True when most of a sprint falls in the increment's window, i.e. its
/// midpoint lies within the dates. A sprint that only touches the window,
/// like the next increment's first sprint starting on this one's last day,
/// belongs to the increment next door.
pub fn in_increment(sprint: &Sprint, increment: &Increment) -> bool {
    // Treat a one-sided span as a point at the known endpoint.
    match (sprint.start_date.or(sprint.end_date), sprint.end_date.or(sprint.start_date)) {
        (Some(s), Some(e)) => {
            let mid = (s + (e - s) / 2).date_naive();
            increment.start_date <= mid && mid <= increment.end_date
        }
        _ => false,
    }
}

/// The increment number that the increment in view belongs to, inferred from
/// its sprints. Anchored on sprints in the increment's date window
/// (so viewing a *past* increment still works even when issues carry forward-
/// spilled sprints from later increments); falls back to the active sprint,
/// then the most recent (max) increment number present. `None` when no sprint
/// name matches the convention — in which case nothing is filtered.
pub fn target_increment_number(
    increment: &Increment,
    sprints: &[Sprint],
    naming: &SprintNaming,
) -> Option<i64> {
    let parsed: Vec<(ParsedSprintName, &Sprint)> = sprints
        .iter()
        .filter_map(|s| naming.parse(&s.name).map(|p| (p, s)))
        .collect();
    if parsed.is_empty() {
        return None;
    }

    // 1. Most common increment number among sprints in the window.
    let mut counts: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
    for (p, s) in &parsed {
        if in_increment(s, increment) {
            *counts.entry(p.increment).or_default() += 1;
        }
    }
    if let Some((n, _)) = counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)))
    {
        return Some(n);
    }

    // 2. The active sprint's increment (definitively the current one).
    if let Some((p, _)) = parsed.iter().find(|(_, s)| s.state == SprintState::Active) {
        return Some(p.increment);
    }

    // 3. The most recent increment number present.
    parsed.iter().map(|(p, _)| p.increment).max()
}

/// Keep only the sprints that belong to the increment in view. Sprints whose
/// name doesn't match the convention are kept (we can't classify them, so we
/// don't hide them). When the target increment can't be determined, all
/// sprints are returned unchanged.
pub fn filter_to_increment(
    increment: &Increment,
    sprints: Vec<Sprint>,
    naming: &SprintNaming,
) -> Vec<Sprint> {
    let Some(target) = target_increment_number(increment, &sprints, naming) else {
        return sprints;
    };
    sprints
        .into_iter()
        .filter(|s| match naming.parse(&s.name) {
            Some(p) => p.increment == target,
            None => true,
        })
        .collect()
}

/// An increment proposed from the team's board sprints.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncrementSuggestion {
    pub name: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// The sprints it would run in.
    pub sprints: Vec<String>,
}

/// Propose the increment running now, or the next one when that is already
/// set up. With the naming convention, an increment is the sprints sharing
/// an increment number; without it, `sprints_per_increment` consecutive
/// sprints from the running (or next) sprint. The name continues the
/// numbering of the configured increments ("PI 24" → "PI 25"), falling back
/// to "Increment <n>".
pub fn suggest_increment(
    sprints: &[Sprint],
    naming: &SprintNaming,
    existing: &[Increment],
    today: NaiveDate,
) -> Option<IncrementSuggestion> {
    let mut dated: Vec<&Sprint> = sprints
        .iter()
        .filter(|s| s.start_date.is_some() && s.end_date.is_some())
        .collect();
    dated.sort_by_key(|s| s.start_date);
    let taken = |name: &str, start: NaiveDate| {
        existing
            .iter()
            .any(|i| i.name.eq_ignore_ascii_case(name) || i.start_date == start)
    };
    let prefix = existing
        .iter()
        .max_by_key(|i| i.start_date)
        .and_then(|i| Regex::new(r"^(.*?)\s*\d+\s*$").ok()?.captures(&i.name).map(|c| c[1].trim().to_string()))
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| "Increment".to_string());
    let span = |group: &[&Sprint]| -> (NaiveDate, NaiveDate) {
        let start = group.iter().filter_map(|s| s.start_date).min().unwrap().date_naive();
        let end = group.iter().filter_map(|s| s.end_date).max().unwrap().date_naive();
        (start, end)
    };
    let names = |group: &[&Sprint]| group.iter().map(|s| s.name.clone()).collect::<Vec<_>>();

    // From the running sprint on (or the next to start).
    let from = dated
        .iter()
        .position(|s| s.state == SprintState::Active)
        .or_else(|| dated.iter().position(|s| s.start_date.unwrap().date_naive() >= today))?;
    let upcoming = &dated[from..];

    // Naming convention: one increment number at a time.
    let mut numbers: Vec<i64> = upcoming.iter().filter_map(|s| naming.parse(&s.name).map(|p| p.increment)).collect();
    numbers.dedup();
    for n in numbers {
        let group: Vec<&Sprint> = dated
            .iter()
            .copied()
            .filter(|s| naming.parse(&s.name).is_some_and(|p| p.increment == n))
            .collect();
        let (start_date, end_date) = span(&group);
        let name = format!("{prefix} {n}");
        if !taken(&name, start_date) {
            return Some(IncrementSuggestion { name, start_date, end_date, sprints: names(&group) });
        }
    }

    // No convention: fixed-size runs of consecutive sprints.
    let size = naming.sprints_per_increment.max(1) as usize;
    let next_number = existing
        .iter()
        .filter_map(|i| Regex::new(r"(\d+)\s*$").ok()?.captures(&i.name)?[1].parse::<i64>().ok())
        .max()
        .map_or(1, |n| n + 1);
    for (k, group) in upcoming.chunks(size).enumerate() {
        let (start_date, mut end_date) = span(group);
        // Fewer sprints planned than an increment holds: extend at their length.
        if group.len() < size {
            let length = (end_date - start_date).num_days() / group.len() as i64;
            end_date += Duration::days(length * (size - group.len()) as i64);
        }
        let name = format!("{prefix} {}", next_number + k as i64);
        if !taken(&name, start_date) {
            return Some(IncrementSuggestion { name, start_date, end_date, sprints: names(group) });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;

    fn increment() -> Increment {
        Increment {
            id: 1,
            name: "Increment 25".into(),
            jql: "fixVersion = \"Increment 25\"".into(),
            start_date: date(2026, 1, 5),
            end_date: date(2026, 3, 27),
            is_active: true,
        }
    }

    fn board_sprints(names: &[&str], first_active: usize) -> Vec<Sprint> {
        names
            .iter()
            .enumerate()
            .map(|(n, name)| {
                let start = dt(2026, 1, 5) + Duration::days(14 * n as i64);
                let state = match n.cmp(&first_active) {
                    std::cmp::Ordering::Less => SprintState::Closed,
                    std::cmp::Ordering::Equal => SprintState::Active,
                    std::cmp::Ordering::Greater => SprintState::Future,
                };
                sprint(n as i64 + 1, name, state, start, start + Duration::days(14))
            })
            .collect()
    }

    #[test]
    fn suggests_the_running_increment_from_sprint_names() {
        let sprints = board_sprints(&["Team 25:5", "Team 25:6", "Team 26:1", "Team 26:2"], 1);
        let s = suggest_increment(&sprints, &SprintNaming::default(), &[], date(2026, 1, 25)).unwrap();
        assert_eq!(s.name, "Increment 25");
        assert_eq!(s.sprints, vec!["Team 25:5", "Team 25:6"]);
        assert_eq!((s.start_date, s.end_date), (date(2026, 1, 5), date(2026, 2, 2)));

        // Increment 25 is set up already ("PI 25"): suggest the next, named alike.
        let mut pi = increment();
        pi.name = "PI 25".into();
        let s = suggest_increment(&sprints, &SprintNaming::default(), &[pi], date(2026, 1, 25)).unwrap();
        assert_eq!(s.name, "PI 26");
        assert_eq!(s.sprints, vec!["Team 26:1", "Team 26:2"]);
    }

    #[test]
    fn without_the_convention_takes_a_run_of_sprints() {
        let sprints = board_sprints(&["Sprint 40", "Sprint 41", "Sprint 42"], 1);
        let naming = SprintNaming { sprints_per_increment: 3, ..SprintNaming::default() };
        let s = suggest_increment(&sprints, &naming, &[], date(2026, 1, 25)).unwrap();
        assert_eq!(s.name, "Increment 1");
        assert_eq!(s.sprints, vec!["Sprint 41", "Sprint 42"]);
        // Two sprints planned of three: the end is extended by one sprint.
        assert_eq!((s.start_date, s.end_date), (date(2026, 1, 19), date(2026, 3, 2)));
    }

    #[test]
    fn parses_increment_and_sprint_numbers() {
        let n = SprintNaming::default();
        assert_eq!(
            n.parse("Pegasus 25:2"),
            Some(ParsedSprintName { increment: 25, sprint: 2 })
        );
        assert_eq!(
            n.parse("24:1"),
            Some(ParsedSprintName { increment: 24, sprint: 1 })
        );
        // Sprint number above the per-increment max is rejected (guards against
        // false matches like dates).
        assert_eq!(n.parse("Sprint 2026:30"), None);
        // No colon convention -> unparseable.
        assert_eq!(n.parse("Hardening Sprint"), None);
    }

    #[test]
    fn filters_old_spilled_sprints_out_of_current_increment() {
        // Current increment 25 sprints (closed + active) plus an old 24:5 that a
        // spilled issue dragged along.
        let sprints = vec![
            sprint(1, "Pegasus 24:5", SprintState::Closed, dt(2025, 11, 1), dt(2025, 11, 14)),
            sprint(2, "Pegasus 25:1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 18)),
            sprint(3, "Pegasus 25:2", SprintState::Active, dt(2026, 1, 19), dt(2026, 2, 1)),
        ];
        let kept = filter_to_increment(&increment(), sprints, &SprintNaming::default());
        let names: Vec<&str> = kept.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Pegasus 25:1", "Pegasus 25:2"]);
    }

    #[test]
    fn keeps_forward_spilled_increment_when_viewing_a_past_increment() {
        // Viewing increment 24; an issue spilled forward into 25:1 drags it in.
        let past = Increment {
            id: 2,
            name: "Increment 24".into(),
            jql: "x".into(),
            start_date: date(2025, 10, 1),
            end_date: date(2025, 12, 26),
            is_active: false,
        };
        let sprints = vec![
            sprint(1, "Pegasus 24:5", SprintState::Closed, dt(2025, 11, 1), dt(2025, 11, 14)),
            sprint(2, "Pegasus 24:6", SprintState::Closed, dt(2025, 11, 15), dt(2025, 11, 28)),
            sprint(3, "Pegasus 25:1", SprintState::Active, dt(2026, 1, 5), dt(2026, 1, 18)),
        ];
        let kept = filter_to_increment(&past, sprints, &SprintNaming::default());
        let names: Vec<&str> = kept.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Pegasus 24:5", "Pegasus 24:6"]);
    }

    #[test]
    fn unparseable_sprints_are_left_untouched() {
        // No sprint matches the convention -> filtering is a no-op.
        let sprints = vec![
            sprint(1, "Hardening", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 18)),
            sprint(2, "Stabilization", SprintState::Active, dt(2026, 1, 19), dt(2026, 2, 1)),
        ];
        let kept = filter_to_increment(&increment(), sprints, &SprintNaming::default());
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn custom_pattern_is_honored() {
        // A team that names sprints "INC25-S2".
        let naming = SprintNaming {
            pattern: r"INC(\d+)-S(\d+)".into(),
            sprints_per_increment: 6,
        };
        assert_eq!(
            naming.parse("INC25-S2"),
            Some(ParsedSprintName { increment: 25, sprint: 2 })
        );
    }
}
