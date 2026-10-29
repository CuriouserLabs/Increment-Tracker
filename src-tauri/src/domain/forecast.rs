//! Delivery forecast — "will we make it?". A Monte Carlo simulation replays
//! the team's demonstrated throughput (planned work done in each closed
//! sprint of the increment) over the sprints still to run, many times over,
//! and reads percentiles off the outcomes. The seed is fixed, so the same
//! data always gives the same forecast.

use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::model::{Increment, Issue, Sprint, SprintState};
use super::progress::{breakdown, ProgressBasis};

pub const TRIALS: usize = 2000;
/// Closed sprints needed before throughput says anything about the future.
pub const MIN_HISTORY: usize = 2;
/// Sprint length assumed when no sprint has dates.
pub const DEFAULT_SPRINT_DAYS: i64 = 14;
/// Sprints simulated past the increment end, to date late finishes.
const HORIZON_SPRINTS: usize = 26;
/// A sprint ending this soon after the increment end still counts toward it.
const END_GRACE_DAYS: i64 = 3;
const EPS: f64 = 1e-9;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Forecast {
    /// Unit of every amount below: story points or items.
    pub basis: ProgressBasis,
    pub total: f64,
    pub done: f64,
    pub remaining: f64,
    /// Planned work done in each closed sprint of the increment, oldest first.
    pub throughput: Vec<f64>,
    /// Sprints of capacity left before the increment end; a running sprint
    /// counts for the part not yet elapsed.
    pub sprints_left: f64,
    /// Share of the scope done by the increment end in at least 85% of the
    /// simulations — the number to commit to.
    pub p85_share_at_end: f64,
    /// … and in at least half of them.
    pub p50_share_at_end: f64,
    /// Share of simulations that finish everything by the increment end.
    pub on_time_likelihood: f64,
    /// Finish dates that 50% / 85% of simulations beat; `None` when beyond
    /// the forecast horizon (or the team delivered nothing so far).
    pub p50_finish: Option<NaiveDate>,
    pub p85_finish: Option<NaiveDate>,
}

/// One sprint of capacity still to come.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub label: String,
    pub end: NaiveDate,
    /// 1 for a whole sprint; the unexpired share for the running one.
    pub weight: f64,
    pub in_increment: bool,
}

/// The forecast plus the simulation behind it, for per-epic finish dates
/// and the burn-up cone.
pub struct Projection {
    pub forecast: Forecast,
    pub steps: Vec<Step>,
    /// Per trial: cumulative work done by the end of each step.
    runs: Vec<Vec<f64>>,
    today: NaiveDate,
}

/// Cone around the burn-up's done line at one future step.
#[derive(Debug, Clone, PartialEq)]
pub struct ConePoint {
    pub label: String,
    pub date: NaiveDate,
    /// 85% of simulations reach at least this much.
    pub low: f64,
    pub mid: f64,
    /// Only 15% of simulations get further.
    pub high: f64,
}

impl Projection {
    /// Finish dates (P50, P85) for `amount` more work, and the share of
    /// simulations done by `target`.
    pub fn finish(&self, amount: f64, target: NaiveDate) -> (Option<NaiveDate>, Option<NaiveDate>, f64) {
        if amount <= EPS {
            return (Some(self.today), Some(self.today), 1.0);
        }
        let mut finishes: Vec<Option<NaiveDate>> = self
            .runs
            .iter()
            .map(|run| {
                run.iter()
                    .position(|cum| *cum + EPS >= amount)
                    .map(|i| self.steps[i].end)
            })
            .collect();
        let on_time = finishes.iter().filter(|f| f.is_some_and(|d| d <= target)).count();
        // Never-finishing runs sort last.
        finishes.sort_by_key(|f| (f.is_none(), *f));
        (
            percentile(&finishes, 0.50),
            percentile(&finishes, 0.85),
            on_time as f64 / self.runs.len() as f64,
        )
    }

