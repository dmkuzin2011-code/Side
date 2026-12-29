# Side packages

Official package collection for the [Side](../README.md) automation tool. Every package is a plain `.side` module with a `side.toml` manifest and no external dependencies — it runs on a stock `side` binary.

## Available packages

| Package | Version | Entry point | Functions |
| --- | --- | --- | --- |
| <kbd><img src="json/Json.png" width="20" height="20" alt="json"></kbd> [`json`](json/README.md) | 0.1.0 | `json/json.side` | `json_parse(text) -> Result`, `json_stringify(value) -> string` |
| <kbd><img src="url/URL.png" width="20" height="20" alt="url"></kbd> [`url`](url/README.md) | 0.1.0 | `url/url.side` | `url_parse(text) -> Result`, `url_parse_query(query) -> Result`, `url_encode(text) -> string`, `url_decode(text) -> Result`, `url_decode_plus(text) -> Result` |
| <kbd><img src="base64/Base64.png" width="20" height="20" alt="base64"></kbd> [`base64`](base64/README.md) | 0.1.0 | `base64/base64.side` | `base64_encode(text) -> string`, `base64_decode(text) -> Result`, `base64_encode_bytes(bytes) -> string`, `base64_decode_bytes(text) -> Result` |

Every module has its own README with the full API, value mapping and error list: [json](json/README.md), [url](url/README.md), [base64](base64/README.md).

## Installing

Packages are installed into the `.venv` folder next to your script and recorded in `side.lock`:

```bash
side pkg add json ./packages/json
side pkg add url ./packages/url
side pkg add base64 ./packages/base64
side pkg list
```

From the Side repository — the package is found in `packages/<name>`:

```bash
side pkg add json https://github.com/dmkuzin2011-code/Side.git
side pkg add url https://github.com/dmkuzin2011-code/Side.git
side pkg add base64 https://github.com/dmkuzin2011-code/Side.git
```

From any other git repository — the package is looked up at the repository root, in `packages/<name>`, in `<name>`, or in an explicit `#subdir`:

```bash
side pkg add json https://github.com/user/side-packages.git
side pkg add json https://github.com/user/monorepo.git#libs/json
```

Local paths are copied into `.venv/<name>/`, git sources are cloned with `--depth 1` and their commit is stored in `side.lock`.

## Using a package

```side
#include super::json
#include super::url
#include super::base64

set payload = json_parse("{\"user\": \"dekavan\", \"roles\": [\"admin\", \"dev\"]}");
if [ payload.is_err() ] {
    set message = payload.err().unwrap_or("parse error");
    print($message);
    exit;
}
set data = payload.unwrap();
set user = $data["user"];
print user: $user
set encoded = base64_encode($user);
print base64: $encoded
set parts = url_parse("https://example.com/search?q=side+lang&page=2");
set info = parts.unwrap();
set query = $info["query"];
set q = $query["q"];
print q: $q
set text = json_stringify($data);
print json: $text
```

Output:

```
user: dekavan
base64: ZGVrYXZhbg==
q: side lang
json: {"roles": ["admin", "dev"], "user": "dekavan"}
```

## Package layout

```
packages/
  json/
    side.toml      # [package] name, version, description
    json.side      # entry point: <name>/<name>.side
    Json.png       # module icon
    README.md      # module documentation
  url/
    side.toml
    url.side
    URL.png
    README.md
  base64/
    side.toml
    base64.side
    Base64.png
    README.md
```

`#include super::<name>` resolves `.venv/<name>.side`, `.venv/<name>/<name>.side` or `.venv/<name>/mod.side`, so a package directory works as a module without any build step.

## Writing a package

1. Create `packages/<name>/side.toml`:

   ```toml
   [package]
   name = "example"
   version = "0.1.0"
   description = "What the package does"
   ```

2. Create `packages/<name>/<name>.side` with plain `fn` definitions. Function names are global after `#include`, so prefix them with the package name (`json_parse`, `url_encode`, …) to avoid collisions.
3. Return `Result` (`Ok(value)` / `Err(message)`) from anything that can fail instead of aborting the script.
4. Add a test in `src/dispatcher/siderunner/test/interpreter/packages.rs` that installs the package into a temporary `.venv` and runs a script against it.
5. Run `cargo test packages`.
6. Add `packages/<name>/README.md` (icon at the top wrapped in `<kbd>`, install command, usage example, API and error list) and a transparent PNG icon `packages/<name>/<Name>.png`; the `<kbd>` wrapper gives the icon a gray background in the README.

## Conventions

- No external dependencies and no network access inside packages.
- No Russian comments or identifiers in code, examples or tests.
- Keep functions pure where possible; pass state explicitly instead of relying on globals.
- `side.toml` carries the package version; the Side binary version is not stored in `Cargo.toml`.
