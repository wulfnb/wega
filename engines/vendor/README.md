# Wega engine vendored sources

## Deno core (`deno/`)

`deno_core` 0.413.0, `deno_ops` 0.289.0, `serde_v8` 0.322.0 and `deno_v8` 0.5.0 are
the published crates.io sources, with documented patches listed in `sources.json`. Deno's MIT license is added as
`LICENSE.md` because the published crates do not include it. Cloudflare's acquisition
of Deno (October 2026) ends upstream runtime development in about a year, so Wega keeps
its own copy. The reasons and the update procedure are in
[docs/v8-engine-plan.md](../../docs/v8-engine-plan.md).

They are used through `[patch.crates-io]`, in the `engines/` workspace and `engines/v8-spike`.
The V8 engine CI workflow (`.github/workflows/v8-engine.yml`) compares every file with crates.io after applying the checked-in patches. When a file has to change, add `Modified by Wega
contributors, 2026` near its top, keep the original header, document the change
here, and update the workflow's comparison.

`deno/V8-PREBUILT-SHA256SUMS` pins the prebuilt V8 static libraries and generated
bindings (`v8` 150.4.0, `simdutf_release`, 5 targets) that the `v8` crate downloads.
The workflow checks that they are still published by `denoland/rusty_v8` and keeps a
verified copy in this repository's `deno-v8-mirror-150.4.0` pre-release. To build from
that copy, download the assets into `<dir>/v150.4.0/` and set `RUSTY_V8_MIRROR=<dir>`
(a plain path, not `file://`).

### Embed extension sources (26 October 2026)

`deno/patches/embed-extension-sources.patch` makes `include_js_files!` and
`include_lazy_loaded_js_files!` embed file bytes in the binary. Upstream 0.413
records absolute build-machine paths because it assumes a startup snapshot. P0 had no startup snapshot; those paths caused packaged Linux workers to
show "No such file or directory" on every page. No extension implementation or
permission behavior changes. CI applies the documented patches to a fresh crates.io
copy before comparing; any other source change still fails integrity validation.
P4 snapshots the trusted Wega factories. Residual lazy Deno sources still need embedding.

### Bound the V8 pool (P4)

`deno/patches/two-platform-workers.patch` caps Deno's existing custom platform at
2 workers (including the unavailable-parallelism fallback). It preserves Deno's
foreground queue, Tokio integration and CppGC support.

### Coordinated dependency upgrades (2 November 2026)

The three `deno/patches/*-dependency-upgrades.patch` files update the vendored
manifests without changing their pinned upstream archives. Core and serde_v8 use
num-bigint 0.5; core pairs bit-vec 0.10 with bit-set 0.11 and uses windows-sys
0.61. Deno's op macros use Syn 3, strum/strum_macros 0.28 and prettyplease 0.3.
The macro adapters preserve function modifiers, explicitly construct lifetime
generic parameters and match Syn 3's pointer mutability enum. Both the engine
and the standalone spike use these same patches and updated lockfiles.

### Hickory security update (12 November 2026)

`deno_net` 0.252.0 and `deno_fetch` 0.284.0 are pinned copies of their
published crates. Their `*-hickory-upgrade.patch` files move both consumers to
Hickory 0.26.3 together: resolver runtime and error APIs, nameserver connections,
and DNS record fields/variants. Permission checks still cover every configured
nameserver IP and port; DNS result types and TTLs retain their existing shape.
The prior Hickory advisory exceptions are removed. The engine lockfile also
replaces yanked `crypto-bigint` 0.7.8 with 0.7.11.

## Blitz, Stylo and Skia adapter (`blitz/`, P4–P5)

### Wega decoded image ownership (18 November 2026)

`blitz/patches/native-owner-baseline.patch` records the already-existing native
campaign modifications at `64ce6ec` that were missing from the archive patch
ledger. It reproduces that baseline; it introduces no new inspector behavior.
`blitz/patches/wega-owned-images.patch` then moves raster/SVG payloads, bounded
decoding and the single process admission/retention budget to `engines/native`
(now `engines/graphics/image`, crate `wega-image`).
Reference imports forward to those types. Broker fetching, SVG font options,
resource completion, cancellation and authorization stay at their existing
boundaries. PNG/JPEG/GIF/WebP features and all decoder budgets remain unchanged.
Copied upstream portions retain their origin headers and licenses under
`engines/native/licenses/`. No second decoder or resource-fetching path is added.

