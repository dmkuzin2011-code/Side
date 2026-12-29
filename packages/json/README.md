<div align="center">
    <img src="assets/Json.png" width=160 height=160>
</div>

# json

JSON parser and serializer for [Side](../../README.md), written in pure `.side` with no external dependencies.

## Install

```sh
side pkg add json https://github.com/dmkuzin2011-code/Side.git
```

Or from a local checkout of the repository:

```sh
side pkg add json ./packages/json
```

`#include super::json` then loads the module from `.venv/`.

## Usage

```side
#include super::json

set value = json_parse("{\"name\": \"Side\", \"version\": 1, \"tags\": [\"fast\", \"small\"], \"ok\": true}");
set data = value.unwrap();
print(data["name"], data["version"], data["tags"][1], data["ok"]);
print(json_stringify($data));
print(json_parse("{oops}").is_err());
print(json_parse("1 2").is_err());
```

Output:

```
Side 1 small true
{"name": "Side", "ok": true, "tags": ["fast", "small"], "version": 1}
true
true
```

## API

| Function | Returns | Description |
| --- | --- | --- |
| `json_parse(text)` | `Result` | Parses a JSON document. `Ok(value)` on success, `Err(message)` with a short reason on invalid input. |
| `json_stringify(value)` | `string` | Serializes a Side value to compact JSON. |

### Value mapping

| JSON | Side |
| --- | --- |
| object | `dict` |
| array | `vec` |
| string | `string` |
| number without `.`/`e`/`E` | `int` |
| number with `.`/`e`/`E` | `float` |
| `true` / `false` | `bool` |
| `null` | `None` |

`json_stringify` writes dicts with keys sorted alphabetically, `None` as `null`, and falls back to `str(value)` for values that have no JSON type.

### Errors

`json_parse` returns `Err(...)` for malformed input, for example:

- `unexpected end of JSON`
- `unterminated string`, `invalid escape \x`, `incomplete \u escape`
- `expected string key in object`, ``expected `:` after key``
- ``expected `,` or `]` in array``, ``expected `,` or `}` in object``
- `invalid literal`, `invalid number`
- `trailing characters after JSON value`

Strings support the standard escapes (`\"`, `\\`, `\/`, `\b`, `\f`, `\n`, `\r`, `\t`, `\uXXXX`). Comments and trailing commas are not part of JSON and are rejected.

## Package layout

```
json/
  side.toml     # [package] name, version, description
  json.side     # entry point: json_parse, json_stringify
  assets/
    Json.png    # module icon
  README.md
```
