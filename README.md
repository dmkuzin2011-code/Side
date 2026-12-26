<div align="center">
    <img src="assets/homunculus.png" width=300 height=300>
</div>

[![Rust](https://img.shields.io/badge/Rust-7A0D25?style=flat&logo=rust&logoColor=white)](https://rust-lang.org)
![CLI](https://img.shields.io/badge/CLI-tool-blue?logo=windowsterminal&logoColor=white)
[![License: MPL 2.0](https://img.shields.io/badge/License-MPL_2.0-brightgreen.svg)](https://opensource.org/licenses/MPL-2.0)
# Side
### This is an automation tool capable of interacting with the network and other binaries.
>How does it differ from a shell?
- Has its own TCP proxy.
- Possibility of global aliases.
- Multithreaded recursion.

## Run
```bash
side init
```
*(create scripts folder with main.toml and proxy.toml and empty bin folder)*
```bash
side run <name_of_the_file.side>
```
## Docker
Build an image with `side` (and `pack`) inside:
```bash
docker build -t side .
```
Run `side` in a container, mounting the current directory as `/workspace`:
```bash
docker run --rm -v "$(pwd):/workspace" -w /workspace side init
docker run --rm -v "$(pwd):/workspace" -w /workspace side run build
```
On Windows PowerShell use `-v "${PWD}:/workspace"`.

Aliases are stored in `/root/.config/side` inside the container. Mount a volume to keep them between runs:
```bash
docker run --rm -v "$(pwd):/workspace" -v side-config:/root/.config/side -w /workspace side alias add b build
```
Use `pack` inside the container to archive binaries and scripts into a zip, the same way CI does:
```bash
docker run --rm -v "$(pwd):/workspace" -w /workspace side pack target scripts side.zip
```
The image contains only `side` and `pack`. If your scripts need extra tools (e.g. `cargo`), extend this image in a custom Dockerfile:
```dockerfile
FROM side
RUN apt-get update && apt-get install -y --no-install-recommends <your-tools> && rm -rf /var/lib/apt/lists/*
```
## How make .side files and main.toml?
Instead of cluttering your terminal with long commands, you can define them in `scripts/main.toml`. Each task is a `[[script]]` block.
```
[[script]]
name = "build"
bin = "cargo"
args = ["build", "--release"]

[[script]]
name = "hello"
file = "hello.side"
args = ["world"]
```
`bin` tasks run a binary; `file` tasks run a `.side` script (resolved relative to the current directory or `scripts/`). Task `args` and extra CLI arguments (`side run hello -- Alice`) are passed to `.side` scripts as `$args`. An optional `[settings]` table overrides the global settings for the project, e.g. `write_on = true` prints the interpreter's command trace. `side init` creates a ready-to-run `hello.side` task.

Shell-like syntax.
```
echo "Hello, World!"
```
Create global aliases that persist across different directories (saved in your system's config folder).
```bash
# Create an alias "b" for the "build" task
side alias add b build

# List all your aliases
side alias list

# Remove an alias when you no longer need it
side alias remove b
```

## .side language
`.side` files are executed by the built-in interpreter: commands are still plain shell-like lines, and the language adds variables, typed values, collections, functions, modules and control flow. Statements are separated by `;` or by a line break; blocks are written in `{ }`, conditions in `[ ]`.

**Types and operators**

- Types: `int` (`42`), `float` (`3.14`), `bool` (`true`/`false`), `string` (`"hi"` / `'hi'`), `array` (fixed size), `vec` (dynamic list), `dict`, `result`, `option`, `file`.
- Variables: `set name = "World"`, interpolated as `$name`, `${name}` or `"Hello, $name!"`. Index assignment: `set a[0] = 5`, `set d["k"] = 1`.
- Operators: `+ - * / %` (int stays int, mixing with float promotes to float, `+` joins strings and concatenates arrays/vecs), comparisons `== != < <= > >=`, logic `&& || !`, parentheses.
- Conversions: `int(x)`, `float(x)`, `str(x)`, `bool(x)`, `typeof(x)`, `len(x)`.

**Control flow**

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

for [ set i in 5 ] { print $i; }              # 0 1 2 3 4
for [ set i in 2 .. 5 ] { print $i; }         # 2 3 4
for [ set item in $vec ] { print $item; }     # elements of an array/vec/dict (keys)/string (chars)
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

**Collections**

```side
set fixed = [0; 500];             # fixed-size array of 500 zeros
set literal = [0, 1, 2, 3];       # array literal
set items = Vec[];                # dynamic vec
items.append(1); items.append(2);
items.insert(0, 0);               # also pop, remove, index, extend, clear, reverse, copy
set d = ("a": 1, "b": 2);         # dict literal; `set d = ();` is an empty dict
set d["c"] = 3;
echo $fixed[0] $d["a"] $items[-1];
```

Python-style methods: vecs — `append`, `extend`, `insert`, `pop`, `remove`, `index`, `clear`, `reverse`, `copy`; dicts — `keys`, `values`, `get`, `contains`, `pop`, `clear`; arrays — `copy`, `to_list`, `reverse`; strings — `upper`, `lower`, `strip`, `split`, `replace`, `contains`, `starts_with`, `ends_with`, `find`.

**Functions**

```side
fn add [a:0; b:0;] { return $a + $b; }      # defaults; `fn add [a; b]` has no defaults
fn safe_div [a; b] -> Result<> {
    if [ $b == 0 ] { return Err("division by zero"); }
    return Ok($a / $b);
}

set r = safe_div(10, 2);
if [ r.is_ok() ] { print r.unwrap(); }       # 5
```

Functions are local: parameters and variables set inside a function do not leak outside, and functions can be called before their declaration. `Result` has `is_ok`, `is_err`, `unwrap`, `unwrap_or`, `ok`, `err`; `Option` (`Some(x)` / `None`) has `is_some`, `is_none`, `unwrap`, `unwrap_or`.

**Match**

`match` destructures `Result`/`Option` or compares with literal patterns:

```side
match [ safe_div(10, 2) ] {
    case Ok(value) { print "result:" value; }
    case Err(error) { print "error:" error; }
    else { print "unexpected"; }
}

match [ Some(7) ] {
    case Some(value) { print value; }
    case None { print "nothing"; }
}
```

**Arguments, environment, processes**

- `$args` — the extra arguments passed after `--` (`side run script.side -- one two`).
- `env(name)` returns an `Option` (`Some(value)` or `None`); `env_or(name, default)` returns the value or the default.
- `spawn(command, vec_of_args)` starts a process without a shell and returns a `process` handle with `wait()`, `try_wait()` (`Option` with the exit code), `kill()` and `pid()`.

```side
set p = spawn("sh", Vec["-c", "sleep 5"]);
set pid = p.pid();
p.kill();
set code = p.wait();
```

**Regex**

`regex_match(pattern, text)` → bool, `regex_find(pattern, text)` → `Option`, `regex_find_all(pattern, text)` → vec, `regex_replace(pattern, text, replacement)` → string (supports `$1` group references).

**Async**

`#include std::async` — HTTP helpers running on a shared tokio runtime (plain `http://` only):

```side
set r = async::fetch("http://127.0.0.1:8080/health");
if [ r.is_ok() ] { print r.unwrap(); }

set results = async::fetch_all(Vec["http://127.0.0.1:8080/a", "http://127.0.0.1:8080/b"]);
```

`async::fetch` runs one request and returns `Result` with the response body; `async::fetch_all` spawns every request as an independent `'static` tokio task, so they run concurrently, and returns a vec of `Result`s in the input order.

**Server sockets**

`#include std::net` — TCP servers and clients:

- `net::listen(addr)` binds a listener and returns a `listener` with `accept()`, `accept_timeout(ms)` (returns an `Option`), `local_addr()` and `close()`.
- `net::connect(addr)` opens an outgoing connection and returns a `connection`.
- A `connection` has `read()` (next chunk, `""` on EOF), `read_until(marker)` and `read_line()` (both return an `Option`, `None` when the peer closes first), `read_to_end()`, `write(text)`, `set_timeout(ms)` (`0` disables the timeout), `peer_addr()`, `local_addr()` and `close()`.
- `server.serve(handler[, limit])` accepts connections in a loop and calls the `fn handler(client)` defined in the script for each one (`limit` stops after that many connections); the handler writes the response and closes the connection.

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

**HTTP helpers**

`#include std::http` — server and client helpers on top of `std::net`:

- `http::parse_request(text)` → dict with `method`, `path`, `version`, `headers` (dict, lowercased names) and `body`.
- `http::response(status, body[, content_type])` → complete HTTP/1.1 response with `Content-Length` and `Connection: close`.
- `http::request(method, url[, headers_dict, body])` → `Result` with a dict of `status`, `headers` and `body`.

```side
#include std::net
#include std::http

fn handle [client] {
    set request = client.read_until("\r\n\r\n");
    if [ request.is_some() ] {
        set req = http::parse_request(request.unwrap());
        set path = $req["path"];
        client.write(http::response(200, "path: " + $path));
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

**Native libraries**

`#include std::native` — load `.dll` / `.so` / `.dylib` libraries and call their C-ABI functions:

```side
#include std::native

set lib = native::load("./math.dll");
if [ lib.has("add") ] {
    set sum = lib.call("add", 2, 3);            # int args -> int
    set half = lib.call_float("half", 8.0);     # float args -> float
    set text = lib.call_text("greet", "hi");    # C strings -> C string
    print($sum, $half, $text);
}
lib.close();
```

`call` passes up to 6 `int64` arguments and returns an `int`, `call_float` does the same with doubles, and `call_text` passes C strings and expects a C string back. The caller is responsible for matching the library's ABI. The library stays loaded until `lib.close()` or the end of the script.

**Modules**

```side
#include std::vector
#include std::io::{File, Path}
#include std::exception::{Result, Option}
#include super::math          # loads .venv/math.side next to the script
```

Standard modules (`vector`, `string`, `io`, `exception`, `math`, `native`, `net`, `http`, `async`, `process`, `regex`, `env`) are built into the interpreter and validated at parse time; their functions (`Vec`, `Ok`, `Err`, `Some`, `File`, `net::listen`, `http::response`, `native::load`, …) are always available. User modules are plain `.side` files loaded from the `.venv` folder next to the script (or next to the current directory).

**Files**

```side
set f = File("file.txt");            # read/write, created on first write; modes: "r", "w", "a", "rw"
f.write("Hello World", "UTF-8");     # encoding is optional (UTF-8 only)
f.close();

set g = File("file.txt", "r");
set text = g.read();
```

**Commands and status**

`print` is a built-in command (and function) that prints its arguments separated by a space. Any other command name is started as a process; its exit code is available as `$status`, and a non-zero exit code does not stop the script. `$(command args...)` runs a command and captures its trimmed stdout — an integer result becomes an `int`, anything else a string:

```side
set running = $(pgrep -c -f "tail -f /workspace/work/keep.txt");
if [ $running < 2 ] {
    sh -c "nohup tail -f /workspace/work/keep.txt >/dev/null 2>&1 &";
}
```

See [examples/process-limit.side](examples/process-limit.side) for a script that keeps at most two worker processes per folder.
