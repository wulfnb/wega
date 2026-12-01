//! Anchor positioning: `position-area` and `position-try-fallbacks`.
//!
//! Ported from Stylo `values/specified/position.rs` (`PositionArea`, `PositionAreaKeyword`,
//! `PositionAreaAxis`, `PositionAreaTrack`, `PositionTryFallbacksList`,
//! `PositionTryFallbacksItem`, `DashedIdentAndOrTryTactic`, `PositionTryFallbacksTryTactic`),
//! `values/generics/position.rs` (`TreeScoped`) and `values/mod.rs` (`DashedIdent`), MPL-2.0.
//!
//! Both grammars are made only of identifiers and commas, so every value is either parsed
//! and serialized here or invalid; nothing is left to the fallback engine.
use super::Specified;
use cssparser::Parser;

/// Encoding of a keyword, as Stylo's `PositionAreaKeyword`: `[0z xxx yyy]`, where `z` is
/// "resolve against the element's own writing mode", `xxx` the axis and `yyy` the track.
type Keyword = u8;

const AXIS_SHIFT: u8 = 3;
const SELF_WM: u8 = 1 << 6;

// `PositionAreaAxis`.
const HORIZONTAL: u8 = 0b000;
const VERTICAL: u8 = 0b001;
const X: u8 = 0b010;
const Y: u8 = 0b011;
const BLOCK: u8 = 0b110;
const INLINE: u8 = 0b111;
const INFERRED: u8 = 0b100;
const NO_AXIS: u8 = 0b101;

// `PositionAreaTrack`.
const START: u8 = 0b001;
const SPAN_START: u8 = 0b011;
const END: u8 = 0b100;
const SPAN_END: u8 = 0b110;
const CENTER: u8 = 0b010;
const SPAN_ALL: u8 = 0b111;

const fn kw(axis: u8, track: u8) -> Keyword {
    (axis << AXIS_SHIFT) | track
}

const NONE: Keyword = kw(NO_AXIS, 0);
const KW_SPAN_ALL: Keyword = kw(NO_AXIS, SPAN_ALL);

/// Every `PositionAreaKeyword` with its CSS name.
const KEYWORDS: &[(&str, Keyword)] = &[
    ("none", NONE),
    ("center", kw(NO_AXIS, CENTER)),
    ("span-all", KW_SPAN_ALL),
    ("start", kw(INFERRED, START)),
    ("end", kw(INFERRED, END)),
    ("span-start", kw(INFERRED, SPAN_START)),
    ("span-end", kw(INFERRED, SPAN_END)),
    ("left", kw(HORIZONTAL, START)),
    ("right", kw(HORIZONTAL, END)),
    ("top", kw(VERTICAL, START)),
    ("bottom", kw(VERTICAL, END)),
    ("x-start", kw(X, START)),
    ("x-end", kw(X, END)),
    ("y-start", kw(Y, START)),
    ("y-end", kw(Y, END)),
    ("block-start", kw(BLOCK, START)),
    ("block-end", kw(BLOCK, END)),
    ("inline-start", kw(INLINE, START)),
    ("inline-end", kw(INLINE, END)),
    ("span-left", kw(HORIZONTAL, SPAN_START)),
    ("span-right", kw(HORIZONTAL, SPAN_END)),
    ("span-top", kw(VERTICAL, SPAN_START)),
    ("span-bottom", kw(VERTICAL, SPAN_END)),
    ("span-x-start", kw(X, SPAN_START)),
    ("span-x-end", kw(X, SPAN_END)),
    ("span-y-start", kw(Y, SPAN_START)),
    ("span-y-end", kw(Y, SPAN_END)),
    ("span-block-start", kw(BLOCK, SPAN_START)),
    ("span-block-end", kw(BLOCK, SPAN_END)),
    ("span-inline-start", kw(INLINE, SPAN_START)),
    ("span-inline-end", kw(INLINE, SPAN_END)),
    ("self-start", SELF_WM | kw(INFERRED, START)),
    ("self-end", SELF_WM | kw(INFERRED, END)),
    ("span-self-start", SELF_WM | kw(INFERRED, SPAN_START)),
    ("span-self-end", SELF_WM | kw(INFERRED, SPAN_END)),
    ("self-x-start", SELF_WM | kw(X, START)),
    ("self-x-end", SELF_WM | kw(X, END)),
    ("self-y-start", SELF_WM | kw(Y, START)),
    ("self-y-end", SELF_WM | kw(Y, END)),
    ("self-block-start", SELF_WM | kw(BLOCK, START)),
    ("self-block-end", SELF_WM | kw(BLOCK, END)),
    ("self-inline-start", SELF_WM | kw(INLINE, START)),
    ("self-inline-end", SELF_WM | kw(INLINE, END)),
    ("span-self-x-start", SELF_WM | kw(X, SPAN_START)),
    ("span-self-x-end", SELF_WM | kw(X, SPAN_END)),
    ("span-self-y-start", SELF_WM | kw(Y, SPAN_START)),
    ("span-self-y-end", SELF_WM | kw(Y, SPAN_END)),
    ("span-self-block-start", SELF_WM | kw(BLOCK, SPAN_START)),
    ("span-self-block-end", SELF_WM | kw(BLOCK, SPAN_END)),
    ("span-self-inline-start", SELF_WM | kw(INLINE, SPAN_START)),
    ("span-self-inline-end", SELF_WM | kw(INLINE, SPAN_END)),
];

