//! Small Actix collector with Flow's routes/controllers/validators separation.
pub mod controllers;
pub mod handlers;
pub mod routes;
pub mod store;
pub mod validators;
use std::sync::Mutex;
pub use wega_diagnostics::{diagnostic_event, error_auth, error_report_model};
pub struct State {
    pub store: Mutex<store::Store>,
}
pub const MAX_BODY: usize = 256 * 1024;
#[cfg(test)]
mod tests;
