<div align="center">
    <img src="assets/Base64.png" width=160 height=160>
</div>

# base64

Base64 encoding and decoding for [Side](../../README.md), written in pure `.side` with no external dependencies.

## Install

```sh
side pkg add base64 https://github.com/dmkuzin2011-code/Side.git
```

Or from a local checkout of the repository:

```sh
side pkg add base64 ./packages/base64
```

`#include super::base64` then loads the module from `.venv/`.

## Usage

```side
#include super::base64

print(base64_encode("hello"));
print(base64_decode("aGVsbG8=").unwrap());
print(base64_encode("привет"));
print(base64_decode("0L/RgNC40LLQtdGC").unwrap());
print(base64_decode("abc").is_err());
print(base64_decode("!!!!").is_err());
```

Output:

```
aGVsbG8=
hello
0L/RgNC40LLQtdGC
привет
true
true
```

## API

| Function | Returns | Description |
| --- | --- | --- |
| `base64_encode(text)` | `string` | Encodes the UTF-8 bytes of `text` with the standard Base64 alphabet (`A-Za-z0-9+/`) and `=` padding. |
| `base64_decode(text)` | `Result` | Decodes Base64 back to a UTF-8 string (`Ok(text)` or `Err(message)`). Whitespace inside the input is ignored. |
| `base64_encode_bytes(bytes)` | `string` | Encodes a `vec` of byte values (`0..255`) — useful for binary data built from numbers. |
| `base64_decode_bytes(text)` | `Result` | Decodes Base64 to a `vec` of byte values (`0..255`) without UTF-8 validation. |

### Errors

`base64_decode` and `base64_decode_bytes` return `Err(...)`:

- `base64 length must be a multiple of 4`
- `invalid base64 character`
- `invalid utf-8 sequence` (only `base64_decode`)

## Package layout

```
base64/
  side.toml     # [package] name, version, description
  base64.side   # entry point: base64_encode, base64_decode, base64_encode_bytes, base64_decode_bytes
  assets/
    Base64.png    # module icon
  README.md
```