/// `PositionAreaType`: the high-level grammar group of a keyword or pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    Physical,
    Logical,
    SelfLogical,
    Inferred,
    SelfInferred,
    Common,
    None,
}

fn axis(k: Keyword) -> u8 {
    (k >> AXIS_SHIFT) & 0b111
}

fn is_physical(axis: u8) -> bool {
    axis & 0b100 == 0
}

/// `PositionAreaAxis::is_canonically_first`.
fn is_canonically_first(axis: u8) -> bool {
    axis != INFERRED && axis & 1 == 0
}

fn name(k: Keyword) -> &'static str {
    KEYWORDS
        .iter()
        .find(|(_, code)| *code == k)
        .map_or("none", |(name, _)| name)
}

/// `PositionAreaKeyword::group_type`.
fn group(k: Keyword) -> Group {
    let self_wm = k & SELF_WM != 0;
    match axis(k) {
        NO_AXIS if k == NONE => Group::None,
        NO_AXIS => Group::Common,
        INFERRED if self_wm => Group::SelfInferred,
        INFERRED => Group::Inferred,
        a if is_physical(a) => Group::Physical,
        _ if self_wm => Group::SelfLogical,
        _ => Group::Logical,
    }
}

/// `PositionAreaKeyword::parse` (derived: one identifier, any ASCII case).
fn parse_keyword(input: &mut Parser) -> Result<Keyword, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    KEYWORDS
        .iter()
        .find(|(name, _)| ident.eq_ignore_ascii_case(name))
        .map(|(_, code)| *code)
        .ok_or(())
}

/// A `<position-area>` value: Stylo's `PositionArea`, where `second` is `NONE` when absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    first: Keyword,
    second: Keyword,
}

impl Area {
    /// `PositionArea::get_type`.
    fn group(&self) -> Group {
        let first = group(self.first);
        let second = group(self.second);
        if matches!(second, Group::None | Group::Common) {
            return first;
        }
        if first == Group::Common {
            return second;
        }
        if first != second {
            return Group::None;
        }
        let first_axis = axis(self.first);
        if first_axis != INFERRED
            && is_canonically_first(first_axis) == is_canonically_first(axis(self.second))
        {
            return Group::None;
        }
        first
    }

    /// `PositionArea::parse_internal`. Like Stylo, a second token that is not a keyword is
    /// left unconsumed for the caller to reject.
    fn parse(input: &mut Parser, allow_none: bool) -> Result<Self, ()> {
        let mut first = parse_keyword(input)?;
        if first == NONE {
            return if allow_none {
                Ok(Self {
                    first: NONE,
                    second: NONE,
                })
            } else {
                Err(())
            };
        }
        let mut second = match input.try_parse(parse_keyword) {
            Ok(NONE) => return Err(()),
            Ok(second) => second,
            Err(()) => {
                return Ok(Self {
                    first,
                    second: NONE,
                });
            }
        };
        let pair = Self { first, second }.group();
        if pair == Group::None {
            return Err(());
        }
        // Span-all is the default for pairs with a canonical order, so it is dropped.
        if matches!(pair, Group::Physical | Group::Logical | Group::SelfLogical) {
            if second == KW_SPAN_ALL {
                second = NONE;
            } else if first == KW_SPAN_ALL {
                first = second;
                second = NONE;
            }
        }
        if first == second {
            second = NONE;
        }
        let mut result = Self { first, second };
        result.canonicalize_order();
        Ok(result)
    }

