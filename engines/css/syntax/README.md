# css/syntax

**Status: IMPLEMENTED** — crate `wega-css-syntax`

## Purpose

The shared result type and token helpers of the CSSOM value parsers.

## Responsibilities

- [`Specified`]: a serialized value, invalid, or not ported yet (the caller falls back)
- Token helpers: `single_token`, `components`, `idents`, `custom_ident`, `list`, `pair`
- `MATH_FUNCTIONS`: the math function names

## Expected dependencies

`cssparser` only.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Shared by `wega-css-calc`, `wega-css-color`, `wega-css-layout-values` and `wega-css-specified`. `wega-engine`'s `native_values_serialize_as_stylo_does` test checks every ported
longhand against Stylo. See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
