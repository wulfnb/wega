# wega-wpt-runner

Runs upstream [web-platform-tests](https://github.com/web-platform-tests/wpt) against the Wega
engine in-process (`wega_engine::Engine` / `View`) and gates CSS work on the results. Modeled on
`blitz/wpt/runner` and pinned to the same WPT commit (`WPT_COMMIT`).

## Setup (once)

A sparse, shallow checkout of the CSS suites is about 140 MB:

```sh
sh engines/tests/compatibility/wpt-runner/checkout.sh ~/my/wpt
```

Set `WPT_DIR` if the checkout is somewhere other than `~/my/wpt`.

## Running

```sh
cd engines
cargo build -p wega-wpt-runner
target/debug/wpt-runner                      # default suites, compared with baseline.json
target/debug/wpt-runner css/css-grid         # one suite, or a single test file
target/debug/wpt-runner --save-failures css/css-color   # PNGs of failing reftests in target/wpt/failures
```

The exit code is 1 when a test listed as passing in `baseline.json` no longer passes. Results for
each test (status, subtest counts, the first failing assertions) are written to
`target/wpt/results.json`.

## The list of expected passes

`.github/workflows/compatibility.yml` runs the suites every night on GitHub's runner. Fonts differ
between computers, so the list must come from there, not from a local `--update-baseline`:

```sh
gh workflow run compatibility.yml     # twice, or take two nightly runs
gh run download RUN_ID --dir run-1    # once per run
python3 scripts/wpt-baseline.py run-1/*/results.json run-2/*/results.json
```

The script lists only tests that pass in every run, and prints the tests that leave the list.
Look at those before committing: each is a regression until explained.

## How it works

- `discover.rs` classifies files the way WPT's manifest does: reftests use `<link rel=match|mismatch>`
  and testharness tests load `/resources/testharness.js`. References, support files, `.sub.`,
  `.https.`, `.any.`/`.window.`/`.worker.` and manual tests are skipped.
- `server.rs` serves the checkout on loopback, since tests use root-relative paths. It replaces
  `testharnessreport.js` with a collector the runner polls.
- `execute.rs` runs testharness tests (a file passes when every subtest passes) and reftests (an
  800×600 screenshot compared with each reference, honouring `<meta name=fuzzy>`).
- `shard.rs` runs in child processes, one per `--jobs`. A crash or a hang (45 s) is recorded as
  CRASH or TIMEOUT for the test that caused it, and the shard restarts after it.
- `report.rs` builds per-suite tallies and the baseline comparison.

Not yet supported: wptserve substitutions and `.headers`, reference chains, `print` reftests, and
`testdriver.js` interactions.
