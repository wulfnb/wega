# Wega testing: implementation plan

Prepared 2027-01-01. Written to be followed on a computer with no earlier context.

Wega is an experimental browser in Rust, split into seven public repositories under `https://github.com/wulfnb/`. This plan adds the tests that matter most after that split. It is a reduced version of a longer testing proposal: section 9 lists what was left out and why.

**Goal:** a mistake in a module is caught in that module, before it is tagged and before it reaches the browser.

## 1. Rules for whoever implements this

1. **Do one phase at a time**, in order. Report after each phase and wait for the owner before starting the next.
2. **Module repositories:** push straight to `main`, no pull requests. Run all checks locally first. Tag only after CI passes on that exact commit.
3. **`wega`:** open a pull request. **The owner merges it, never you.** A merge to `main` publishes a new test app and Docker image if all checks pass.
4. **Never move or delete a published tag.** Publish a new one.
5. Do not lower a coverage limit, delete a test, or mark a test ignored to make CI pass.
6. Do not redesign modules or change public APIs just to make testing easier. If a small API change is really needed, ask first.
7. A new test must be able to fail. Break the code on purpose once, see the test fail, then restore the code.
8. Report honestly. If something could not be run, say so.
9. Do not touch the live error collector or any deployed service.
10. Statements marked *(check)* come from reading the code, not from running it. Confirm them before building on them.

## 2. Starting point

| Repository | Latest tag | Depends on | Tests passing on Linux |
|---|---|---|---|
| `wega-foundation` | `v0.1.0` | none | 168 |
| `wega-dom` | `v0.1.0` | none | 30 |
| `wega-css` | `v0.1.1` | dom | 149 |
| `wega-layout` | `v0.1.1` | dom, css | 17 |
| `wega-js` | `v0.1.0` | foundation | **0** |
| `wega-error-collector` | `v0.1.0` | foundation | 4, plus a container test |
| `wega` | none | the first five | engine 859, Python 129, desktop suites |

Every module's CI already runs formatting, Clippy, tests, `cargo audit`, Gitleaks and CodeQL. Modules test on Linux, macOS and Windows; the collector on Linux only. **Extend the existing workflows; do not replace them.**

Already covered, so do not write again:
- real operating-system sandbox tests (`wega-foundation/platform/tests/native_sandbox.rs`)
- collector tests for tampered, replayed, unknown, revoked and oversized reports
- DOM tree links, deep documents and parser node limits
- browser smoke, WebDriver, download, container isolation and pixel comparison tests in `wega`

**Before starting:** check that the latest "CD - Build & Publish Test Release" run on `wega`'s `main` passed. When this was written, the first full run after the split was still queued. If it failed, fix that first.

## 3. Set up the computer

Needs Git, Rust through `rustup`, Python 3.11 or newer, and the GitHub CLI signed in with push access. Linux is the easiest system to use. Put all repositories side by side; the scripts depend on that.

    mkdir wega-work && cd wega-work
    for r in wega wega-foundation wega-dom wega-css wega-layout wega-js wega-error-collector; do
      git clone https://github.com/wulfnb/$r.git
    done

Linux packages for `wega` are listed in `wega/docker/builder-packages.txt`. Keep at least 60 GB of disk free. The Rust version is pinned in each repository and installs itself.

Read first, in `wega`: `docs/modules.md`, `docs/testing.md`, `docs/ci-release-fixes.md`.

**Checks in a module:**

    cargo fmt --all --check
    cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
    cargo test --locked --workspace --all-targets --all-features -- --test-threads=1
    cargo audit

**Build the browser against local module changes**, from `wega`:

    python3 scripts/local-modules.py on wega-css     # name the modules you changed
    cargo test --manifest-path engines/Cargo.toml --workspace --all-targets -- --test-threads=1
    python3 scripts/local-modules.py off             # always before committing

While it is on, the lockfiles change, so `--locked` cannot be used.

**Release order.** A module that depends on a changed one needs its own new tag:

    wega-dom -> wega-css -> wega-layout -> wega
    wega-foundation -> wega-js -> wega

Then in `wega`: `python3 scripts/bump-module.py wega-css=vX.Y.Z wega-layout=vX.Y.Z`, and open a pull request. `wega-error-collector` also uses `wega-foundation`, but is released separately.

Changes that only add tests or CI do not need a new tag.

## 4. Phase 1: test the browser with each module change

**Why first:** a change can pass in `wega-css` and still break the browser. Today that only shows up after tagging.

**Design:** one reusable workflow in `wega`, called by five modules. This avoids five copies.

