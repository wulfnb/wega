# layout/grid

**Status: IMPLEMENTED** — crate `wega-layout-grid`

## Purpose

CSS Grid layout.

## Responsibilities

- Row and column layout from sized tracks
- Item alignment, baselines, auto margins and static positions

Placement (`grid_placement`) and track sizing (`grid_tracks`) are in `layout/inline`, because intrinsic sizing needs both.

## Expected dependencies

`std` only for now (`foundation/*` deferred). Independent contract with plain input/output types: no dependency on `css/*`, `dom/*` or `graphics/*`; an adapter converts style and DOM data (precedent: `stylo_taffy` inside Blitz). Within this group: `layout/core`, `layout/inline`, `layout/block`.

## Dependencies to avoid

`css/*`, `dom/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*`; Blitz, Taffy or Parley types in public APIs.

## Current status

Implemented as `wega-layout-grid`, a member of the `engines` workspace, split out of the single `wega-layout` crate by formatting context (CSS engine modularization plan). Crates are layered with no cycles: `core` → `text` → `inline` → `block` → `flex`/`grid`/`table` → `engine` (`wega-layout`).

Actual dependencies: `wega-layout-core`, `wega-layout-inline`, `wega-layout-block`, `wega-style`, `wega-css-values`.

Deviations from the target: Builds on `ComputedStyle` (`wega-style`, `wega-css-values`) directly rather than a plain layout style from `adapters/style-layout` (target of the modularization plan). See [`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
