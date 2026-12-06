//! Native shorthand parsing and serialization for CSSOM declaration blocks.
//!
//! Ported from Stylo 0.22.0 (MPL-2.0): `properties/shorthands.rs` (each shorthand's
//! `parse_value` and `ToCss for LonghandsToSerialize`), the generated `four_sides`,
//! `two_properties` and `single_border` shorthands of `properties/helpers.mako.rs` (with
//! their kinds from `properties/shorthands.toml`), and the derived serialization of the
//! `derive_serialize` shorthands.
//!
//! Stylo parses a shorthand from one token stream, each part trying its longhand's parser
//! with `try_parse`. Here the value is split into its top-level components, and each part
//! takes the longest run of components its longhand's parser accepts, which is what a
//! greedy `try_parse` consumes. Longhand values come from `native_values`; a longhand value
//! that is not ported yet makes the whole shorthand [`Shorthand::Unported`], so the caller
//! falls back. Serialization works on the longhands' serialized specified values, comparing
//! them as Stylo compares specified values.
use crate::parse_longhand;
use cssparser::{Parser, Token};
use wega_css_parser::properties_table::{longhand, shorthand};
use wega_css_specified::{MATH_FUNCTIONS, Specified};

mod animation;
mod border;
mod boxes;
mod font;
mod grid;
mod layers;
mod sides;

/// The result of parsing a shorthand value.
pub(crate) enum Shorthand {
    /// Every longhand the shorthand sets with its serialized specified value, in the
    /// shorthand's longhand order, or `None` if the value is invalid.
    Parsed(Option<Vec<(String, String)>>),
    /// A shorthand or a longhand value this module does not handle yet.
    Unported,
}

/// Why a shorthand value did not parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fail {
    Invalid,
    Unported,
}

pub(super) type Out<T> = Result<T, Fail>;

/// Parse `value` (no CSS-wide keyword, `var()` or `!important`) for the shorthand `name`.
pub(crate) fn parse_shorthand(name: &str, value: &str) -> Shorthand {
    let Some(info) = shorthand(name) else {
        return Shorthand::Unported;
    };
    let first = info.longhands[0];
    let parsed = match (info.kind, name) {
        ("four_sides", _) => sides::four_sides(first, value),
        ("two_properties", _) => sides::two_properties(first, value),
        ("single_border", _) => border::single_border(first, value),
        // `all` takes only CSS-wide keywords, which the declaration block handles.
        ("all", _) => Err(Fail::Invalid),
        (_, "border") => border::border(value),
        (_, "border-block" | "border-inline") => border::logical_border(first, value),
        (_, "border-image") => border::border_image(value),
        (_, "border-radius") => sides::border_radius(value),
        (_, "corner-shape") => sides::four_sides(first, value),
        (_, "gap") => sides::gap(value),
        (_, "place-content" | "place-self" | "place-items") => sides::place(info.longhands, value),
        (_, "grid-row" | "grid-column") => sides::grid_line_pair(value),
        (_, "grid-area") => sides::grid_area(value),
        (_, "grid-template") => grid::grid_template_shorthand(value),
        (_, "grid") => grid::grid(value),
        (_, "outline") => border::outline(value),
        (_, "columns") => border::columns(value),
        (_, "text-decoration") => border::text_decoration(value),
        (_, "flex") => boxes::flex(value),
        (_, "flex-flow") => boxes::flex_flow(value),
        (_, "white-space") => boxes::white_space(value),
        (_, "list-style") => boxes::list_style(value),
        (_, "vertical-align") => boxes::vertical_align(value),
        (_, "background") => layers::background(value),
        (_, "background-position") => layers::position(value, true),
        (_, "mask") => layers::mask(value),
        (_, "mask-position") => layers::position(value, false),
        (_, "transition") => animation::transition(value),
        (_, "animation") => animation::animation(value),
        (_, "font") => font::font(value),
        (_, "font-variant") => font::font_variant(value),
        (_, "-webkit-transform") => legacy("transform", value, |v| {
            v.to_ascii_lowercase().contains("perspective")
        }),
        (_, "-webkit-perspective") => legacy("perspective", value, |v| v.parse::<f32>().is_ok()),
        (_, "-webkit-line-clamp") => webkit_line_clamp(value),
        _ => return Shorthand::Unported,
    };
    match parsed {
        Ok(values) => {
            debug_assert_eq!(values.len(), info.longhands.len(), "{name}");
            Shorthand::Parsed(Some(
                info.longhands
                    .iter()
                    .map(|l| (*l).to_owned())
                    .zip(values)
                    .collect(),
            ))
        }
        Err(Fail::Invalid) => Shorthand::Parsed(None),
        Err(Fail::Unported) => Shorthand::Unported,
    }
}

