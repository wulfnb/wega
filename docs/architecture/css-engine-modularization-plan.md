# Wega CSS engine: modularization and Blitz/Stylo-referenced port

Status: IN PROGRESS. Phases 0–2 are done. Phase 3 is implemented: Stylo is out of the page worker (2026-12-22); its closing checks are listed at the end of Phase 3. Phase 4 is in progress.

## Why

The native engine (`engines/native`, crate `wega-native`) became the only renderer in
`71938eb`. Real sites exposed a long tail of CSS defects:
- Rules were dropped by one unknown pseudo-class.
- `@layer`, `@supports` and `@property` were ignored.
- Color spaces, logical properties, range media queries and units were missing.
- `border-color` and `border-width` shorthands were silently ignored.
- `z-index: calc()` was ignored.

Most were fixed one at a time while debugging Google, Hacker News, Wikipedia and
edudia.in. The causes are structural, and they will keep producing bugs:

1. **One crate does everything.** `css.rs` (3,973 lines) and `syntax.rs` (1,425 lines)
   mix values, parsing, selectors, cascade, the UA sheet and property application.
   `layout.rs` is 2,873 lines. This contradicts `module-map.md`, which already plans
   independent `css/*`, `layout/*` and `graphics/*` crates.
2. **Declarations stay strings until the cascade.** `apply_declaration` re-parses every
   value when it is applied, and on failure drops it with no diagnostic. Shorthands are
   half-expanded. Stylo's model avoids this whole class of bugs: it parses every
   property into a typed specified value at parse time and expands shorthands into
   longhands.
3. **The CSS source is a Stylo round-trip.** `native_stylesheet_text` re-serializes
   Stylo's CSSOM, so anything Stylo rejects (for example `:has()`) never reaches Wega.
   Stylo's serialization quirks also leak in: `color-mix()` loses `in oklab`, and
   shorthands are merged.
4. **No conformance gate.** The "real-world" tests use hand-written fixtures. Nothing
   measures Wega against WPT the way Blitz does (`blitz/wpt/runner`).

Decision (owner): keep a Wega-owned CSS engine. Use Stylo (`engines/vendor/blitz/stylo`,
MPL-2.0, the same license as Wega) and Blitz (`/home/wolverine/my/blitz`, MIT/Apache-2.0)
as the behavioral and structural reference. Do not use Stylo for style resolution.

## Target crates (per `module-map.md`)

| Crate (path) | Owns | Ported from / reference |
|---|---|---|
| `wega-css-values` (`css/values`) | Typed values: length, percentage, `calc()`/`min()`/`max()`/`clamp()`, number, angle, color (all color spaces, `color-mix`), image (url, gradients), shadow, transform, grid track. Specified-to-computed conversion. | `stylo/values/{specified,computed}/*`, `cssparser-color` |
| `wega-css-parser` (`css/parser`) | Tokenizer glue, stylesheet, rule and at-rule structures (`@media`, `@layer`, `@supports`, `@property`, `@font-face`, `@import`, `@container`, nesting). **Property table:** one typed `parse` per longhand, shorthand to longhand expansion, CSS-wide keywords. | `stylo/properties/*` (longhand/shorthand definitions), `stylo/stylesheets/*`, `stylo/media_queries`, `stylo/queries` |
| `wega-css-selectors` (`css/selectors`) | Selector AST, parser, specificity and matching through an `ElementView` trait (no DOM dependency). Includes pseudo-elements and `:has` with relative selectors. | `selectors` crate (`parser.rs`, `matching.rs`, `bloom.rs`) |
| `wega-css-style` (`css/style-engine`) | Cascade (origins, layers, importance, scoping), UA stylesheet, presentational hints, custom properties and `var()`, `@property` registrations, inheritance, `ComputedStyle` built from per-family structs. | `stylo/rule_tree`, `stylo/applicable_declarations.rs`, `stylo/custom_properties.rs`. Blitz: `blitz-dom/src/stylo/{presentational_hints.rs,user_agent.rs}` and `assets/default.css` |
| `wega-css-cache` (`css/cache`) | Rule hashing by id, class and tag (selector map), descendant bloom filter, style sharing. | `stylo/selector_map.rs`, `stylo/sharing/*`, `selectors/bloom.rs` |
| `wega-css-invalidation` (`css/invalidation`) | Restyle hints for DOM and attribute changes and stylesheet changes. | `stylo/invalidation/*` |
| `wega-layout-*` (`layout/{core,block,inline,flex,grid,text}`) | Layout from **plain input types** (`LayoutStyle`), split by formatting context: block and floats, inline and text, flex, grid, table, intrinsic sizing. | Taffy algorithms (block, flex, grid), Blitz `blitz-dom/src/layout/*` (inline, table, replaced) |
| `wega-display-list` (`graphics/display-list`) | Display items, stacking contexts, painting order. | `blitz-paint` |
| `wega-adapter-style-layout` (`adapters/`) | `ComputedStyle` to `LayoutStyle` conversion. This is the only crate that depends on both. | `stylo_taffy/convert.rs` |
| `wega-adapter-dom-css` (`adapters/`) | `ElementView` implemented for `WegaDocument` (state, attributes, siblings). | `blitz-dom/src/stylo/dom.rs`, `wega/src/document/selectors.rs` |

### Rules
- Contract crates (`css/*`, `layout/*`, `graphics/display-list`) depend only on `std`,
  `cssparser`, `parley`, `kurbo` and `peniko`, plus lower crates in their own group.
  Integration happens only in `adapters/*`.
- **Size budgets:** source files of 600 lines or fewer, and crates of about 3k lines or
  fewer. Property handling is split by family (`box`, `border`, `background`, `text`,
  `font`, `flex`, `grid`, `position`, `effects`), one module each.
- **No silent drops.** A declaration that fails to parse reports a CSS diagnostic
  (property, value, location) through the existing `WEGA_DIAGNOSTIC` channel.
- Every ported module names its reference source in its module doc comment, and
  `engines/vendor/sources.json` / `NOTICE` record what was ported (Stylo is MPL-2.0,
  Blitz is MIT/Apache-2.0).