1. In `wega`, add `.github/workflows/module-check.yml`:
   - Trigger: `workflow_call`, with inputs `module` (required) and `wega_ref` (default `main`).
   - Runner: `ubuntu-24.04`, timeout 100 minutes, `permissions: contents: read`.
   - Check out the calling repository into `<module>/` and `wulfnb/wega` at `wega_ref` into `wega/`, side by side. Use `persist-credentials: false` and the same pinned action versions as the other workflows.
   - In `wega/`, reuse the Linux setup steps from `standalone-engine-validation.yml`: native libraries, `scripts/v8_prebuilt.py --github-env "$GITHUB_ENV"`, and the Rust cache. Give the cache its own key and save it only from a module's `main`.
   - Run `python3 scripts/local-modules.py on <module>`, then the "Engine regression suite" commands **without** `--locked`.
   - Validate `module` against the known module names before using it. Pass inputs through `env`, not directly into shell text.
2. Open the `wega` pull request and wait for the owner to merge it. Modules cannot call the workflow until it is on `main`.
3. In each of the five modules (not the collector), add a `browser` job to `ci.yml`:

       browser:
         name: Wega with this change
         uses: wulfnb/wega/.github/workflows/module-check.yml@main
         permissions:
           contents: read
         with:
           module: wega-css
           wega_ref: ${{ inputs.wega_ref || 'main' }}

   Give `workflow_dispatch` an optional `wega_ref` input. It is needed when a module and `wega` must change together: push a `wega` branch and test against it.
4. Update the "Release" section in each module's README and `docs/modules.md` in `wega`: tag only when this job passes.

**Known limits:** it runs on Linux only, and it tests one changed module with the others at the tags `wega` pins. For a change across several modules, test locally with `local-modules.py on` naming all of them.

**Cost:** the same suite took about 13 minutes on GitHub's Linux runner with a warm cache.

**Done when:**
- all five modules show a passing `browser` job on `main`
- a deliberately broken `wega-css` change on a throwaway branch, started with `workflow_dispatch`, makes the job fail; delete the branch afterwards

## 5. Phase 2: standalone tests for `wega-js`

**Why:** the code that runs untrusted page scripts has no tests in its own repository.

`V8Host<E: ScriptEnvironment>` in `adapters/v8/src/host.rs` is generic, so a test can supply a small fake environment instead of the browser *(check)*. Related definitions:
- `ScriptEnvironment` in `env.rs`, `NativeHost` in `native_ops.rs`, `ScriptNetwork` in `net.rs`
- `HostConfig` takes limits, a V8 snapshot and a bootstrap script
- `wega/engines/wega/src/script.rs` and `wega/engines/wega/build.rs` show how the browser creates the host and the snapshot

**Work**
1. Add `adapters/v8/tests/support/mod.rs` with a fake environment that records calls, serves module source from memory, and can be told to refuse a request. Use a minimal bootstrap script, and no network.
2. Add these tests:

| File | What it must prove |
|---|---|
| `runtime.rs` | Scripts run; exceptions and unhandled rejections are reported; promises and timers finish; a second host works after the first is dropped |
| `limits.rs` | An endless loop stops at `script_time`; running out of `js_heap_bytes` ends the page's VM, not the process; an oversized module is refused |
| `modules.rs` | Named, default, circular and dynamic imports work; a missing module or invalid URL gives an error; a module is fetched once |
| `host_ops.rs` | See below |
| `snapshot.rs` | A snapshot builds and restores, and two hosts from one snapshot share no state |

3. `host_ops.rs` covers the operations listed in the `wega_dom` extension in `native_ops.rs`. Test wrong argument types, missing arguments and very long strings. Above all, prove that `fetch` and WebSocket **ask the host first and stop when it refuses** (`connect_check`), that redirects are checked again, and that `Cookie` and `Origin` set by a page are dropped.

The rules themselves, such as CSP and CORS decisions, are tested in `wega/engines/wega/tests/security.rs`. Here, test that the adapter asks and obeys.

If V8 tests interfere with each other in one process, put them in separate test files. See `wega/engines/wega/tests/isolate_safety.rs` for known isolate issues.

Do not test a corrupted snapshot unless it can be shown to fail safely; V8 may abort the process.

**Done when:** the tests pass on all three systems, run without `wega`, and pass 20 times in a row on Linux.

## 6. Phase 3: fuzz the untrusted inputs

Use `cargo-fuzz`. It needs nightly Rust, while the repositories pin a stable version. So:
- put targets in a `fuzz/` folder that is **its own workspace**, excluded from the main one, with its own lockfile
- pin one nightly date and run `cargo +nightly-YYYY-MM-DD fuzz run <target>`

| Order | Repository | Targets | Entry point |
|---|---|---|---|
| 1 | `wega-foundation` | IPC messages | `wega_protocol::read`, for commands and events |
| 2 | `wega-foundation` | Cookies, CSP | parsers in `services/cookies`, `services/security/src/csp.rs` |
| 3 | `wega-layout` | Images, SVG | `decode_raster`, `decode_svg` in `graphics/image` |
| 4 | `wega-dom` | HTML, XML | `Parser::new` with `step`, `parse_fragment`, `parse_xml` |
| 5 | `wega-css` | Stylesheets, selectors, media queries | `StyleSheet::parse`, `parse_selector_list`, `parse_media_query_list` |

