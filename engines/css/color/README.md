# css/color

**Status: IMPLEMENTED** — crate `wega-css-color`

## Purpose

`<color>` specified values as the CSSOM serializes them: keywords, hex, every color function, relative colors, `color-mix()`, `light-dark()` and system colors.

## Responsibilities

- `color`, `caret_color`, `color_scheme`, `scrollbar_color`

## Expected dependencies

`cssparser`, `wega-css-syntax`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `values/specified/color.rs` and `color/` (MPL-2.0). Math functions inside a color are not ported yet. `wega-engine`'s `native_values_serialize_as_stylo_does` test checks every ported
longhand against Stylo. See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
