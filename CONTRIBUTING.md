# Contributing to Side

Thanks for taking the time to improve Side! This guide explains how the project is laid out, how to build and test it, and how to add features to the `.side` language. For a step-by-step development cycle (writing `.side`, modules/packages/plugins, native DLL/SO/DYLIB libraries), see [GUIDE.md](GUIDE.md).

## Requirements

- Rust toolchain (stable, edition 2024; the CI uses `dtolnay/rust-toolchain@stable`)
- Git
- Docker (optional, for testing the container image)
- `bash` and/or PowerShell for the packaging scripts

## Getting started

```bash
git clone <your fork>
cd side
cargo test
cargo build
```

Useful day-to-day commands:

```bash
cargo test                 # unit tests (interpreter, config, proxy)
cargo test interpreter     # only interpreter tests
cargo build                # debug binaries: side and pack
cargo build --release      # release binaries (LTO, stripped)
cargo clippy               # lints
cargo bench                # interpreter benchmarks (release profile)
side fmt --check           # check formatting of .side files (built binary)
python benches/compare.py  # same workloads in Side and CPython
```

Run a script locally:

```bash
cargo run -- run examples/process-limit.side
```

## Adding a language feature

Language changes usually touch the same set of files in order:

1. **Lexer** (`interpreter/lexer.rs`) — add tokens or literal forms if needed.
2. **AST** (`interpreter/ast.rs`) — add `Expr` / `Stmt` variants.
3. **Parser** (`interpreter/parser.rs`) — parse the new syntax and produce a `ParseError` with a line number on bad input.
4. **Evaluator** (`interpreter/eval.rs`) — implement runtime behaviour (`Value`, methods, builtins).
5. **Tests** (`siderunner/test.rs`) — add focused tests with `MockRunner` (no real processes needed) covering happy paths and error cases.
6. **Docs** (`README.md`) — describe the syntax in the `.side language` section.

Guidelines:

- Keep syntax consistent with the existing language: conditions in `[ ]`, blocks in `{ }`, `;` or newlines as statement separators.
- Errors must point at a line: `ParseError` and `RuntimeError` both carry `line`.
- Prefer pure functions in the evaluator helpers (`apply_binary`, `index_get`, …) and return `RuntimeError` instead of panicking.
- Do not break existing scripts: new syntax should be additive.

## Packages

Side ships with an official package collection in [`packages/`](packages/) — a standalone repository layout (`side-packages`) installed with `side pkg`:

```bash
side pkg add json ./packages/json                                  # from a local checkout
side pkg add json https://github.com/dmkuzin2011-code/Side.git     # from the Side repository
side pkg add url ./packages/url
side pkg add base64 ./packages/base64
```

Each package is a folder with a `side.toml` manifest and a `<name>.side` entry point; `#include super::<name>` loads it from `.venv`. The current collection contains `json` (parse/stringify), `url` (parse, query strings, percent-encoding), `base64` (encode/decode) and `math` (trigonometry, roots, rounding).

To contribute a package:

1. Add `packages/<name>/side.toml` and `packages/<name>/<name>.side`.
2. Prefix functions with the package name (`json_parse`, `url_encode`, …) — included functions share one global namespace.
3. Return `Result` from fallible functions instead of aborting the script.
4. Add a test to `src/dispatcher/siderunner/test/interpreter/packages.rs` and run `cargo test packages`.
5. Add `packages/<name>/README.md` (install, usage, API, errors) and an icon in `packages/<name>/assets/`; keep the header image `<img src="assets/<Icon>.png" width=160 height=160>` centered like in the existing modules.

See each module README — [`json`](packages/json/README.md), [`url`](packages/url/README.md), [`base64`](packages/base64/README.md), [`math`](packages/math/README.md) — for the API, examples and conventions.

## Plugins

Plugins live in `plugins/` of a project (or the global plugins folder) and are loaded automatically into every script. Create a scaffold with `side plugin new <name>`: it writes `plugins/<name>/side.toml` and `plugins/<name>/<name>.side` with an example function and the three hooks (`hook_before_run`, `hook_after_run`, `hook_on_error`). Plugin code is ordinary `.side`, prepended before the script with a source map, so errors point at the plugin file. The implementation is in `src/plugins.rs`, `src/dispatcher/plugin_cmd.rs` and the hook runner in `src/dispatcher/siderunner/interpreter/eval/mod.rs`; see [README.md](README.md#plugins) for the context dict and examples.

## Tests and checks

- Every pull request must keep `cargo test` green.
- Add or update tests for behaviour you change. Do not weaken existing tests to make a change pass.
- Run `cargo build --release` before opening a PR so `pack` packaging is verified.

## Packaging

`pack` bundles the release binaries (and `scripts/` if present) into a zip archive:

```bash
cargo build --release
target/release/pack target/release side.zip                     # binaries only
target/release/pack target/release scripts side.zip             # binaries + scripts/
```

Convenience scripts run the release tests, build and package in one go:

```bash
./script.sh              # Linux / macOS / Git Bash
./script.ps1             # Windows PowerShell
```

Both create `dist/side-<platform>.zip`.

The Windows installer is built with Inno Setup (7 or 6) from `installer/side.iss`:

```powershell
iscc installer\side.iss /DMyAppVersion=0.1.5 /DMyReleaseDir=..\target\release
```

It creates `dist/side-<version>-windows-setup.exe` (per-user install, adds the install folder to the user PATH, bundles `side.exe` and `pack.exe`). The release workflow builds and publishes it automatically on version tags.

## Docker

```bash
docker build -t side .
docker run --rm -v "$(pwd):/workspace" -w /workspace side run some.side
```

## Commits and pull requests

- Keep commits focused and write imperative subjects, e.g. `Add switch/case operator`.
- Describe what changed and why in the PR body; mention the syntax additions.
- Make sure the README reflects any user-visible change.
- Be respectful in reviews and discussions — see the project license (`LICENSE.txt`, MPL 2.0).
