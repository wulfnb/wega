# Modules

Wega is built from this repository and five module repositories. Cargo fetches the modules at
the tags pinned in `Cargo.toml` and `engines/Cargo.toml`; nothing needs to be cloned by hand.

| Repository | Contents | Depends on | Was in |
|---|---|---|---|
| [wega-foundation](https://github.com/wulfnb/wega-foundation) | Sandbox and processes, browser/worker protocol, network, cookies, storage, security, permissions, diagnostics | – | `engines/{platform,protocol,network,services}` |
| [wega-dom](https://github.com/wulfnb/wega-dom) | DOM tree, HTML parser | – | `engines/{dom,html}` |
| [wega-css](https://github.com/wulfnb/wega-css) | Parsing, selectors, values, CSSOM, cascade | dom | `engines/css` |
| [wega-layout](https://github.com/wulfnb/wega-layout) | Layout, text, images, display list, Skia forks | dom, css | `engines/{layout,graphics}` |
| [wega-js](https://github.com/wulfnb/wega-js) | V8 adapter, Deno forks, V8 spike | foundation | `engines/{adapters/v8,vendor/deno,v8-spike}` |
| **wega** | Desktop app (`src`), page worker (`engines/wega`), Skia and Blitz adapters, WPT runner, packaging | all of the above | |

[wega-error-collector](https://github.com/wulfnb/wega-error-collector) is a separate service. It shares
only `wega-diagnostics`, the report format and its signatures, from `wega-foundation`.

Documents written before January 2027 use the old paths in the last column.

## Work on a module

Clone the modules you need beside this repository, then:

    python3 scripts/local-modules.py on            # or: on wega-css wega-layout
    cargo test --manifest-path engines/Cargo.toml  # builds against your edits
    python3 scripts/local-modules.py off           # back to the pinned tags

While it is on, the lockfiles describe your computer. Turn it off before committing.

## Test the browser with a module change

Each module's CI calls `.github/workflows/module-check.yml` of this repository. It builds Wega's
`main` against the module's commit and runs the engine suite, on Linux only, with the other
modules at the tags pinned here. Where the module itself asks for a newer tag of another one, that
tag is used for the whole build. For a change across several modules, test locally with
`local-modules.py on` and all their names.

When a module and this repository must change together, push a branch here and run the module's
CI by hand against it: `gh workflow run ci.yml -R wulfnb/wega-css -f wega_ref=my-branch`.

## Release a change

Tag in dependency order, and give every module that depends on a changed one a new tag too:

    wega-dom -> wega-css -> wega-layout -> wega
    wega-foundation -> wega-js -> wega

1. In each module: update the tags of the modules it uses, merge, and wait for CI. Push a new
   `vX.Y.Z` tag only when its "Wega with this change" job passed on that exact commit. Never move
   a published tag.
2. Here: `python3 scripts/bump-module.py wega-css=v0.2.0 wega-layout=v0.2.0`, then open a pull request.

`scripts/check-module-versions.py` runs in CI. It fails if two tags of one module would be built
together, including between the app and the page worker, which must speak the same protocol.

Cargo applies `[patch.crates-io]` only from the workspace being built, so `engines/Cargo.toml`
selects the Deno and Skia forks again. `bump-module.py` keeps those tags in step.