## Phases

Each phase ends with:
- `cargo test` passing for the native suites.
- No drop in the WPT pass rate.
- Google (legacy page), Hacker News, Wikipedia and edudia.in rendering at least as well
  as before, compared against Chrome screenshots with `examples/render_url`.

### Phase 0: Conformance and reference gates (before any refactor)
1. Check out WPT at Blitz's pin (`blitz/wpt/WPT_COMMIT` = `92d37954…`) into
   `~/my/wpt`. This needs a git clone of web-platform-tests, about 1 GB.
2. Add `engines/tools/wpt-runner`, modeled on `blitz/wpt/runner`: reftests and
   testharness tests, run in-process through `wega_engine::View` (as `render_url`
   does). It records pass/fail per test to JSON.
3. Baseline these suites: `css/selectors`, `css/css-cascade`, `css/css-color`,
   `css/css-values`, `css/mediaqueries`, `css/css-conditional`,
   `css/css-variables`, `css/css-logical`, `css/css-flexbox`, `css/css-grid`,
   `css/CSS2/floats`, `css/CSS2/tables`, `css/css-backgrounds`.
4. Add a real-site corpus test (saved HTML and CSS snapshots of the four sites plus
   Chrome reference PNGs). Fix the Chrome path in `tests/support/native_visual.rs`
   (macOS only today) so the comparisons also run on Linux.

**Phase 0 status (2026-11-21):**
- WPT: a sparse checkout of about 140 MB at `~/my/wpt`, pinned to Blitz's commit.
- Runner: `engines/tests/compatibility/wpt-runner` (crate `wega-wpt-runner`). It runs child
  processes with crash and hang isolation and gates on `baseline.json`.
- Site corpus: `wega/tests/native_site_corpus.rs` with `fixtures/site_corpus/`. Frozen snapshots
  of Google (the consent page Chrome receives), Hacker News, Wikipedia, edudia.in and example.com,
  plus Chrome references captured by `tests/support/site_snapshot.mjs`. Geometry, size and pixel
  scores are recorded in `scores.json`.
- The Chrome comparison tests find Chrome on Linux through `native_visual::chrome_binary()`.
- Findings already fixed:
  - Percentage heights against an auto-height container now behave as `auto` (CSS 2.1 §10.5).
  - The root element resolves percentage heights against the viewport.
  - Overflow on `body` and `html` propagates to the viewport.
  - Fixed and absolute boxes escape overflow clips outside their containing-block chain.
  - UA input and textarea borders and padding now match Chrome.

  Together these made the Google consent dialog render.
- Findings still open:
  - Stylo's `AtomicRefCell` panics with "already immutably borrowed" after many Views in one
    process. This is state leaking across Views, and more support for Phase 3.
  - SVG children report empty client rects.
  - Font fallback for Verdana is wider than Chrome's.
  - `::after` is not generated.
  - The viewport ignores `overflow:hidden`.
- WPT baseline (`baseline.json`), 7,628 tests:
  - 1,858 pass (24.4%), and 11,544 of 28,711 subtests pass (40.2%).
  - Of the rest, 4,628 fail, 867 time out, 270 are errors and 5 crash.
  - The weakest suites are CSS2 tables (4%), css-grid (17%) and mediaqueries (29%).
- Still left to close Phase 0:
  - [ ] The full `cargo test -p wega-native -p wega-engine` run. Don't run it alongside the WPT
    runner: together they ran out of memory. Deferred to the end of Phase 1.
  - [x] `native_accessibility.rs:76`: option selectedness lived only in JS (`_selected`, since
    round 13), so native readers saw the `selected` attribute. It now lives in `WegaDocument`
    (`option_selected`), like checkedness. The next assertion (input width) now expects
    Chrome's 218 px.
  - [ ] Re-record the site scores with `WEGA_UPDATE_SITE_SCORES=1`. Deferred to the end of Phase 1.
  - [x] Clippy with `-D warnings` (engines workspace) and `wega-architecture-check` (0 violations
    before Phase 1).
  - [x] Commit (`969f183`).

### Phase 1: Mechanical split (no behavior change)
1. Create the crates above and move code:
   - `values` ← the value types in `css.rs`/`syntax.rs`
   - `parser` ← `syntax.rs` plus the media and at-rule parts of `css.rs`
   - `selectors` ← selector types and matching
   - `style` ← cascade, UA sheet, hints, `apply_declaration`
   - layout split by formatting context
   - `display-list` ← `display_list.rs`
2. Keep `wega-native` as a thin re-export facade until `wega-engine` is moved over, then
   delete it.
3. Gate: all tests and WPT results identical.

Done (2026-11-21), test gate pending:

| Crate | Directory | From |
|---|---|---|
| `wega-css-values` | `css/values` | value types and `calc` from `css.rs`/`syntax.rs`; value parts of `graphics.rs` |
| `wega-css-selectors` | `css/selectors` | selector types, matching, selector parsing |
| `wega-css-parser` | `css/parser` | rules and at-rules, declarations, media, shorthands, `var()` |
| `wega-style` | `css/style-engine` | `ComputedStyle`, cascade, `apply_declaration`, UA sheet, hints, `computed.rs` |
| `wega-layout` | `layout/core` | `layout.rs` as modules per formatting context; `text.rs`, `controls.rs` |
| `wega-display-list` | `graphics/display-list` | `display_list.rs`; `hit_test_node` |
| `wega-image` | `graphics/image` | `images/`; SVG parts of `graphics.rs` |

- `wega-native` is deleted:
  - `wega-engine` and `wega-adapter-blitz` import the new crates directly.
  - `wega_engine::native_engine::css` groups the four CSS crates for embedders.
  - `NativeResources` moved to `wega_layout::resources`.
  - The vendored `blitz-dom` imports image payloads from `wega-image`.
    `wega-owned-images.patch` is updated, and `verify-engine-vendor.py` passes.
  - `wega-native`'s tests moved: `images.rs` to `wega-image`; `owned_pipeline.rs` and
    `benchmark.rs` to `wega-display-list`. The Blitz-independence test now checks
    `wega-display-list`, which depends on every pipeline crate.
