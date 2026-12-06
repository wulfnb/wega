# css/native-values

**Status: IMPLEMENTED** — crate `wega-css-native-values`

## Purpose

The native value engine of CSSOM declaration blocks: `NativeFirst` maps each longhand to its
ported value parser and parses and serializes shorthands natively, falling back to another
[`ValueEngine`] only where a value is not ported yet.

## Responsibilities

- Longhand dispatch by value type (`lib.rs`), keyword properties from the property table
- Native shorthands (`shorthands/`): box sides, borders, layers (`background`, `mask`),
  `transition`, `animation`, `font`, `flex`, `grid-row`/`-column`/`-area` and more

## Expected dependencies

`cssparser`, `wega-css-parser` (`ValueEngine`, property table), `wega-css-specified`,
`wega-css-shapes`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Shorthands are ported from Stylo `properties/shorthands.rs` (MPL-2.0). `wega-engine`'s
`native_values_serialize_as_stylo_does` and `native_shorthands_match_stylo` compare this
engine with Stylo. See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
