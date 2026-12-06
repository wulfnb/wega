//! Native property values for CSSOM declaration blocks, with a fallback [`ValueEngine`] for
//! value types not ported yet. This crate maps each longhand to its value parser in
//! `wega_css_specified` (keyword properties are handled here, from the property
//! table); each parser validates and serializes specified values as Stylo does, so moving a
//! type here changes no output.
#![forbid(unsafe_code)]

mod shorthands;
use crate::shorthands::{Shorthand, parse_shorthand, serialize_shorthand};
use cssparser::{Parser, Token};
use wega_css_parser::ValueEngine;
use wega_css_parser::properties_table::{KEYWORD_TYPES, Longhand, longhand};
use wega_css_specified::{self as values, Specified};

/// Native values first, `fallback` for the rest.
pub struct NativeFirst<F: ValueEngine>(pub F);

impl<F: ValueEngine> ValueEngine for NativeFirst<F> {
    fn parse(&self, property: &str, value: &str) -> Option<Vec<(String, String)>> {
        if let Shorthand::Parsed(parsed) = parse_shorthand(property, value) {
            return parsed;
        }
        if let Some(info) = longhand(property) {
            match parse_longhand(info, value) {
                Specified::Parsed(parsed) => {
                    return parsed.map(|value| vec![(property.to_owned(), value)]);
                }
                Specified::Unported => {}
            }
        }
        self.0.parse(property, value)
    }

    fn serialize_shorthand(&self, shorthand: &str, longhands: &[&str]) -> Option<String> {
        if let Some(serialized) = serialize_shorthand(shorthand, longhands) {
            return serialized;
        }
        self.0.serialize_shorthand(shorthand, longhands)
    }
}

