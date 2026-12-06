# css/cssom

**Status: IN PROGRESS** — crate `wega-css-cssom`

## Purpose

The CSSOM rule tree: a stylesheet's rules as `document.styleSheets` exposes them, with
`cssText` serialized as Stylo serializes it, and `insertRule()`/`deleteRule()` with Stylo's
errors (`HierarchyRequestError`, `InvalidStateError`, `IndexSizeError`, `SyntaxError`).

## Responsibilities

- Rule parsing (`parser.rs`): the `@import`/`@namespace`/`@layer` ordering states, CSS
  nesting with nested declarations rules, which rules a style rule may contain
- Style, `@media`, `@supports`, `@container`, `@layer`, `@import`, `@namespace` and
  `@keyframes` rules and their serialization
- [`Context`]: the caller supplies the value engine and the selector, media list and
  container condition serializers

## Expected dependencies

`cssparser`, `wega-css-parser` (`DeclarationBlock`, property table, the cascade's
`StyleSheet`), `wega-css-selectors`, `wega-css-specified`, `wega-css-supports`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `stylesheets/*` (MPL-2.0) and wired into the engine: `document.styleSheets`,
`insertRule()`/`deleteRule()` and DevTools rule inspection read the tree for every sheet it
ports; a rule with a value not ported yet (`CssRule::Unported`) leaves the sheet on Stylo.

`StyleSheet::cascade()` (`cascade.rs`) gives the native cascade its sheet from the tree, so a
sheet is parsed once: conditions, layers and namespaces come from the tree, and each style
rule's declarations from its block text as written (`CssRule::Style::source`), which the
cascade parses with its own declaration parser.

Checks in `wega-engine`: `native_rule_tree_matches_stylo` and `native_rule_edits_match_stylo`
compare the tree with Stylo's CSSOM; `cascade_from_tree_matches_cascade_from_text` compares
`cascade()` with the cascade parsing the sheet's text.
