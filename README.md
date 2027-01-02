<div align="center">
    <img src="assets/homunculus.png" width=300 height=300>
</div>

[![Rust](https://img.shields.io/badge/Rust-7A0D25?style=flat&logo=rust&logoColor=white)](https://rust-lang.org)
![CLI](https://img.shields.io/badge/CLI-tool-blue?logo=windowsterminal&logoColor=white)
[![License: MPL 2.0](https://img.shields.io/badge/License-MPL_2.0-brightgreen.svg)](https://opensource.org/licenses/MPL-2.0)

# Side

Side is an automation tool and an embedded scripting language (`.side`) in a single binary. It runs shell-like commands, talks to the network (TCP, HTTP, async requests), loads native libraries (`.dll` / `.so` / `.dylib`) and ships its own TCP proxy.

[Preview](#preview) · [Quick start](#quick-start) · [Commands](#commands) · [Plugins](#plugins) · [Tasks and aliases](#tasks-and-aliases) · [Language](#side-language) · [Standard library](#standard-library) · [Docker](#docker) · [Benchmarks](#benchmarks) · [Contributing](CONTRIBUTING.md)

## Preview

![Side preview](assets/side-preview.gif)

[Watch the full-quality MP4](assets/side-preview.mp4) — `side pkg add`, `side run`, `side up`, `side ps` and `side down` in one run.

## Quick start

Download the archive for your platform from [Releases](https://github.com/dmkuzin2011-code/Side/releases) (`side-linux.zip`, `side-macos.zip` or `side-windows.zip`), unpack it and put `side` on your `PATH`:

```sh
unzip side-linux.zip -d side
export PATH="$PWD/side:$PATH"     # Windows: add the unpacked folder to PATH
side --version
```

On Windows you can instead run `side-<version>-windows-setup.exe` from [Releases](https://github.com/dmkuzin2011-code/Side/releases): the installer copies `side.exe` and `pack.exe` to `%LOCALAPPDATA%\Side`, adds that folder to your user `PATH`, and includes an uninstaller. Restart your terminal after installing.

On Linux and macOS, `install.sh` downloads the matching release zip and installs `side` and `pack` into `~/.local/bin`:

```sh
curl -fsSL https://raw.githubusercontent.com/dmkuzin2011-code/Side/main/install.sh -o install.sh
sh install.sh
```

Use `sh install.sh --version 0.1.5` for a specific release, `--dir DIR` for another install folder, or `--uninstall` to remove `side` and `pack` from the install directory.

Initialize a project in the current directory — this creates `scripts/` (`main.toml`, `proxy.toml`, `hello.side`) and `bin/`:

```sh
side init
```

Save as `hello.side`:

```side
set name = "world";
if [ len($args) > 0 ] {
    set name = $args[0];
}
print("Hello, $name!");
```

```console
$ side run hello.side -- Side
Hello, Side!
```

## Commands

| Command | Behavior |
| --- | --- |
| `side init` | Creates `scripts/` (`main.toml`, `proxy.toml`, `hello.side`), `bin/` and `plugins/` in the current directory. |
| `side run <target> [--dry-run] [--strict] [-- <args...>]` | Runs a `.side` file, a task from `scripts/main.toml` or an alias chain; extra arguments are passed to the script as `$args`. Safety analyzer warnings are printed before execution; `--strict` aborts on them. |
| `side alias add <name> <target>` / `list` / `remove <name>` | Manages global aliases stored in the system config folder (`aliases.toml`). |
| `side bin <name> [args...]` | Runs a binary from `bin/`. |
| `side proxy [--nginx \| --container]` | Parses `scripts/proxy.toml`, generates an nginx snippet (`--nginx`, default `scripts/side-proxy.conf`) or runs the built-in TCP proxy (`--container`). |
| `side check <target>` | Checks a `.side` file or task without running it: includes, syntax and statement count; errors point at the file and line. |
| `side analyze <target>` | Runs the static safety analyzer without executing: unchecked `unwrap()`, conversions that can fail, divisions without a zero check, `File.read()` without `exists()`, unreachable code; exits with code 1 when warnings are found. |
| `side fmt [paths...] [--check \| --diff]` | Formats `.side` files (indentation, spacing, `$` variables per `[format]` in `scripts/main.toml`); `--check` and `--diff` do not write files. |
| `side pkg add <name> <source>` / `list` / `remove <name>` | Installs a module from a git URL or a local path into `.venv`, records it in `side.lock`, lists or removes packages. |
| `side up [names...]` | Starts processes from `scripts/processes.toml` in the foreground and supervises them (restarts per policy, logs, Ctrl+C stops all). |
| `side ps` | Shows processes from the manifest, whether they are running, their pid and the supervisor status. |
| `side logs <name> [--lines N]` | Shows the tail of a process log (`.side/logs/<name>.log`). |
| `side down [names...]` | Stops the supervisor and running processes. |
| `side plugin list` | Lists plugins from `plugins/` and the global plugins folder. |
| `side plugin new <name>` | Creates `plugins/<name>/side.toml` and `plugins/<name>/<name>.side`. |
| `side -v` / `--version` | Prints the version. |

`pack` bundles the release binaries (and `scripts/` if present) into a zip archive:

```sh
target/release/pack target/release side.zip
target/release/pack target/release scripts side.zip
```

## Processes

`scripts/processes.toml` describes long-running processes of a project. `side up` starts them, prefixes their output with `[name]`, writes logs to `.side/logs/<name>.log` and restarts them according to their policy:

```toml
[[process]]
name = "api"
file = "api.side"          # a .side script with fn main, or use bin = "cargo"
args = ["--port", "8080"]
restart = "on-failure"     # never | on-failure | always
restart_limit = 3          # 0 = unlimited

[[process]]
name = "worker"
bin = "cargo"
args = ["run", "--bin", "worker"]
env = { RUST_LOG = "info" }
restart = "always"
```

```sh
side up                 # start everything and supervise (Ctrl+C stops all)
side up api             # only selected processes
side ps                 # status, pid, restart policy, supervisor
side logs api --lines 20
side down               # stop the supervisor and all processes
side down api           # stop one process
```

A `.side` process runs as `side run <file> -- <args>`. A script may define a reserved entry function `main`; it is called after the top-level statements and its `Result` decides the exit status: `Ok(..)` (or any non-`Result` value) is success, `Err(message)` fails the script with exit code 1 and a scoped error:

```side
fn main [] -> Result<> {
    print("starting");
    if [ len($args) == 0 ] {
        return Err("missing argument");
    }
    return Ok(0);
}
```

```console
$ side run fail.side
starting
[ERROR] Line [1]: main returned Err(boom)
  at main (fail.side:1)
```

State lives in `.side/` (`pids/`, `logs/`, `supervisor.pid`, `stop`); add `.side/` to `.gitignore`.

## Plugins

Plugins extend Side without rebuilding it: their functions are loaded into every script, and their hooks run around each script or task. A plugin is a folder in `plugins/` (next to `scripts/`) or in the global plugins folder (`~/.config/side/plugins`, or `$SIDE_HOME/plugins`):

```sh
side plugin new docker          # creates plugins/docker/side.toml and plugins/docker/docker.side
side plugin list                # name, version, scope and entry of every plugin
```

```
plugins/
  docker/
    side.toml                   # [plugin] name, version, description
    docker.side                 # entry: functions and hooks
```

```toml
[plugin]
name = "docker"
version = "0.1.0"
description = "docker helpers"
```

`docker.side` defines ordinary `.side` functions — they become available in every script, so prefix them with the plugin name to avoid clashes — and optional hooks:

```side
fn docker_ps [] {
    return $(docker ps -q);
}

fn hook_before_run [ctx] {
    set target = $ctx["target"];
    print("[docker] running $target");
}

fn hook_after_run [ctx] {
    set status = $ctx["status"];
    print("[docker] finished with status $status");
}

fn hook_on_error [ctx] {
    set error = $ctx["error"];
    if [ error.is_some() ] {
        set message = error.unwrap();
        print("[docker] error: $message");
    }
}
```

Hooks receive one `ctx` dict:

| Key | Meaning |
| --- | --- |
| `event` | `hook_before_run`, `hook_after_run` or `hook_on_error` |
| `command` | `run` for scripts and tasks |
| `target` | script path or task name |
| `args` | `Vec` of extra arguments |
| `project` | current directory |
| `status` | exit code: `0` on success, `1` on failure (after/on_error) |
| `error` | `Some(message)` on failure, `None` on success (after/on_error) |

- `hook_before_run` runs before the script body; an error in the hook stops the run.
- `hook_after_run` runs after the script (and its `main`) finishes, on success and on failure.
- `hook_on_error` runs when the script fails with a runtime error.
- `side check` loads plugins too, so plugin syntax errors are reported with the plugin file and line.
- A plugin can be a single `plugins/<name>.side` file instead of a folder; a project plugin shadows a global plugin with the same name.
- Errors inside plugin code point at the plugin file (`plugins/docker/docker.side:12`).

## Tasks and aliases

Instead of long terminal commands, define tasks in `scripts/main.toml`. Each task is a `[[script]]` block:

```toml
[settings]
write_on = false

[[script]]
name = "build"
bin = "cargo"
args = ["build", "--release"]

[[script]]
name = "hello"
file = "hello.side"
args = ["world"]
```

`bin` tasks run a binary; `file` tasks run a `.side` script (resolved relative to the current directory or `scripts/`). Task `args` and extra CLI arguments (`side run hello -- Alice`) are passed to `.side` scripts as `$args`. `[settings] write_on = true` prints the interpreter's command trace for the project.

Global aliases persist across directories:

```sh
side alias add b build     # alias "b" for the "build" task
side alias list
side alias remove b
```

### Automation from `.side`

`#include std::side` exposes the automation layer inside scripts:

- `side::tasks()` → dict of tasks from `scripts/main.toml` (`{name: {bin | file, args}}`);
- `side::task(name[, args])` → runs a task (`.side` tasks run in a nested interpreter, binary tasks are spawned) and returns its exit code;
- `side::project()` → dict with `dir`, `scripts` and `tasks`.

```side
set tasks = side::tasks();
if [ tasks.contains("build") ] {
    set code = side::task("build", Vec["--release"]);
    if [ $code != 0 ] { print "build failed"; }
}
```

## `.side` language

`.side` files are executed by the built-in interpreter: commands are still plain shell-like lines, and the language adds variables, typed values, collections, functions, modules and control flow. Statements are separated by `;` or by a line break; blocks are written in `{ }`, conditions in `[ ]`.

### Types and operators

- Types: `int` (`42`), `float` (`3.14`), `bool` (`true`/`false`), `string` (`"hi"` / `'hi'`), `fstring` (`f"hi {name}"`), `array` (fixed size), `vec` (dynamic list), `dict`, `result`, `option`, `file`, `process`, `listener`, `connection`, `library`, `buffer`, and user-defined `struct` types.
- Integer literals: decimal (`42`), hex (`0x5f3759df`), binary (`0b1010`), octal (`0o17`), with `_` separators (`1_000_000`, `1_000.5`). Prefixed literals wrap to 64-bit two's complement, so `0xFFFFFFFFFFFFFFFF` is `-1` — handy for C flags and masks.
- Variables: `set name = "World"`, interpolated as `$name`, `${name}` or `"Hello, $name!"`. In expressions a variable may be written with or without `$` (`$name` or `name`); the command form (`print $name;`) still requires `$`. Index assignment: `set a[0] = 5`, `set d["k"] = 1`.
- Operators: `+ - * / %` (int stays int, mixing with float promotes to float, `+` joins strings and concatenates arrays/vecs), comparisons `== != < <= > >=`, logic `&& || !`, parentheses.
- Conversions: `int(x)`, `float(x)`, `str(x)`, `bool(x)`, `typeof(x)`, `len(x)`.
- Fixed-width types (explicit, used at FFI boundaries): `int8`, `int16`, `int32`, `int64`, `uint8`, `uint16`, `uint32`, `uint64`, `float32`.
- Comments: `// ...` runs to the end of the line and `/* ... */` is a block comment. `#` is not a comment; a line that starts with `#include` (followed by a space) is a module import.

### F-strings

Python-style f-strings interpolate expressions written in `{ }` inside `f"…"` or `f'…'` literals. Expressions use the normal `.side` syntax (variables with or without `$`, calls, operators, nested strings); `{{` and `}}` produce literal braces, and `$` in the text is literal:

```side
set name = "Side";
set n = 3;
set s = f"Hello, {name}! {n + 1} * 2 = {(n + 1) * 2}";
print($s);                    // Hello, Side! 4 * 2 = 8
print(f"braces {{}} and {name.upper()}");   // braces {} and SIDE
```

An f-string is its own type — `typeof($s)` reports `fstring` — that inherits all string behaviour: it works with `len`, indexing, iteration, `+`, comparisons, every string method (`upper`, `split`, `starts_with`, …), `print`, file/network writes and anywhere a string argument is expected. `str($s)` converts it to a plain `string`.

Strings and f-strings also have a `format` method with positional placeholders: `{}` takes the next argument and `{0}` an explicit index; `{{`/`}}` are literal braces. Calling `.format()` with no arguments on an f-string returns it as a plain `string`:

```side
print("{} + {} = {}".format(1, 2, 3));   // 1 + 2 = 3
print("{1} {0}".format("a", "b"));        // b a
print(typeof(f"hi {1}".format()));        // string
```

### Fixed-width numbers

`int8(x)`, `uint8(x)`, `int32(x)`, `float32(x)` … convert a value to the explicit type; integers wrap to two's complement of their width and `typeof` reports the type name:

```side
set small = int8(200);          // -56
set byte = uint8(300);          // 44
set flags = $byte + 10;         // same kind stays uint8 (wraps)
set wide = int8(100) + int16(100);   // promotes to int16: 200
set mixed = int8(5) + 10;       // mixed with plain int → int64: 15
```

Arithmetic promotes to the wider kind; equal widths keep their kind (signed + unsigned of the same width widen to the next signed kind). `int(x)` turns any typed integer back into a plain `int`. Plain `int`/`float` stay the default — existing scripts are unaffected.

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

for [ set i in 5 ] { print $i; }              // 0 1 2 3 4
for [ set i in 2 .. 5 ] { print $i; }         // 2 3 4
for [ set item in $vec ] { print $item; }     // elements of an array/vec/dict (keys)/string (chars)
```

`else if` is a synonym for `elif`. `break` leaves the nearest loop, `continue` jumps to its next iteration, `exit` stops the script.

`switch` compares a value with `case` labels (several labels may share one branch; there is no fallthrough) and falls back to `else`:

```side
switch [ $status ] {
    case 0 { print "ok"; }
    case 1, 2 { print "warning"; }
    else { print "failure"; }
}
```

### Collections

```side
set fixed = [0; 500];             // fixed-size array of 500 zeros
set literal = [0, 1, 2, 3];       // array literal
set items = Vec[];                // dynamic vec
items.append(1); items.append(2);
items.insert(0, 0);               // also pop, remove, index, extend, clear, reverse, copy
set d = ("a": 1, "b": 2);         // dict literal; `set d = ();` is an empty dict
set d["c"] = 3;
print($fixed[0], $d["a"], $items[-1]);
```

Python-style methods: vecs — `append`, `extend`, `insert`, `pop`, `remove`, `index`, `clear`, `reverse`, `copy`; dicts — `keys`, `values`, `get`, `contains`, `pop`, `clear`; arrays — `copy`, `to_list`, `reverse`; strings and f-strings — `upper`, `lower`, `strip`, `split`, `replace`, `contains`, `starts_with`, `ends_with`, `find`, `format`.

### Functions

```side
fn add [a:0; b:0;] { return $a + $b; }      // defaults; `fn add [a; b]` has no defaults
fn safe_div [a; b] -> Result<> {
    if [ $b == 0 ] { return Err("division by zero"); }
    return Ok($a / $b);
}

set r = safe_div(10, 2);
if [ r.is_ok() ] { print r.unwrap(); }       // 5
```

Functions are local: parameters and variables set inside a function do not leak outside, and functions can be called before their declaration. `Result` has `is_ok`, `is_err`, `unwrap`, `unwrap_or`, `ok`, `err`; `Option` (`Some(x)` / `None`) has `is_some`, `is_none`, `unwrap`, `unwrap_or`.

A function named `main` is reserved: if the script defines it and does not call it itself, it runs after the top-level statements and its `Result` decides the exit status (`Ok` → 0, `Err(message)` → error and exit code 1). See [Processes](#processes).

### Structs and methods

`struct` declares a named record with default field values; calling the struct name constructs a new instance, passing fields positionally (omitted fields use their defaults, fields without `=` default to `null`):

```side
struct Point {
    set x = 0
    set y = 0
}

set p = Point(1, 2);
set origin = Point();
print($p.x, $p.y);          // 1 2
print(typeof($p));          // Point
print($p);                  // Point { x: 1, y: 2 }
```

Methods are functions named `Struct::method` whose first parameter is `self`; `self` is bound to the instance, so fields are read as `self.x` and mutated with `set self.x = …`. Both `p.move(3, 4)` and the explicit `Point::move($p, 3, 4)` call the same method:

```side
fn Point::move [self; dx; dy] {
    set self.x = self.x + $dx;
    set self.y = self.y + $dy;
    return self;
}

fn Point::describe [self] {
    return f"Point({self.x}, {self.y})";
}

set p = Point(1, 2);
p.move(3, 4);
print(p.describe());        // Point(4, 6)
Point::move($p, 1, 1);
print($p.describe());       // Point(5, 7)
```

Structs are **reference values**: assigning a struct to another variable, passing it to a function, or putting it into a `vec`/`dict` shares the same instance, so mutations are visible through every reference. `==` compares the type name and all fields; `str($p)` produces `Point { x: …, y: … }`. Field access and assignment work on variables, nested fields (`line.end.x`) and collection elements (`set items[0].y = 1`); reading or writing an unknown field is a runtime error. Default field expressions are evaluated for each new instance, so `set items = Vec[]` gives every instance its own vec.

### Match

`match` destructures `Result`/`Option` or compares with literal patterns:

```side
match [ safe_div(10, 2) ] {
    case Ok(value) { print "result:" $value; }
    case Err(error) { print "error:" $error; }
    else { print "unexpected"; }
}

match [ Some(7) ] {
    case Some(value) { print $value; }
    case None { print "nothing"; }
}
```

### Errors and scope

Every runtime and parse error carries its location: the failing line, the function it happened in, the file (`#include super::` modules are mapped back to their own files) and the call stack of user functions:

```
Line [2]: index 5 out of range (length 2)
  at explode (helpers.side:2)
  at run (app.side:3)
  at main (app.side:5)
```

`server.serve` prints the same scoped error for a failing handler (`[SERVE] handler ... failed: ...`) and continues with the next client, so one bad request cannot take the server down.

### Handling errors

Runtime errors can be caught with `try { ... } catch [e] { ... }`: the catch variable receives the error message as a string, and execution continues after the block. Errors raised in functions called from the `try` body are caught too; `return`, `break` and `continue` inside `try` are not errors and propagate normally.

```side
try {
    set number = int(input("Number: "));
    print(100 / $number);
} catch [e] {
    print("failed:", $e);
}
```

`try_int(x)` and `try_float(x)` convert a value to an `int` / `float` and return an `Option` (`Some(value)` or `None`) instead of failing:

```side
set n = try_int(input("Number: "));
if [ n.is_some() ] {
    print("number:", n.unwrap());
}
```

### Safety analyzer

`side analyze <target>` (and every `side run`, before executing the script) runs a static pass over the AST and prints `[WARN]` lines with the rule name:

- `unwrap` — `unwrap()` without an `is_ok()` / `is_some()` check (or a `match` arm) guarding it;
- `conversion` — `int(...)` / `float(...)` / fixed-width conversions that may fail on non-numeric input (use `try_int` / `try_float` or validate with `regex_match`);
- `division` — `/` or `%` by zero or by a divisor without a `!= 0` check;
- `file` — `File.read()` without an `exists(path)` check;
- `unreachable` — statements after `return`, `break`, `continue` or `exit`.

`side run --strict` stops before execution when the analyzer finds warnings; without `--strict` the warnings are informational. `side analyze` exits with code 1 when there are warnings, so it can be used as a CI gate.

### Formatter

`side fmt [paths...]` formats `.side` files — by default every `.side` file in the current project (skipping `.venv`, `.side`, `target`, `.git`, `node_modules`, `dist`). It normalizes 4-space indentation, expands one-line blocks to separate lines, puts single spaces around operators and after commas, normalizes `#include` lines and blank lines, preserves comments and string literals, and keeps the code valid: `side check` passes on formatted files. `--check` lists files that would change and exits with code 1 (for CI); `--diff` prints the changed lines without writing.

The `$` sigil is optional in expressions (`$name` and `name` are equivalent there; the command form still requires `$`: `print $name;`). The formatter rewrites code to the style configured in `scripts/main.toml`:

```toml
[format]
dollar = true   # true: $name in expressions; false: plain name (command form keeps $)
indent = 4      # spaces per indentation level
```

### Commands and status

`print` is built into the interpreter in two forms and prints its arguments joined by a space:

- **command form** — a plain line of whitespace-separated words (literals and `$vars`, no expressions or commas): `print "Hello," $name;`;
- **function form** — a normal call with comma-separated expressions: `print("sum:", $a + $b);` (also usable inside expressions; returns `null`).

There is no `printf`: use string interpolation (`"Hello, $name!"`), `str(x)` + `+`, or several arguments to `print`. Any other command name is started as a process; its exit code is available as `$status`, and a non-zero exit code does not stop the script. `$(command args...)` runs a command and captures its trimmed stdout — an integer result becomes an `int`, anything else a string:

```side
set running = $(pgrep -c -f "tail -f /workspace/work/keep.txt");
if [ $running < 2 ] {
    sh -c "nohup tail -f /workspace/work/keep.txt >/dev/null 2>&1 &";
}
```

See [examples/process-limit.side](examples/process-limit.side) for a script that keeps at most two worker processes per folder.

## Standard library

```side
#include std::vector
#include std::io::{File, Path}
#include std::exception::{Result, Option}
#include super::math          // loads .venv/math.side next to the script
```

Standard modules (`vector`, `string`, `io`, `exception`, `math`, `native`, `net`, `http`, `async`, `process`, `regex`, `env`, `side`) are built into the interpreter and validated at parse time; their functions (`Vec`, `Ok`, `Err`, `Some`, `File`, `net::listen`, `http::response`, `native::load`, `side::task`, …) are always available. User modules are plain `.side` files loaded from the `.venv` folder next to the script (or next to the current directory). Packages can contain several files: `#include super::rose` loads the package entry point, `#include super::rose::routes` loads `routes.side` from inside the installed `rose` package directory (`.venv/rose/`), and inside a package module `#include super::util` checks a sibling file next to the current module first.

### Packages

Official packages live in [`packages/`](packages/): [`json`](packages/json/README.md) (parse/stringify), [`url`](packages/url/README.md) (parse, query strings, percent-encoding), [`base64`](packages/base64/README.md) (encode/decode), [`math`](packages/math/README.md) (trigonometry, roots including Quake III `rsqrt`, rounding) and [`fetch`](packages/fetch/README.md) (download files and folders from URLs, GitHub and GitLab without git).

`side pkg` installs modules, native libraries and extensions into `.venv` and records them in `side.lock`:

```sh
side pkg add math ./math.side                      # a single-file module
side pkg add mathx ./lib                           # a package directory
side pkg add math=./math.side json=./packages/json # several modules at once
side pkg add json https://github.com/dmkuzin2011-code/Side.git   # from GitHub without git
side pkg add json https://github.com/dmkuzin2011-code/Side/tree/main/packages/json
side pkg add json https://github.com/user/monorepo.git#libs/json # explicit subdirectory
side pkg add libfoo https://example.com/releases/libfoo.so       # a native .so/.dll/.dylib
side pkg add demo https://example.com/demo.vsix                  # an extension archive
side pkg add mylib ./mylib.dll                     # local native library
side pkg list
side pkg remove math json
```

**Sources without git.** GitHub (`github.com/owner/repo`, `/tree/<ref>/<dir>`, `/blob/<ref>/<file>`, `/archive/<ref>.zip`) and GitLab (`gitlab.com/group/repo`, `/-/tree/<ref>/<dir>`, `/-/blob/<ref>/<file>`) URLs are downloaded as archives or raw files using `curl` — no git repository is cloned. Local `.zip` and `.vsix` archives are extracted too. Other git URLs (`*.git`, `git@…`, `file://` repositories) are still cloned with `--depth 1`.

**Recursive lookup.** After extraction or cloning the package root is looked up recursively: the root itself, an explicit `#subdir`, `packages/<name>`, `<name>`, or any nested directory that contains the module entry (preferring a `side.toml` whose `[package] name` matches).

**Dependencies.** A project or package `side.toml` can list dependencies; `side pkg install` installs them all (or only the named ones), and package dependencies are installed recursively:

```toml
[package]
name = "app"
version = "0.1.0"

[dependencies]
json = "./packages/json"
fetch = { git = "https://github.com/dmkuzin2011-code/Side/tree/main/packages/fetch" }
url = { url = "https://example.com/url.zip" }
```

```sh
side pkg install          # every [dependencies] entry
side pkg install json     # only json
```

**Package kinds.** A package is a Side module (`<name>.side` or a directory with `<name>/<name>.side` / `<name>/mod.side`), a **native** package (`.dll` / `.so` / `.dylib` files, placed in `.venv/<name>/` and found by `native::load`), or an **extension** (`.vsix`/`.zip` archives extracted into `.venv/<name>/`). `side.lock` records name, source, version, git commit and kind:

```toml
[[package]]
name = "mylib"
source = "./mylib.dll"
kind = "native"
```

If the installed package has no module entry, native library or archive content, the installation is rolled back. Native libraries are searched in `.venv/`, `.venv/lib/`, `.venv/<name>/`, `.venv/<name>/lib/` and their platform subfolders (`windows-x64`, `linux-x64`, `macos-arm64`, …).

### Files

```side
set f = File("file.txt");            // read/write, created on first write; modes: "r", "w", "a", "rw"
f.write("Hello World", "UTF-8");     // encoding is optional (UTF-8 only)
f.close();

set g = File("file.txt", "r");
set text = g.read();
```

`exists(path)` returns `true` when a file or directory exists, so scripts can check before reading: `if [ exists("public/index.html") ] { … }`.

### Arguments, environment, processes

- `$args` — the extra arguments passed after `--` (`side run script.side -- one two`).
- `input([prompt])` reads one line from stdin (the optional prompt is printed without a newline), strips the trailing newline and returns the text; `""` at EOF. `set name = input("Your name: ");`.
- `env(name)` returns an `Option` (`Some(value)` or `None`); `env_or(name, default)` returns the value or the default.
- `spawn(command, vec_of_args)` starts a process without a shell and returns a `process` handle with `wait()`, `try_wait()` (`Option` with the exit code), `kill()` and `pid()`.

```side
set p = spawn("sh", Vec["-c", "sleep 5"]);
set pid = p.pid();
p.kill();
set code = p.wait();
```

### Regex

`regex_match(pattern, text)` → bool, `regex_find(pattern, text)` → `Option`, `regex_find_all(pattern, text)` → vec, `regex_replace(pattern, text, replacement)` → string (supports `$1` group references).

### Async

`#include std::async` — HTTP helpers running on a shared tokio runtime (plain `http://` only):

```side
set r = async::fetch("http://127.0.0.1:8080/health");
if [ r.is_ok() ] { print r.unwrap(); }

set results = async::fetch_all(Vec["http://127.0.0.1:8080/a", "http://127.0.0.1:8080/b"]);
```

`async::fetch` runs one request and returns `Result` with the response body; `async::fetch_all` spawns every request as an independent `'static` tokio task, so they run concurrently, and returns a vec of `Result`s in the input order.

### Workers, channels and shared memory

`go worker(args...)` starts a Go-style worker: a separate OS thread with its own interpreter and stack, running the named function with the evaluated arguments. Workers share functions and `struct` definitions and receive their arguments and channel values by reference, so mutable values (structs, vecs, arrays, dicts, `Result`, `Option`, channels, mutexes) are the same objects on every worker — use a mutex to guard updates that must be atomic:

```side
fn worker [ch] {
    set msg = ch.receive();
    if [ msg.is_some() ] {
        ch.send("pong: " + msg.unwrap());
    }
}

set ch = channel();          // unbuffered: send waits for a receiver
go worker($ch);
ch.send("ping");
print(ch.receive().unwrap()); // pong: ping
```

Channels are created with `channel([capacity])` (`channel()` is unbuffered, `channel(4)` buffers four values) and have:

- `send(value)` — blocks until the value is accepted (or a buffer slot is free); fails on a closed channel.
- `try_send(value)` — non-blocking, returns `true` when accepted and `false` when full or unbuffered.
- `receive()` — blocks for the next value; returns `Option` (`Some(value)`, or `None` once the channel is closed and drained).
- `try_receive()` — non-blocking `Option` (`None` when empty).
- `close()`, `is_closed()`, `len()`, `capacity()`.

`call(name, args...)` invokes a script function by its name string and returns its result; this enables dynamic dispatch such as routing tables and plugins:

```side
fn add [a; b] {
    return $a + $b;
}

print(call("add", 2, 3)); // 5
```

`mutex()` creates a blocking lock that can be passed to workers or sent through channels:

- `lock()` — waits until unlocked, then acquires it.
- `try_lock()` — acquires and returns `true`, or returns `false` when already locked.
- `unlock()` — releases the lock and wakes one waiting worker.
- `is_locked()` — whether the lock is currently held.

The lock is not reentrant: calling `lock()` twice from the same worker deadlocks, so always pair it with `unlock()`:

```side
struct Counter {
    set value = 0;
}

fn bump [counter; lock; times; done] {
    set i = 0;
    while [ $i < $times ] {
        lock.lock();
        set counter.value = counter.value + 1;
        lock.unlock();
        set i = $i + 1;
    }
    done.send(true);
}

set counter = Counter(0);
set lock = mutex();
set done = channel(2);
go bump($counter, $lock, 500, $done);
go bump($counter, $lock, 500, $done);
done.receive();
done.receive();
print(counter.value); // 1000
```

Every worker has its own `variables` and stack; it can use builtins, structs, functions, commands and `print`. The script waits for all spawned workers before exiting, and an uncaught error in a worker fails the script with the worker name and its trace. `go` followed by anything other than `name(...)` (for example `go build`) is still a normal command.

### Server sockets

`#include std::net` — TCP servers and clients:

- `net::listen(addr)` binds a listener and returns a `listener` with `accept()`, `accept_timeout(ms)` (returns an `Option`), `local_addr()` and `close()`.
- `net::connect(addr)` opens an outgoing connection and returns a `connection`.
- A `connection` has `read()` (next chunk, `""` on EOF), `read_until(marker)` and `read_line()` (both return an `Option`, `None` when the peer closes first), `read_exact(n)` (exactly `n` bytes, error on early close), `try_read()` (non-blocking: `None` while no data is available, `Some("")` on EOF), `read_to_end()`, `write(text)`, `set_timeout(ms)` (`0` disables the timeout), `peer_addr()`, `local_addr()` and `close()`.
- `server.serve(handler[, limit])` accepts connections in a loop and calls the `fn handler(client)` defined in the script for each one (`limit` stops after that many connections); the handler writes the response and closes the connection. If the handler fails, the error is logged with its file/function scope and the server keeps serving.

String literals support `\n`, `\r`, `\t`, `\0` escapes, so a plain HTTP server fits in a short script (see [examples/http-server.side](examples/http-server.side)):

```side
#include std::net

set server = net::listen("127.0.0.1:8080");
print("listening on", server.local_addr());

while [ true ] {
    set client = server.accept();
    client.set_timeout(5000);
    set request = client.read_until("\r\n\r\n");
    if [ request.is_some() ] {
        set body = "<h1>Hello from Side</h1>";
        set response = "HTTP/1.1 200 OK\r\nContent-Length: " + str(len($body)) + "\r\nConnection: close\r\n\r\n" + $body;
        client.write($response);
    }
    client.close();
}
```

Connections are handled one at a time (the loop is synchronous); `accept_timeout` lets a loop poll for new clients between handling existing connections, `serve` hides the accept loop behind a handler function, and `set_timeout` keeps a slow client from blocking the server forever.

### HTTP helpers

`#include std::http` — server and client helpers on top of `std::net`:

- `http::parse_request(text)` → dict with `method`, `path`, `version`, `headers` (dict, lowercased names) and `body`.
- `http::response(status, body[, content_type])` → complete HTTP/1.1 response with `Content-Length` and `Connection: close`.
- `http::read_request(client)` → `Option` with the same dict as `parse_request`, reading headers and then the `Content-Length` body from the connection (`None` when the peer closes before headers).
- `http::request(method, url[, headers_dict, body, timeout_ms])` → `Result` with a dict of `status`, `headers` and `body`; `timeout_ms` bounds the whole round-trip (`None`/`null` skips a positional argument).

```side
#include std::net
#include std::http

fn handle [client] {
    set request = http::read_request($client);
    if [ request.is_some() ] {
        set req = request.unwrap();
        set path = $req["path"];
        set body = $req["body"];
        client.write(http::response(200, "path: " + $path + " body: " + $body));
    }
    client.close();
}

set server = net::listen("127.0.0.1:8080");
server.serve("handle");

set r = http::request("GET", "http://127.0.0.1:8080/health");
if [ r.is_ok() ] {
    set resp = r.unwrap();
    print($resp["status"], $resp["body"]);
}
```

See [examples/http-server.side](examples/http-server.side) and [examples/http-client.side](examples/http-client.side) for a complete client/server pair.

### Native libraries

`#include std::native` — load `.dll` / `.so` / `.dylib` libraries and call their C-ABI functions:

```side
#include std::native

set lib = native::load("./math.dll");
if [ lib.has("add") ] {
    set sum = lib.call("add", 2, 3);            // int args -> int
    set half = lib.call_float("half", 8.0);     // float args -> float
    set text = lib.call_text("greet", "hi");    // C strings -> C string
    print($sum, $half, $text);
}
lib.close();
```

`call` passes up to 6 `int64` arguments and returns an `int`, `call_float` does the same with doubles, and `call_text` passes C strings and expects a C string back. The caller is responsible for matching the library's ABI. The library stays loaded until `lib.close()` or the end of the script.

Typed calls match the C return width exactly and return the matching fixed-width value: `lib.call_i8`, `call_i16`, `call_i32`, `call_i64`, `call_u8`, `call_u16`, `call_u32`, `call_u64`, `call_f32` (C `float`), `call_bool` (C `_Bool`) and `call_void`:

```side
set sum = lib.call_i32("add32", 2, 3);     // int32, 5
set byte = lib.call_u8("sub_u8", 1, 2);    // uint8, 255
set half = lib.call_f32("half32", 8.0);    // float32, 4.0
lib.call_void("reset", 0);
```

#### Typed `extern` declarations

Instead of calling through `lib.call*`, describe the C signatures once and call them by name. The library is loaded when the `extern` block runs, and every call converts its arguments to the declared C types — up to 16 integer/pointer arguments (enough for wide Win32 APIs like `CreateWindowExA`), or up to 8 when floats are mixed in:

```side
extern "mathlib" {
    fn add(a: int64, b: int64) -> int64;
    fn half(x: float64) -> float64;
    fn greet(name: string) -> string;
    fn touch(a: int32);
}

set sum = mathlib::add(2, 3);
set h = mathlib::half(8.0);
print($sum, $h, mathlib::greet("Side"));
```

- Types: `int8`…`int64`, `uint8`…`uint64`, `float32`, `float64` (alias `float`), `bool`, `string` (`const char *`), `ptr` (raw address, `void *`), `Buffer` (passes the buffer's data pointer) and `void` (return only; omit `->` for `void`).
- A bare name like `"mathlib"` is looked up as `mathlib.dll` (`.so` / `.dylib` on other platforms) in the current directory, the `side` binary's directory and its `bin/` / `lib/` folders, and the `.venv` package folders (`.venv/`, `.venv/lib/` and `.venv/<package>/`); a path (`"./libs/math.dll"`) is used as-is.
- The call namespace defaults to the library name, or to the file stem for paths (`"libs/math.dll"` → `math`); use `as name` to choose it explicitly: `extern "libs/math.dll" as math { … }`.
- The library is loaded when the `extern` block runs, so a missing library fails at the declaration with the tried paths; a missing symbol fails at the call.
- Returned integers keep their declared width (`int32` returns an `int32` value), `string` results are copied and not freed (same as `call_text`), and `ptr` returns the raw address as `int`.

#### Buffers

`Buffer` is a fixed-size block of zeroed memory that can be read, written and passed to C functions:

```side
set buf = Buffer.alloc(16);
buf.write_str(0, "hello");            // UTF-8 plus a trailing NUL when there is room
print(buf.read_str(0), buf.size());   // hello 16

set raw = Buffer.from([1, 2, 3, 4]);  // or Buffer.from("abc")
print(raw.read_u8(2));                // 3
raw.free();
```

| Method | Description |
| --- | --- |
| `Buffer.alloc(size)` | zeroed buffer of `size` bytes |
| `Buffer.from(value)` | buffer copied from a string (UTF-8 bytes) or a vec of byte values |
| `buf.size()` / `buf.len()` | length in bytes |
| `buf.ptr()` | memory address as `int` (errors after `free()`) |
| `buf.free()` | releases memory; later reads, writes and `ptr()` fail with `buffer is freed` |
| `buf.read_i8` … `buf.read_u64(offset)` | fixed-width integer, little-endian |
| `buf.write_i8` … `buf.write_u64(offset, value)` | writes a fixed-width integer, little-endian |
| `buf.read_f32` / `buf.read_f64(offset)`, `buf.write_f32` / `buf.write_f64(offset, value)` | little-endian floats |
| `buf.read_str(offset)` | UTF-8 string up to the first NUL or the end of the buffer |
| `buf.write_str(offset, text)` | writes text and a trailing NUL if it fits, returns bytes written |
| `buf.read_bytes(offset, len)` | `vec` of byte values |
| `buf.write_bytes(offset, value)` | accepts a string or a vec of byte values, returns bytes written |
| `buf.to_str()` | the whole buffer as a lossy UTF-8 string |

Reads and writes are bounds-checked (`out of bounds for buffer of N bytes`). An `extern` function declared with a `Buffer` parameter receives the buffer's data pointer, and `Buffer` values are also accepted by `lib.call*` as their pointer. Freed memory is never used after `free()` by the interpreter itself — the library must not keep the pointer past `buf.free()`.

## Docker

Build an image with `side` (and `pack`) inside:

```sh
docker build -t side .
```

Run `side` in a container, mounting the current directory as `/workspace`:

```sh
docker run --rm -v "$(pwd):/workspace" -w /workspace side init
docker run --rm -v "$(pwd):/workspace" -w /workspace side run build
```

On Windows PowerShell use `-v "${PWD}:/workspace"`.

Aliases are stored in `/root/.config/side` inside the container. Mount a volume to keep them between runs:

```sh
docker run --rm -v "$(pwd):/workspace" -v side-config:/root/.config/side -w /workspace side alias add b build
```

Use `pack` inside the container to archive binaries and scripts into a zip, the same way CI does:

```sh
docker run --rm -v "$(pwd):/workspace" -w /workspace side pack target scripts side.zip
```

The image contains only `side` and `pack`. If your scripts need extra tools (e.g. `cargo`), extend this image in a custom Dockerfile:

```dockerfile
FROM side
RUN apt-get update && apt-get install -y --no-install-recommends <your-tools> && rm -rf /var/lib/apt/lists/*
```

## Benchmarks

`benches/interpreter.rs` is a dependency-free benchmark suite (`harness = false`, runs in the release profile):

```sh
cargo bench              # all benchmarks
cargo bench -- fib       # only names containing "fib"
```

It reports total time and microseconds per iteration for arithmetic loops, recursive `fib(20)`, function calls, `vec`/`dict`/string operations, typed integer arithmetic and parsing (`parse_1k_stmts`, `parse_10k_stmts`). The interpreter is exposed as a library (`side::dispatcher::siderunner::interpreter`), so benchmarks and integration tests can drive `parse` / `execute` directly.

`benches/compare.py` runs the same workloads in Side and CPython and prints a comparison table (process startup is measured separately and subtracted):

```sh
cargo build --release
python benches/compare.py                # or: uv run python benches/compare.py
python benches/compare.py --iters 15 --side target/release/side --python python3
```

Python workloads run at module top level, like the Side scripts; wrapping Python code in a function (local variable access) makes CPython faster, so the ratios shift accordingly.

Latest numbers, progress over time and where Side is already faster than CPython are collected in [`benches/RESULTS.txt`](benches/RESULTS.txt).

## Contributing

Build from source (Rust stable, edition 2024):

```sh
cargo build --release     # binaries: target/release/side and target/release/pack
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the project layout, how to add a language feature and the test/benchmark commands, and [GUIDE.md](GUIDE.md) for the full development cycle: writing `.side` scripts, connecting modules/packages/plugins, calling DLL/SO/DYLIB libraries and maintaining the codebase.

## License

Side is licensed under the [Mozilla Public License 2.0](LICENSE.txt).
