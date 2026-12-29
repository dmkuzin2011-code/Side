# Side development guide

This is the practical handbook for working on and with Side: how to write `.side` scripts, connect modules, packages and plugins, call native libraries (DLL / SO / DYLIB), and how to change and ship the Side codebase itself.

It complements [README.md](README.md) (user reference), [CONTRIBUTING.md](CONTRIBUTING.md) (contributor rules) and the per-module READMEs in `packages/<name>/README.md`.

## 1. Repository map

Side is a single Rust binary (`side`) plus a small packaging helper (`pack`). Scripts are interpreted by the built-in interpreter; shell-like lines inside a script are started as real processes.

| Path | What lives there |
| --- | --- |
| `src/main.rs`, `src/lib.rs` | binary entry point and library root |
| `src/args.rs` | CLI definition (`clap`): `Commands`, `PkgAction`, `PluginAction` |
| `src/config.rs` | project config (`scripts/main.toml`, `proxy.toml`), aliases, config dirs (`AppConfig`) |
| `src/dispatcher/mod.rs` | command dispatch and `print_help()` table |
| `src/dispatcher/init.rs` | `side init` (`scripts/`, `bin/`, `plugins/`) |
| `src/dispatcher/fmt_cmd.rs` | `side fmt` command (file discovery, `--check`, `--diff`) |
| `src/dispatcher/alias.rs`, `bin.rs`, `proxy_cmd.rs` | aliases, `bin/` runner, nginx/container proxy |
| `src/dispatcher/pkg_cmd.rs` | `side pkg add/list/remove` |
| `src/dispatcher/process_cmd.rs` | `side up/ps/logs/down` |
| `src/dispatcher/plugin_cmd.rs` | `side plugin list/new` |
| `src/dispatcher/siderunner/etc.rs` | `side run` / `side check` entry points, task lookup |
| `src/dispatcher/siderunner/run.rs` | runs one script file: includes, plugins, parse, execute |
| `src/dispatcher/siderunner/interpreter/` | the `.side` language |
| `.../interpreter/lexer.rs` | tokens and literals |
| `.../interpreter/ast.rs` | `Expr` / `Stmt` / `Program` |
| `.../interpreter/parser.rs` | parser (interned `Symbol`s, `ParseError` with line) |
| `.../interpreter/formatter.rs` | token-based source formatter used by `side fmt` (`FormatOptions`: `dollar`, `indent`) |
| `.../interpreter/value.rs` | runtime `Value`, fixed-width integer kinds |
| `.../interpreter/eval/mod.rs` | evaluator, scopes, calls, `fn main`, plugin hooks (`execute_with_context`, `call_hook`) |
| `.../interpreter/eval/builtins.rs` | built-in functions and `std::` module functions (`File`, `native::load`, `net::listen`, …) |
| `.../interpreter/eval/methods.rs` | methods on values (`Vec.append`, `string.split`, `connection.write`, `library.call`, …) |
| `.../interpreter/eval/ops.rs` | operators and conversions |
| `.../interpreter/modules.rs` | `STD_MODULES`, `#include` expansion, `.venv` resolution, source map |
| `.../interpreter/runner.rs` | `CommandRunner`: spawns shell commands and captures output |
| `.../interpreter/stdlib/` | Rust implementations of `native.rs`, `net.rs`, `http.rs`, `runtime.rs` (tokio) |
| `src/dispatcher/siderunner/test/` | all tests (`test/interpreter/{syntax,eval,types,errors,stdlib,packages,entry,hooks,automation}.rs`) |
| `src/pkg.rs` | package installation, `.venv`, `side.lock` |
| `src/plugins.rs` | plugin discovery, manifest, source prepending, hooks |
| `src/processes.rs` | process supervisor (`scripts/processes.toml`, `.side/` state) |
| `src/proxy.rs` | TCP proxy |
| `packages/` | official `.side` packages (`json`, `url`, `base64`) |
| `benches/` | `interpreter.rs` (cargo bench), `compare.py` (Side vs CPython), `RESULTS.txt` |
| `examples/` | runnable example scripts |
| `assets/` | README preview GIF/MP4, logo |
| `etc_docs/` | local working reports (gitignored, not shipped) |

Day-to-day commands (Rust stable, edition 2024):