    /// `PositionArea::canonicalize_order`.
    fn canonicalize_order(&mut self) {
        let first_axis = axis(self.first);
        if is_canonically_first(first_axis) || self.second == NONE {
            return;
        }
        let second_axis = axis(self.second);
        if first_axis == second_axis {
            return;
        }
        if is_canonically_first(second_axis) || (second_axis == NO_AXIS && first_axis != INFERRED) {
            std::mem::swap(&mut self.first, &mut self.second);
        }
    }

    /// The derived `ToCss`: the second keyword is skipped when `none`.
    fn serialize(&self) -> String {
        if self.second == NONE {
            name(self.first).to_owned()
        } else {
            format!("{} {}", name(self.first), name(self.second))
        }
    }
}

/// Runs `parse` over the whole of `value`: its serialization, or `None` if it fails or
/// leaves input behind (as Stylo's `parse_entirely`).
fn entirely(value: &str, parse: impl FnOnce(&mut Parser) -> Result<String, ()>) -> Specified {
    let mut parser = Parser::new(value);
    let parsed = parse(&mut parser).ok().filter(|_| parser.is_exhausted());
    Specified::Parsed(parsed)
}

/// `position-area`: `none` or one or two `<position-area>` keywords, validated and put in
/// canonical order as Stylo does (dropping a redundant `span-all` or repeated keyword).
pub fn position_area(value: &str) -> Specified {
    entirely(value, |p| Area::parse(p, true).map(|area| area.serialize()))
}

/// `PositionTryFallbacksTryTacticKeyword`.
const TACTICS: &[&str] = &[
    "flip-block",
    "flip-inline",
    "flip-start",
    "flip-x",
    "flip-y",
];

/// `PositionTryFallbacksTryTactic::parse`: one to five distinct flip keywords, in order.
fn parse_tactic(input: &mut Parser) -> Result<Vec<&'static str>, ()> {
    let mut result = Vec::new();
    for _ in 0..TACTICS.len() {
        let Ok(tactic) = input.try_parse(|i| {
            let ident = i.expect_ident().map_err(|_| ())?;
            TACTICS
                .iter()
                .find(|t| ident.eq_ignore_ascii_case(t))
                .copied()
                .ok_or(())
        }) else {
            break;
        };
        if result.contains(&tactic) {
            return Err(());
        }
        result.push(tactic);
    }
    if result.is_empty() {
        return Err(());
    }
    Ok(result)
}

/// `DashedIdent::parse`: an identifier starting with `--` (case-sensitive), serialized.
fn parse_dashed_ident(input: &mut Parser) -> Result<String, ()> {
    let ident = input.expect_ident().map_err(|_| ())?;
    if !ident.starts_with("--") {
        return Err(());
    }
    let mut out = String::new();
    cssparser::serialize_identifier(ident, &mut out).map_err(|_| ())?;
    Ok(out)
}

/// `DashedIdentAndOrTryTactic`: `<dashed-ident> || <try-tactic>`, serialized as the ident
/// then the tactic whatever the written order.
fn parse_ident_and_or_tactic(input: &mut Parser) -> Result<String, ()> {
    let mut ident: Option<String> = None;
    let mut tactic: Vec<&str> = Vec::new();
    loop {
        if ident.is_none()
            && let Ok(parsed) = input.try_parse(parse_dashed_ident)
        {
            ident = Some(parsed);
            continue;
        }
        if tactic.is_empty()
            && let Ok(parsed) = input.try_parse(parse_tactic)
        {
            tactic = parsed;
            continue;
        }
        break;
    }
    if ident.is_none() && tactic.is_empty() {
        return Err(());
    }
    Ok(ident
        .into_iter()
        .chain(tactic.into_iter().map(str::to_owned))
        .collect::<Vec<_>>()
        .join(" "))
}

/// `PositionTryFallbacksItem::parse` (derived): the first variant that parses.
fn parse_item(input: &mut Parser) -> Result<String, ()> {
    if let Ok(item) = input.try_parse(parse_ident_and_or_tactic) {
        return Ok(item);
    }
    Area::parse(input, false).map(|area| area.serialize())
}

/// `position-try-fallbacks`: `none` or a comma-separated list of `<dashed-ident> ||
/// <try-tactic>` or `<position-area>` items (Stylo `PositionTryFallbacksList`).
pub fn position_try_fallbacks(value: &str) -> Specified {
    entirely(value, |input| {
        if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
            return Ok("none".into());
        }
        let mut items = vec![parse_item(input)?];
        while input.try_parse(|i| i.expect_comma()).is_ok() {
            items.push(parse_item(input)?);
        }
        Ok(items.join(", "))
    })
}

#[cfg(test)]
#[path = "anchor_tests.rs"]
mod tests;
