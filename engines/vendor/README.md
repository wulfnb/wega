# Wega engine vendored sources

Blitz, Stylo and the WebDriver protocol crate. The Deno forks moved to `vendor/deno` in
[wega-js](https://github.com/wulfnb/wega-js) and the Skia forks to `vendor/blitz` in
[wega-layout](https://github.com/wulfnb/wega-layout), with their documentation.

## Blitz, Stylo and Skia adapter (`blitz/`, P4–P5)

### Wega decoded image ownership (18 November 2026)

`blitz/patches/native-owner-baseline.patch` records the already-existing native
campaign modifications at `64ce6ec` that were missing from the archive patch
ledger. It reproduces that baseline; it introduces no new inspector behavior.
`blitz/patches/wega-owned-images.patch` then moves raster/SVG payloads, bounded
decoding and the single process admission/retention budget to `engines/native`
(now crate `wega-image` in `wega-layout`; its tag is pinned in that patch too).
Reference imports forward to those types. Broker fetching, SVG font options,
resource completion, cancellation and authorization stay at their existing
boundaries. PNG/JPEG/GIF/WebP features and all decoder budgets remain unchanged.
Copied upstream portions retain their origin headers and licenses under
`engines/native/licenses/`. No second decoder or resource-fetching path is added.

Published `blitz-dom`/`blitz-paint` 0.3.0-beta.4 and `stylo` 0.22.0 are pinned by archive SHA-256 in `sources.json`.
`blitz/patches/` is the exact reviewable delta from those releases:

- `blitz-dom.patch`: two-thread Stylo pool, sequential traversal below the
  embedder's 512-node threshold, redundant image-cache release, scheme-aware UA
  text color, content-box container sizes and bounded query restyle convergence,
  visual sticky offsets without cumulative drift, clamped line-box height,
  collapsed select labels without author-DOM mutations, and keeping the hidden
  style-query context alive until its layout work has been flushed. The optional
  `error-diagnostics` feature reports external, imported, inline and CSSOM parse
  errors as structured JSON for the browser diagnostic outbox.
- `blitz-paint.patch`: CSS blend compositing, inherited text/shadow colors,
  back-to-front text shadows, and font-measured horizontal ellipsis/clamp painting.
- `stylo.patch`: expose the existing line-clamp/-webkit-line-clamp parsers and
  size-container rule parser to the Servo/Blitz configuration.

These patches are ready to submit upstream; no upstream PR has been sent.
Original source headers remain intact. Original license texts, Skia's BSD notice,
and their exact source URLs/checksums are in `blitz/licenses/`.

Run `python3 scripts/verify-engine-vendor.py` to download and verify every source
archive and compare every file after applying the patches. For offline validation,
pass `--cache <Cargo registry archive directory>`. CI runs the same verifier; an
unrecorded source change fails even if it builds. The code and pixel/WPT tests
remain the authority for the supported subset; this is not full CSS conformance.

## Standalone content services and image budgets (1 November 2026)

`blitz/patches/content-image-budgets.patch` applies after `blitz-dom.patch` and
adds bounded bitmap/SVG decode, retained-image accounting, no external SVG file
resolver, and explicit broker font data with system discovery disabled. SVG charges
estimate native allocation; process supervision remains a backstop. The same
archive-and-patch verifier checks these changes.

## Component boundaries and clone ownership (2 November 2026)

`blitz/patches/document-id-scope.patch` prevents document ID lookup from returning
single indexed candidates from detached fragment or shadow trees. Scope-local
selectors continue through the native selector engine; bindings do not duplicate
tree traversal in JavaScript.

`blitz/patches/detached-style-elements.patch` (Round 9, 14 November 2026) stops the
mutator from creating a stylesheet for a `<style>` element that is not in the
document. Before it, setting the text of a never-inserted `<style>` (or appending
one to a detached element or a shadow root) applied its rules to the document. The
element is still processed when it is inserted.

`blitz/patches/own-scroll-bounding-rect.patch` (Round 10, 14 November 2026) stops
`get_client_bounding_rect` from subtracting an element's own scroll offset from its own
box: a scrolled container's `getBoundingClientRect()` moved by its `scrollLeft/Top`,
although scrolling moves the content, not the container.

## WebDriver protocol crate (`webdriver/`, 26 November 2026)

`webdriver` 0.54.0 is the published crates.io source used by the browser's
optional WebDriver endpoint (`desktop` feature), through `[patch.crates-io]` in
the root workspace. It is the latest release and still declares `cookie ^0.16`,
which RUSTSEC-2026-0594 flags and which has no patched 0.16.x. The crate never
uses `cookie`, and Mozilla has already removed it upstream (mozilla-central
`testing/webdriver`). `webdriver/patches/drop-unused-cookie.patch` makes the same
change: it removes the dependency from `Cargo.toml` and the unused
`extern crate cookie;` from `src/lib.rs`. No WebDriver behavior changes. The
crate's own published `Cargo.lock` is not used by any workspace and is left as
published. Remove this copy and the root `[patch.crates-io]` entry once a
`webdriver` release without `cookie` is available.