```sh
cargo test                 # all unit tests (currently 149)
cargo test interpreter     # only interpreter tests
cargo test packages        # only package tests
cargo build                # debug: target/debug/side.exe
cargo build --release      # release: target/release/side.exe
cargo clippy               # lints
cargo run -- run examples/http-client.side
cargo bench                # interpreter benchmarks (release profile, slow)
python benches/compare.py --iters 9   # Side vs CPython comparison
```

`side` prints its version from the latest git tag (`build.rs` runs `git describe --tags --abbrev=0`; `Cargo.toml` deliberately has no `version`). Tags are `vX.Y.Z`; if the binary reports `0.0.0`, there is no tag reachable from the current commit.

## 2. Writing `.side` scripts

A script is a sequence of statements separated by `;` or a newline. Comments start with `#`. Conditions go in `[ ]`, blocks in `{ }`, variables are read with `$name` (or `${name}`), and a string `"Hello, $name!"` interpolates them.

### Variables and types

```side
set name = "World";
set count = 3;
set ratio = 1.5;
set flag = true;
print "Hello, $name!";
print "count=${count} ratio=$ratio flag=$flag";
```

Types: `int`, `float`, `bool`, `string`, `array` (fixed size), `vec` (dynamic list), `dict`, `result`, `option`, `file`, `process`, `listener`, `connection`, `library`.

Fixed-width integers/floats exist for FFI and bit work: `int8`, `int16`, `int32`, `int64`, `uint8`, `uint16`, `uint32`, `uint64`, `float32`:

```side
set small = int8(200);              # -56
set byte = uint8(300);              # 44
set sum = int8(100) + int16(100);   # int16: 200
set plain = int($byte);             # back to plain int
```

Conversions and introspection: `int(x)`, `float(x)`, `str(x)`, `bool(x)`, `typeof(x)`, `len(x)`, `chr(n)`, `ord(c)`.

Operators: `+ - * / %`, comparisons `== != < <= > >=`, logic `&& || !`, parentheses. `+` joins strings and concatenates arrays/vecs. `int` arithmetic stays `int`, mixing with `float` promotes to `float`.

### Control flow

```side
set total = 0;
while [ $total < 3 ] {
    print "step" $total;
    set total = $total + 1;
}

if [ $total == 3 ] {
    print "three";
} elif [ $total == 2 ] {
    print "two";
} else {
    print "other";
}

for [ set i in 5 ] { print $i; }            # 0 1 2 3 4
for [ set i in 2 .. 5 ] { print $i; }       # 2 3 4
for [ set item in $items ] { print $item; } # array/vec/dict keys/string chars
```

`break`, `continue` and `exit` work as expected; `switch [ $status ] { case 0 { ... } case 1, 2 { ... } else { ... } }` compares a value with literal labels (no fallthrough).

### Collections

```side
set fixed = [0; 500];               # fixed-size array of 500 zeros
set literal = [0, 1, 2, 3];         # array literal
set items = Vec[];                  # dynamic vec
items.append(1);
items.insert(0, 0);                 # also pop, remove, index, clear, reverse, copy, extend
set d = ("a": 1, "b": 2);           # dict literal; `set d = ();` is an empty dict
set d["c"] = 3;
print $literal[0] $d["a"] $items[-1];
```

Methods: vecs — `append`, `extend`, `insert`, `pop`, `remove`, `index`, `clear`, `reverse`, `copy`; dicts — `keys`, `values`, `get`, `contains`, `pop`, `clear`; arrays — `copy`, `to_list`, `reverse`; strings — `upper`, `lower`, `strip`, `split`, `replace`, `contains`, `starts_with`, `ends_with`, `find`.

### Functions, `Result`, `Option`, `match`

```side
fn add [a:0; b:0;] { return $a + $b; }      # defaults after `:`; `fn add [a; b]` has none

fn safe_div [a; b] -> Result<> {
    if [ $b == 0 ] { return Err("division by zero"); }
    return Ok($a / $b);
}

set r = safe_div(10, 2);
if [ r.is_ok() ] { print r.unwrap(); }      # 5

match [ safe_div(10, 0) ] {
    case Ok(value) { print "result:" value; }
    case Err(error) { print "error:" error; }
    else { print "unexpected"; }
}
```

Functions are local (parameters and inner variables do not leak), may be called before their declaration, and return `Result` / `Option` instead of throwing. `Result`: `is_ok`, `is_err`, `unwrap`, `unwrap_or`, `ok`, `err`. `Option` (`Some(x)` / `None`): `is_some`, `is_none`, `unwrap`, `unwrap_or`.