- Moved items are identical after normalizing whitespace and visibility, except four
  deliberate edits:
  - `ClipPath::path` takes a `kurbo::Rect`, so values do not depend on `wega-dom`.
  - The cascade sets the viewport through `set_viewport()`.
  - `hit_test_node` moved to display-list, which breaks the layout ↔ display-list cycle.
  - `paint_context` builds the `kurbo::Rect` for `ClipPath::path`.
- Clippy with `-D warnings` is clean.
- Known deviations, now exit criteria for later phases:
  - **Architecture check ARCH-003 violations:** `wega-layout -> wega-dom`,
    `wega-display-list -> wega-layout` and `wega-display-list -> wega-dom`.
    `adapters/style-layout` and `adapters/dom-css` remove these.
  - **The checker's contract list still names a single `wega-css` crate**, so
    `wega-css-selectors -> wega-dom` and `wega-style -> wega-dom` are not reported yet.
  - **Formatting contexts are mutually recursive through `layout_box`**, so they are modules,
    not crates, until a dispatch trait exists. (Resolved 2026-11-26, see below.)
  - **Two files exceed 600 lines**, each a single function: `apply.rs` (687) and
    `block.rs` (653). (Both now under 600.)

Follow-up (2026-11-26): **budgets and the layout split.**
- **Layout is one crate per formatting context**, layered with no cycles: `wega-layout-core`
  (box tree, box model, layout context) → `-text` → `-inline` (with intrinsic sizing) →
  `-block` (with floats and the container sizing flex, grid and table share) →
  `-flex`/`-grid`/`-table` → `wega-layout` (`layout/engine`). Formatting contexts recurse
  through `wega_layout_core::layout_box`, which calls the dispatcher `wega-layout` installs in
  the layout context, so the crates no longer need each other. `wega-layout`'s public API is
  unchanged. `block.rs` is under 600 lines (form-control text centering moved out).
- **CSSOM value parsers moved to `wega-css-values`** (`specified`, one module per family),
  as the target table says; `wega-css-parser` keeps only the longhand-to-parser mapping.
- **Files over 600 lines split:** `color.rs` (the `color()` spaces and the tests moved out),
  `typed.rs` (tests) and `rules.rs` (`@supports` moved to `supports.rs`).
- **Crate sizes** (non-test, non-generated lines): `wega-css-values` about 3,050 and
  `wega-css-parser` about 3,100, against the 3k budget.
- Still open: layout reads `ComputedStyle` and `wega-dom` directly (ARCH-003); a plain
  `LayoutStyle` from `adapters/style-layout` removes that.

### Phase 2: Typed property model (the structural fix)
1. In `css/parser`, add a property table modeled on Stylo's longhand/shorthand
   definitions. Each entry has a typed `parse(&mut Parser) -> Result<SpecifiedValue>`,
   and shorthands expand to longhands at parse time.
2. Declarations become `PropertyDeclaration` enums, not strings. `var()`-dependent
   declarations stay token streams, substituted at compute time (as in Stylo's
   `custom_properties.rs`).
3. The cascade applies typed values, so `apply_declaration`'s string re-parsing goes
   away.
4. Port property families in priority order of real-site impact:
   1. box model and position
   2. color and background
   3. border and outline
   4. font and text
   5. flex and grid
   6. transforms and effects
   7. animations and transitions (computed only)
5. Gate: the WPT `css-cascade`, `css-values`, `css-color` and `css-variables` pass
   rates rise. Unsupported properties appear in diagnostics.

Progress (2026-11-21), step 1 of the port order (box and position), test gate pending:
- **Types:** `wega_css_parser::PropertyDeclaration` (`typed.rs`). `Declaration::new`
  parses the value once, at stylesheet parse time, into `Declaration::typed`:
  - `Parsed::Typed` for ported longhands.
  - `Parsed::Invalid` for ported longhands with bad values.
  - `Parsed::Deferred` for everything still on the string path: unported families,
    shorthands, logical properties, CSS-wide keywords, `var()` and `currentcolor`.
- **Ported longhands:**
  - `display`, `position`, `box-sizing`, `visibility`, `pointer-events`
  - widths and heights with their min/max variants
  - margin and padding longhands, `top`, `right`, `bottom`, `left`
  - `z-index`, `float`, `clear`, `overflow-x`, `overflow-y`
- **Cascade:** applies `Typed` declarations with `apply_typed` (no re-parse), skips
  `Invalid` ones, and sends `Deferred` ones to `apply_declaration` as before.
  Presentational hints are parsed when matched.
- **Behavior change (spec fix):** an invalid `float`, `clear` or `z-index` used to reset
  the property to its initial value. It is now dropped, so the previous cascaded value
  wins (CSS Syntax §5.4.4 / CSS Cascade §4). All other ported properties keep their
  exact previous acceptance rules: the typed parsers call the same value parsers.
- **Diagnostics:** `StyleSheet::unsupported` was collected but never reported. `wega-engine`
  now emits each entry once per document as a `css` warning `WEGA_DIAGNOSTIC`:
  - unsupported properties
  - invalid values (`invalid value:<property>: <value>`)
  - unsupported at-rules and selectors
  - viewport-relative typography
- **Steps 2–6 (2026-11-22):** color and background, border, font and text, flex and grid,
  transforms and effects.
  - 64 longhands are typed. Values that depend on the element (`em` borders, gaps,
    `border-spacing`, `line-height` lengths) stay specified and are resolved in
    `apply_typed`.
  - Math functions with viewport units are deferred at parse time;
    `PropertyDeclaration::parse_value` types them once the viewport is known.
  - `apply_declaration` maps logical properties and shorthands, then calls
    `parse_value`. Its 64 string arms for ported properties are deleted, so `apply.rs`
    went from 687 to 293 lines.
  - Still strings (each needs a real parser first):
    - shorthands: `margin`, `padding`, `border*`, `background`, `mask`, `overflow`,
      `grid-template`, `grid-area`
    - `border-radius`
    - `background-image` (gradients need `currentcolor`)
    - `font-size`, which the cascade special-cases
    - `grid-row`/`grid-column` and their start/end longhands, which depend on each other
  - `clip-path`, `transform`, `box-shadow` and `font-style` keep their exact previous
    behavior: their parsers return `None` for valid values that aren't painted yet, so
    "invalid" can't be told apart from "unsupported".
  - Site corpus scores are identical before and after.
