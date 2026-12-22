//! `@font-face`: its descriptors, parsed and serialized as Stylo does.
//!
//! Ported from Stylo `font_face.rs` (`Source`, `SourceList`, `UrlSource`,
//! `FontFaceSourceFormatKeyword`, the `tech()` flags, `FontDisplay`, the `impl_range!`
//! ranges and `FontStyleRange`), `properties/font_face_descriptors.toml` with the generated
//! `Descriptors` of `properties/properties.mako.rs` (`generate_descriptors`), and
//! `values/{computed,specified}/font.rs` (`SingleFontFamily`, `FamilyName`,
//! `AbsoluteFontWeight`, `SpecifiedFontStyle::parse_angle`, `FontWidth`, `MetricsOverride`)
//! (MPL-2.0).
//!
//! Each descriptor is parsed entirely (so `!important` or trailing tokens make it invalid);
//! a valid repeated descriptor overrides the earlier one, and the rule serializes as
//! `@font-face { name: value; ... }` in the descriptor table's order. `tech()` is behind
//! `layout.css.font-tech.enabled`, which is off in the Servo build, so a source using it is
//! dropped. Math functions are parsed by `wega-css-calc` and kept unclamped, as in Stylo.
use crate::{Context, DroppedKind};
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, ParserState,
    QualifiedRuleParser, RuleBodyItemParser, RuleBodyParser, ToCss, Token, UnicodeRange,
};
use wega_css_calc::{CalcKind, math_function_without_element};
use wega_css_specified::{MATH_FUNCTIONS, Specified};

pub(crate) type PResult<T> = Result<T, ParseError<()>>;

pub(crate) fn invalid<T>() -> PResult<T> {
    Err(ParseError::unexpected_token())
}

/// Consumes the block of the function or bracket whose opening token was just read.
pub(crate) fn skip_block(input: &mut Parser<'_>) -> PResult<()> {
    input.parse_nested_block(|p| {
        while p.next().is_ok() {}
        Ok(())
    })
}

/// A math function of a descriptor, serialized. There is no element, so tree-counting
/// functions are invalid.
fn math(input: &mut Parser<'_>, kind: CalcKind) -> PResult<String> {
    math_with(input, |text| math_function_without_element(text, kind))
}

/// A math function that `parse` accepts, serialized; anything else is left unconsumed and
/// invalid.
pub(crate) fn math_with(
    input: &mut Parser<'_>,
    parse: impl FnOnce(&str) -> Specified,
) -> PResult<String> {
    input.try_parse(|p| {
        p.skip_whitespace();
        let start = p.position();
        let name = p.expect_function()?.clone();
        if !MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)) {
            return invalid();
        }
        skip_block(p)?;
        specified(parse(p.slice_from(start)))
    })
}

/// The rest of the input as written.
pub(crate) fn rest_text<'i>(input: &mut Parser<'i>) -> &'i str {
    let start = input.position();
    while input.next().is_ok() {}
    input.slice_from(start)
}