### `fn main`, arguments, exit codes

```side
fn main [] -> Result<> {
    if [ len($args) == 0 ] {
        return Err("missing argument");
    }
    print("hello", $args[0]);
    return Ok(0);
}
```

`main` is reserved: if defined and not called explicitly, it runs after the top-level statements; `Ok(...)` (or any non-`Result` value) exits 0, `Err(message)` prints a scoped error and exits 1. Extra CLI arguments after `--` arrive in `$args` (`side run script.side -- one two`).

### Commands, capture and status

`print` is a built-in command/function; any other command name is started as a real process. `$status` holds its exit code (non-zero does not stop the script), and `$(...)` captures trimmed stdout (an integer result becomes an `int`):

```side
set count = $(pgrep -c -f "worker");
if [ $count < 2 ] {
    print "starting worker";
    start-worker;
}
print "last status: $status";
```

`spawn(command, Vec[args...])` starts a process without a shell and returns a handle with `wait()`, `try_wait()` (`Option`), `kill()`, `pid()`.

### Files, env, regex, network

```side
#include std::io
#include std::regex
#include std::env

set f = File("out.txt");            # modes: "r", "w", "a", "rw"; created on first write
f.write("hello");
f.close();
set g = File("out.txt", "r");
print g.read();

set name = env_or("USER", "unknown");   # env("NAME") returns Option
print regex_replace("a1b2", "[0-9]", "#");
```

- `std::net` — `net::listen(addr)` → `listener` (`accept()`, `accept_timeout(ms)`, `serve(handler[, limit])`, `local_addr()`, `close()`); `net::connect(addr)` → `connection` (`read`, `read_until`, `read_line`, `read_exact`, `try_read`, `read_to_end`, `write`, `set_timeout`, `peer_addr`, `local_addr`, `close`).
- `std::http` — `http::parse_request(text)`, `http::response(status, body[, content_type])`, `http::read_request(client)`, `http::request(method, url[, headers, body, timeout_ms])` → `Result` with `{status, headers, body}`.
- `std::async` — `async::fetch(url)` and `async::fetch_all(Vec[urls])` on a shared tokio runtime (plain `http://` only).
- `std::side` — `side::tasks()`, `side::task(name[, args])`, `side::project()` to run tasks from `scripts/main.toml`.
- `std::process` — `spawn` and process helpers.

See [examples/http-server.side](examples/http-server.side), [examples/http-client.side](examples/http-client.side) and [examples/process-limit.side](examples/process-limit.side) for complete scripts.

### Errors, checks and debugging

Every parse and runtime error carries a line, the function, the file (mapped back through includes and plugins) and the user call stack:

```
Line [2]: index 5 out of range (length 2)
  at explode (helpers.side:2)
  at run (app.side:3)
  at main (app.side:5)
```

- `side check script.side` parses includes, plugins and syntax without running anything; errors point at `file:line:column`.
- `side fmt [paths...]` formats `.side` files (indentation, spacing, `$` sigil per `[format]` in `scripts/main.toml`); `side fmt --check` fails when a file would change, `--diff` prints changes. Variables in expressions may be written with or without `$`; the command form (`print $name;`) still requires `$`.
- `side run script.side --dry-run` prints the command trace without running commands.
- `[settings] write_on = true` in `scripts/main.toml` prints the command trace for a project.

## 3. Connecting modules

### Standard modules

Built into the interpreter and validated at parse time. `#include` documents the dependency and fails fast on typos; the functions themselves are resolved by name at runtime.

```side
#include std::vector
#include std::io
#include std::exception
```

Available modules: `vector`, `string`, `io`, `exception`, `math`, `async`, `http`, `native`, `net`, `process`, `regex`, `env`, `side`.

### User modules and packages

`#include super::<name>` loads a `.side` file from `.venv` next to the script (falling back to `.venv` in the current directory). Resolution order:

1. `.venv/<name>.side` — a single-file module;
2. `.venv/<name>/<name>.side` — a package directory;
3. `.venv/<name>/mod.side` — a package directory with a `mod.side` entry.

Include expansion is textual: the module's source is prepended before the script with a source map, so errors inside a module point at the module file and line. Included functions share one global namespace — prefix them with the module name (`json_parse`, `url_encode`) to avoid clashes.

Install packages with `side pkg`:

```sh
side pkg add json ./packages/json                                  # local folder
side pkg add json https://github.com/dmkuzin2011-code/Side.git     # from the Side repo
side pkg add json https://github.com/user/monorepo.git#libs/json   # explicit subdirectory
side pkg list
side pkg remove json
```

- Sources: a local `.side` file or directory (copied), a git URL (`--depth 1` clone), optionally with `#subdir`. Git sources are searched at the repository root, in `packages/<name>`, in `<name>`, or in `#subdir`.
- `side.lock` records `name`, `source`, `version` and the git commit of every installed package; `.venv/` holds the files. Add `.venv/` and `.side/` to `.gitignore` (or commit `side.lock` to pin versions).
- A package folder may carry a `side.toml` manifest:

```toml
[package]
name = "json"
version = "0.1.0"
description = "JSON parser and serializer for Side"
```

Official packages live in [`packages/`](packages/): [`json`](packages/json/README.md), [`url`](packages/url/README.md), [`base64`](packages/base64/README.md). To write a new one: create `packages/<name>/side.toml` and `packages/<name>/<name>.side`, prefix every function with the package name, return `Result` from fallible functions, add a test in `src/dispatcher/siderunner/test/interpreter/packages.rs`, and document it in `packages/<name>/README.md` with an icon in `packages/<name>/assets/`.

### Plugins

Plugins extend Side without rebuilding it. A plugin is a folder `plugins/<name>/` with `side.toml` and `<name>.side` (or a single `plugins/<name>.side`), or the same layout in the global plugins folder (`~/.config/side/plugins`, or `$SIDE_HOME/plugins`). Project plugins shadow global ones.

```sh
side plugin new docker      # scaffolds plugins/docker/side.toml and docker.side
side plugin list
```

```side
fn docker_ps [] {
    return $(docker ps -q);
}

fn hook_before_run [ctx] {
    set target = $ctx["target"];
    print("[docker] running $target");
}

fn hook_after_run [ctx] {
    print("[docker] finished with status " + str($ctx["status"]));
}
```

Hooks: `hook_before_run` (error stops the run), `hook_after_run` (always), `hook_on_error` (on runtime failure). They receive one `ctx` dict: `event`, `command`, `target`, `args`, `project`, `status`, `error` (`Some(message)` / `None`). Plugin functions are loaded into every script — prefix them with the plugin name. Plugin source is prepended with a source map, so errors point at the plugin file. Implementation: `src/plugins.rs`, `src/dispatcher/plugin_cmd.rs`, `call_hook` in `src/dispatcher/siderunner/interpreter/eval/mod.rs`; tests in `src/plugins.rs` and `test/interpreter/hooks.rs`.

## 4. Native libraries (DLL / SO / DYLIB)

`#include std::native` gives access to `native::load(path)`, which loads a dynamic library into the Side process and returns a `library` handle.

```side
#include std::native

set lib = native::load("./mathlib.dll");
if [ lib.has("add") ] {
    set sum = lib.call("add", 2, 3);
    set half = lib.call_float("half", 8.0);
    set text = lib.call_text("greet", "Side");
    print($sum, $half, $text);
}
lib.close();
```

### API

| Method | C signature | Side result |
| --- | --- | --- |
| `lib.has(name)` | — | `bool` (false if closed or missing) |
| `lib.call(name, ...)` | `int64_t f(int64_t, ...)` | `int` |
| `lib.call_i8/i16/i32/i64`, `call_u8/u16/u32/u64` | same, return of that width | matching fixed-width int |
| `lib.call_float(name, ...)` | `double f(double, ...)` | `float` |
| `lib.call_f32(name, ...)` | `float f(float, ...)` | `float32` |
| `lib.call_bool(name, ...)` | `_Bool f(int64_t, ...)` | `bool` |
| `lib.call_void(name, ...)` | `void f(int64_t, ...)` | — |
| `lib.call_text(name, ...)` | `const char *f(const char *, ...)` | `string` |
| `lib.close()` | — | — (library stays loaded until `close()` or script end) |

Rules of the calling convention:

- C ABI only (`extern "C"`), **up to 6 arguments**, one return value.
- **All arguments of one call use the same slot type**: integers (`int64` slots) for `call` / `call_i*` / `call_u*` / `call_bool` / `call_void`, doubles for `call_float`, floats for `call_f32`, C strings for `call_text`. A function mixing integer and floating-point parameters must be wrapped in a C-ABI shim with a uniform signature.
- No structs by value, no callbacks/function pointers, no variadic functions. Pointers fit in an `int64` slot — pass them as integers.
- Strings are NUL-terminated UTF-8 (`const char *`); `call_text` copies the returned string and does **not** free it (return a static/pooled buffer or accept the small leak).
- Errors are runtime errors with the script line and call trace, e.g. `failed to load library ...` or ``symbol `nope` not found: ...``; after `lib.close()`, `has` returns `false` and calls fail with `library is closed`.
- The architecture of the library must match the `side` binary (x64 with the official builds).

### Worked example: a Rust `cdylib`

Create a tiny library:

```sh
cargo new --lib mathlib
cd mathlib
```

`Cargo.toml`:

```toml
[package]
name = "mathlib"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]
```

`src/lib.rs` (on edition 2021 use `#[no_mangle]` instead of `#[unsafe(no_mangle)]`):

```rust
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[unsafe(no_mangle)]
pub extern "C" fn add(a: i64, b: i64) -> i64 {
    a + b
}

#[unsafe(no_mangle)]
pub extern "C" fn add32(a: i32, b: i32) -> i32 {
    a + b
}

#[unsafe(no_mangle)]
pub extern "C" fn half(x: f64) -> f64 {
    x / 2.0
}

#[unsafe(no_mangle)]
pub extern "C" fn greet(name: *const c_char) -> *mut c_char {
    let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
    CString::new(format!("Hello, {name}!")).unwrap().into_raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn reset(_seed: i64) {}
```

Build it:

```sh
cargo build --release
# Windows: mathlib\target\release\mathlib.dll
# Linux:   mathlib/target/release/libmathlib.so
# macOS:   mathlib/target/release/libmathlib.dylib
```

Call it from Side (`demo.side` next to the project):

```side
#include std::native

set lib = native::load("./mathlib/target/release/mathlib.dll");
print("has add:", lib.has("add"));
print("add:", lib.call("add", 2, 3));
print("add32:", lib.call_i32("add32", 2, 3));
print("half:", lib.call_float("half", 8.0));
print("greet:", lib.call_text("greet", "Side"));
lib.call_void("reset", 0);
print("reset: ok");
lib.close();
```

Output (verified on Windows x64):

```
has add: true
add: 5
add32: 5
half: 4.0
greet: Hello, Side!
reset: ok
```

### Opaque handles: real libraries with state

Because pointers fit in `int64` slots, a library can expose opaque handles instead of structs:

```rust
pub struct Counter {
    total: i64,
}

#[unsafe(no_mangle)]
pub extern "C" fn counter_new() -> i64 {
    Box::into_raw(Box::new(Counter { total: 0 })) as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn counter_add(handle: i64, value: i64) -> i64 {
    let counter = unsafe { &mut *(handle as *mut Counter) };
    counter.total += value;
    counter.total
}

#[unsafe(no_mangle)]
pub extern "C" fn counter_free(handle: i64) {
    unsafe { drop(Box::from_raw(handle as *mut Counter)) };
}
```

```side
#include std::native

set lib = native::load("./mathlib/target/release/mathlib.dll");
set counter = lib.call("counter_new");
print("add 10:", lib.call("counter_add", $counter, 10));   # 10
print("add 5:", lib.call("counter_add", $counter, 5));     # 15
lib.call_void("counter_free", $counter);
lib.close();
```

The same pattern works for wrapping a C/C++ library: write a small C-ABI shim crate (or C file) that hides structs, callbacks and mixed argument types behind `handle`-based `int64`/`double`/`const char *` functions, and load the shim from Side.

### System libraries

Libraries in the system search path can be loaded by name — no path needed. Verified on Windows:

```side
#include std::native

set kernel = native::load("kernel32.dll");
if [ kernel.has("GetTickCount64") ] {
    print("uptime ms:", kernel.call_u64("GetTickCount64"));
}
kernel.close();
```

On Linux/macOS the same works with `libc.so.6`, `libm.so.6`, etc. (`call_float` for `double`, `call_text` for `const char *`).

### C / C++ skeleton

```c
#include <stdint.h>
#ifdef _WIN32
#define EXPORT __declspec(dllexport)
#else
#define EXPORT __attribute__((visibility("default")))
#endif

EXPORT int64_t add(int64_t a, int64_t b) { return a + b; }
EXPORT int32_t add32(int32_t a, int32_t b) { return a + b; }
EXPORT double half(double x) { return x / 2.0; }
```