- **Step 7 (animations):** nothing to port. The native engine has no animation or
  transition properties yet.

### Phase 3: Own stylesheet source and CSSOM
1. Parse stylesheets from their original source text in `css/parser`. Drop the Stylo
   re-serialization (`native_stylesheet_text`).
2. Back the CSSOM (`insertRule`, `cssText` and so on) with Wega's stylesheet model.
3. Retire Stylo from the worker, and with it the duplicated parse and memory cost.
4. Gate: CSSOM tests (`round15`, `inspector_styles`, `css`) pass. `:has()` and
   anything else Stylo rejected now apply.

Progress (2026-11-22): **tried and reverted.**
- **What was tried:** feeding the native engine the original stylesheet text (`b473723`).
- **Results:** `:has()` worked and the site corpus didn't change. But the full WPT run found
  37 baseline regressions; all 37 pass again with Stylo's text.
- **Cause:** Stylo used to validate the CSS before the native engine saw it, and the native
  parsers are more lenient than Stylo. Examples:
  - mixed-unit `rgb()`/`hsl()`
  - invalid media types
  - `@supports` edge cases
  - `revert`/`revert-layer`
  - negative `background-size`
  - some selectors
- **Reverted in:** the commit after `ad3f036`.
- **Re-landing condition:** the native parsers must reject these first. With the source text
  re-enabled, every one of these tests must pass:
  - `css/css-backgrounds/background-size-with-negative-value.html`
  - `css/css-cascade/revert-layer-001.html`
  - `css/css-cascade/revert-layer-002.html`
  - `css/css-cascade/revert-layer-006.html`
  - `css/css-cascade/revert-layer-007.html`
  - `css/css-cascade/revert-rule-layer.html`
  - `css/css-cascade/revert-val-001.html`
  - `css/css-color/relative-currentcolor-rec2020-02.html`
  - `css/css-color/t421-rgb-func-no-mixed-f.xht`
  - `css/css-color/t422-rgba-func-no-mixed-f.xht`
  - `css/css-color/t424-hsl-parsing-f.xht`
  - `css/css-color/t425-hsla-parsing-f.xht`
  - `css/css-conditional/at-supports-020.html`
  - `css/css-conditional/at-supports-026.html`
  - `css/css-conditional/css-supports-013.xht`
  - `css/css-conditional/css-supports-014.xht`
  - `css/css-conditional/css-supports-039.xht`
  - `css/css-flexbox/balance/balance-002.html`
  - `css/css-flexbox/flex-basis-004.html`
  - `css/css-flexbox/relayout-image-load.html`
  - `css/css-grid/alignment/grid-gutters-002.html`
  - `css/css-grid/alignment/grid-gutters-004.html`
  - `css/css-grid/alignment/grid-gutters-006.html`
  - `css/css-values/angle-units-001.html`
  - `css/css-values/attr-IACVT.html`
  - `css/css-values/calc-rgb-percent-001.html`
  - `css/css-variables/revert-rule-to-var.html`
  - `css/css-variables/variable-declaration-11.html`
  - `css/css-variables/variable-declaration-12.html`
  - `css/css-variables/variable-declaration-13.html`
  - `css/mediaqueries/mq-invalid-media-type-001.html`
  - `css/mediaqueries/mq-invalid-media-type-002.html`
  - `css/mediaqueries/mq-invalid-media-type-004.html`
  - `css/mediaqueries/mq-invalid-media-type-layer-001.html`
  - `css/selectors/dir-selector-ltr-002.html`
  - `css/selectors/selectors-attr-white-space-001.html`
  - `css/selectors/x-pseudo-element.html`

Progress (2026-11-26): **step 1 re-landed.** The native engine parses the original
stylesheet text again (`b473723`), after the native parsers were made to reject what the
spec rejects:
- **Colors:** CSS Color 4 grammar for `rgb()`/`hsl()`/`hwb()` (no mixed legacy numbers and
  percentages, hue units), `calc()`/`min()`/`max()`/`clamp()` channels, unclamped `hsl()`,
  `color()` with the predefined spaces (`rec2020` uses the 2.4 gamma), relative
  `color(from …)`, and `color-mix(in srgb, …)` mixing encoded values, rounded once.
- **Media queries:** `only`, `not`, `and`, `or` and `layer` are not media types; invalid
  queries never match.
- **`@supports`:** syntax errors drop the rule (leftover tokens, `and`/`or` mixed without
  parentheses, `or(`); declaration tests check the value, allowing `!important`.
- **Selectors:** unknown pseudo-elements invalidate the list (`-webkit-` ones are kept, as
  Chrome does); `:dir()` takes only `ltr`/`rtl`; attribute selectors accept `[|a]` and
  `[*|a]`, not whitespace around `|`.
- **Values:** negative `flex-basis`, gaps and `background-size` are invalid; `flex-wrap`
  keywords; gradient angle units are validated at parse time; `grid-gap` aliases;
  `flex-flow` is now supported.
- **Cascade:** `revert`, `revert-layer` and `revert-rule`; `var()` fallbacks reject a
  top-level `;` or `!`; `attr()` substitution with IACVT; `currentcolor` inside values, and
  a `currentcolor`-relative `background-color` re-resolves when inherited.

