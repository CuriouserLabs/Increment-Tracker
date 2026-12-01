//! Pure domain core. No I/O, no Jira wire types, no SQL — every module here
//! is unit-testable with plain values. All progress / spillover / insight
//! math lives here and nowhere else; the frontend never re-derives a number.

pub mod changes;
pub mod colors;
pub mod delivery;
pub mod flow;
pub mod forecast;
pub mod health;
pub mod insights;
pub mod mapper;
pub mod model;
pub mod plan;
pub mod progress;
pub mod scope;
pub mod spillover;
pub mod sprint_naming;
pub mod thresholds;
pub mod timeline;
pub mod view;
