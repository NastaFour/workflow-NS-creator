//! Workflow Creator Phase 0 core library.
//!
//! Modules:
//! - [`schema`]: Typed contracts and offline validators.
//! - [`state`]: Plain JSON/JSONL run state, snapshots, defect persistence, circuit breakers, and static ETA priors.
//! - [`host_port`]: Portable `doctor()` lookup chain for host tools, `skillsGV`, and `NastaFour/prompt-shield`.
//! - [`export`]: Same-volume staging exporter, static security/hermeticity gate, and `--update-scripts`.
//! - [`eval`]: Staged 6-axis evaluation funnel, stall detection, A/B tie-breaking, and `pass^3`.

pub mod eval;
pub mod export;
pub mod host_port;
pub mod schema;
pub mod state;
