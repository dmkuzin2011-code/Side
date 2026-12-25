#!/usr/bin/env bash
# Build, test and package Side with the `pack` binary.
set -euo pipefail

cd "$(dirname "$0")"

echo "==> Running tests"
cargo test --release

echo "==> Building release binaries"
cargo build --release

case "$(uname -s)" in
    Linux*) platform="linux" ;;
    Darwin*) platform="macos" ;;
    MINGW*|MSYS*|CYGWIN*) platform="windows" ;;
    *) platform="$(uname -s | tr '[:upper:]' '[:lower:]')" ;;
esac

pack="target/release/pack"
if [ -f "${pack}.exe" ]; then
    pack="${pack}.exe"
fi
if [ ! -f "$pack" ]; then
    echo "error: pack binary not found at $pack" >&2
    exit 1
fi

mkdir -p dist
archive="dist/side-${platform}.zip"

if [ -d scripts ]; then
    "$pack" target/release scripts "$archive"
else
    "$pack" target/release "$archive"
fi

echo "==> Done: $archive"