/// A legacy prefixed shorthand of one longhand: the longhand's value. A value the
/// longhand rejects stays with the fallback when `legacy_only` says the prefixed form may
/// take it (unitless perspective lengths, which Stylo's legacy parsers allow).
fn legacy(longhand_name: &str, value: &str, legacy_only: fn(&str) -> bool) -> Out<Vec<String>> {
    let info = longhand(longhand_name).expect("a longhand");
    match parse_longhand(info, value) {
        Specified::Parsed(Some(value)) => Ok(vec![value]),
        Specified::Parsed(None) if legacy_only(value.trim()) => Err(Fail::Unported),
        Specified::Parsed(None) => Err(Fail::Invalid),
        Specified::Unported => Err(Fail::Unported),
    }
}

/// `-webkit-line-clamp` (Stylo `LineClamp::parse_legacy`): a positive integer or `none`.
fn webkit_line_clamp(value: &str) -> Out<Vec<String>> {
    let mut p = Parser::new(value);
    let math = match p.next() {
        Ok(Token::Ident(word)) if word.eq_ignore_ascii_case("none") => false,
        Ok(Token::Number {
            int_value: Some(n), ..
        }) if *n >= 1 => false,
        Ok(Token::Function(name))
            if MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)) =>
        {
            true
        }
        _ => return Err(Fail::Invalid),
    };
    if !math && !p.is_exhausted() {
        return Err(Fail::Invalid);
    }
    if math {
        // ponytail: a positive-integer math function is left to the fallback.
        return Err(Fail::Unported);
    }
    legacy("line-clamp", value, |_| false)
}

/// Serialize the shorthand `name` from its longhands' serialized values (in the shorthand's
/// longhand order): `Some(None)` when the values cannot be expressed by the shorthand, `None`
/// when the shorthand is not ported.
pub(crate) fn serialize_shorthand(name: &str, values: &[&str]) -> Option<Option<String>> {
    let info = shorthand(name)?;
    if values.len() != info.longhands.len() {
        return None;
    }
    let v = values;
    let out = match (info.kind, name) {
        ("four_sides", _) | (_, "corner-shape") => Some(sides::rect(v[0], v[1], v[2], v[3])),
        ("two_properties", _) | (_, "gap" | "place-content" | "place-self" | "place-items") => {
            Some(sides::pair(v[0], v[1]))
        }
        ("single_border", _) | (_, "border-block" | "border-inline") => {
            Some(border::directional(v[0], v[1], v[2]))
        }
        ("all", _) => None,
        (_, "border") => border::serialize_border(v),
        (_, "border-image") => Some(border::serialize_border_image(v)),
        (_, "grid-template") => grid::serialize_template(v[0], v[1], v[2]),
        (_, "grid") => grid::serialize_grid(v),
        (_, "border-radius") => sides::serialize_border_radius(v),
        (_, "grid-row" | "grid-column") => Some(sides::serialize_grid_line_pair(v[0], v[1])),
        (_, "grid-area") => Some(sides::serialize_grid_area(v)),
        (_, "-webkit-transform" | "-webkit-perspective") => Some(v[0].to_owned()),
        // Only a legacy-parsed value serializes (Stylo `LineClamp::to_css_legacy`), and the
        // longhand's serialization does not say whether it was; `none` always does.
        (_, "-webkit-line-clamp") => (v[0] == "none").then(|| "none".to_owned()),
        (_, "outline") => Some(border::serialize_outline(v)),
        (_, "columns") => Some(border::serialize_columns(v)),
        (_, "text-decoration") => Some(border::serialize_text_decoration(v)),
        // Derived `ToCss`: every longhand, space-separated.
        (_, "flex") => Some(v.join(" ")),
        (_, "flex-flow") => Some(boxes::serialize_flex_flow(v)),
        (_, "white-space") => Some(boxes::serialize_white_space(v)),
        (_, "list-style") => Some(boxes::serialize_list_style(v)),
        (_, "vertical-align") => Some(boxes::serialize_vertical_align(v)),
        (_, "background") => layers::serialize_background(v),
        (_, "background-position" | "mask-position") => layers::serialize_position(v),
        (_, "mask") => layers::serialize_mask(v),
        (_, "transition") => animation::serialize_transition(v),
        (_, "animation") => animation::serialize_animation(v),
        (_, "font") => font::serialize_font(v),
        (_, "font-variant") => font::serialize_font_variant(v),
        _ => return None,
    };
    // Stylo serializes an inexpressible shorthand as the empty string.
    Some(out.filter(|s| !s.is_empty()))
}