/// Stylo's `layout.css.anchor-positioning.enabled`: off in Wega (no anchor positioning in
/// layout yet), so `anchor()` and `anchor-size()` are invalid, as in Stylo.
static ANCHOR_POSITIONING: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Turns `anchor()` and `anchor-size()` on or off, with Stylo's preference of the same name.
pub fn set_anchor_positioning(enabled: bool) {
    ANCHOR_POSITIONING.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn anchor_positioning() -> bool {
    ANCHOR_POSITIONING.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn parse_longhand(info: &Longhand, value: &str) -> Specified {
    let parsed = parse_longhand_value(info, value);
    if !matches!(parsed, Specified::Parsed(Some(_)))
        && let Some(anchored) = anchor_functions(info, value)
    {
        return anchored;
    }
    match parsed {
        Specified::Unported => match whole_math_function(info, value) {
            Specified::Unported => invalid_or_unported(info, value),
            parsed => parsed,
        },
        parsed => parsed,
    }
}

/// `anchor()` and `anchor-size()`, whole or in a math function, for the properties Stylo
/// allows them in: insets take both, sizes and margins `anchor-size()`. `None` if `value` is
/// none of these.
fn anchor_functions(info: &Longhand, value: &str) -> Option<Specified> {
    if !anchor_positioning() {
        return None;
    }
    let anchors = match info.value_type {
        "Inset" => values::Anchors {
            anchor: true,
            anchor_size: true,
        },
        "Size" | "MaxSize" | "Margin" => values::Anchors {
            anchor: false,
            anchor_size: true,
        },
        _ => return None,
    };
    let Some(Token::Function(name)) = values::single_token(value) else {
        return None;
    };
    if anchors.anchor && name.eq_ignore_ascii_case("anchor") {
        // The fallback of `anchor()` is an inset without `auto`
        // (Stylo `parse_as_anchor_function_fallback`).
        return Some(values::anchor_function(value, &|fallback| {
            if fallback.eq_ignore_ascii_case("auto") {
                Specified::Parsed(None)
            } else {
                parse_longhand(info, fallback)
            }
        }));
    }
    if name.eq_ignore_ascii_case("anchor-size") {
        // The fallback of `anchor-size()` is the property's own value.
        return Some(values::anchor_size_function(value, &|fallback| {
            parse_longhand(info, fallback)
        }));
    }
    values::MATH_FUNCTIONS
        .iter()
        .any(|f| name.eq_ignore_ascii_case(f))
        .then(|| values::length_percentage_with_anchors(value, anchors))
}

/// How a value of these types is built: at most `most` components per item (comma-separated
/// items when `list`), each a token or function. Their parsers know every keyword and literal,
/// so the fallback is only for what they could not do (see [`invalid_or_unported`]).
struct Simple {
    most: usize,
    list: bool,
}

const fn simple(most: usize) -> Simple {
    Simple { most, list: false }
}

const fn simple_list(most: usize) -> Simple {
    Simple { most, list: true }
}

const SIMPLE_TYPES: &[(&str, Simple)] = &[
    ("AnimationDuration", simple_list(1)),
    ("AnimationIterationCount", simple_list(1)),
    ("AspectRatio", simple(4)),
    ("BackgroundSize", simple_list(2)),
    ("BaselineShift", simple(1)),
    ("BorderCornerRadius", simple(2)),
    ("BorderImageWidth", simple(4)),
    ("BorderSideOffset", simple(1)),
    ("BorderSideWidth", simple(1)),
    ("BorderSpacing", simple(2)),
    ("ColumnCount", simple(1)),
    ("FlexBasis", simple(1)),
    ("FontSize", simple(1)),
    ("FontSizeAdjust", simple(2)),
    ("FontWeight", simple(1)),
    ("Image", simple_list(1)),
    ("Inset", simple(1)),
    ("Integer", simple(1)),
    ("LengthPercentage", simple(1)),
    ("LengthPercentageOrAuto", simple(1)),
    ("LetterSpacing", simple(1)),
    ("LineClamp", simple(3)),
    ("LineHeight", simple(1)),
    ("Margin", simple(1)),
    ("MathDepth", simple(1)),
    ("MaxSize", simple(1)),
    ("NonNegativeLengthOrNumber", simple(1)),
    ("NonNegativeLengthOrNumberRect", simple(4)),
    ("NonNegativeLengthPercentage", simple(1)),
    ("NonNegativeLengthPercentageOrAuto", simple(1)),
    ("NonNegativeNumber", simple(1)),
    ("Opacity", simple(1)),
    ("OverflowClipMargin", simple(2)),
    ("Perspective", simple(1)),
    ("Rotate", simple(4)),
    ("SVGLength", simple(1)),
    ("SVGOpacity", simple(1)),
    ("SVGStrokeDashArray", simple(usize::MAX)),
    ("SVGWidth", simple(1)),
    ("Scale", simple(3)),
    ("Size", simple(1)),
    ("TextDecorationInset", simple(2)),
    ("TextDecorationLength", simple(1)),
    ("TextIndent", simple(3)),
    ("Time", simple_list(1)),
    ("TransformOrigin", simple(3)),
    ("Translate", simple(3)),
    ("WordSpacing", simple(1)),
    ("ZIndex", simple(1)),
    ("background::BackgroundSize", simple_list(2)),
    ("length::NonNegativeLengthOrAuto", simple(1)),
    ("length::NonNegativeLengthPercentageOrNormal", simple(1)),
    ("position::HorizontalPosition", simple_list(2)),
    ("position::VerticalPosition", simple_list(2)),
];

/// What a parser left to the fallback, for the types of [`SIMPLE_TYPES`]: still left to it
/// only with a part the native code cannot do; anything else is invalid.
fn invalid_or_unported(info: &Longhand, value: &str) -> Specified {
    let Some((_, ty)) = SIMPLE_TYPES.iter().find(|(t, _)| *t == info.value_type) else {
        return Specified::Unported;
    };
    let unported_part = |part: &String| match values::single_token(part) {
        Some(Token::Function(name))
            if values::MATH_FUNCTIONS
                .iter()
                .any(|f| name.eq_ignore_ascii_case(f)) =>
        {
            use values::CalcKind::*;
            // Unported for one type means it holds something the port cannot decide.
            [
                Number,
                LineHeightNumber,
                Percentage,
                NumberPercentage,
                LengthPercentage,
                Angle,
                AnglePercentage,
                Time,
                Resolution,
            ]
            .iter()
            .any(|kind| matches!(values::math_function(part, *kind), Specified::Unported))
        }
        _ => false,
    };
    let items: Vec<&str> = if ty.list {
        let mut items = Vec::new();
        let mut parser = Parser::new(value);
        let split = parser.parse_comma_separated(|p| {
            let start = p.position();
            while p.next().is_ok() {}
            Ok::<_, cssparser::ParseError<()>>(p.slice_from(start))
        });
        match split {
            Ok(parts) => items.extend(parts),
            Err(_) => return Specified::Parsed(None),
        }
        items
    } else {
        vec![value]
    };
    let mut unported = false;
    for item in items {
        let Some(parts) = values::components(item) else {
            return Specified::Parsed(None);
        };
        if parts.is_empty() || parts.len() > ty.most {
            return Specified::Parsed(None);
        }
        unported |= parts.iter().any(unported_part);
    }
    if unported {
        Specified::Unported
    } else {
        Specified::Parsed(None)
    }
}

/// A whole value that is one math function, for the value types whose parsers leave math
/// to the fallback: the calc kinds the type accepts, tried in Stylo's order.
fn whole_math_function(info: &Longhand, value: &str) -> Specified {
    use values::CalcKind::*;
    let kinds: &[values::CalcKind] = match info.value_type {
        "AnimationDuration" => &[Time],
        "AnimationIterationCount" | "FontWeight" | "FontSizeAdjust" => &[Number],
        "ColumnCount" | "LineClamp" | "MathDepth" | "GridLine" => &[Integer],
        "Opacity" | "SVGOpacity" | "BorderImageSlice" | "Scale" => &[NumberPercentage],
        "FontSize" | "SVGLength" | "SVGWidth" => &[LengthPercentage],
        "LineHeight" => &[LineHeightNumber, LengthPercentage],
        "NonNegativeLengthOrNumber" => &[Number, Length],
        "OverflowClipMargin" => &[Length],
        _ => return Specified::Unported,
    };
    let mut p = Parser::new(value);
    let single_function = matches!(p.next(), Ok(Token::Function(name))
        if values::MATH_FUNCTIONS.iter().any(|f| name.eq_ignore_ascii_case(f)))
        && p.parse_nested_block(|p| {
            while p.next().is_ok() {}
            Ok::<_, cssparser::ParseError<()>>(())
        })
        .is_ok()
        && p.is_exhausted();
    if !single_function {
        return Specified::Unported;
    }
    for kind in kinds {
        match values::math_function(value, *kind) {
            Specified::Parsed(None) => continue,
            other => return other,
        }
    }
    Specified::Parsed(None)
}

fn parse_longhand_value(info: &Longhand, value: &str) -> Specified {
    use values::*;
    if !info.keywords.is_empty() {
        return Specified::Parsed(keywords(info, value));
    }
    let base = info.value_type.rsplit("::").next().unwrap_or_default();
    // A longhand with its own parse method does not use the type's derived keyword parser.
    if let Ok(i) = KEYWORD_TYPES.binary_search_by(|(name, _)| (*name).cmp(base))
        && info.parse_method.is_empty()
    {
        return Specified::Parsed(keyword_enum(info, KEYWORD_TYPES[i].1, value));
    }
    let each = |item: fn(&str) -> Specified| list(info.list, value, item);
    // The intrinsic sizes and their `-moz-` aliases (Stylo `parse_size_non_length`), with
    // `-webkit-fill-available` and `stretch`, whose preferences are on.
    if matches!(info.value_type, "Size" | "MaxSize" | "FlexBasis")
        && let Some(Token::Ident(word)) = single_token(value)
    {
        let word = word.to_ascii_lowercase();
        let word = match word.as_str() {
            "-moz-min-content" | "-moz-max-content" | "-moz-fit-content" => &word[5..],
            _ => &word,
        };
        if [
            "min-content",
            "max-content",
            "fit-content",
            "-webkit-fill-available",
            "stretch",
        ]
        .contains(&word)
        {
            return Specified::Parsed(Some(word.to_owned()));
        }
        // Any other keyword but `auto` / `none` / `content` is invalid.
        let other: &[&str] = match info.value_type {
            "Size" => &["auto"],
            "MaxSize" => &["none"],
            _ => &["content", "auto"],
        };
        if !other.contains(&word) {
            return Specified::Parsed(None);
        }
    }
    // `fit-content(<length-percentage>)` (Stylo `parse_fit_content_function!`).
    if matches!(info.value_type, "Size" | "MaxSize" | "FlexBasis") {
        let mut p = Parser::new(value);
        if p.expect_function_matching("fit-content").is_ok() {
            let argument = p.parse_nested_block(|p| {
                let start = p.position();
                while p.next().is_ok() {}
                Ok::<_, cssparser::ParseError<()>>(p.slice_from(start).to_owned())
            });
            return match argument {
                Ok(argument) if p.is_exhausted() => {
                    match values::length_percentage(argument.trim(), &[], false, true) {
                        Specified::Parsed(css) => {
                            Specified::Parsed(css.map(|css| format!("fit-content({css})")))
                        }
                        Specified::Unported => Specified::Unported,
                    }
                }
                _ => Specified::Parsed(None),
            };
        }
    }
    // `(keywords handled here, negative values allowed, percentages allowed)`.
    let (words, negative, percent): (&[&str], bool, bool) = match info.value_type {
        "Margin" | "Inset" => (&["auto"], true, true),
        "Size" => (&["auto"], false, true),
        "MaxSize" => (&["none"], false, true),
        "NonNegativeLengthPercentage" => (&[], false, true),
        "NonNegativeLengthPercentageOrAuto" => (&["auto"], false, true),
        "length::NonNegativeLengthPercentageOrNormal" => (&["normal"], false, true),
        "LengthPercentage" => (&[], true, true),
        "BorderSideWidth" => (&["thin", "medium", "thick"], false, false),
        "length::NonNegativeLengthOrAuto" => (&["auto"], false, false),
        "LengthPercentageOrAuto" => (&["auto"], true, true),
        "BorderSideOffset" => (&[], true, false),
        "Perspective" => (&["none"], false, false),
        "LetterSpacing" | "WordSpacing" => (&["normal"], true, true),
        "TextIndent" => (&[], true, true),
        "BaselineShift" => (&["sub", "super", "top", "center", "bottom"], true, true),
        "TextDecorationLength" => (&["auto", "from-font"], true, true),
        "FlexBasis" => (&["content", "auto"], false, true),
        "TextAlign" => return text_align(value),
        "TimingFunction" => return each(timing_function),
        "GridLine" => return grid_line(value),
        "GridTemplateComponent" => return grid_template(value),
        "ImplicitGridTracks" => return implicit_tracks(value),
        "GridTemplateAreas" => return grid_template_areas(value),
        "Position" => return position(value),
        "PositionArea" => return position_area(value),
        "PositionTryFallbacks" => return position_try_fallbacks(value),
        "AspectRatio" => return aspect_ratio(value),
        "AnimationName" => return each(animation_name),
        "ContainerName" => return container_name(value),
        "WillChange" => return will_change(value),
        "TransitionProperty" => return transition_property(value),
        "SVGLength" => return svg_length(value, true),
        "SVGWidth" => return svg_length(value, false),
        "SVGStrokeDashArray" => return dash_array(value),
        "GridAutoFlow" => return grid_auto_flow(value),
        "ColorScheme" => return color_scheme(value),
        "SVGPaint" => return svg_paint(value),
        "Transform" => return transform(value),
        "Rotate" => return rotate(value),
        "Scale" => return scale(value),
        "Translate" => return translate(value),
        "TransformOrigin" => return transform_origin(value),
        "BoxShadow" => return shadows(value, true),
        "SimpleShadow" => return shadows(value, false),
        "Filter" => return filters(value),
        "FontSize" => return font_size(value),
        "FontFamily" => return font_family(value),
        "FontVariantEastAsian" => return flags(value, &FONT_VARIANT_EAST_ASIAN).into(),
        "FontVariantLigatures" => return flags(value, &FONT_VARIANT_LIGATURES).into(),
        "FontVariantNumeric" => return flags(value, &FONT_VARIANT_NUMERIC).into(),
        "FontStyle" => return font_style(value),
        "FontWidth" => return font_width(value),
        "FontFeatureSettings" => return font_settings(value, true),
        "FontLanguageOverride" => return font_language_override(value),
        "MathDepth" => return math_depth(value),
        "Quotes" => return quotes(value),
        "AnimationTimeline" => return each(animation_timeline),
        "AnimationRangeStart" => return each(|v| animation_range(v, 0.0)),
        "AnimationRangeEnd" => return each(|v| animation_range(v, 1.0)),
        // Stylo `WritingModeProperty` (Servo build: no `sideways-*`), with its aliases.
        "WritingModeProperty" => {
            return Specified::Parsed(keyword_enum(info, WRITING_MODES, value));
        }
        // Not exposed to web content (Stylo `enabled_in = ""`).
        "XLang" => return Specified::Parsed(None),
        "ClipRectOrAuto" => return clip(value),
        "LineClamp" => return line_clamp(value),
        "basic_shape::ClipPath" => return wega_css_shapes::clip_path(value),
        "OffsetPath" => return wega_css_shapes::offset_path(value),
        "DProperty" => return wega_css_shapes::d(value),
        "FontVariantAlternates" => return font_variant_alternates(value),
        "FontSizeAdjust" => return font_size_adjust(value),
        "OverflowClipMargin" => return overflow_clip_margin(value),
        "TextDecorationInset" => return text_decoration_inset(value),
        "CornerShape" => return corner_shape(value),
        "BorderImageSlice" => return border_image_slice(value),
        "BorderImageWidth" => return border_image_width(value),
        "NonNegativeLengthOrNumberRect" => return border_image_outset(value),
        "BorderImageRepeat" => return border_image_repeat(value),
        "Content" => return content(value, any_image),
        "Cursor" => return cursor(value),
        "ListStyleType" => return list_style_type(value),
        "CounterIncrement" => return counters(value, 1, false),
        "CounterReset" => return counters(value, 0, true),
        "CounterSet" => return counters(value, 0, false),
        "ScrollbarColor" => return scrollbar_color(value),
        "ViewTransitionName" => return view_transition_name(value),
        "ViewTransitionClass" => return view_transition_class(value),
        "FontVariationSettings" => return font_settings(value, false),
        "TextOverflow" => return text_overflow(value),
        "NonNegativeLengthOrNumber" => return length_or_number(value),
        "SVGOpacity" => return svg_opacity(value),
        "FlexWrap" => return flex_wrap(value).into(),
        "OutlineStyle" => return outline_style(value),
        "TextDecorationLine" => return flags(value, &TEXT_DECORATION_LINE).into(),
        "TouchAction" => return flags(value, &TOUCH_ACTION).into(),
        "TextTransform" => return flags(value, &TEXT_TRANSFORM).into(),
        "TextUnderlinePosition" => return flags(value, &TEXT_UNDERLINE_POSITION).into(),
        "Contain" => return flags(value, &CONTAIN).into(),
        "ContainerType" => return flags(value, &CONTAINER_TYPE).into(),
        "Color" | "ColorPropertyValue" => return color(value),
        "color::CaretColor" => return caret_color(value),
        "NonNegativeNumber" | "Integer" | "ZIndex" => {
            let kind = match info.value_type {
                "NonNegativeNumber" => CalcKind::Number,
                _ => CalcKind::Integer,
            };
            let parsed = match number(info.value_type, value) {
                // `flex-line-count` takes `<integer [1,∞]>`.
                Specified::Parsed(Some(n)) if info.parse_method == "parse_positive" => {
                    Specified::Parsed(n.parse::<i32>().is_ok_and(|n| n >= 1).then_some(n))
                }
                parsed => parsed,
            };
            return or_math(parsed, value, kind);
        }
        "Time" => {
            let each = |v: &str| or_math(time(v, info.non_negative), v, CalcKind::Time);
            return list(info.list, value, each);
        }
        // `auto` needs the scroll-driven animations preference, which is off.
        "AnimationDuration" => return each(|v| time(v, true)),
        "AnimationIterationCount" => return each(animation_iteration_count),
        "ColumnCount" => return column_count(value),
        "Opacity" => return opacity(value),
        "LineHeight" => return line_height(value),
        "FontWeight" => return font_weight(value),
        "BorderCornerRadius" => return corner_radius(value),
        "BorderSpacing" => return border_spacing(value),
        "Display" => return display(value).into(),
        "BackgroundRepeat" => return each(background_repeat),
        "BackgroundClip" => {
            let for_background = info.parse_method == "parse_for_background";
            return list(info.list, value, |v| background_clip(v, for_background));
        }
        "BackgroundSize" | "background::BackgroundSize" => return each(background_size),
        "Image" => return each(any_image),
        "position::HorizontalPosition" => {
            return each(|v| position_component(v, ["left", "right"]));
        }
        "position::VerticalPosition" => return each(|v| position_component(v, ["top", "bottom"])),
        "ContentDistribution" | "SelfAlignment" | "ItemPlacement" | "JustifyItems" => {
            let grammar = match info.value_type {
                "ContentDistribution" => Grammar::ContentDistribution,
                "SelfAlignment" => Grammar::SelfAlignment,
                _ => Grammar::ItemPlacement,
            };
            let axis = if info.parse_method == "parse_block" {
                Axis::Block
            } else {
                Axis::Inline
            };
            return alignment(value, grammar, axis).into();
        }
        _ => return Specified::Unported,
    };
    let kind = if percent {
        CalcKind::LengthPercentage
    } else {
        CalcKind::Length
    };
    or_math(
        length_percentage(value, words, negative, percent),
        value,
        kind,
    )
}

/// A whole value that is one math function (`calc()`, `min()`, …) when `parsed` left it to
/// the fallback. Stylo keeps the specified expression and clamps ranges only once computed.
/// A `url()`, a gradient or an `image-set()`.
fn any_image(value: &str) -> Specified {
    let mut parser = Parser::new(value);
    if let Ok(Token::Function(name)) = parser.next()
        && (name.eq_ignore_ascii_case("image-set")
            || name.eq_ignore_ascii_case("-webkit-image-set"))
    {
        let inner = parser.parse_nested_block(|p| {
            let start = p.position();
            while p.next().is_ok() {}
            Ok::<_, cssparser::ParseError<()>>(p.slice_from(start).to_owned())
        });
        return match inner {
            Ok(inner) if parser.is_exhausted() => values::image_set(&inner, any_image),
            _ => Specified::Parsed(None),
        };
    }
    match values::image(value) {
        Specified::Unported => wega_css_shapes::gradient(value),
        parsed => parsed,
    }
}

fn or_math(parsed: Specified, value: &str, kind: values::CalcKind) -> Specified {
    match parsed {
        Specified::Unported => values::math_function(value, kind),
        parsed => parsed,
    }
}

/// `writing-mode` keywords and their legacy aliases (Stylo `logical_geometry.rs`).
const WRITING_MODES: &[(&str, &[&str])] = &[
    ("horizontal-tb", &["lr", "lr-tb", "rl", "rl-tb"]),
    ("vertical-rl", &["tb", "tb-rl"]),
    ("vertical-lr", &[]),
];

/// A keyword enum value type (generated from Stylo's `#[derive(Parse)]` enums): one of its
/// keywords or their aliases, serialized as the keyword; a comma-separated list for list
/// properties.
fn keyword_enum(
    info: &Longhand,
    variants: &[(&'static str, &'static [&'static str])],
    value: &str,
) -> Option<String> {
    let one = |p: &mut Parser<'_>| -> Result<String, cssparser::ParseError<()>> {
        let ident = p.expect_ident()?.clone();
        variants
            .iter()
            .find(|(keyword, aliases)| {
                ident.eq_ignore_ascii_case(keyword)
                    || aliases.iter().any(|a| ident.eq_ignore_ascii_case(a))
            })
            .map(|(keyword, _)| (*keyword).to_owned())
            .ok_or_else(cssparser::ParseError::unexpected_token)
    };
    let mut parser = Parser::new(value);
    let values = parser
        .parse_entirely(|p| {
            if info.list {
                p.parse_comma_separated(one)
            } else {
                one(p).map(|k| vec![k])
            }
        })
        .ok()?;
    Some(values.join(", "))
}

/// `transition-property`: `none`, or a comma-separated list of property names (written in
/// their canonical, unaliased form) and other names except `none` (Stylo
/// `TransitionProperty`).
fn transition_property(value: &str) -> Specified {
    use wega_css_parser::properties_table::canonical_property;
    let mut parser = Parser::new(value);
    if parser
        .try_parse(|p| p.expect_ident_matching("none"))
        .is_ok()
        && parser.is_exhausted()
    {
        return Specified::Parsed(Some("none".into()));
    }
    let mut parser = Parser::new(value);
    let names = parser.parse_entirely(|p| {
        p.parse_comma_separated(|p| {
            let ident = p.expect_ident()?.clone();
            canonical_property(&ident)
                .or_else(|| values::custom_ident(&ident, &["none"]))
                .ok_or_else(cssparser::ParseError::<()>::unexpected_token)
        })
    });
    Specified::Parsed(names.ok().map(|n| n.join(", ")))
}

/// `outline-style`: `auto` or a `<border-style>` other than `hidden` (Stylo `OutlineStyle`).
fn outline_style(value: &str) -> Specified {
    let styles = KEYWORD_TYPES
        .iter()
        .find(|(name, _)| *name == "BorderStyle")
        .map(|(_, variants)| *variants)
        .unwrap_or_default();
    let mut parser = Parser::new(value);
    let parsed = parser.parse_entirely(|p| {
        let ident = p.expect_ident()?.clone();
        std::iter::once("auto")
            .chain(styles.iter().map(|(k, _)| *k).filter(|k| *k != "hidden"))
            .find(|k| ident.eq_ignore_ascii_case(k))
            .map(str::to_owned)
            .ok_or_else(cssparser::ParseError::<()>::unexpected_token)
    });
    Specified::Parsed(parsed.ok())
}

/// A keyword property (Stylo `single_keyword`): one of its keywords, ASCII
/// case-insensitively, serialized in lowercase; a comma-separated list for list properties.
fn keywords(info: &Longhand, value: &str) -> Option<String> {
    let one = |p: &mut Parser<'_>| -> Result<String, cssparser::ParseError<()>> {
        let ident = p.expect_ident()?.clone();
        info.keywords
            .iter()
            .find(|k| ident.eq_ignore_ascii_case(k))
            .map(|k| (*k).to_owned())
            .ok_or_else(cssparser::ParseError::unexpected_token)
    };
    let mut parser = Parser::new(value);
    let values = parser
        .parse_entirely(|p| {
            if info.list {
                p.parse_comma_separated(one)
            } else {
                one(p).map(|k| vec![k])
            }
        })
        .ok()?;
    Some(values.join(", "))
}

#[cfg(test)]
#[path = "native_values_tests.rs"]
mod tests;