/// A native value parser's result as a parse result.
fn specified(value: Specified) -> PResult<String> {
    match value {
        Specified::Parsed(Some(value)) => Ok(value),
        Specified::Parsed(None) | Specified::Unported => invalid(),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    let _ = cssparser::serialize_string(text, &mut out);
    out
}

/// `<family-name>`: a string or identifiers, not a generic family (Stylo `FamilyName::parse`
/// through `SingleFontFamily::parse`), serialized.
pub(crate) fn family_name(input: &mut Parser<'_>) -> PResult<String> {
    /// `GenericFontFamily` in the Servo build (`system-ui` is behind a pref that is on).
    const GENERICS: &[&str] = &[
        "serif",
        "sans-serif",
        "monospace",
        "-moz-fixed",
        "cursive",
        "fantasy",
        "system-ui",
    ];
    if let Ok(name) = input.try_parse(|p| p.expect_string_cloned()) {
        return Ok(quoted(&name));
    }
    let first = input.expect_ident_cloned()?;
    if GENERICS.iter().any(|g| first.eq_ignore_ascii_case(g)) {
        return invalid();
    }
    let reserved = ["inherit", "initial", "unset", "revert", "default"]
        .iter()
        .any(|k| first.eq_ignore_ascii_case(k));
    let mut words = vec![first.to_string()];
    if reserved {
        words.push(input.expect_ident()?.to_string());
    }
    while let Ok(ident) = input.try_parse(|p| p.expect_ident_cloned()) {
        words.push(ident.to_string());
    }
    if words.iter().any(|w| w.contains(' ')) {
        return Ok(quoted(&words.join(" ")));
    }
    Ok(words
        .iter()
        .map(|w| crate::ident_css(w))
        .collect::<Vec<_>>()
        .join(" "))
}

/// One `src` entry: `local(<family-name>)` or `url() [format()]` (Stylo `Source::parse`).
fn source(input: &mut Parser<'_>) -> PResult<String> {
    if input
        .try_parse(|p| p.expect_function_matching("local"))
        .is_ok()
    {
        let name = input.parse_nested_block(family_name)?;
        return Ok(format!("local({name})"));
    }
    let mut out = crate::url_css(&input.expect_url()?);
    if input
        .try_parse(|p| p.expect_function_matching("format"))
        .is_ok()
    {
        const KEYWORDS: &[&str] = &[
            "collection",
            "embedded-opentype",
            "opentype",
            "svg",
            "truetype",
            "woff",
            "woff2",
        ];
        let hint = input.parse_nested_block(|p| {
            let keyword = p.try_parse(|p| {
                let ident = p.expect_ident().map_err(|_| ())?;
                KEYWORDS
                    .iter()
                    .find(|k| ident.eq_ignore_ascii_case(k))
                    .map(|k| (*k).to_owned())
                    .ok_or(())
            });
            match keyword {
                Ok(keyword) => Ok(keyword),
                Err(()) => Ok(quoted(&p.expect_string()?.clone())),
            }
        })?;
        out.push_str(&format!(" format({hint})"));
    }
    Ok(out)
}

/// `src`: the valid entries of a comma-separated list, or invalid if none is (Stylo
/// `SourceList::parse`).
fn source_list(input: &mut Parser<'_>) -> PResult<String> {
    let list = input.parse_comma_separated(|p| {
        let entry = p.parse_entirely(source);
        while p.next().is_ok() {}
        Ok(entry.ok())
    })?;
    let list: Vec<String> = list.into_iter().flatten().collect();
    if list.is_empty() {
        return invalid();
    }
    Ok(list.join(", "))
}

/// An angle for `font-style: oblique`, serialized: a literal from -90deg to 90deg, or a math
/// function (which may exceed the range).
fn oblique_angle(input: &mut Parser<'_>) -> PResult<String> {
    if let Ok(css) = math(input, CalcKind::Angle) {
        return Ok(css);
    }
    let Token::Dimension { value, unit, .. } = input.next()?.clone() else {
        return invalid();
    };
    let (unit, degrees) = match unit.to_ascii_lowercase().as_str() {
        "deg" => ("deg", value),
        "grad" => ("grad", value * 0.9),
        "rad" => ("rad", value * (180.0 / std::f32::consts::PI)),
        "turn" => ("turn", value * 360.0),
        _ => return invalid(),
    };
    if !(-90.0..=90.0).contains(&degrees) {
        return invalid();
    }
    Ok(format!("{}{unit}", value.to_css_string()))
}

/// `font-style`: `normal`, `italic` or `oblique [<angle> <angle>?]?` (Stylo
/// `FontStyleRange`).
fn style_range(input: &mut Parser<'_>) -> PResult<String> {
    if input
        .try_parse(|p| p.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok("normal".into());
    }
    let ident = input.expect_ident_cloned()?;
    if ident.eq_ignore_ascii_case("italic") {
        return Ok("italic".into());
    }
    if !ident.eq_ignore_ascii_case("oblique") {
        return invalid();
    }
    const DEFAULT: &str = "14deg";
    let first = input
        .try_parse(oblique_angle)
        .unwrap_or_else(|_| DEFAULT.into());
    let second = input
        .try_parse(oblique_angle)
        .unwrap_or_else(|_| first.clone());
    if first == "0deg" && first == second {
        return Ok("normal".into());
    }
    let mut out = String::from("oblique");
    if first != DEFAULT || first != second {
        out.push(' ');
        out.push_str(&first);
    }
    if first != second {
        out.push(' ');
        out.push_str(&second);
    }
    Ok(out)
}

/// One or two components, the second written only when it differs (Stylo `impl_range!`).
fn range<'i>(
    input: &mut Parser<'i>,
    component: impl Fn(&mut Parser<'i>) -> PResult<String>,
) -> PResult<String> {
    let first = component(input)?;
    match input.try_parse(&component) {
        Ok(second) if second != first => Ok(format!("{first} {second}")),
        _ => Ok(first),
    }
}

/// `AbsoluteFontWeight`: a number from 1 to 1000, `normal` or `bold`.
fn absolute_weight(input: &mut Parser<'_>) -> PResult<String> {
    if let Ok(css) = math(input, CalcKind::Number) {
        return Ok(css);
    }
    match input.next()?.clone() {
        Token::Number { value, .. } if (1.0..=1000.0).contains(&value) => Ok(value.to_css_string()),
        Token::Ident(i) if i.eq_ignore_ascii_case("normal") => Ok("normal".into()),
        Token::Ident(i) if i.eq_ignore_ascii_case("bold") => Ok("bold".into()),
        _ => invalid(),
    }
}

/// A `<percentage>` that is not negative (Stylo `NonNegativePercentage`).
fn non_negative_percentage(input: &mut Parser<'_>) -> PResult<String> {
    if let Ok(css) = math(input, CalcKind::Percentage) {
        return Ok(css);
    }
    match input.next()?.clone() {
        Token::Percentage { unit_value, .. } if unit_value >= 0.0 => {
            Ok(format!("{}%", (unit_value * 100.0).to_css_string()))
        }
        _ => invalid(),
    }
}

/// `FontWidth` without system fonts: a non-negative percentage or a keyword.
fn width(input: &mut Parser<'_>) -> PResult<String> {
    if let Ok(css) = math(input, CalcKind::Percentage) {
        return Ok(css);
    }
    input.skip_whitespace();
    let start = input.position();
    match input.next()?.clone() {
        Token::Ident(_) | Token::Percentage { .. } => {
            let text = input.slice_from(start);
            specified(wega_css_specified::font_width(text))
        }
        _ => invalid(),
    }
}

/// `MetricsOverride`: a non-negative percentage or `normal`.
fn metrics_override(input: &mut Parser<'_>) -> PResult<String> {
    if input
        .try_parse(|p| p.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok("normal".into());
    }
    non_negative_percentage(input)
}

/// The descriptors, in Stylo's order (`font_face_descriptors.toml`).
const NAMES: [&str; 14] = [
    "font-family",
    "src",
    "font-style",
    "font-weight",
    "font-width",
    "font-display",
    "unicode-range",
    "font-feature-settings",
    "font-variation-settings",
    "font-language-override",
    "ascent-override",
    "descent-override",
    "line-gap-override",
    "size-adjust",
];

/// A descriptor's index in [`NAMES`] (`font-stretch` is an alias of `font-width`).
fn descriptor(name: &str) -> Option<usize> {
    if name.eq_ignore_ascii_case("font-stretch") {
        return Some(4);
    }
    NAMES.iter().position(|n| name.eq_ignore_ascii_case(n))
}

/// Parse descriptor `index`'s value.
fn value(index: usize, input: &mut Parser<'_>) -> PResult<String> {
    match index {
        0 => family_name(input),
        1 => source_list(input),
        2 => style_range(input),
        3 => range(input, absolute_weight),
        4 => range(input, width),
        5 => {
            let ident = input.expect_ident()?;
            ["auto", "block", "swap", "fallback", "optional"]
                .iter()
                .find(|k| ident.eq_ignore_ascii_case(k))
                .map(|k| (*k).to_owned())
                .ok_or_else(ParseError::unexpected_token)
        }
        6 => {
            let ranges =
                input.parse_comma_separated(|p| UnicodeRange::parse(p).map_err(Into::into))?;
            Ok(ranges
                .iter()
                .map(|r| r.to_css_string())
                .collect::<Vec<_>>()
                .join(", "))
        }
        7 | 8 => {
            let text = rest_text(input);
            specified(wega_css_specified::font_settings(text, index == 7))
        }
        9 => {
            let text = rest_text(input);
            specified(wega_css_specified::font_language_override(text))
        }
        10..=12 => metrics_override(input),
        _ => non_negative_percentage(input),
    }
}

/// A `@font-face` rule: its descriptors' serialized values.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FontFace {
    values: [Option<String>; 14],
}

