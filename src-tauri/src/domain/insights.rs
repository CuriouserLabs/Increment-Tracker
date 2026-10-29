//! Conservative, high-signal insight rules (§10 of the spec). Insights are
//! computed on demand, deduplicated by id, capped at MAX_INSIGHTS, and each
//! card explains *why* it fired and links to its evidence.

use std::collections::HashMap;

use chrono::{Duration, NaiveDate};

use super::delivery::{DeliveryStatus, EpicDelivery};
use super::forecast::Forecast;
use super::model::{Epic, Increment, Issue, Sprint, SprintState};
use super::progress::{breakdown, increment_scope, planned_issues, ProgressBasis};
use super::thresholds::Thresholds;
use super::timeline::{gantt, sprint_completion};
use super::view::{Insight, InsightSeverity};

pub const MAX_INSIGHTS: usize = 7;
/// The increment is off track when 85% of simulations get less than this
/// share of the scope done by the end.
const PROJECTION_TARGET: f64 = 0.85;
const OWNER_SHARE_WARN: f64 = 0.40;
const IMPUTED_RATIO_WARN: f64 = 0.30;

#[allow(clippy::too_many_arguments)]
pub fn generate(
    increment: &Increment,
    epics: &[Epic],
    issues: &[Issue],
    sprints: &[Sprint],
    delivery: &HashMap<String, EpicDelivery>,
    forecast: Option<&Forecast>,
    thresholds: &Thresholds,
    today: NaiveDate,
) -> Vec<Insight> {
    let mut out: Vec<Insight> = Vec::new();
    let rows = gantt(epics, issues, delivery);
    let planned = planned_issues(epics, issues);
    let completion = sprint_completion(sprints, issues);
    let closed: Vec<_> = completion
        .iter()
        .filter(|c| c.state == SprintState::Closed)
        .collect();
    let one_sprint_elapsed = today >= increment.start_date + Duration::days(14);
    let unit = |basis: ProgressBasis, amount: f64| match basis {
        ProgressBasis::StoryPoints => format!("{amount:.0} SP"),
        ProgressBasis::ItemCount => format!("{amount:.0} item(s)"),
    };

    // --- Epic off track -------------------------------------------------------
    // At-risk epics are on the delivery board; only off-track ones get a card.
    for row in &rows {
        let Some(d) = delivery.get(&row.epic_key) else { continue };
        if d.status != DeliveryStatus::OffTrack || !one_sprint_elapsed {
            continue;
        }
        out.push(Insight {
            id: format!("epic-off-track:{}", row.epic_key),
            severity: InsightSeverity::Warning,
            title: format!("Epic off track: {}", row.name),
            detail: format!("{} has {} left. {}", row.epic_key, unit(d.basis, d.remaining), d.reason),
            sp_impact: row.total_sp - row.done_sp,
            link: Some(format!("/epics/{}", row.epic_key)),
        });
    }

    // --- Unplanned work ---------------------------------------------------------
    if let Some(last) = closed.last() {
        let sprint_sp = last.committed_sp + last.added_sp;
        if sprint_sp > 0.0 && last.unplanned_sp / sprint_sp > thresholds.unplanned_share_warn {
            out.push(Insight {
                id: format!("unplanned-work:{}", last.sprint_id),
                severity: InsightSeverity::Warning,
                title: format!("Unplanned work in {}", last.name),
                detail: format!(
                    "{:.0}% of the sprint ({:.0} of {:.0} SP) was work outside the increment's epics.",
                    last.unplanned_sp / sprint_sp * 100.0,
                    last.unplanned_sp,
                    sprint_sp
                ),
                sp_impact: last.unplanned_sp,
                link: Some(format!("/sprints/{}", last.sprint_id)),
            });
        }
    }

    // --- Sprint spillover warning -------------------------------------------
    if let Some(last) = closed.last() {
        if last.spillover_rate > thresholds.sprint_spill_warn {
            out.push(Insight {
                id: format!("sprint-spill:{}", last.sprint_id),
                severity: InsightSeverity::Warning,
                title: format!("High spillover in {}", last.name),
                detail: format!(
                    "{:.0}% of committed SP ({:.0} of {:.0}) was not done at sprint close.",
                    last.spillover_rate * 100.0,
                    last.spilled_sp,
                    last.committed_sp
                ),
                sp_impact: last.spilled_sp,
                link: Some(format!("/sprints/{}", last.sprint_id)),
            });
        }
    }
    let chronic: Vec<&Issue> = planned
        .iter()
        .filter(|i| i.in_scope() && !i.is_done() && i.spill_count >= 2)
        .collect();
    if !chronic.is_empty() {
        let sp: f64 = chronic.iter().map(|i| i.effective_sp).sum();
        let keys: Vec<&str> = chronic.iter().take(5).map(|i| i.key.as_str()).collect();
        out.push(Insight {
            id: "chronic-spill".into(),
            severity: InsightSeverity::Critical,
            title: format!("{} issue(s) spilled across 2+ sprints", chronic.len()),
            detail: format!(
                "{:.0} SP keep moving sprint to sprint ({}{}).",
                sp,
                keys.join(", "),
                if chronic.len() > 5 { ", …" } else { "" }
            ),
            sp_impact: sp,
            link: Some("/sprints?tab=spillover".into()),
        });
    }

    // --- Increment off track ------------------------------------------------
    if let Some(f) = forecast.filter(|f| f.p85_share_at_end < PROJECTION_TARGET) {
        let at_end = f.p85_share_at_end * f.total;
        out.push(Insight {
            id: "increment-off-track".into(),
            severity: InsightSeverity::Critical,
            title: "Increment likely to miss its target".into(),
            detail: format!(
                "At the throughput of the last {} sprint(s), 85% of simulations finish only {:.0}% of the scope ({} of {}) by {}; half reach {:.0}%.",
                f.throughput.len(),
                f.p85_share_at_end * 100.0,
                unit(f.basis, at_end),
                unit(f.basis, f.total),
                increment.end_date,
                f.p50_share_at_end * 100.0
            ),
            sp_impact: match f.basis {
                ProgressBasis::StoryPoints => f.total - at_end,
                ProgressBasis::ItemCount => 0.0,
            },
            link: Some("/epics".into()),
        });
    }

    // --- Owner bottleneck -----------------------------------------------------
    let total_remaining: f64 = delivery.values().map(|d| d.remaining).sum();
    if total_remaining > 0.0 {
        let mut by_owner: HashMap<&str, (f64, u32)> = HashMap::new();
        for r in &rows {
            let Some(d) = delivery.get(&r.epic_key).filter(|d| d.status.is_risky()) else {
                continue;
            };
            if let Some(o) = &r.owner {
                let e = by_owner.entry(o.as_str()).or_default();
                e.0 += d.remaining;
                e.1 += 1;
            }
        }
        for (owner, (remaining, epic_count)) in by_owner {
            if epic_count >= 2 && remaining / total_remaining > OWNER_SHARE_WARN {
                out.push(Insight {
                    id: format!("owner-bottleneck:{owner}"),
                    severity: InsightSeverity::Warning,
                    title: format!("Load concentration on {owner}"),
                    detail: format!(
                        "{owner} owns {:.0}% of all remaining work across {epic_count} at-risk epics — consider rebalancing.",
                        remaining / total_remaining * 100.0
                    ),
                    sp_impact: remaining,
                    link: Some("/epics".into()),
                });
            }
        }
    }

    // --- Data quality ---------------------------------------------------------
    let b = breakdown(&increment_scope(increment, epics, issues));
    let health = Some("/health".to_string());
    if b.total_count > 0 && b.basis == ProgressBasis::ItemCount {
        out.push(Insight {
            id: "data-quality-unestimated".into(),
            severity: InsightSeverity::Info,
            title: "Too few estimates for story points".into(),
            detail: format!(
                "Only {:.0}% of items are estimated ({} without an estimate), so progress counts items instead of story points.",
                b.estimate_coverage * 100.0,
                b.unestimated_count
            ),
            sp_impact: 0.0,
            link: health.clone(),
        });
    } else if b.total_sp > 0.0 && b.imputed_sp / b.total_sp > IMPUTED_RATIO_WARN {
        out.push(Insight {
            id: "data-quality-unestimated".into(),
            severity: InsightSeverity::Info,
            title: "Estimates are unreliable".into(),
            detail: format!(
                "{:.0}% of total SP is imputed because {} issue(s) have no estimate — progress numbers are approximate.",
                b.imputed_sp / b.total_sp * 100.0,
                b.unestimated_count
            ),
            sp_impact: b.imputed_sp,
            link: health.clone(),
        });
    }
    let no_children: Vec<&str> = rows
        .iter()
        .filter(|r| r.no_children)
        .map(|r| r.epic_key.as_str())
        .collect();
    if !no_children.is_empty() {
        out.push(Insight {
            id: "data-quality-no-children".into(),
            severity: InsightSeverity::Info,
            title: format!("{} epic(s) have no child issues", no_children.len()),
            detail: format!(
                "Progress for {} falls back to the epic's own status.",
                no_children.join(", ")
            ),
            sp_impact: 0.0,
            link: health.clone(),
        });
    }
    let mismatched: Vec<&str> = rows
        .iter()
        .filter(|r| r.status_note.is_some())
        .map(|r| r.epic_key.as_str())
        .collect();
    if !mismatched.is_empty() {
        out.push(Insight {
            id: "data-quality-status-mismatch".into(),
            severity: InsightSeverity::Info,
            title: format!("{} epic(s) disagree with their child issues", mismatched.len()),
            detail: format!(
                "Jira's epic status doesn't match the children's for {} — close the epic or its leftover issues.",
                mismatched.join(", ")
            ),
            sp_impact: 0.0,
            link: health,
        });
    }

    // Highest severity first, then SP at stake; hard cap.
    out.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then(b.sp_impact.partial_cmp(&a.sp_impact).unwrap())
    });
    out.truncate(MAX_INSIGHTS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::delivery::assess;
    use crate::domain::forecast::project;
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

    fn link(sprint_id: i64, done_at_close: Option<bool>) -> IssueSprint {
        IssueSprint {
            sprint_id,
            was_committed: true,
            added_mid_sprint: false,
            done_at_close,
        }
    }

    /// The dashboard's pipeline: forecast, delivery status, then insights.
    fn run(epics: &[Epic], issues: &[Issue], sprints: &[Sprint], today: NaiveDate) -> Vec<Insight> {
        let inc = increment();
        let scope = increment_scope(&inc, epics, issues);
        let now = today.and_hms_opt(12, 0, 0).unwrap().and_utc();
        let projection = project(&inc, sprints, &scope, &planned_issues(epics, issues), now);
        let basis = breakdown(&scope).basis;
        let t = Thresholds::default();
        let delivery = assess(&inc, epics, issues, &scope, basis, projection.as_ref(), &t, today);
        let forecast = projection.as_ref().map(|p| &p.forecast);
        generate(&inc, epics, issues, sprints, &delivery, forecast, &t, today)
    }

    #[test]
    fn quiet_when_on_track() {
        let epics = vec![epic("E-1", "Healthy")];
        // Halfway through time, half done.
        let issues = vec![issue("A-1", "E-1", 5.0, Done), issue("A-2", "E-1", 5.0, New)];
        let insights = run(&epics, &issues, &[], date(2026, 2, 15));
        assert!(
            insights.iter().all(|i| i.severity == InsightSeverity::Info),
            "expected no warnings, got {insights:?}"
        );
    }

    #[test]
    fn chronic_spill_is_critical_and_capped() {
        let epics = vec![epic("E-1", "Spilly epic")];
        let sprints = vec![
            sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19)),
            sprint(2, "S2", SprintState::Closed, dt(2026, 1, 20), dt(2026, 2, 2)),
        ];
        let mut chronic = issue("A-1", "E-1", 8.0, InProgress);
        chronic.sprints = vec![link(1, Some(false)), link(2, Some(false))];
        chronic.spill_count = 2;
        let insights = run(&epics, &[chronic], &sprints, date(2026, 2, 15));
        assert!(insights.len() <= MAX_INSIGHTS);
        let top = &insights[0];
        assert_eq!(top.severity, InsightSeverity::Critical);
        assert!(top.id == "chronic-spill" || top.id == "increment-off-track");
        let chronic = insights.iter().find(|i| i.id == "chronic-spill").expect("fires");
        assert_eq!(chronic.link.as_deref(), Some("/sprints?tab=spillover"));
    }

    #[test]
    fn unestimated_off_track_epic_is_reported_in_items() {
        let epics = vec![epic("E-1", "Unestimated bugs")];
        let issues: Vec<Issue> = (1..=4)
            .map(|n| {
                let mut i = issue(&format!("A-{n}"), "E-1", 0.0, if n == 1 { Done } else { New });
                i.sp = None;
                i
            })
            .collect();
        // Most of the timeline gone, 1 of 4 items done.
        let insights = run(&epics, &issues, &[], date(2026, 3, 10));
        let off = insights.iter().find(|i| i.id == "epic-off-track:E-1").expect("fires");
        assert!(off.detail.contains("3 item(s) left"), "{}", off.detail);
        assert_eq!(off.link.as_deref(), Some("/epics/E-1"));
        assert!(insights.iter().any(|i| i.title == "Too few estimates for story points"));
    }

    #[test]
    fn unplanned_heavy_sprint_is_flagged() {
        let epics = vec![epic("E-1", "Planned")];
        let sprints = vec![sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19))];
        let mut planned = issue("A-1", "E-1", 3.0, Done);
        planned.sprints = vec![link(1, Some(true))];
        let mut support = issue("S-1", "", 6.0, Done);
        support.origin = crate::domain::model::WorkOrigin::NoEpic;
        support.sprints = vec![link(1, Some(true))];
        let insights = run(&epics, &[planned, support], &sprints, date(2026, 1, 25));
        let i = insights.iter().find(|i| i.id == "unplanned-work:1").expect("fires");
        assert!(i.detail.starts_with("67% of the sprint (6 of 9 SP)"), "{}", i.detail);
        assert_eq!(i.link.as_deref(), Some("/sprints/1"));
    }

    #[test]
    fn off_track_forecast_fires_with_low_throughput() {
        let epics = vec![epic("E-1", "Big")];
        let sprints = vec![
            sprint(1, "S1", SprintState::Closed, dt(2026, 1, 5), dt(2026, 1, 19)),
            sprint(2, "S2", SprintState::Closed, dt(2026, 1, 19), dt(2026, 2, 2)),
        ];
        // 100 SP scope, 2 SP done per closed sprint, ~4 sprints left:
        // ≈ 12 SP by the end, far below 85.
        let mut issues = Vec::new();
        for (n, sprint_id) in [(1, 1), (2, 2)] {
            let mut done = issue(&format!("D-{n}"), "E-1", 2.0, Done);
            done.sprints = vec![link(sprint_id, Some(true))];
            issues.push(done);
        }
        for n in 1..=48 {
            issues.push(issue(&format!("A-{n}"), "E-1", 2.0, New));
        }
        let insights = run(&epics, &issues, &sprints, date(2026, 2, 3));
        let off = insights.iter().find(|i| i.id == "increment-off-track").expect("fires");
        assert!(off.detail.starts_with("At the throughput of the last 2 sprint(s)"), "{}", off.detail);
    }
}
