//! Workflow Creator Phase 0 core library.
//!
//! Modules:
//! - [`schema`]: Typed contracts and offline validators.
//! - [`state`]: Plain JSON/JSONL run state, snapshots, defect persistence, circuit breakers, and static ETA priors.
//! - [`host_port`]: Portable `doctor()` lookup chain for host tools, `skillsGV`, and `NastaFour/prompt-shield`.
//! - [`export`]: Same-volume staging exporter, static security/hermeticity gate, and `--update-scripts`.
//! - [`eval`]: Staged 6-axis evaluation funnel, stall detection, A/B tie-breaking, and `pass^3`.
//! - [`review_ui`]: Local `127.0.0.1` `axum` Review Studio with Host/token/path-traversal guards.
//! - [`preview`]: Generic `PreviewProfile` runner with OS process-tree containment, secret scrubbing, log watermarks, and advisory mutex.

//! - [`proc`]: Shared process containment, atomic writes, path confinement, hashing, and text screening.

pub mod eval;
pub mod export;
pub mod host_port;
pub mod preview;
pub mod proc;
pub mod review_ui;
pub mod schema;
pub mod state;