Compile with `gcc -shared -fPIC math.c -o libmath.so` (Linux), `clang -dynamiclib math.c -o libmath.dylib` (macOS) or `cl /LD math.c` (Windows). Export names must be undecorated — use `extern "C"` in C++ (and a `.def` file or `dllexport` on Windows).

### Limitations and workarounds

- **Callbacks from native code** (events, UI callbacks, native threads calling back into Side) are not supported — the interpreter is single-threaded. Keep the event loop in Side: e.g. poll with `lib.call("poll", handle)` from a Side loop, or expose the callback surface as TCP/HTTP and use `listener.serve("handler")`.
- **Mixed argument types**: wrap in a shim with all-integer slots, or pass doubles via a handle/out-pointer.
- **Structures**: pass a pointer to a Side-allocated buffer? No — use `new`/`free` functions inside the library and pass the handle as `int64`.
- **Error details**: there is no `errno`/exception bridge; agree on return codes (e.g. `0` success, negative error) or add `lib.call_text("last_error")`.
- **Debugging**: check the export name with `lib.has("name")`; on Windows, `dumpbin /exports mathlib.dll` (or `objdump -p`) lists exports; decorated C++ names will not be found. `side check` only parses the script — it does not load libraries.

## 5. Working on Side itself

### Branches, commits, releases

- Work on `dev`; when `cargo test` is green and the change is tried on a real script, merge `dev` into `main` and push both.
- Commit subjects are imperative and focused: `Add switch/case operator`, `Fix native call_text on closed library`.
- Version comes from git tags: `git tag v0.1.3` + push the tag; `build.rs` picks up `git describe --tags --abbrev=0`. Do not add `version` back to `Cargo.toml`.
- `etc_docs/`, `.side/`, `.venv/`, `target/` are gitignored; put long reports in `etc_docs/`.
- Keep user-visible changes in `README.md`, contributor-facing rules in `CONTRIBUTING.md`.

### Development loop

1. Pick the smallest place that owns the behaviour (see the map above).
2. Make the change.
3. Add or update a test in `src/dispatcher/siderunner/test/` (or next to the module for `pkg.rs`, `plugins.rs`, `processes.rs`).
4. `cargo test` — keep all tests green; never weaken an existing test.
5. Try it on a real script: `cargo run -- run examples/http-server.side`, `target/debug/side.exe check ...`.
6. `cargo build --release` (also verifies `pack` packaging).
7. Commit on `dev`, merge into `main`, push.
8. For performance work: `cargo bench -- <filter>` and `python benches/compare.py --iters 9`, then update `benches/RESULTS.txt`.

### Recipes: where to touch what

| Task | Files |
| --- | --- |
| New built-in function | `eval/builtins.rs` (match arm + arity/type checks), `eval/methods.rs` if it is a method, test in `test/interpreter/eval.rs` or `stdlib.rs`, `README.md` |
| New method on an existing type | `eval/methods.rs`, test in `test/interpreter/eval.rs`/`types.rs`, `README.md` |
| New std module function | Rust implementation in `stdlib/*.rs` if it needs OS/tokio, register the name in `eval/builtins.rs`, add the module to `STD_MODULES` in `modules.rs`, tests |
| New syntax | `lexer.rs` → `ast.rs` → `parser.rs` → `eval/mod.rs` (and `ops.rs`/`methods.rs`) → tests → `README.md` |
| New CLI command | `args.rs` (`Commands` + sub-enum if needed) → `dispatcher/mod.rs` (match arm + `print_help` row) → new `src/dispatcher/<name>_cmd.rs` → tests |
| Formatter rule | `interpreter/formatter.rs` (`tokenize_line`, `render_expression`, `normalize_word`, `format_source`), tests in `test/interpreter/format.rs`, `README.md` (Formatter) |
| New package | `packages/<name>/{side.toml,<name>.side,README.md,assets/}`, test in `test/interpreter/packages.rs`, `CONTRIBUTING.md` |
| New plugin feature | `src/plugins.rs`, `plugin_cmd.rs`, hooks in `eval/mod.rs` (`call_hook`), tests in `src/plugins.rs` and `test/interpreter/hooks.rs`, `README.md` |
| Process supervisor | `src/processes.rs`, `dispatcher/process_cmd.rs`, `scripts/processes.toml` schema in `README.md` |
| Performance | `benches/interpreter.rs` (criterion-style, harness = false), `benches/compare.py`, `benches/RESULTS.txt` |

