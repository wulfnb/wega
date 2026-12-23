# css/queries

**Status: IMPLEMENTED** — crate `wega-css-queries`

## Purpose

Media query lists and `@container` conditions, parsed and serialized as the CSSOM serializes them (`@media` and `@import` preludes, `MediaList.mediaText`, `@container` preludes).

## Responsibilities

- `media_query_list`: a media query list as Stylo serializes it (invalid queries become `not all`; an empty list is empty)
- `container_condition`: an `@container` prelude as Stylo serializes it, or invalid
- `MediaList`, `MediaQuery`, `Condition`, `FeatureExpression`, `FeatureValue`, `ContainerConditions`: the parsed AST, so evaluation can move onto it later

## Expected dependencies

`cssparser`, `wega-css-syntax`, `wega-css-calc`.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Stylo.

## Current status

Ported from Stylo `media_queries/*`, `queries/*`, `servo/media_features.rs` and `stylesheets/container_rule.rs` (MPL-2.0); each module names its source. Preferences match Wega's Stylo: container queries on; `style()`, custom media and `-moz-pref()` off, so they are `<general-enclosed>`. Math functions `wega-css-calc` does not port make the result `Specified::Unported`. Evaluation stays in `wega-css-parser`'s `media.rs`. `wega-engine`'s `media_queries_serialize_as_stylo_does` test checks a corpus of several thousand lists and preludes against Stylo. See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
