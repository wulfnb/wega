//! Pseudo-classes and pseudo-elements for [`crate::serialize`].
//!
//! Ported from the `selectors` crate 0.41.0 (`src/parser.rs`: `parse_functional_pseudo_class`,
//! `parse_simple_pseudo_class`, `parse_nth_pseudo_class`, `NthSelectorData`, `AnPlusB`) and
//! Stylo 0.22.0 (`servo/selector_parser.rs`: `ToCss for NonTSPseudoClass` and
//! `PseudoElement`), both MPL-2.0. Names Wega accepts beyond the Servo build (marked "Wega")
//! serialize as their lowercase name, the way the `selectors` crate writes pseudo-classes.
use crate::serialize::{
    Context, PResult, Relative, SimpleResult, identifier, invalid, parse_inner_compound_selector,
    parse_list, state::*,
};
use cssparser::Parser;

/// Servo's non-tree-structural pseudo-classes, then Wega's extra ones.
const NON_TS_PSEUDO_CLASSES: &[&str] = &[
    "active",
    "any-link",
    "autofill",
    "checked",
    "default",
    "defined",
    "disabled",
    "enabled",
    "focus",
    "focus-visible",
    "focus-within",
    "fullscreen",
    "hover",
    "indeterminate",
    "invalid",
    "link",
    "modal",
    "open",
    "optional",
    "out-of-range",
    "placeholder-shown",
    "popover-open",
    "read-only",
    "read-write",
    "required",
    "target",
    "user-invalid",
    "user-valid",
    "valid",
    "visited",
    "-moz-meter-optimum",
    "-moz-meter-sub-optimum",
    "-moz-meter-sub-sub-optimum",
    // Wega.
    "in-range",
    "target-within",
    "-webkit-autofill",
];

/// Servo's pseudo-elements (`true` when element-backed), then Wega's extra ones.
const PSEUDO_ELEMENTS: &[(&str, bool)] = &[
    ("before", false),
    ("after", false),
    ("backdrop", false),
    ("selection", false),
    ("file-selector-button", false),
    ("first-letter", false),
    ("marker", false),
    ("details-content", true),
    ("color-swatch", false),
    ("placeholder", false),
    ("slider-fill", false),
    ("slider-thumb", false),
    ("slider-track", false),
    ("-moz-progress-bar", false),
    // Wega.
    ("first-line", false),
    ("cue", false),
    ("grammar-error", false),
    ("spelling-error", false),
    ("target-text", false),
    ("view-transition", false),
    ("picker-icon", false),
    ("checkmark", false),
    ("column", false),
    ("scroll-marker", false),
    ("scroll-marker-group", false),
    ("scroll-button", false),
];

/// Wega's functional pseudo-elements besides `::part()` and `::slotted()`.
const FUNCTIONAL_PSEUDO_ELEMENTS: &[&str] = &[
    "highlight",
    "picker",
    "scroll-button",
    "cue",
    "view-transition-group",
    "view-transition-image-pair",
    "view-transition-old",
    "view-transition-new",
];

/// A pseudo-element after `::` (or a CSS2 one after `:`); `input` holds a functional one's
/// arguments, kept as written (trimmed).
pub(crate) fn pseudo_element(name: &str, input: Option<&mut Parser<'_>>) -> PResult<SimpleResult> {
    let lower = name.to_ascii_lowercase();
    let webkit = lower.starts_with("-webkit-");
    match input {
        None => {
            let element_backed = match PSEUDO_ELEMENTS.iter().find(|(n, _)| *n == lower) {
                Some((_, element_backed)) => *element_backed,
                None if webkit => false,
                None => return invalid(),
            };
            Ok(SimpleResult::PseudoElement(
                format!("::{}", identifier(&lower)),
                element_backed,
            ))
        }
        Some(input) => {
            if !webkit && !FUNCTIONAL_PSEUDO_ELEMENTS.contains(&lower.as_str()) {
                return invalid();
            }
            let start = input.position();
            while input.next().is_ok() {}
            let arguments = input.slice_from(start).trim();
            Ok(SimpleResult::PseudoElement(
                format!("::{}({arguments})", identifier(&lower)),
                false,
            ))
        }
    }
}