Results (Linux, comparing the source text with Stylo's text at `2384b98`):
- All 37 acceptance tests pass.
- `flex-flow` now taking effect exposed missing flex layout, which is ported after Taffy
  (the layout engine Blitz uses): multi-line `align-content` (`normal` stretches lines),
  `flex-wrap: balance` (Taffy's balancing dynamic program, without its zero-sized-item
  rule) and `wrap-reverse`, and flex axes that follow `writing-mode` and `direction`.
  Logical properties map by writing mode and direction, percentage gaps resolve at layout,
  and a vertical-writing-mode flex container with `width: auto` fits its content.
- No regressions: the 1,858 baseline-passing tests, the full `css-flexbox` suite (362 →
  441 passing) and `css-logical` + `css-grid` (464 → 478) were compared test by test.
- `relayout-image-load` is timing-dependent: it fails when run alone with either text.
- The CSSOM gates (`round15_acceptance`, `inspector_styles`, `native_real_css_gaps`) pass,
  and the ignored `css` tests fail identically with either text.

Progress (2026-11-26): **steps 2–3, part 1 of 4: DOM selector queries.**
Steps 2–3 run in four parts, each compared test by test with the previous commit:
1. `querySelector`/`matches`/`closest` on `wega-css-selectors` (done).
2. Inline styles (`element.style`) with a native serializer, together with `CSS.supports`.
   Moving `CSS.supports` alone broke feature detection (container-query tests stop at
   `CSS.supports("container-type: size")`) and would disagree with `element.style`;
   `supports_text`/`supports_property_value` are ready in `css/parser`.
3. The CSSOM rule tree (`cssRules`, `insertRule`, `cssText`).
4. Stylesheet loading and DevTools inspection, then removing Stylo from the worker.

Part 1 adds to `wega-css-selectors`: a real `:scope`, `:nth-child(An+B of S)`, type
selectors that keep their case (case-insensitive only on HTML elements) and attribute names
likewise, HTML's case-insensitive attribute values, `*|E`/`|E`/`ns|E` with `@namespace`
(default namespace rules for `:is()`/`:where()`/`:not()`, top of sheet only), `:empty`
ignoring comments, parentless elements as only children, and the pseudo-classes and
pseudo-elements Stylo accepted. Invalid selectors (and other `SyntaxError:` native errors)
throw a `SyntaxError` `DOMException`.

Results: selector API, `css/selectors` and `css/cssom` files 316 → 395 passing, subtests
4,813 → 5,536, no regressions. The 1,858 baseline tests and `css/css-conditional` show none
either; `css-cascade/parsing/supports-import-parsing.html` times out only under parallel load.

Part 2, first step (2026-11-26): `element.style` runs on a native CSSOM declaration block
(`css/parser/src/block.rs`): parsing with `!important` precedence, `setProperty`/
`removeProperty` with Stylo's logical-group reordering, `cssText` with shorthand
recombination (including `all`), `var()` shorthands with pending longhands, CSS-wide
keywords, and `length`/`item()`/`getPropertyPriority()` from the block (they were guessed
from `cssText`). The property table (names, aliases, shorthands, keywords, inheritance,
logical groups) is generated from Stylo's metadata by `tools/css-properties/generate.py`.
Values go through `NativeFirst`: keyword properties are native, other value types still use
Stylo (`StyloValues`) until ported. `parsing/` suites and `css/cssom`: 68 more subtests
pass, none lost against the previous commit.

Part 2, value types (2026-12-01): every longhand value type has a native parser (parts of
some grammars, such as math functions inside colors, still fall back to Stylo), and most
shorthands parse and serialize natively (not yet `grid`/`grid-template`). Ported
from Stylo 0.22.0, each module naming its source:
- **Crates:** `wega-css-syntax` (the `Specified` result and token helpers),
  `wega-css-calc` (math functions, lengths, numbers), `wega-css-color` (every color
  function, relative colors, `color-mix()`, `light-dark()`), `wega-css-layout-values`
  (display, alignment, grid templates, positions, transforms), `wega-css-shapes`
  (`clip-path`, `offset-path`, `d`) and `wega-css-specified`
  (the rest, re-exporting the others); `wega-css-native-values` holds `NativeFirst` and the shorthands.
- **Checks:** `native_values_serialize_as_stylo_does` and `native_shorthands_match_stylo`
  compare every longhand and shorthand over a corpus of edge cases with Stylo, with the
  production Stylo preferences on. Deliberate differences: standard keywords Stylo's Servo
  build compiles out (listed in `WEGA_ONLY`), and `writing-mode` (behind a preference Wega
  leaves off), which has its own unit test.
- **`CSS.supports(conditionText)`** is native (`wega-css-supports`, Stylo's grammar):
  declarations validate as in `element.style`, `selector()` uses `wega-css-selectors` in a
  strict mode without forgiving `:is()`/`:where()` lists, and `at-rule()` knows the at-rules
  of the Servo build. `native_supports_matches_stylo` compares it with Stylo; the one
  difference is `selector(:has(…))`, which Wega implements.
- **Results:** no WPT test lost against the previous commit in `css/cssom`, `css/css-color`,
  `css/css-values`, the `parsing/` suites and `css-grid`.

Part 4, the cascade reads the rule tree (2026-12-04): for every sheet the native tree ports,
`wega_css_cssom::StyleSheet::cascade()` gives the native cascade its sheet, so the sheet is
parsed once and edited sheets no longer go through Stylo's serialization. Conditions, layers,
namespaces, `@import`, `@font-face` and `@property` come from the tree; each style rule keeps
its block text (`CssRule::Style::source`), which the cascade parses with its own declaration
parser, because it applies shorthands as authored. Sheets the tree does not port keep the
text path.
- `cascade_from_tree_matches_cascade_from_text` compares the two over 480 sheets (the CSSOM
  corpora and the site fixtures' `<style>` sheets); every site sheet matches. Intended
  differences, all where the tree follows Stylo: invalid `@property` rules and `@font-face`
  descriptors are dropped, media features with `calc()` parse, and rules whose selectors all
  use a `-webkit-` pseudo-element Stylo rejects are dropped.
- WPT `css-cascade`, `mediaqueries`, `css-conditional`, `css-namespaces`, `css-fonts` and
  `cssom`: 925 tests in common, 6 better (`mediaqueries/mq-calc-00*`), none worse.
- Not yet: the cascade ignores nested style rules and `@container`, as before.

Part 4, value fallbacks on real sites (2026-12-04): no value on the site fixtures goes to
Stylo any more. Ported: `-webkit-gradient()` (rewritten into a modern linear or radial
gradient as Stylo does: direction from the two points, stops as sorted percentages, mirrored
for a shrinking radial), `-webkit-line-clamp` (Stylo's legacy syntax: a positive integer or
`none`), and the size keywords `-webkit-fill-available` and `stretch` (other keywords are
invalid rather than left to Stylo). Still with Stylo, and not seen on the sites: math functions
inside colors, `@font-face` and `@property` descriptors and `-webkit-line-clamp`, `scroll()`
and `view()`, transform types and `var()` in `@property` initial values, `image-set()`.
WPT `css-images`, `css-sizing`, `css-overflow`, `css-backgrounds` and `cssom`: 1,752 tests in
common, no change.

Part 4, value fallbacks in the corpus (2026-12-04): no value Stylo accepts in the corpus of
`native_values_serialize_as_stylo_does` goes to Stylo any more, and the test now asserts it.
Ported: math functions as whole values and inside positions, transform functions (lengths,
factors, angles), `translate`, `scale`, `transform-origin`, `fit-content()`, dash arrays,
`border-image-slice`/`-width`/`-outset` items (a number tried before a length, as Stylo does),
`aspect-ratio`, `font-width`, counters, grid lines (Stylo checks `0` and `1` on literals only)
and `line-clamp`; `-webkit-gradient()` with math (a math stop stays a `calc()` percentage and
sorts as Stylo's comparison does); images in `content`; `image-set()`; `symbols()`; and
`scroll()`/`view()` timelines. Still with Stylo: invalid values some parsers leave to it rather
than reject (they must answer "invalid" before Stylo goes), math functions Stylo cannot
simplify at parse time, math inside colors, and the `@font-face`/`@property` descriptor cases
above. WPT `css-values`, `css-backgrounds`, `css-transforms`, `css-sizing`, `cssom`,
`css-images`, `css-grid`, `css-lists`, `css-content`, `css-overflow` and `css-fonts`: 4,732
tests, no change (the tests that differed between runs, script deadlines on a loaded machine,
give the same result for both builds when rerun side by side).

Part 4, invalid values answered natively (2026-12-04): a value the native parsers reject no
longer goes to Stylo to be rejected there. `native_values_serialize_as_stylo_does` now fails
on any corpus value, valid or not, left to the fallback, except the four in `KNOWN_FALLBACKS`:
`sibling-index()` in math (tree-counting functions are not in the calc port) and `anchor()`
/ `anchor-size()` (valid only in some properties, not checked yet).
- For lengths, numbers and the other simple types (`SIMPLE_TYPES` in `wega-css-native-values`),
  what a parser leaves unanswered is invalid unless a part is a math function that does not
  simplify at parse time or an anchor function.
- Infinite numbers serialize as Stylo does (`infinity * 1px`, `calc::dimension`).
- Hashless colors (`color: 0`) are invalid: the CSSOM path parses as a no-quirks document,
  as its Stylo fallback did. Quirks mode for CSSOM values is still to do.
- Ported on the way: `image(<color>)`, `paint()`, `image-set()` in `cursor`, math in cursor
  hotspots; `cross-fade()` and `light-dark()` images are invalid (their preferences are off).
- The number of `line-height` takes percentages hinted as lengths (Stylo
  `parse_line_height_number`, `CalcKind::LineHeightNumber`), so `calc(10% / 20%)` is a valid
  number that stays with Stylo (typed arithmetic) rather than an invalid value.
WPT `css-values`, `css-color`, `css-backgrounds`, `css-sizing` and `cssom`: 2,596 tests in
common, no change.

Part 4, the rest of the math functions (2026-12-06): `wega-css-calc` parses every math
function Stylo does, so values with math no longer go to Stylo; only `anchor()` and
`anchor-size()` are left in `KNOWN_FALLBACKS`.
- **Typed arithmetic:** products and quotients of dimensions fold when every factor is known
  in its canonical unit (`calc(2px / 1px)` is `calc(2)`, `calc(1in / 1px)` is `calc(96)`);
  otherwise they stay as written (`calc(1em / 1px)`, `calc(10% / 20%)` in `line-height`).
- **Tree-counting functions:** `sibling-index()` and `sibling-count()` are number leaves
  that nothing folds into (Stylo's `Leaf::TreeCountingFunction`: no value at parse time, so
  `abs()`, `sign()`, `round()`, comparisons and products stop at them). Media and container
  queries reject them (no element), through `math_function_without_element`.
- **`progress([no-clamp] value, start, end)`:** folded when the three arguments share a
  unit, clamped to `[0, 1]` unless `no-clamp`.
- **`rotate`** takes math angles and axis numbers, which went to Stylo before. A math axis
  number is never zero nor parallel to an axis (Stylo compares literal numbers only); a
  reversed axis negates a math angle in place (`negated_math_function`, Stylo `Angle::neg`).
  Stylo's debug build asserts when that negation puts a `Negate` node at the root
  (`calc(sibling-index() * 1deg)` on `-1 0 0`), so the corpus leaves those out and a unit
  test pins the release output.
WPT `css-values`, `css-color`, `css-backgrounds`, `css-sizing` and `cssom`: 2,596 tests, no
change.

Part 4, anchor functions (2026-12-06): no value in the corpus goes to the Stylo fallback any
more (`KNOWN_FALLBACKS` is gone). `anchor()` and `anchor-size()` are ported
(`wega-css-calc::anchor`): whole values and inside math functions, with Stylo's fallbacks (a
lone length as written, a calculation simplified with its own `calc()`; an `anchor()` side
percentage simplified in place of its fallback), `inset` taking both, sizes and margins
`anchor-size()`, and `anchor-size()` falling back to the property's own value. Stylo's
`layout.css.anchor-positioning.enabled` is off in Wega (layout has no anchor positioning), so
they are invalid there as in Stylo: `wega_css_native_values::set_anchor_positioning` mirrors
the preference. `anchor_functions_with_the_preference_on` (ignored: it flips process-wide
preferences, so it runs alone) turns both on and compares the corpus, with 46 anchor cases;
they all match. WPT `css-values` and `css-sizing`: 1,281 tests, no change.

Stylo retired from the worker (2026-12-22, `e32c3c3`); it is now a dev-dependency, the oracle of
the differential tests. WPT comparison with the commit before (`352fee5`), both built and run on
macOS (2026-12-23), default suites and `css/cssom`: 7,908 tests, 2,234 → 2,230 passing, 9
results different.
- **Regression, fixed:** some parsers still answered "unported" for values Stylo had been
  parsing: math functions in `filter`, `cubic-bezier()`, `steps()`, `matrix()`, `repeat()`,
  font settings, `oblique`, `font-size-adjust` and `add()`, and `linear()` easing altogether.
  The differential corpus had no such values; it now does.
- **Not a regression:** reftests using a web font failed at random. The runner did not repaint
  while waiting, so a stylesheet arriving after the first paint had its font requested only by
  the final one. It now paints whenever the view needs it.
- **Still to do before closing Phase 3:**
  - [ ] Rerun the WPT comparison with these fixes, and `css/css-fonts` (not in the sparse checkout).
  - [ ] Look into the 42 tests of `baseline.json` that fail on macOS both before and after.
  - [ ] Rerun the console flood test on an idle machine, and the macOS CI job.

### Phase 4: Layout fidelity, ported per formatting context
Driven by WPT flexbox, grid, floats and tables plus the site corpus. Replace
approximations made during the bug-fix rounds:
- float line shortening (currently a narrowed containing block)
- per-corner `border-radius`
- inset shadows
- generated content for `::before`/`::after`
- `filter: blur()`
- gradient text through `background-clip: text`

Progress (2026-11-22):
- **Done: per-corner `border-radius`.**
  - `ComputedStyle::border_radii` holds four `(px, %)` corners from the shorthand
    (1–4 values) or the corner longhands. The old precedence hack, which ignored a
    longhand after the shorthand, is gone; the cascade decides.
  - `LayoutBox::radii()` resolves percentages and scales overlapping radii down
    (CSS Backgrounds 3 §5.5).
  - Display items carry `kurbo::RoundedRectRadii`, and padding-box clips subtract each
    corner's adjacent borders.
  - Still approximated: elliptical radii use their horizontal value, and blurred
    shadows use the largest corner.
- **Done in Phase 3 (2026-11-26):** multi-line `align-content`, `flex-wrap: balance`,
  `wrap-reverse`, and writing-mode-aware flex axes. Block and inline layout still ignore
  vertical writing modes.
- **Done: `::before` and `::after` (2026-12-23).**
  - `css/values/content.rs` parses `content` and `quotes`; `style-engine/pseudo.rs` runs the
    cascade for a pseudo-element; `layout/core/generated.rs` builds its box.
  - Supported: strings, `attr()`, `var()`, quotes with nesting (also the default marks of `q`),
    every `display` type, floats and positioning, `getComputedStyle(element, "::before")`.
  - A generated box has a key derived from its element (`NodeKey::before`/`after`). Hit testing
    answers with the element; the element's own rectangles do not include the box.
  - Absolutely positioned children no longer turn an inline parent into a block or split its
    line, and are now laid out inside inline boxes, against the inline box if it is positioned.
  - Not yet: `counter()`/`counters()`, images in `content` (both reported as invalid values),
    `::marker`, and quote marks by language.
- **Done: floats (2026-12-23).**
  - `layout/core/floats.rs` keeps the floats of one block formatting context; every block in it
    shares them. `layout/text/floats.rs` shortens each line beside them, and
    `layout/block/floats.rs` places floats, including those that start inside a line.
  - Block boxes keep their full width beside a float; only their lines are shortened. Boxes that
    start a formatting context move beside or below it. `clear` and margin collapsing follow
    CSS 2.1 §8.3.1 and §9.5.
  - WPT, 15 layout suites (6,378 tests, this machine): 1,485 → 1,615 passing tests, together
    with generated content. Lost: five tests that passed by luck and need unsupported features
    (multicol, `quotes: match-parent`, MathML `display`, `::marker`), and
    `CSS2/floats/float-nowrap-4`.
  - Fixed on the way: assigning deeply nested `innerHTML` took quadratic time.
- **Done: shadows, `filter` and gradient text (2026-12-23).**
  - `css/values/effects.rs` parses them; `graphics/display-list/effects.rs` paints them.
  - `box-shadow` paints every layer, outer and inset, with `currentcolor` and corners that
    follow the spread.
  - `filter` supports every function except `url()`, and makes a stacking context.
  - `background-clip: text` masks the real background with the glyphs instead of painting them
    in the gradient's middle color. `-webkit-text-fill-color` is new.
  - An inline box now has one fragment per line, not one per text run, so its background and
    `getClientRects()` no longer split at a nested element.
  - Not yet: `backdrop-filter`, `text-shadow`, `url()` filters; blurred outer shadows still use
    the largest corner; neither a filter nor a transform contains fixed descendants.
- **Done: tables, grid and flex alignment (2026-12-23).**
  - Tables: `layout/core/table_grid.rs` and `layout/inline/table_columns.rs` (cell grid and
    column widths), `layout/table/table.rs` (rows, captions, collapsed borders).
  - Grid: `layout/inline/grid_placement.rs` (named lines and areas, spans, dense and column
    flow, auto-repeat), `layout/inline/grid_tracks.rs` (CSS Grid 2 §12) and `layout/grid`.
  - Flex: `align-self`, auto margins, baselines, minimum and maximum sizes, `order`.
  - Absolutely positioned boxes are laid out by their containing block once its size is final;
    a transform or filter makes one.
  - Contents of a stretched flex or grid item resolve percentage heights
    (`layout/core/indefinite.rs`).
- **Done: text and values the sites needed (2026-12-23).**
  - `line-height: normal` from font metrics, `letter-spacing`, `word-spacing`,
    `font-size-adjust`, `text-wrap`, the `lh` unit, nested math functions, em-based default
    margins, and Chrome's default fonts and their metric equivalents. This also settled the
    Verdana fallback width and the Google card.
  - `css/values/transform.rs`: percentages in `transform`; `translate`, `rotate` and `scale`.
  - SVG child elements have client rects.
  - A viewport with `overflow: hidden` scrolls for scripts only.
- WPT, 11 layout suites (7,203 tests, this machine): 2,439 → 2,842 passing between the table
  work and the first Phase 5 round. Most of the 69 lost tests need subgrid or
  grid-lanes and passed by luck.
- **Done: `aspect-ratio` (2026-12-23).**
  - `layout/core/ratio.rs` turns a content size on one axis into one on the other;
    `layout/inline/ratio.rs` gives automatic widths, with transferred minimum and maximum
    heights. Block, positioned, flex and grid layout and intrinsic sizes use them.
  - Replaced elements go the same way with their natural ratio. Their `width` and `height`
    attributes are hints now: they no longer override `auto` from a style sheet, which
    distorted images with `max-width: 100%; height: auto`. They also reserve room for images
    that have not loaded. A `canvas` has a natural size.
  - `normal` alignment is distinct from `stretch`. A single flex line of known size is no
    larger than its container.
  - Scripts see the window size before the first frame; it was 0 × 0. `in` works on style
    declarations.
  - Open: ratios of tables; percentage heights in intrinsic widths; `flex-basis: content`;
    natural sizes of `iframe` and `object`.
- **Open:** `safe` alignment; subgrid; vertical writing modes in block, inline
  and grid layout; fieldset as a flex or grid container; `box-decoration-break`.

### Phase 5: Performance
1. Selector map and bloom filter (`css/cache`).
2. Style sharing.
3. Restyle invalidation (`css/invalidation`) in place of full restyles.
4. Gate: `native_benchmark`, `hot_path_bench` and `render_bench` do not regress.
   Restyle on large pages (Wikipedia) is faster.

Progress (2026-11-22):
- **Done: selector map** (`css/cache`, crate `wega-css-cache`).
  - Rules are bucketed by the id, class or tag of their subject compound, and the
    cascade tests only those candidates, in source order.
  - The matched declarations and their order are unchanged. CSS tests and site
    corpus scores are identical.
  - The site corpus test took 56 s against 74 s before. That's one wall-clock sample,
    not a benchmark.

Progress (2026-12-23):
- **Done: ancestor Bloom filter**, and pseudo-element rules indexed apart (`css/cache`).
- **Done: shared custom properties.** An element shares the map of its parent until a value
  differs, and only changed values are substituted. Before, each element copied and
  substituted all of them, up to three times with `::before` and `::after`.
- **Done: matched declarations are borrowed** from the style sheets, not copied.
- **Done: layout reuse within a flush** (`layout/core` `cache`, `layout/inline` `forced`).
  Content widths are measured once per box. Flex, grid and table containers keep an item's
  layout when its final size gives the same result. Before, each nesting level multiplied the
  work, so cost grew exponentially with depth.
- **Done: short font lists** (`layout/text` `families`). A generic family stands for up to 178
  system fonts here, all copied for each span. Plain Latin text now names the first one.
- Medians of a full flush, release build, this machine, idle (`native_restyle_bench`):

  | Page (elements) | Style before → after | Layout before → after |
  |---|---|---|
  | Hacker News (813) | 7.3 → 4.3 ms | 199 → 11 ms |
  | Google (492) | 20 → 2.6 ms | 131 → 2.7 ms |
  | Wikipedia (4,557) | 1,081 → 80 ms | 1,242 → 67 ms |
  | Edudia (246) | 63 → 7.3 ms | 18 → 4.0 ms |

- Gate: `hot_path_bench` and `render_bench`, old and new builds, medians of three runs: up
  to 23 % faster where a flush is included, other paths within 4 %. Two calls of a few
  microseconds are 0.2–0.4 µs (5–10 %) slower: `CSS.supports`/`matchMedia`, and
  `getComputedStyle` after an unchanged inline write. `native_benchmark` cannot run
  headless on this machine, before or after: it paints no glyphs.
- **Done: partial restyles** (`css/invalidation`, `layout/core` `style_cache`,
  `dom/core` `changes`).
  - The DOM keeps a bounded log of changes. The dependencies of all selectors say which
    elements a change can affect; all others keep their style from the last flush.
  - Boxes share the style of their element and copy it only when layout changes something in
    it. Viewport units and font metrics are resolved once, when an element is styled.
  - `:hover`, `:focus` and `:active` restyle only elements that a selector with them could
    match. Before, any such selector restyled the document when the pointer moved.
- **Done: shaped text is kept** (`layout/text` `shaped`). A paragraph is shaped once and then
  broken at its minimum, maximum and final width. It is shaped again only if its text, styles
  or fonts change, also in later flushes.
- Medians, same setup as above, before and after both. One change is an attribute that no
  selector looks at; moving the pointer onto a link costs the same.

  | Page | First flush: style | First flush: layout | One change: style | One change: layout |
  |---|---|---|---|---|
  | Hacker News | 4.0 → 3.4 ms | 10.6 → 6.4 ms | 4.0 → 0.8 ms | 10.6 → 3.2 ms |
  | Google | 2.5 → 2.5 ms | 2.5 → 2.0 ms | 2.5 → 0.4 ms | 2.5 → 0.7 ms |
  | Wikipedia | 79 → 73 ms | 65 → 39 ms | 79 → 6.8 ms | 66 → 26 ms |
  | Edudia | 7.2 → 7.0 ms | 3.9 → 2.6 ms | 7.3 → 0.7 ms | 3.9 → 0.8 ms |

- Gate: `hot_path_bench`, against the build before Phase 4's `aspect-ratio`: geometry reads
  after a style write, class toggles and computed styles after a write take a quarter of the
  time or less. `querySelectorAll`/`matches` are 12 % slower (70 → 78 µs), although their code
  is the same. Creating a styled document is 2 % slower. `render_bench` is unchanged.

- **Not done:**
  - style sharing between siblings with the same id, classes and attributes
  - partial layout: every change still lays out the whole document
  - images that arrive and changed style sheets still restyle the whole document

## Decisions
- WPT lives at `~/my/wpt` as a sparse checkout of the CSS suites, at the pinned commit.
- Retiring Stylo (Phase 3) comes after Phase 2.
- The User-Agent string is unchanged for now (Google serves its legacy page to
  `Wega/0.1 (Native/V8)`). This is still open for the owner.