Published `blitz-dom`/`blitz-paint` 0.3.0-beta.4, `stylo` 0.22.0 and
`anyrender_skia` 0.12.0 are pinned by archive SHA-256 in `sources.json`.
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
- `anyrender_skia.patch`: multiply color and glyph-brush alpha instead of
  overwriting the color's alpha (transparent text was otherwise black).

These patches are ready to submit upstream; no upstream PR has been sent.
Original source headers remain intact. Original license texts, Skia's BSD notice,
and their exact source URLs/checksums are in `blitz/licenses/`.

Run `python3 scripts/verify-engine-vendor.py` to download and verify every source
archive and compare every file after applying the patches. For offline validation,
pass `--cache <Cargo registry archive directory>`. CI runs the same verifier; an
unrecorded source change fails even if it builds. The code and pixel/WPT tests
remain the authority for the supported subset; this is not full CSS conformance.

## MSVC Skia and V8 coexistence (26 October 2026)

`skia-bindings` 0.153.3 is also pinned in `sources.json`, with the exact
`blitz/patches/skia-bindings.patch` delta. Its upstream Windows binary is built
with `_HAS_EXCEPTIONS=0`. MSVC STL then defines an inline `std::terminate` in
`SkExecutor`; V8 150.4.0's bundled libc++ supplies a non-COMDAT definition of the
same symbol. Linking both fails with LNK2005/LNK1169, independent of library
ordering. Merely selecting a different CRT does not remove that definition.

On MSVC targets, the patch bypasses incompatible upstream binary downloads and
builds Skia with `/U_HAS_EXCEPTIONS /D_HAS_EXCEPTIONS=1 /EHsc`. MSVC STL then uses
the CRT's `::terminate` declaration. Bindgen and the C++ shim use the same header
and unwind configuration. The upstream choice of `/MD` or `/MT` continues to
follow Cargo's `crt-static` feature. Other targets retain upstream binary-cache
behavior. This patch applies to direct Cargo builds, tests, the helper installer
and CD without relying on runner environment flags. Windows needs the normal
Skia source-build prerequisites (LLVM, Python, Ninja and Visual Studio C++).
The first Windows build takes longer; its compiled output remains cacheable.
No duplicate-symbol errors are suppressed.

The original bindings MIT license and its pinned source/hash are included in
`blitz/licenses/`, alongside Skia's BSD notice. Run the same vendor verifier to
check all eleven source archives and their documented patches.

## Standalone content services and image budgets (1 November 2026)

`deno_webstorage` 0.255.0 and `deno_websocket` 0.265.0 are pinned published
sources with MIT license copies. Their `*-broker.patch` files add Rust-injected
storage/stream backends; upstream JavaScript WebIDL/proxy/framing code is unchanged.
Bound content workers use the host resource broker; unbound library embeddings
retain the original backend behavior. Integrity verification now covers 11 crates.

`deno/patches/deno_webstorage-sqlite-upgrade.patch` updates rusqlite to 0.41.1,
matching the browser service and error collector. Its bundled libsqlite3-sys
0.39 release fixes RUSTSEC-2026-0459. The engine no longer exempts that advisory.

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

`deno/patches/transactional-arraybuffer-transfer.patch` validates the complete
ArrayBuffer transfer list before storing backing references. A successful serialize
detaches sources after V8 has read typed-array views. Failure removes reserved
backing stores and leaves the sources attached. Wega creates a separate transfer
store per document; it is not a shared origin or cross-frame message service.
The Rust extension adapter maps transfer serialization TypeErrors to DataCloneError
at the pinned Deno structuredClone boundary. Runtime ownership regressions cover
failure, duplicates and successful typed-array transfer.

Deno event and structured-clone JavaScript sources remain from the pinned crate.
`engines/wega/src/extension_adapter.rs` applies checked, narrow native DOM hooks at
runtime/snapshot creation. The hook installer and native DOM call bridge are removed
from page globals after trusted bootstrap.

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

## Web Crypto on curve25519-dalek 5.1 (4 December 2026)

`deno_crypto` 0.274.0 is a pinned published source with an MIT license copy.
`deno/patches/deno_crypto-curve25519-dalek-5.patch` moves it from
`curve25519-dalek` 4.1.3 and `x25519-dalek` 2.0 to 5.1.0 and 3.0.0, which fix
RUSTSEC-2026-0620 (AVX-512 scalar multiplication); its Rust and JavaScript sources
are unchanged. `wega-engine`'s `webcrypto_x25519_matches_rfc_7748` checks X25519
against the RFC 7748 §6.1 vector. Integrity verification now covers 15 crates.