    /// Done-line cone at each step inside the increment, in the forecast's
    /// unit, capped at the total.
    pub fn cone(&self) -> Vec<ConePoint> {
        let f = &self.forecast;
        self.steps
            .iter()
            .enumerate()
            .filter(|(_, s)| s.in_increment)
            .map(|(i, s)| {
                let mut at: Vec<f64> = self.runs.iter().map(|r| r[i]).collect();
                at.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let pick = |p: f64| (f.done + quantile(&at, p)).min(f.total);
                ConePoint {
                    label: s.label.clone(),
                    date: s.end,
                    low: pick(0.15),
                    mid: pick(0.50),
                    high: pick(0.85),
                }
            })
            .collect()
    }
}

/// Simulate the increment's remaining `scope` at the planned throughput of
/// its closed `sprints`. `None` until enough sprints have closed.
pub fn project(
    increment: &Increment,
    sprints: &[Sprint],
    scope: &[Issue],
    planned: &[Issue],
    now: DateTime<Utc>,
) -> Option<Projection> {
    let b = breakdown(scope);
    let (total, done) = match b.basis {
        ProgressBasis::StoryPoints => (b.total_sp, b.done_sp),
        ProgressBasis::ItemCount => (b.total_count as f64, b.done_count as f64),
    };
    if total <= 0.0 {
        return None;
    }
    let throughput = throughput(sprints, planned, b.basis);
    if throughput.len() < MIN_HISTORY {
        return None;
    }
    let steps = future_steps(increment, sprints, now);
    let remaining = (total - done).max(0.0);

    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let runs: Vec<Vec<f64>> = (0..TRIALS)
        .map(|_| {
            let mut cum = 0.0;
            steps
                .iter()
                .map(|s| {
                    cum += throughput[rng.below(throughput.len())] * s.weight;
                    cum
                })
                .collect()
        })
        .collect();

    // Work done by the increment end, per trial.
    let last_in = steps.iter().rposition(|s| s.in_increment);
    let mut at_end: Vec<f64> = runs
        .iter()
        .map(|r| last_in.map_or(0.0, |i| r[i]).min(remaining))
        .collect();
    at_end.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let share = |p: f64| (done + quantile(&at_end, p)) / total;
    let on_time = at_end.iter().filter(|v| **v + EPS >= remaining).count() as f64 / TRIALS as f64;

    let mut projection = Projection {
        forecast: Forecast {
            basis: b.basis,
            total,
            done,
            remaining,
            throughput,
            sprints_left: steps.iter().filter(|s| s.in_increment).map(|s| s.weight).sum(),
            p85_share_at_end: share(0.15),
            p50_share_at_end: share(0.50),
            on_time_likelihood: if remaining <= EPS { 1.0 } else { on_time },
            p50_finish: None,
            p85_finish: None,
        },
        steps,
        runs,
        today: now.date_naive(),
    };
    let (p50, p85, _) = projection.finish(remaining, increment.end_date);
    projection.forecast.p50_finish = p50;
    projection.forecast.p85_finish = p85;
    Some(projection)
}

/// Planned work done at close in each closed sprint, oldest first, on
/// `basis`. Work outside the plan doesn't burn the plan down.
pub fn throughput(sprints: &[Sprint], planned: &[Issue], basis: ProgressBasis) -> Vec<f64> {
    let mut closed: Vec<&Sprint> = sprints.iter().filter(|s| s.state == SprintState::Closed).collect();
    closed.sort_by_key(|s| s.closed_at());
    closed
        .iter()
        .map(|s| {
            planned
                .iter()
                .filter(|i| i.in_scope())
                .filter(|i| i.sprints.iter().any(|l| l.sprint_id == s.id && l.done_at_close == Some(true)))
                .map(|i| match basis {
                    ProgressBasis::StoryPoints => i.effective_sp,
                    ProgressBasis::ItemCount => 1.0,
                })
                .sum()
        })
        .collect()
}

/// Median sprint length in days, from sprints that have both dates.
pub fn cadence_days(sprints: &[Sprint]) -> i64 {
    let mut lengths: Vec<i64> = sprints
        .iter()
        .filter_map(|s| Some((s.end_date? - s.start_date?).num_days()))
        .filter(|d| *d > 0)
        .collect();
    if lengths.is_empty() {
        return DEFAULT_SPRINT_DAYS;
    }
    lengths.sort_unstable();
    lengths[lengths.len() / 2]
}