### How the tests work

Tests live in `src/dispatcher/siderunner/test/`. Most drive the interpreter without spawning real processes: `MockRunner` implements `CommandRunner`, records every executed command into `calls`, and returns a configurable `status` and captured `output`. Helpers in `test/interpreter/mod.rs`:

```rust
let calls = run_program("set x = 2; echo $x;").unwrap();        // status 0, no output
let calls = run_program_with("set s = $(date);", 0, "2026-01-01").unwrap();
```

- `syntax.rs`, `eval.rs`, `types.rs`, `errors.rs` — language behaviour and error messages/lines.
- `stdlib.rs` — `net`, `http`, `native` (builds a small Rust `cdylib` fixture with `cargo` in a temp dir and loads it), regex, files.
- `packages.rs` — copies `packages/<name>` into a temp `.venv`, expands `#include super::<name>` and runs a script.
- `hooks.rs` — plugins and hooks via `execute_with_context`; `entry.rs` — `fn main`; `automation.rs` — `std::side` tasks.

Module-level tests (`pkg.rs`, `plugins.rs`, `processes.rs`, `config.rs`, `proxy.rs`) cover the Rust side; `cargo test <filter>` runs a subset.

### Conventions

- Code, comments, examples and tests are in English.
- `ParseError` and `RuntimeError` always carry a line; user-facing messages name the offending value/type.
- New syntax is additive; do not break existing scripts.
- Fallible `.side` functions return `Result`; library code returns `Result<_, String>` or `RuntimeError`, never panics.
- Package and plugin functions are prefixed with their name (one global namespace).
- Every user-visible change updates `README.md` (and `packages/<name>/README.md` / `CONTRIBUTING.md` where relevant).

### Packaging and release artifacts

```sh
./script.sh                          # Linux/macOS/Git Bash: tests, release build, zip
./script.ps1                         # Windows PowerShell
target/release/pack target/release side.zip          # binaries only
target/release/pack target/release scripts side.zip  # binaries + scripts/
docker build -t side . && docker run --rm -v "$(pwd):/workspace" -w /workspace side run some.side
```

## 6. Troubleshooting

| Symptom | Cause / fix |
| --- | --- |
| `side is not initialized in ...` | run `side init` in the project folder (creates `scripts/`, `bin/`, `plugins/`) |
| `unknown standard module std::x (available: ...)` | typo in `#include std::...`; see the list in the message or `STD_MODULES` in `modules.rs` |
| `invalid include ... (expected std::... or super::...)` | only `std::` and `super::` includes exist |
| `#include super::name` cannot find the module | install it with `side pkg add` or place `.venv/<name>.side` next to the script |
| `Line [N]: ... at fn (file:line)` | scoped runtime error; `N` is the line in the mapped file (module/plugin files are mapped back) |
| `main returned Err(...)` | `fn main` returned `Err`; exit code is 1 |
| `failed to load library ...` | wrong path (relative to the current directory), wrong architecture, or missing dependency |
| ``symbol `x` not found: ...`` | export is missing or decorated; check with `lib.has("x")` / `dumpbin /exports` |
| `at most 6 arguments are supported` | wrap the function in a C-ABI shim with a handle |
| `library is closed` | `lib.close()` was called; reload with `native::load` |
| `package ... not found in ...` | the source does not contain `<name>.side` / `<name>/<name>.side` / `mod.side` at root, `packages/<name>`, `<name>` or `#subdir` |
| `side -v` shows `0.0.0` | no git tag reachable from the commit (`git describe --tags --abbrev=0`) |
| Plugin error points at `plugins/...` | expected: plugin source is prepended with its own source map |
| `side up` / `ps` shows nothing | run from the project root; manifest is `scripts/processes.toml`, state in `.side/` |

## 7. Where to look next

- User-facing reference: [README.md](README.md) — commands, language, stdlib, packages, plugins, processes, native.
- Contributor rules and packaging: [CONTRIBUTING.md](CONTRIBUTING.md).
- Official packages: [packages/](packages/) — each module has its own README and icon in `assets/`.
- Benchmarks and where Side stands against CPython: [benches/RESULTS.txt](benches/RESULTS.txt).
- Longer working notes and experiment reports (ignored by git): `etc_docs/`.
