//! Wega core and application services. The core build has no GPU dependency.
#![forbid(unsafe_code)]
pub mod diagnostics;
pub mod downloads;
pub mod error_reporting;
pub mod model;
pub mod options;
pub mod profile;
pub mod session;
pub mod storage;
#[cfg(feature = "desktop")]
pub mod theme {
    pub use crate::model::{Palette, install, palette};
}
pub mod application;
pub mod base64_text;
pub mod container_launch;
pub mod containers;
pub mod deadline;
pub mod engine_choice;
pub use wega_diagnostics::{diagnostic_event, error_auth, error_report_model};
pub use wega_protocol as engine_protocol;
pub mod lifecycle;
pub mod navigation;
pub mod permissions;