/// `parse_simple_pseudo_class`.
pub(crate) fn simple_pseudo_class(name: &str, state: u16) -> PResult<SimpleResult> {
    if !allows_non_functional_pseudo_classes(state) {
        return invalid();
    }
    let lower = name.to_ascii_lowercase();
    if allows_tree_structural_pseudo_classes(state) {
        let structural = [
            "first-child",
            "last-child",
            "only-child",
            "root",
            "empty",
            "scope",
            "host",
            "first-of-type",
            "last-of-type",
            "only-of-type",
        ];
        if structural.contains(&lower.as_str()) {
            return Ok(SimpleResult::Simple(format!(":{lower}"), lower == "host"));
        }
    }
    if !NON_TS_PSEUDO_CLASSES.contains(&lower.as_str()) {
        return invalid();
    }
    if state & AFTER_NON_ELEMENT_BACKED_PSEUDO != 0
        && !matches!(lower.as_str(), "active" | "hover" | "focus")
    {
        return invalid();
    }
    Ok(SimpleResult::Simple(format!(":{lower}"), false))
}

/// `parse_functional_pseudo_class`, inside the parentheses.
pub(crate) fn functional_pseudo_class(
    cx: &Context,
    input: &mut Parser<'_>,
    name: &str,
    state: u16,
) -> PResult<SimpleResult> {
    let lower = name.to_ascii_lowercase();
    let simple = |text: String| Ok(SimpleResult::Simple(text, false));
    let inner = state | SKIP_DEFAULT_NAMESPACE | DISALLOW_PSEUDOS;
    match lower.as_str() {
        "nth-child" | "nth-of-type" | "nth-last-child" | "nth-last-of-type" => {
            if !allows_tree_structural_pseudo_classes(state) {
                return invalid();
            }
            let (a, b) = cssparser::parse_nth(input)?;
            let mut out = format!(":{lower}({})", an_plus_b(a, b));
            // `of S` (Wega): the Servo build has `layout.css.nth-child-of.enabled` off.
            if !lower.ends_with("of-type")
                && input.try_parse(|i| i.expect_ident_matching("of")).is_ok()
            {
                let list = parse_list(cx, input, inner, false, Relative::No)?;
                out.pop();
                out += &format!(" of {})", list.join(", "));
            }
            return simple(out);
        }
        // `:matches()` and `:-webkit-any()` (Wega) are `:is()`.
        "is" | "where" | "matches" | "-webkit-any" => {
            let list = parse_list(cx, input, inner, true, Relative::No)?;
            let name = if lower == "where" { "where" } else { "is" };
            return simple(format!(":{name}({})", list.join(", ")));
        }
        // `:has()` (Wega): the Servo build has `layout.css.has-selector.enabled` off.
        "has" => {
            if state & (DISALLOW_RELATIVE_SELECTOR | AFTER_PSEUDO) != 0 {
                return invalid();
            }
            let inner = inner | DISALLOW_RELATIVE_SELECTOR;
            let list = parse_list(cx, input, inner, false, Relative::ForHas)?;
            return simple(format!(":has({})", list.join(", ")));
        }
        // `:host-context()` (Wega) parses like `:host()`.
        "host" | "host-context" => {
            if !allows_tree_structural_pseudo_classes(state) {
                return invalid();
            }
            let selector = parse_inner_compound_selector(cx, input, state)?;
            return Ok(SimpleResult::Simple(format!(":{lower}({selector})"), true));
        }
        "not" => {
            let list = parse_list(cx, input, inner, false, Relative::No)?;
            return simple(format!(":not({})", list.join(", ")));
        }
        _ => {}
    }
    if state & (AFTER_NON_ELEMENT_BACKED_PSEUDO | AFTER_SLOTTED) != 0 {
        return invalid();
    }
    let after_part = state & AFTER_PART_LIKE != 0;
    match lower.as_str() {
        "lang" if !after_part => simple(format!(
            ":lang({})",
            identifier(&input.expect_ident_or_string()?.clone())
        )),
        "state" => simple(format!(
            ":state({})",
            identifier(&input.expect_ident()?.clone())
        )),
        // Wega.
        "dir" => {
            let direction = input.expect_ident()?.to_ascii_lowercase();
            if direction != "ltr" && direction != "rtl" {
                return invalid();
            }
            simple(format!(":dir({direction})"))
        }
        _ => invalid(),
    }
}

/// `ToCss for AnPlusB`.
fn an_plus_b(a: i32, b: i32) -> String {
    match (a, b) {
        (0, 0) => "0".into(),
        (1, 0) => "n".into(),
        (-1, 0) => "-n".into(),
        (_, 0) => format!("{a}n"),
        (0, _) => format!("{b}"),
        (1, _) => format!("n{b:+}"),
        (-1, _) => format!("-n{b:+}"),
        (_, _) => format!("{a}n{b:+}"),
    }
}
