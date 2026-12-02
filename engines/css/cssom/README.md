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

`cssparser`, `wega-css-parser` (`DeclarationBlock`, property table), `wega-css-specified`,
`wega-css-supports`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `stylesheets/*` (MPL-2.0). `wega-engine`'s `native_rule_tree_matches_stylo`
and `native_rule_edits_match_stylo` compare it with Stylo's CSSOM. Not wired into the engine
yet: `@font-face`, `@property` and `@font-feature-values` are still `CssRule::Unported`, and
native selector and media query serialization are in progress.
