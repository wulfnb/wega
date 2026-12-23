//! Style resolution: cascade, user-agent sheet, presentational hints and computed values.
//!
//! Reference (concepts, not code): Stylo `rule_tree` and `custom_properties.rs`;
//! Blitz `user_agent.rs` and `presentational_hints.rs`.
#![forbid(unsafe_code)]
mod apply;
mod cascade;
pub mod computed;
mod computed_style;
mod copy;
mod gradient;
mod hints;
mod matched;
mod pseudo;
mod typed;
mod user_agent;
mod values;

use apply::*;
pub use cascade::*;
pub use computed_style::*;
use copy::*;
use gradient::*;
use hints::*;
use matched::*;
pub use pseudo::*;
use typed::*;
pub use user_agent::*;
use values::*;
pub use wega_css_cache::AncestorFilter;
