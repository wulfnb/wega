//! Wire formats shared by the desktop browser, the page worker and the error collector.
#![forbid(unsafe_code)]
pub mod diagnostic_event;
#[cfg(feature = "signing")]
pub mod error_auth;
pub mod error_report_model;
