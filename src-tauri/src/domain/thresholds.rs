//! The judgement calls behind the dashboard's verdicts, adjustable in
//! Settings. Defaults are the values the app shipped with.
//!
//! The estimate-coverage threshold decides the progress basis inside
//! [`super::progress::breakdown`], which every screen calls; it is held
//! process-wide (set at start-up and on save) so all of them agree without
//! threading it through each call. Everything else is passed explicitly.

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const DEFAULT_MIN_ESTIMATE_COVERAGE: f64 = 0.7;

static MIN_ESTIMATE_COVERAGE: AtomicU64 = AtomicU64::new(DEFAULT_MIN_ESTIMATE_COVERAGE.to_bits());

/// Share of items that must carry an estimate for story points to be the
/// progress basis.
pub fn min_estimate_coverage() -> f64 {
    f64::from_bits(MIN_ESTIMATE_COVERAGE.load(Ordering::Relaxed))
}

/// Make `t` the thresholds in effect for the progress basis.
pub fn apply(t: &Thresholds) {
    MIN_ESTIMATE_COVERAGE.store(t.min_estimate_coverage.to_bits(), Ordering::Relaxed);
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Thresholds {
    /// Below this share of estimated items, progress counts items, not SP.
    pub min_estimate_coverage: f64,
    /// With a forecast: on track at or above this chance of meeting the target…
    pub on_track_likelihood: f64,
    /// … at risk down to this one, off track below it.
    pub at_risk_likelihood: f64,
    /// Without a forecast: at risk when progress lags elapsed time by more
    /// than this, off track at twice it.
    pub at_risk_lag: f64,
    /// Work in progress longer than this many days is ageing; 0 = one sprint.
    pub ageing_days: u32,
    /// Insight when more than this share of a sprint was unplanned work.
    pub unplanned_share_warn: f64,
    /// Insight when more than this share of a sprint's commitment spilled.
    pub sprint_spill_warn: f64,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            min_estimate_coverage: DEFAULT_MIN_ESTIMATE_COVERAGE,
            on_track_likelihood: 0.85,
            at_risk_likelihood: 0.5,
            at_risk_lag: 0.15,
            ageing_days: 0,
            unplanned_share_warn: 0.3,
            sprint_spill_warn: 0.25,
        }
    }
}

impl Thresholds {
    /// Shares clamped to [0, 1]; the at-risk line never above on-track.
    pub fn sanitized(self) -> Self {
        let share = |v: f64, default: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { default };
        let d = Self::default();
        let on_track = share(self.on_track_likelihood, d.on_track_likelihood);
        Self {
            min_estimate_coverage: share(self.min_estimate_coverage, d.min_estimate_coverage),
            on_track_likelihood: on_track,
            at_risk_likelihood: share(self.at_risk_likelihood, d.at_risk_likelihood).min(on_track),
            at_risk_lag: share(self.at_risk_lag, d.at_risk_lag),
            ageing_days: self.ageing_days.min(365),
            unplanned_share_warn: share(self.unplanned_share_warn, d.unplanned_share_warn),
            sprint_spill_warn: share(self.sprint_spill_warn, d.sprint_spill_warn),
        }
    }

    /// Ageing threshold in days, given the team's sprint length.
    pub fn ageing_after(&self, sprint_days: i64) -> i64 {
        if self.ageing_days == 0 {
            sprint_days
        } else {
            self.ageing_days as i64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizing_keeps_the_bands_in_order() {
        let t = Thresholds {
            on_track_likelihood: 0.6,
            at_risk_likelihood: 0.9,
            min_estimate_coverage: 1.4,
            sprint_spill_warn: f64::NAN,
            ..Thresholds::default()
        }
        .sanitized();
        assert_eq!(t.at_risk_likelihood, 0.6);
        assert_eq!(t.min_estimate_coverage, 1.0);
        assert_eq!(t.sprint_spill_warn, 0.25);
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let t: Thresholds = serde_json::from_str(r#"{"ageingDays": 10}"#).unwrap();
        assert_eq!(t.ageing_days, 10);
        assert_eq!(t.on_track_likelihood, 0.85);
        assert_eq!(t.ageing_after(14), 10);
        assert_eq!(Thresholds::default().ageing_after(14), 14);
    }
}
