# css/supports

**Status: IMPLEMENTED** — crate `wega-css-supports`

## Purpose

`<supports-condition>` evaluation for `CSS.supports(conditionText)`, following Stylo's
grammar and the at-rules of its Servo build.

## Responsibilities

- `supports(condition, cx)`: `not`/`and`/`or`, declarations, `selector()`, `at-rule()`,
  `named-feature()`, and `<general-enclosed>` as false
- [`SupportsContext`]: the caller decides whether a declaration or selector is valid

## Expected dependencies

`cssparser` only.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `stylesheets/supports_rule.rs` (MPL-2.0). `wega-engine`'s
`native_supports_matches_stylo` compares it with Stylo. The stylesheet `@supports` path in
`wega-css-parser` is still separate and moves here with Phase 3 step 4.
