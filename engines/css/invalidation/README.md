# css/invalidation

**Status: PARTIAL** — crate `wega-css-invalidation`

## Purpose

Style invalidation from DOM and stylesheet changes.

## Intended responsibilities

- Dependency tracking for selectors and attributes
- Restyle hints for changed subtrees

## Expected dependencies

`css/selectors`. No dependency on `dom/*` or `layout/*`: `layout/core` (`style_cache`) applies the answers to the document.

## Dependencies to avoid

`dom/*`, `layout/*`, `graphics/*`, `javascript/*`, `services/*`, `adapters/*` (Stylo is reached only through a future `adapters/stylo`); Blitz, V8. Also: `layout/invalidation` (coordinate via events, not imports).

## Current status

`Dependencies` collects the ids, classes, attributes and pseudo-classes that the selectors of
all style sheets look at. For a changed attribute, child list or text it returns a `Scope`:
nothing, the element, the contents of its parent, or the document, always with all descendants.
The scope may be too large, never too small; `wega/tests/native_restyle.rs` compares random
changes with pages styled from scratch, one kind of selector at a time.

`State` covers `:hover`, `:focus`, `:focus-within` and `:active`. An element that gains or loses
one restyles only if a compound selector with it could match the element by tag, id and classes.

Not yet: finer scopes than the parent's contents; changes of style sheets, which restyle the
document. See
[`css-engine-modularization-plan.md`](../../../docs/architecture/css-engine-modularization-plan.md).
