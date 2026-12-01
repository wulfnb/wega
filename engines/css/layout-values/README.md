# css/layout-values

**Status: IMPLEMENTED** — crate `wega-css-layout-values`

## Purpose

Layout specified values as the CSSOM serializes them.

## Responsibilities

- `display` and box values (`aspect-ratio`, `flex-wrap`, `line-clamp`, `overflow-clip-margin`, corner shapes)
- Alignment, grid lines, grid track lists and template areas
- Positions and transforms

## Expected dependencies

`cssparser`, `wega-css-syntax`, `wega-css-calc`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `values/specified/*` and `values/generics/*` (MPL-2.0); each module names its source. `wega-engine`'s `native_values_serialize_as_stylo_does` test checks every ported
longhand against Stylo. See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