/// The top-level components of a value: a token, or a whole function or block.
pub(super) struct Cursor {
    parts: Vec<String>,
    at: usize,
}

impl Cursor {
    pub(super) fn new(value: &str) -> Out<Self> {
        let parts = wega_css_specified::components(value).ok_or(Fail::Invalid)?;
        Ok(Self { parts, at: 0 })
    }

    pub(super) fn done(&self) -> bool {
        self.at == self.parts.len()
    }

    /// `value` if every component was consumed (`parse_entirely`), else invalid.
    pub(super) fn finish<T>(&self, value: T) -> Out<T> {
        if self.done() {
            Ok(value)
        } else {
            Err(Fail::Invalid)
        }
    }

    /// Consume the identifier `keyword` (ASCII case-insensitively) if it is next.
    pub(super) fn ident(&mut self, keyword: &str) -> bool {
        let found = self
            .parts
            .get(self.at)
            .is_some_and(|p| is_ident(p, keyword));
        self.at += usize::from(found);
        found
    }

    /// Consume the delimiter `delim` if it is next.
    pub(super) fn delim(&mut self, delim: char) -> bool {
        let found = self.parts.get(self.at).is_some_and(
            |p| matches!(wega_css_specified::single_token(p), Some(Token::Delim(d)) if d == delim),
        );
        self.at += usize::from(found);
        found
    }

    /// The remaining components, joined, all consumed.
    pub(super) fn rest(&mut self) -> String {
        let rest = self.parts[self.at..].join(" ");
        self.at = self.parts.len();
        rest
    }

    /// The longest run of at most `max` components (starting here) that `parse` accepts:
    /// its serialization, consumed; `Ok(None)` if no run is accepted.
    pub(super) fn with(
        &mut self,
        max: usize,
        parse: impl Fn(&str) -> Specified,
    ) -> Out<Option<String>> {
        let available = self.parts.len() - self.at;
        for count in (1..=max.min(available)).rev() {
            let text = self.parts[self.at..self.at + count].join(" ");
            match parse(&text) {
                Specified::Parsed(Some(value)) => {
                    self.at += count;
                    return Ok(Some(value));
                }
                Specified::Parsed(None) => {}
                Specified::Unported => return Err(Fail::Unported),
            }
        }
        Ok(None)
    }

    /// A value of the longhand `name` from at most `max` components (see [`Cursor::with`]).
    pub(super) fn longhand(&mut self, name: &str, max: usize) -> Out<Option<String>> {
        self.with(max, |text| one(name, text))
    }

    /// A value of the longhand `name` that must be next.
    pub(super) fn require(&mut self, name: &str, max: usize) -> Out<String> {
        self.longhand(name, max)?.ok_or(Fail::Invalid)
    }
}

/// Try one longhand in each loop iteration while its slot is empty (Stylo `try_parse_one!`).
macro_rules! try_one {
    ($slot:ident, $parse:expr) => {
        if $slot.is_none()
            && let Some(value) = $parse?
        {
            $slot = Some(value);
            continue;
        }
    };
}
pub(super) use try_one;

/// One value of the longhand `name` (a single item for list properties).
pub(super) fn one(name: &str, text: &str) -> Specified {
    let Some(info) = longhand(name) else {
        return Specified::Unported;
    };
    refine(info.value_type, text, parse_longhand(info, text))
}

/// `value` as the longhand `name`, invalid if not accepted.
pub(super) fn whole(name: &str, value: &str) -> Out<String> {
    match one(name, value) {
        Specified::Parsed(Some(v)) => Ok(v),
        Specified::Parsed(None) => Err(Fail::Invalid),
        Specified::Unported => Err(Fail::Unported),
    }
}

/// Color functions (Stylo `Color::parse` and cssparser's color functions).
const COLOR_FUNCTIONS: &[&str] = &[
    "rgb",
    "rgba",
    "hsl",
    "hsla",
    "hwb",
    "lab",
    "lch",
    "oklab",
    "oklch",
    "color",
    "color-mix",
    "light-dark",
    "contrast-color",
];