Each target must fail on a panic, excessive memory use (`-rss_limit_mb`) and a hang (`-timeout`). Seed each one with a few small real samples.

Also add one normal test to `wega-dom`: text inserted through `Parser::write` in one piece and in many pieces gives the same tree. Splitting inside a UTF-8 character does not apply, because the parser receives text that is already decoded.

**CI:** add `.github/workflows/fuzz.yml`, weekly and manual, Linux only, about 10 minutes per target. Upload any crashing input. Do not run fuzzing on every push.

**When a crash is found:** reduce the input, add it as a normal regression test, then fix the code. If it is a security problem in a public repository, **tell the owner privately before pushing anything that describes it**, and do not upload the input publicly.

**Done when:** every target has run for 30 minutes locally without a failure, and the weekly job has passed once.

## 7. Phase 4: correctness

**4a. Layout tests in `wega-layout`.** It has 17 tests for about 12,000 lines. Start from `graphics/display-list/tests/owned_pipeline.rs`, which already goes from HTML to a display list. Add a helper that returns element positions and sizes, then one test file each for block (including margin collapsing), inline and wrapping, flex, grid, table, floats and positioning.
- Work out expected numbers from the CSS specification, not by copying the current output.
- Use boxes with fixed sizes where possible. Where text matters, load a font file from the repository, never a system font.
- If a test reveals a layout bug, report it. Do not write the wrong number as expected.
- Screenshots stay in `wega`, which already has pixel comparison.

**4b. Cascade tests in `wega-css`.** `css/style-engine` has only two tests. Cover specificity, source order, `!important`, inheritance, inline styles, variables with fallbacks, and the default stylesheet.

**4c. Collector.** Test the age limits for reports and replay records, a locked database, and deeply nested JSON. Add a test that proves an unsigned or wrongly signed body never reaches the JSON parser.

**Done when:** each new area has both normal and failing-input cases, and CI passes.

## 8. Phase 5: web platform tests and performance

**5a. Web platform tests, nightly, in `wega`.** The runner is `engines/tests/compatibility/wpt-runner`; its README explains the setup.
- The stored list of expected passes is out of date. It names 1,858 tests, while 3,354 of 7,628 pass now. 92 of the listed ones no longer pass: 84 from before the split, and 8 because Wega now correctly reports that it lacks container queries.
- List those 84 for the owner first. Some may be real bugs.
- Create the new list **on the GitHub runner**, because fonts differ between computers. Run it twice and leave out tests whose result changes.
- Add a nightly and manual workflow, Linux only, that uploads `results.json` and fails when a listed test stops passing. A run took 8 to 14 minutes on a 16-core computer; expect longer on GitHub, and give it a generous timeout.

**5b. Memory check, in `wega`.** `scripts/browser-bench.py` already runs in CI. Six stored Linux runs from different versions showed:

| Measurement | Range | Usable as a limit? |
|---|---|---|
| Memory, 1 tab | 218–229 MB | Yes |
| Memory, 5 tabs | 465–480 MB | Yes |
| Load time, 1 tab | 0.24–0.32 s | No |
| CPU | 70–121% | No |

Compare memory with the median of recent `main` runs on the same system, using at least three repeats. Report it as a warning for two weeks. Then, if it has been stable, fail when it is more than 10% higher.

**5c. Speed comparison, in `wega`.** Do not compare times between different GitHub machines. Add a manual workflow that builds the old and new versions **in the same job**, alternates runs between them, and uses `scripts/engine-bench.py --compare`. Run it before a release. It reports; it does not fail CI.

**Done when:** the nightly job has passed three nights in a row, and the memory report appears in CI.

## 9. Left out on purpose

| Suggestion | Reason |
|---|---|
| Loom | The concurrency is mainly between processes; using Loom would mean rewriting code |
| Miri | Cannot run V8 or the operating-system calls where most unsafe code is |
| Test262 | Mostly tests Google's V8, which Google already tests |
| Shared fixtures repository | One more repository to version and tag, for little gain |
| Benchmarks in every module | Start with the whole browser; add CSS and layout later if a slowdown needs locating |
| cargo-nextest, insta, cargo-deny | Current tools are enough; add one only when a phase needs it |
| Coverage limits in modules | Worth doing after phase 4, set at the level reached by then |

## 10. Report after each phase

- What was added, by repository, with commit links
- Commands run and their real results, including failures and skipped parts
- Bugs found, and whether they are fixed
- Dependencies added, and why
- How much longer CI takes
- What is still not covered
- Anything in this plan that turned out to be wrong

## 11. First message to give the AI

> Read `docs/testing-plan.md` on the `testing` branch of `wega` completely. Set up the computer as in section 3, then check the starting point in section 2 and tell me about any differences. Then do phase 1 only. Follow the rules in section 1: push module changes to `main`, but open a pull request for `wega` and let me merge it. Stop and report after phase 1.
