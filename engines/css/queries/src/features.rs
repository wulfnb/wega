//! The media and container feature tables.
//!
//! Ported from Stylo `servo/media_features.rs` (`MEDIA_FEATURES`, the Servo build),
//! `stylesheets/container_rule.rs` (`CONTAINER_FEATURES`), `queries/feature.rs` and
//! `queries/values.rs` (MPL-2.0). Only what parsing and serialization need is kept: the
//! name, whether `min-`/`max-` and range syntax are allowed, the value type and whether
//! the name needs a `-webkit-` prefix.

/// Whether a feature belongs to a media query or a container query
/// (Stylo `FeatureType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatureType {
    /// A media feature (`@media`, `@import`, `MediaList`).
    Media,
    /// A container size feature (`@container`).
    Container,
}

/// The type of value a feature takes (Stylo `Evaluator`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueType {
    /// `<length>` (Stylo `Evaluator::Length` and `OptionalLength`).
    Length,
    /// `<number>` (Stylo `Evaluator::Float`).
    Number,
    /// `<ratio>` (Stylo `Evaluator::NumberRatio` and `OptionalNumberRatio`).
    Ratio,
    /// `<resolution>`.
    Resolution,
    /// One of the given keywords, in serialization form (Stylo `Evaluator::Enumerated`).
    Keyword(&'static [&'static str]),
}

/// One media or container feature (Stylo `QueryFeatureDescription`).
#[derive(Debug, PartialEq, Eq)]
pub struct Feature {
    /// The feature name, in ASCII lowercase and without prefixes.
    pub name: &'static str,
    /// Whether `min-`/`max-` prefixes and range syntax are allowed.
    pub allows_ranges: bool,
    /// The type of value the feature takes.
    pub value: ValueType,
    /// Whether the feature is only recognized with a `-webkit-` prefix (and serialized with
    /// it); Stylo `FeatureFlags::WEBKIT_PREFIX`.
    pub webkit_prefix: bool,
}

const ORIENTATION: &[&str] = &["portrait", "landscape"];
const POINTER: &[&str] = &["none", "coarse", "fine"];
const HOVER: &[&str] = &["none", "hover"];
const SCAN: &[&str] = &["progressive", "interlace"];
const PREFERS_COLOR_SCHEME: &[&str] = &["light", "dark"];

const fn feature(name: &'static str, allows_ranges: bool, value: ValueType) -> Feature {
    Feature {
        name,
        allows_ranges,
        value,
        webkit_prefix: false,
    }
}

/// Servo's media features, in Stylo's order.
pub static MEDIA_FEATURES: [Feature; 15] = [
    feature("width", true, ValueType::Length),
    feature("height", true, ValueType::Length),
    feature("orientation", false, ValueType::Keyword(ORIENTATION)),
    feature("pointer", false, ValueType::Keyword(POINTER)),
    feature("any-pointer", false, ValueType::Keyword(POINTER)),
    feature("hover", false, ValueType::Keyword(HOVER)),
    feature("any-hover", false, ValueType::Keyword(HOVER)),
    feature("aspect-ratio", true, ValueType::Ratio),
    feature("device-width", true, ValueType::Length),
    feature("device-height", true, ValueType::Length),
    feature("scan", false, ValueType::Keyword(SCAN)),
    feature("resolution", true, ValueType::Resolution),
    Feature {
        name: "device-pixel-ratio",
        allows_ranges: true,
        value: ValueType::Number,
        webkit_prefix: true,
    },
    feature("-moz-device-pixel-ratio", true, ValueType::Number),
    feature(
        "prefers-color-scheme",
        false,
        ValueType::Keyword(PREFERS_COLOR_SCHEME),
    ),
];

/// The container size features, in Stylo's order.
pub static CONTAINER_FEATURES: [Feature; 6] = [
    feature("width", true, ValueType::Length),
    feature("height", true, ValueType::Length),
    feature("inline-size", true, ValueType::Length),
    feature("block-size", true, ValueType::Length),
    feature("aspect-ratio", true, ValueType::Ratio),
    feature("orientation", false, ValueType::Keyword(ORIENTATION)),
];

impl FeatureType {
    /// The features of this type.
    pub fn features(self) -> &'static [Feature] {
        match self {
            FeatureType::Media => &MEDIA_FEATURES,
            FeatureType::Container => &CONTAINER_FEATURES,
        }
    }

    /// The feature with the given lowercase name.
    pub fn find(self, name: &str) -> Option<&'static Feature> {
        self.features().iter().find(|f| f.name == name)
    }
}