/// System colors of the Servo build (Stylo `SystemColor`), lowercase.
const SYSTEM_COLORS: &[&str] = &[
    "accentcolor",
    "accentcolortext",
    "activetext",
    "linktext",
    "visitedtext",
    "buttonborder",
    "buttonface",
    "buttontext",
    "canvas",
    "canvastext",
    "field",
    "fieldtext",
    "graytext",
    "highlight",
    "highlighttext",
    "mark",
    "marktext",
    "selecteditem",
    "selecteditemtext",
    "activeborder",
    "inactiveborder",
    "threeddarkshadow",
    "threedhighlight",
    "threedlightshadow",
    "threedshadow",
    "windowframe",
    "buttonhighlight",
    "buttonshadow",
    "threedface",
    "activecaption",
    "appworkspace",
    "background",
    "inactivecaption",
    "infobackground",
    "menu",
    "scrollbar",
    "window",
    "captiontext",
    "infotext",
    "menutext",
    "windowtext",
    "inactivecaptiontext",
];

/// A single component a longhand's parser left unported, decided where the type's grammar
/// settles it: an unknown keyword of a length, color or image type, a token that cannot
/// start one, or a function that is not a math function (or a color or image function).
/// Inside a shorthand, other longhands' components (`solid` for a border width) reach every
/// parser, so they must not make the whole shorthand unported.
pub(super) fn refine(value_type: &str, text: &str, parsed: Specified) -> Specified {
    if parsed != Specified::Unported {
        return parsed;
    }
    let Some(token) = wega_css_specified::single_token(text) else {
        return parsed;
    };
    let lengths: Option<&[&str]> = match value_type {
        "Margin" => Some(&["anchor-size"]),
        "Inset" => Some(&["anchor", "anchor-size"]),
        "NonNegativeLengthPercentage"
        | "LengthPercentage"
        | "BorderSideWidth"
        | "length::NonNegativeLengthPercentageOrNormal"
        | "length::NonNegativeLengthOrAuto"
        | "TextDecorationLength"
        | "LengthPercentageOrAuto"
        | "LineHeight"
        | "FontWeight"
        | "NonNegativeNumber"
        | "Integer"
        | "Time"
        | "AnimationDuration"
        | "ColumnCount"
        | "AnimationIterationCount" => Some(&[]),
        _ => None,
    };
    let invalid = Specified::Parsed(None);
    match (value_type, token) {
        (_, Token::Function(name)) => {
            let any = |list: &[&str]| list.iter().any(|f| name.eq_ignore_ascii_case(f));
            let possible = match value_type {
                "Color" => any(COLOR_FUNCTIONS),
                "Image" => true,
                _ => match lengths {
                    Some(extra) => {
                        any(MATH_FUNCTIONS) || (crate::anchor_positioning() && any(extra))
                    }
                    None => true,
                },
            };
            if possible { parsed } else { invalid }
        }
        ("Color", Token::Ident(ident)) => {
            if SYSTEM_COLORS.iter().any(|c| ident.eq_ignore_ascii_case(c)) {
                parsed
            } else {
                invalid
            }
        }
        // An infinite dimension may still be clamped by Stylo.
        (_, Token::Dimension { value, .. }) if !value.is_finite() => parsed,
        ("Color" | "Image", _) => invalid,
        _ if lengths.is_some() => invalid,
        _ => parsed,
    }
}

/// Whether `part` is the identifier `keyword`, ASCII case-insensitively.
pub(super) fn is_ident(part: &str, keyword: &str) -> bool {
    matches!(wega_css_specified::single_token(part), Some(Token::Ident(i)) if i.eq_ignore_ascii_case(keyword))
}

/// The items of a comma-separated value, trimmed, or `None` if one is empty.
pub(super) fn split_commas(value: &str) -> Option<Vec<String>> {
    let mut parser = Parser::new(value);
    parser
        .parse_comma_separated(|p| {
            let start = p.position();
            while p.next().is_ok() {}
            let item = p.slice_from(start).trim().to_owned();
            if item.is_empty() {
                Err(p.new_error_for_next_token::<()>())
            } else {
                Ok(item)
            }
        })
        .ok()
}

/// The items of each comma-separated longhand list, or `None` if they differ in length from
/// the first.
pub(super) fn layers(values: &[&str]) -> Option<Vec<Vec<String>>> {
    let lists: Vec<Vec<String>> = values
        .iter()
        .map(|v| split_commas(v))
        .collect::<Option<_>>()?;
    let len = lists.first()?.len();
    lists.iter().all(|l| l.len() == len).then_some(lists)
}

/// Item `i` of each of the first `N` lists.
pub(super) fn row<const N: usize>(lists: &[Vec<String>], i: usize) -> [&str; N] {
    std::array::from_fn(|n| lists[n][i].as_str())
}

/// Items written with single spaces (Stylo's `SequenceWriter`).
pub(super) fn words<'a>(items: impl IntoIterator<Item = &'a str>) -> String {
    items
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