/// Capacity still to come: the running sprint (its unexpired share), dated
/// future sprints, then sprints at the team's cadence up to the horizon.
pub fn future_steps(increment: &Increment, sprints: &[Sprint], now: DateTime<Utc>) -> Vec<Step> {
    let cadence = Duration::days(cadence_days(sprints));
    let cutoff = increment.end_date + Duration::days(END_GRACE_DAYS);
    let mut steps: Vec<Step> = Vec::new();
    let mut cursor = now;
    let push = |steps: &mut Vec<Step>, label: String, end: DateTime<Utc>, weight: f64| {
        steps.push(Step {
            label,
            end: end.date_naive(),
            weight,
            in_increment: end.date_naive() <= cutoff,
        });
    };

    let mut dated: Vec<&Sprint> = sprints
        .iter()
        .filter(|s| matches!(s.state, SprintState::Active | SprintState::Future))
        .filter(|s| s.start_date.is_some() && s.end_date.is_some())
        .collect();
    dated.sort_by_key(|s| s.start_date);
    for s in dated {
        let (start, end) = (s.start_date.unwrap(), s.end_date.unwrap());
        if end <= cursor {
            continue;
        }
        let length = (end - start).num_seconds().max(1) as f64;
        let left = (end - cursor.max(start)).num_seconds() as f64;
        push(&mut steps, s.name.clone(), end, (left / length).clamp(0.0, 1.0));
        cursor = end;
    }

    let mut beyond = steps.iter().filter(|s| !s.in_increment).count();
    let mut n = 0;
    while beyond < HORIZON_SPRINTS {
        n += 1;
        cursor += cadence;
        push(&mut steps, format!("Sprint +{n}"), cursor, 1.0);
        if cursor.date_naive() > cutoff {
            beyond += 1;
        }
    }
    steps
}

/// Value at quantile `p` of sorted `values` (nearest rank).
fn quantile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted[idx]
}

fn percentile(sorted: &[Option<NaiveDate>], p: f64) -> Option<NaiveDate> {
    let idx = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len()) - 1;
    sorted.get(idx).copied().flatten()
}

