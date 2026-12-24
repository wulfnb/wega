# Dependency upgrades, 23 December 2026

One pull request in place of Dependabot #59, #60, #66, #69, #70 and #80 to #84. All five
lockfiles (browser, engine, V8 spike, engine tools, error collector) are refreshed to the
latest compatible versions.

| Dependency | Where | Result |
| --- | --- | --- |
| rfd (#59) | browser | 0.18.0 |
| egui, egui-winit, egui_glow | browser | 0.38.1; `code_bg_color` is now `code.bg_color` |
| getrandom | browser, network | 0.4 |
| base64 | browser, network | 0.23 |
| rusqlite (#66) | error collector | 0.44.0 |
| actix-web (#81) | error collector | 4.24.2 |
| sha2 | browser, error collector | 0.11.3 |
| sys_traits (#82) | engine | 0.1.30 |
| GitHub Actions (#80) | workflows | as proposed |

## Not upgraded

- **glow 0.18 (#60).** `egui_glow` 0.38.1 requires 0.17 and hands us its own context type.
- **anyrender (#70), anyrender_skia, skia-safe, usvg, parley, kurbo, selectors (#69), Stylo and
  Blitz.** They have to move together with the patched copies in `engines/vendor`, whose
  patches must be ported and whose rendering must be compared again.
- **Deno crates, with deno_error (#84).** The same: pinned, patched copies.
- **reqwest 0.13.** Its rustls feature trusts the certificate authorities of the operating
  system; 0.12 bundles a list. This decides which sites the browser trusts, so it needs a
  decision of its own. It also has to work inside the sandbox and in the Docker image.
- **rusqlite in the engine.** It must match the patched `deno_webstorage` (0.41.1), because only
  one copy of SQLite can be linked.
- **windows-sys 0.101.** egui, surfman and Deno use 0.61.
