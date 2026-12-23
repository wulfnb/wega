# css/shapes

**Status: IMPLEMENTED** — crate `wega-css-shapes`

## Purpose

CSS shape values as the CSSOM serializes them: `clip-path`, `offset-path` and `d`, so
`element.style` and `cssText` read back exactly as Stylo writes them.

## Responsibilities

- `<basic-shape>`: `inset()`, `xywh()`, `rect()`, `circle()`, `ellipse()`, `polygon()`,
  `path()` and `shape()` (`shapes`, `shape_function`)
- SVG path data strings (`svg_path`), `<position>` inside shapes (`position`)
- The longhands, with `url()`, geometry and coord boxes and `ray()` (`properties`)
- [`Specified`]: a serialized value, invalid, or not ported (the caller falls back)

## Expected dependencies

`cssparser` and `wega-css-specified` (length-percentages, math functions).
`wega-css-parser` maps the three longhands to these parsers.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo 0.22.0 `values/specified/{basic_shape,svg_path,motion,svg}.rs` and
`values/generics/{basic_shape,motion}.rs` (MPL-2.0), with the Servo build's preferences
plus Wega's (`shape()` on; `ellipse()` corner radii and `url()` offset paths off). Each
module names its sources. `wega-engine`'s `native_values_serialize_as_stylo_does` test
checks every corpus value against Stylo.