/// xorshift64 — tiny, deterministic, good enough for resampling.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x % n as u64) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::test_support::*;
    use crate::domain::model::{IssueSprint, StatusCategory::*};

    fn increment() -> Increment {
        Increment {
            id: 1,
            name: "Increment 25".into(),
            jql: String::new(),
            start_date: date(2026, 1, 5),
            end_date: date(2026, 3, 27),
            is_active: true,
        }
    }

    fn done_in(key: &str, sp: f64, sprint_id: i64) -> Issue {
        let mut i = issue(key, "E-1", sp, Done);
        i.sprints = vec![IssueSprint { sprint_id, was_committed: true, added_mid_sprint: false, done_at_close: Some(true) }];
        i
    }

    /// Six two-week sprints, the first `closed` of them closed.
    fn sprints(closed: usize) -> Vec<Sprint> {
        (0..6)
            .map(|n| {
                let start = dt(2026, 1, 5) + Duration::days(14 * n as i64);
                let state = if n < closed {
                    SprintState::Closed
                } else if n == closed {
                    SprintState::Active
                } else {
                    SprintState::Future
                };
                sprint(n as i64 + 1, &format!("S{}", n + 1), state, start, start + Duration::days(14))
            })
            .collect()
    }

    #[test]
    fn needs_two_closed_sprints() {
        let issues = vec![done_in("A-1", 5.0, 1), issue("A-2", "E-1", 5.0, New)];
        assert!(project(&increment(), &sprints(1), &issues, &issues, dt(2026, 1, 20)).is_none());
    }

    #[test]
    fn steady_throughput_gives_a_tight_forecast() {
        // 10 SP done in each of S1 and S2; 40 SP left; S3 just started, so
        // S3–S6 is four sprints of 10 SP: exactly enough.
        let mut issues = vec![done_in("A-1", 10.0, 1), done_in("A-2", 10.0, 2)];
        issues.extend((3..=6).map(|n| issue(&format!("A-{n}"), "E-1", 10.0, New)));
        let p = project(&increment(), &sprints(2), &issues, &issues, dt(2026, 2, 2) - Duration::hours(12)).unwrap();
        let f = &p.forecast;
        assert_eq!(f.basis, ProgressBasis::StoryPoints);
        assert_eq!(f.throughput, vec![10.0, 10.0]);
        assert_eq!((f.done, f.remaining), (20.0, 40.0));
        assert!((f.sprints_left - 4.0).abs() < 0.01, "{}", f.sprints_left);
        assert!(f.p85_share_at_end > 0.99 && f.on_time_likelihood > 0.99, "{f:?}");
        assert_eq!(f.p50_finish, Some(date(2026, 3, 30)), "end of S6");
    }

    #[test]
    fn slow_throughput_misses_and_dates_the_late_finish() {
        // 2 SP per sprint against 40 SP left: ~8 SP by the end, done ~20 sprints out.
        let mut issues = vec![done_in("A-1", 2.0, 1), done_in("A-2", 2.0, 2)];
        issues.extend((3..=6).map(|n| issue(&format!("A-{n}"), "E-1", 10.0, New)));
        let p = project(&increment(), &sprints(2), &issues, &issues, dt(2026, 2, 2)).unwrap();
        let f = &p.forecast;
        assert!(f.p85_share_at_end < 0.4, "{f:?}");
        assert_eq!(f.on_time_likelihood, 0.0);
        assert!(f.p50_finish.unwrap() > increment().end_date);
        // The cone stays inside the increment and widens monotonically.
        let cone = p.cone();
        assert!(cone.iter().all(|c| c.date <= date(2026, 3, 30) && c.low <= c.mid && c.mid <= c.high));
    }

    #[test]
    fn item_count_basis_counts_items() {
        let unestimated = |key: &str, sprint_id: Option<i64>| {
            let mut i = match sprint_id {
                Some(id) => done_in(key, 0.0, id),
                None => issue(key, "E-1", 0.0, New),
            };
            i.sp = None;
            i
        };
        let issues = vec![
            unestimated("A-1", Some(1)),
            unestimated("A-2", Some(1)),
            unestimated("A-3", Some(2)),
            unestimated("A-4", None),
        ];
        let p = project(&increment(), &sprints(2), &issues, &issues, dt(2026, 2, 2)).unwrap();
        assert_eq!(p.forecast.basis, ProgressBasis::ItemCount);
        assert_eq!(p.forecast.throughput, vec![2.0, 1.0]);
        assert_eq!(p.forecast.remaining, 1.0);
    }

    #[test]
    fn calendar_steps_fill_in_undated_future_sprints() {
        let mut ss = sprints(2);
        ss.truncate(3); // S3 active; nothing dated after it
        let steps = future_steps(&increment(), &ss, dt(2026, 2, 9));
        assert_eq!(steps[0].label, "S3");
        assert!((steps[0].weight - 0.5).abs() < 0.01, "half of S3 is left");
        assert_eq!(steps[1].label, "Sprint +1");
        assert_eq!(steps[1].end, date(2026, 3, 2));
        assert_eq!(steps.iter().filter(|s| s.in_increment).count(), 4, "S3 and three calendar sprints");
        assert_eq!(steps.iter().filter(|s| !s.in_increment).count(), HORIZON_SPRINTS);
    }

    #[test]
    fn same_data_same_forecast() {
        let mut issues = vec![done_in("A-1", 3.0, 1), done_in("A-2", 13.0, 2)];
        issues.extend((3..=6).map(|n| issue(&format!("A-{n}"), "E-1", 8.0, New)));
        let a = project(&increment(), &sprints(2), &issues, &issues, dt(2026, 2, 2)).unwrap();
        let b = project(&increment(), &sprints(2), &issues, &issues, dt(2026, 2, 2)).unwrap();
        assert_eq!(a.forecast.p85_share_at_end, b.forecast.p85_share_at_end);
        assert_eq!(a.cone(), b.cone());
    }
}
