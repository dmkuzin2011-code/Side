<div align="center">
    <img src="assets/URL.png" width=160 height=160>
</div>

# url

URL parsing, query strings and percent-encoding for [Side](../../README.md), written in pure `.side` with no external dependencies.

## Install

```sh
side pkg add url https://github.com/dmkuzin2011-code/Side.git
```

Or from a local checkout of the repository:

```sh
side pkg add url ./packages/url
```

`#include super::url` then loads the module from `.venv/`.

## Usage

```side
#include super::url

set parts = url_parse("https://user:pass@example.com:8080/a/b?x=1&y=hello+world#top");
set info = parts.unwrap();
print(info["scheme"], info["host"], info["port"], info["path"], info["fragment"]);
set query = info["query"];
print(query["x"], query["y"]);
print(url_encode("a b&c/привет"));
print(url_decode("a%20b%26c%2F%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82").unwrap());
print(url_parse_query("name=Side&lang=ru").unwrap()["name"]);
print(url_parse("http://example.com:abc/").is_err());
print(url_decode("%ZZ").is_err());
```

Output:

```
https example.com 8080 /a/b top
1 hello world
a%20b%26c%2F%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82
a b&c/привет
Side
true
true
```

## API

| Function | Returns | Description |
| --- | --- | --- |
| `url_parse(text)` | `Result` | Splits a URL into `scheme`, `userinfo`, `host`, `port` (`int` or `None`), `path`, `query` (`dict`) and `fragment`. `scheme` is lowercased; `port` must be digits or parsing fails with `invalid port ...`. |
| `url_parse_query(query)` | `Result` | Parses `a=1&b=two` into a `dict`. Pairs are split on `&`, `+` is treated as a space, percent escapes are decoded; a key without `=` gets an empty string value. |
| `url_encode(text)` | `string` | Percent-encodes everything except unreserved characters (`A-Z`, `a-z`, `0-9`, `-`, `_`, `.`, `~`). Multi-byte UTF-8 characters are encoded byte by byte with uppercase hex (`%D0%BF`). |
| `url_decode(text)` | `Result` | Decodes `%XX` escapes back into a UTF-8 string; `+` stays `+`. Fails on incomplete or invalid escapes and invalid UTF-8 sequences. |
| `url_decode_plus(text)` | `Result` | Same as `url_decode`, but `+` is decoded as a space (query-string form encoding). |

### Errors

`url_parse`, `url_parse_query`, `url_decode` and `url_decode_plus` return `Err(...)`:

- `empty url`
- `invalid port ...` (non-digit port)
- `incomplete percent escape`, `invalid percent escape`
- `invalid utf-8 sequence`

## Package layout

```
url/
  side.toml     # [package] name, version, description
  url.side      # entry point: url_parse, url_parse_query, url_encode, url_decode, url_decode_plus
  assets/
    URL.png    # module icon
  README.md
```
