//! CSSOM serialization of style-rule selector lists (`CSSStyleRule.selectorText`), exactly as
//! Stylo serializes a parsed `SelectorList`.
//!
//! Ported from the `selectors` crate 0.41.0 (`src/parser.rs`: `parse_selector`,
//! `parse_compound_selector`, `parse_one_simple_selector`, `parse_qualified_name`,
//! `parse_attribute_selector`, `ToCss for Selector`/`Component`, `AnPlusB`) and from Stylo 0.22.0
//! (`servo/selector_parser.rs`), both MPL-2.0. The parse mirrors their validity rules and the
//! Servo build's preferences, with the extensions Wega's selector engine supports (`:has()`,
//! `:nth-child(An+B of S)` and the pseudo-classes/elements in [`crate::serialize_pseudo`]),
//! serialized the way the `selectors` crate serializes them.
use crate::parser::default_namespace;
use crate::serialize_names::{parse_attribute_selector, parse_type_selector};
use crate::serialize_pseudo::{functional_pseudo_class, pseudo_element, simple_pseudo_class};
use cssparser::{Delimiter, ParseError, Parser, Token, serialize_identifier};
use std::cell::Cell;

pub(crate) type PResult<T> = Result<T, ParseError<()>>;

pub(crate) fn invalid<T>() -> PResult<T> {
    Err(ParseError::unexpected_token())
}

/// `SelectorParsingState` of the `selectors` crate.
pub(crate) mod state {
    pub const SKIP_DEFAULT_NAMESPACE: u16 = 1 << 0;
    pub const AFTER_SLOTTED: u16 = 1 << 1;
    pub const AFTER_PART_LIKE: u16 = 1 << 2;
    pub const AFTER_NON_ELEMENT_BACKED_PSEUDO: u16 = 1 << 3;
    pub const AFTER_NON_STATEFUL_PSEUDO_ELEMENT: u16 = 1 << 4;
    /// Never set: no Servo pseudo-element reports `is_before_or_after()`.
    pub const AFTER_BEFORE_OR_AFTER_PSEUDO: u16 = 1 << 5;
    pub const AFTER_PSEUDO: u16 = AFTER_PART_LIKE
        | AFTER_SLOTTED
        | AFTER_NON_ELEMENT_BACKED_PSEUDO
        | AFTER_BEFORE_OR_AFTER_PSEUDO;
    pub const DISALLOW_COMBINATORS: u16 = 1 << 6;
    pub const DISALLOW_PSEUDOS: u16 = 1 << 7;
    pub const DISALLOW_RELATIVE_SELECTOR: u16 = 1 << 8;