impl FontFace {
    /// The set descriptors, in serialization order, as `(name, value)`.
    pub fn descriptors(&self) -> impl Iterator<Item = (&'static str, &str)> {
        NAMES
            .iter()
            .zip(&self.values)
            .filter_map(|(name, value)| Some((*name, value.as_deref()?)))
    }

    /// `cssText` (Stylo `FontFaceRule::to_css`).
    pub fn to_css(&self) -> String {
        let mut out = String::from("@font-face { ");
        for (name, value) in self.descriptors() {
            out.push_str(&format!("{name}: {value}; "));
        }
        out.push('}');
        out
    }
}

struct FaceParser {
    face: FontFace,
}

impl<'i> AtRuleParser<'i> for FaceParser {
    type Prelude = ();
    type AtRule = ();
    type Error = ();
}

impl<'i> QualifiedRuleParser<'i> for FaceParser {
    type Prelude = ();
    type QualifiedRule = ();
    type Error = ();
}

impl<'i> DeclarationParser<'i> for FaceParser {
    type Declaration = ();
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> PResult<()> {
        let Some(index) = descriptor(&name) else {
            return invalid();
        };
        let value = input.parse_entirely(|p| value(index, p))?;
        self.face.values[index] = Some(value);
        Ok(())
    }
}

impl<'i> RuleBodyItemParser<'i, (), ()> for FaceParser {
    fn parse_qualified(&self) -> bool {
        false
    }
    fn parse_declarations(&self) -> bool {
        true
    }
}

/// The block of a `@font-face` rule (Stylo `parse_font_face_block`).
pub(crate) fn parse(input: &mut Parser<'_>, cx: &dyn Context) -> FontFace {
    let mut parser = FaceParser {
        face: FontFace::default(),
    };
    let body = RuleBodyParser::new(input, &mut parser);
    crate::exhaust(body, DroppedKind::FontFaceDescriptor, cx);
    parser.face
}
