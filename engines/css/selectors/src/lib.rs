//! CSS selectors: parsing, specificity and matching through `wega_dom::DocumentView`.
//!
//! Reference (concepts, not code): the `selectors` crate.
#![forbid(unsafe_code)]
mod matching;
mod parser;
mod serialize;
mod serialize_names;
mod serialize_pseudo;
mod types;

pub use parser::*;
pub use serialize::{serialize_nested_selector_list, serialize_selector_list};
pub use types::*;