    pub fn allows_part_or_slotted(s: u16) -> bool {
        s & (AFTER_PSEUDO | DISALLOW_PSEUDOS) == 0
    }
    pub fn allows_non_functional_pseudo_classes(s: u16) -> bool {
        s & (AFTER_SLOTTED | AFTER_NON_STATEFUL_PSEUDO_ELEMENT) == 0
    }
    pub fn allows_tree_structural_pseudo_classes(s: u16) -> bool {
        s & AFTER_PSEUDO == 0
    }
}
use state::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Relative {
    No,
    ForHas,
    ForNesting,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Combinator {
    Descendant,
    Child,
    NextSibling,
    LaterSibling,
    PseudoElement,
    Part,
    SlotAssignment,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `|`, `*|` or `prefix|`: a namespace that is serialized.
    ExplicitNamespace,
    /// The default namespace, implied or named by its prefix: never serialized.
    DefaultNamespace,
    Universal,
    RelativeAnchor,
    Other,
}

pub(crate) enum Component {
    Combinator(Combinator),
    Simple(Kind, String),
}

/// What [`parse_one_simple_selector`] found.
pub(crate) enum SimpleResult {
    /// A simple selector; `true` for `:host`, which ignores the default namespace.
    Simple(String, bool),
    /// A pseudo-element and whether it is element-backed (`::details-content`).
    PseudoElement(String, bool),
    Slotted(String),
    Part(String),
}

/// Parser-wide context: the `&` count (for implicit nesting) and the nesting depth.
pub(crate) struct Context {
    parents: Cell<u32>,
    depth: Cell<u32>,
}

/// Serialize the selector list of a style rule, or `None` if the rule would be dropped.
pub fn serialize_selector_list(text: &str) -> Option<String> {
    serialize(text, Relative::No)
}

/// Serialize the selector list of a nested style rule (CSS Nesting), parsed relative to its
/// parent: a selector without `&` gets an implicit leading `& `, and a leading combinator is
/// relative to `&`.
pub fn serialize_nested_selector_list(text: &str) -> Option<String> {
    serialize(text, Relative::ForNesting)
}

fn serialize(text: &str, relative: Relative) -> Option<String> {
    let context = Context {
        parents: Cell::new(0),
        depth: Cell::new(0),
    };
    let mut input = Parser::new(text);
    let list = input
        .parse_entirely(|input| parse_list(&context, input, 0, false, relative))
        .ok()?;
    Some(list.join(", "))
}

/// `SelectorList::parse_with_state`: each entry serialized; with `forgiving`, an invalid entry
/// is kept as its trimmed source text (`Component::Invalid`).
pub(crate) fn parse_list(
    cx: &Context,
    input: &mut Parser<'_>,
    state: u16,
    forgiving: bool,
    relative: Relative,
) -> PResult<Vec<String>> {
    if cx.depth.get() > 64 {
        return invalid();
    }
    cx.depth.set(cx.depth.get() + 1);
    let mut values = Vec::new();
    let result = loop {
        let selector = input.parse_until_before(Delimiter::Comma, |input| {
            let start = input.position();
            let mut selector = parse_selector(cx, input, state, relative);
            if forgiving && (selector.is_err() || input.expect_exhausted().is_err()) {
                input.expect_no_error_token()?;
                let raw = input.slice_from(start).trim();
                if contains_parent(raw) {
                    cx.parents.set(cx.parents.get() + 1);
                }
                selector = Ok(raw.to_owned());
            }
            selector
        });
        match selector {
            Ok(selector) => values.push(selector),
            Err(error) => break Err(error),
        }
        if input.next().is_err() {
            break Ok(values);
        }
    };
    cx.depth.set(cx.depth.get() - 1);
    result
}

/// `Selector::new_invalid`'s `check_for_parent`: whether any token, nested or not, is `&`.
fn contains_parent(text: &str) -> bool {
    fn walk(input: &mut Parser<'_>) -> bool {
        while let Ok(token) = input.next() {
            let block = match token {
                Token::Delim('&') => return true,
                Token::Function(_)
                | Token::ParenthesisBlock
                | Token::CurlyBracketBlock
                | Token::SquareBracketBlock => true,
                _ => false,
            };
            if block
                && input
                    .parse_nested_block(|i| Ok::<_, ParseError<()>>(walk(i)))
                    .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }
    walk(&mut Parser::new(text))
}

/// `parse_selector`, returning the serialization.
pub(crate) fn parse_selector(
    cx: &Context,
    input: &mut Parser<'_>,
    mut state: u16,
    relative: Relative,
) -> PResult<String> {
    let parents = cx.parents.get();
    let mut components = Vec::new();
    input.skip_whitespace();
    match relative {
        Relative::No => {}
        Relative::ForHas => {
            let combinator = try_parse_combinator(input);
            components.push(Component::Simple(Kind::RelativeAnchor, String::new()));
            components.push(Component::Combinator(
                combinator.unwrap_or(Combinator::Descendant),
            ));
        }
        Relative::ForNesting => {
            if let Ok(combinator) = try_parse_combinator(input) {
                cx.parents.set(cx.parents.get() + 1);
                components.push(Component::Simple(Kind::Other, "&".into()));
                components.push(Component::Combinator(combinator));
            }
        }
    }
    loop {
        if parse_compound_selector(cx, &mut state, input, &mut components)? {
            return invalid();
        }
        if state & AFTER_PSEUDO != 0 {
            break;
        }
        let Ok(combinator) = try_parse_combinator(input) else {
            break;
        };
        if state & DISALLOW_COMBINATORS != 0 {
            return invalid();
        }
        components.push(Component::Combinator(combinator));
    }
    if relative == Relative::ForNesting && cx.parents.get() == parents {
        cx.parents.set(parents + 1);
        components.splice(
            0..0,
            [
                Component::Simple(Kind::Other, "&".into()),
                Component::Combinator(Combinator::Descendant),
            ],
        );
    }
    Ok(to_css(&components))
}

/// `parse_inner_compound_selector` (`:host()`, `::slotted()`).
pub(crate) fn parse_inner_compound_selector(
    cx: &Context,
    input: &mut Parser<'_>,
    state: u16,
) -> PResult<String> {
    parse_selector(
        cx,
        input,
        state | DISALLOW_PSEUDOS | DISALLOW_COMBINATORS,
        Relative::No,
    )
}

fn try_parse_combinator(input: &mut Parser<'_>) -> Result<Combinator, ()> {
    let mut any_whitespace = false;
    loop {
        let before = input.state();
        match input.next_including_whitespace() {
            Err(_) => return Err(()),
            Ok(Token::WhiteSpace(_)) => any_whitespace = true,
            Ok(Token::Delim('>')) => return Ok(Combinator::Child),
            Ok(Token::Delim('+')) => return Ok(Combinator::NextSibling),
            Ok(Token::Delim('~')) => return Ok(Combinator::LaterSibling),
            Ok(_) => {
                input.reset(&before);
                return if any_whitespace {
                    Ok(Combinator::Descendant)
                } else {
                    Err(())
                };
            }
        }
    }
}

/// `ToCss for Selector` (CSSOM "serialize a selector"), over components in parse order.
fn to_css(components: &[Component]) -> String {
    let mut out = String::new();
    let mut combinators = components.iter().filter_map(|c| match c {
        Component::Combinator(c) => Some(*c),
        Component::Simple(..) => None,
    });
    fn simple(c: &Component) -> (Kind, &str) {
        match c {
            Component::Simple(kind, text) => (*kind, text.as_str()),
            Component::Combinator(_) => unreachable!(),
        }
    }
    let compounds = components.split(|c| matches!(c, Component::Combinator(_)));
    for compound in compounds {
        let Some(first) = compound.first() else {
            continue;
        };
        if simple(first).0 == Kind::RelativeAnchor {
            if let Some(c) = combinators.next() {
                write_combinator(&mut out, c, false);
            }
            continue;
        }
        let (can_elide_namespace, first_non_namespace) = match simple(first).0 {
            Kind::ExplicitNamespace => (false, 1),
            Kind::DefaultNamespace => (true, 1),
            _ => (true, 0),
        };
        let next = combinators.next();
        let only_universal = first_non_namespace == compound.len() - 1
            && !matches!(
                next,
                Some(Combinator::PseudoElement | Combinator::SlotAssignment)
            )
            && simple(&compound[first_non_namespace]).0 == Kind::Universal;
        for component in compound {
            let (kind, text) = simple(component);
            if !only_universal && kind == Kind::Universal && can_elide_namespace {
                continue;
            }
            out.push_str(text);
        }
        if let Some(c) = next {
            write_combinator(&mut out, c, true);
        }
    }
    out
}

fn write_combinator(out: &mut String, combinator: Combinator, prefix_space: bool) {
    let text = match combinator {
        Combinator::PseudoElement | Combinator::Part | Combinator::SlotAssignment => return,
        Combinator::Descendant => "",
        Combinator::Child => "> ",
        Combinator::NextSibling => "+ ",
        Combinator::LaterSibling => "~ ",
    };
    if prefix_space {
        out.push(' ');
    }
    out.push_str(text);
}

pub(crate) fn identifier(name: &str) -> String {
    let mut out = String::new();
    let _ = serialize_identifier(name, &mut out);
    out
}

/// `parse_compound_selector`; `Ok(true)` when empty.
fn parse_compound_selector(
    cx: &Context,
    state: &mut u16,
    input: &mut Parser<'_>,
    components: &mut Vec<Component>,
) -> PResult<bool> {
    input.skip_whitespace();
    let mut empty = !parse_type_selector(input, *state, components)?;
    while let Some(result) = parse_one_simple_selector(cx, input, *state)? {
        if empty
            && default_namespace().is_some()
            && *state & SKIP_DEFAULT_NAMESPACE == 0
            && !matches!(result, SimpleResult::Simple(_, true))
        {
            components.push(Component::Simple(Kind::DefaultNamespace, String::new()));
        }
        empty = false;
        let (combinator, text) = match result {
            SimpleResult::Simple(text, _) => {
                components.push(Component::Simple(Kind::Other, text));
                continue;
            }
            SimpleResult::Part(text) => {
                *state |= AFTER_PART_LIKE;
                (Combinator::Part, text)
            }
            SimpleResult::Slotted(text) => {
                *state |= AFTER_SLOTTED;
                (Combinator::SlotAssignment, text)
            }
            SimpleResult::PseudoElement(text, element_backed) => {
                *state |= if element_backed {
                    AFTER_PART_LIKE
                } else {
                    AFTER_NON_ELEMENT_BACKED_PSEUDO
                };
                // No Servo pseudo-element accepts state pseudo-classes.
                *state |= AFTER_NON_STATEFUL_PSEUDO_ELEMENT;
                (Combinator::PseudoElement, text)
            }
        };
        components.push(Component::Combinator(combinator));
        components.push(Component::Simple(Kind::Other, text));
    }
    Ok(empty)
}

/// `parse_one_simple_selector`: `None` (input not consumed) when not a simple selector.
fn parse_one_simple_selector(
    cx: &Context,
    input: &mut Parser<'_>,
    state: u16,
) -> PResult<Option<SimpleResult>> {
    let start = input.state();
    let Ok(token) = input.next_including_whitespace().cloned() else {
        input.reset(&start);
        return Ok(None);
    };
    let simple = |text: String| Ok(Some(SimpleResult::Simple(text, false)));
    match token {
        Token::IDHash(id) => {
            if state & AFTER_PSEUDO != 0 {
                return invalid();
            }
            simple(format!("#{}", identifier(&id)))
        }
        Token::Delim(delim @ ('.' | '&')) => {
            if state & AFTER_PSEUDO != 0 {
                return invalid();
            }
            if delim == '&' {
                cx.parents.set(cx.parents.get() + 1);
                return simple("&".into());
            }
            match input.next_including_whitespace() {
                Ok(Token::Ident(class)) => simple(format!(".{}", identifier(class))),
                _ => invalid(),
            }
        }
        Token::SquareBracketBlock => {
            if state & AFTER_PSEUDO != 0 {
                return invalid();
            }
            simple(input.parse_nested_block(parse_attribute_selector)?)
        }
        Token::Colon => {
            let (single_colon, next) = match input.next_including_whitespace()?.clone() {
                Token::Colon => (false, input.next_including_whitespace()?.clone()),
                t => (true, t),
            };
            let (name, functional) = match next {
                Token::Ident(name) => (name, false),
                Token::Function(name) => (name, true),
                _ => return invalid(),
            };
            let css2 = ["before", "after", "first-line", "first-letter"]
                .iter()
                .any(|n| name.eq_ignore_ascii_case(n));
            if single_colon && !css2 {
                return Ok(Some(if functional {
                    input.parse_nested_block(|i| functional_pseudo_class(cx, i, &name, state))?
                } else {
                    simple_pseudo_class(&name, state)?
                }));
            }
            if state & DISALLOW_PSEUDOS != 0
                || (state & AFTER_NON_ELEMENT_BACKED_PSEUDO != 0
                    && state & AFTER_BEFORE_OR_AFTER_PSEUDO == 0)
            {
                return invalid();
            }
            if functional && name.eq_ignore_ascii_case("part") {
                if !allows_part_or_slotted(state) {
                    return invalid();
                }
                let names = input.parse_nested_block(|input| {
                    let mut names = vec![identifier(&input.expect_ident()?.clone())];
                    while !input.is_exhausted() {
                        names.push(identifier(&input.expect_ident()?.clone()));
                    }
                    Ok::<_, ParseError<()>>(names)
                })?;
                return Ok(Some(SimpleResult::Part(format!(
                    "::part({})",
                    names.join(" ")
                ))));
            }
            if functional && name.eq_ignore_ascii_case("slotted") {
                if !allows_part_or_slotted(state) {
                    return invalid();
                }
                let selector =
                    input.parse_nested_block(|i| parse_inner_compound_selector(cx, i, state))?;
                return Ok(Some(SimpleResult::Slotted(format!(
                    "::slotted({selector})"
                ))));
            }
            let element = if functional {
                input.parse_nested_block(|i| pseudo_element(&name, Some(i)))?
            } else {
                pseudo_element(&name, None)?
            };
            // No Servo pseudo-element is valid after `::slotted()`.
            if state & AFTER_SLOTTED != 0 {
                return invalid();
            }
            Ok(Some(element))
        }
        _ => {
            input.reset(&start);
            Ok(None)
        }
    }
}
