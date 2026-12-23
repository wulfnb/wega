# css/calc

**Status: IMPLEMENTED** — crate `wega-css-calc`

## Purpose

Numeric specified values as the CSSOM serializes them: math functions (`calc()`, `min()`, `round()`, `sin()`, …), lengths, numbers, integers and times.

## Responsibilities

- `math_function`: parse, simplify, type-check and serialize a math function for a `CalcKind`
- `length_percentage`, `number`, `time`, `opacity` and the other numeric value parsers

## Expected dependencies

`cssparser`, `wega-css-syntax`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `values/specified/calc.rs`, `values/generics/calc.rs` and the numeric types (MPL-2.0); each module names its source. The tests include WPT serialization and invalid-value cases. `wega-engine`'s `native_values_serialize_as_stylo_does` test checks every ported
longhand against Stylo. See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
