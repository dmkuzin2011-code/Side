#!/bin/sh
# Side installer for Linux and macOS.
#
# Downloads a release archive (side-linux.zip or side-macos.zip), installs
# side and pack into ~/.local/bin (or --dir) and prints a PATH hint.
set -eu

REPO="dmkuzin2011-code/Side"
ASSET=""
VERSION=""
INSTALL_DIR="${SIDE_INSTALL_DIR:-$HOME/.local/bin}"
ARCHIVE=""
ACTION="install"

usage() {
    cat <<EOF
Usage: install.sh [options]

Options:
  --version VERSION   Install a specific release (for example 0.1.5 or v0.1.5)
  --dir DIR           Install directory (default: ~/.local/bin)
  --archive FILE      Use a local release zip instead of downloading
  --uninstall         Remove side and pack from the install directory
  -h, --help          Show this help

Environment:
  SIDE_INSTALL_DIR    Default install directory
EOF
}

need_value() {
    if [ "$#" -lt 2 ]; then
        echo "error: $1 needs a value" >&2
        usage >&2
        exit 2
    fi
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            need_value "$@"
            VERSION="$2"
            shift 2
            ;;
        --dir)
            need_value "$@"
            INSTALL_DIR="$2"
            shift 2
            ;;
        --archive)
            need_value "$@"
            ARCHIVE="$2"
            shift 2
            ;;
        --uninstall)
            ACTION="uninstall"
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ "$ACTION" = "uninstall" ]; then
    removed=0
    for name in side pack; do
        if [ -f "$INSTALL_DIR/$name" ]; then
            rm -f "$INSTALL_DIR/$name"
            removed=1
        fi
    done
    if [ "$removed" -eq 1 ]; then
        echo "Removed side and pack from $INSTALL_DIR"
    else
        echo "Nothing to remove in $INSTALL_DIR"
    fi
    echo "If you added $INSTALL_DIR to PATH manually, remove it from your shell config."
    exit 0
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/side-install.XXXXXX")"
cleanup() {
    rm -rf "$TMP_DIR"
}
trap cleanup EXIT HUP INT TERM

if [ -n "$ARCHIVE" ]; then
    if [ ! -f "$ARCHIVE" ]; then
        echo "error: archive not found: $ARCHIVE" >&2
        exit 1
    fi
    ARCHIVE_PATH="$ARCHIVE"
else
    case "$(uname -s)" in
        Linux*) ASSET="side-linux.zip" ;;
        Darwin*) ASSET="side-macos.zip" ;;
        *)
            echo "error: this installer supports Linux and macOS; on Windows use side-<version>-windows-setup.exe" >&2
            exit 1
            ;;
    esac
    if [ -n "$VERSION" ]; then
        VERSION="${VERSION#v}"
        URL="https://github.com/$REPO/releases/download/v$VERSION/$ASSET"
    else
        URL="https://github.com/$REPO/releases/latest/download/$ASSET"
    fi
    ARCHIVE_PATH="$TMP_DIR/$ASSET"
    echo "Downloading $URL"
    if command -v curl >/dev/null 2>&1; then
        curl -fL --retry 3 -o "$ARCHIVE_PATH" "$URL"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$ARCHIVE_PATH" "$URL"
    else
        echo "error: curl or wget is required to download Side" >&2
        exit 1
    fi
fi

EXTRACT_DIR="$TMP_DIR/extract"
mkdir -p "$EXTRACT_DIR"
if command -v unzip >/dev/null 2>&1; then
    unzip -q "$ARCHIVE_PATH" -d "$EXTRACT_DIR"
elif command -v python3 >/dev/null 2>&1; then
    python3 -m zipfile -e "$ARCHIVE_PATH" "$EXTRACT_DIR"
elif command -v python >/dev/null 2>&1; then
    python -m zipfile -e "$ARCHIVE_PATH" "$EXTRACT_DIR"
else
    echo "error: unzip or python3 is required to unpack $ARCHIVE_PATH" >&2
    exit 1
fi

find_binary() {
    name="$1"
    if [ -f "$EXTRACT_DIR/$name" ]; then
        printf '%s\n' "$EXTRACT_DIR/$name"
        return 0
    fi
    found="$(find "$EXTRACT_DIR" -type f -name "$name" -print 2>/dev/null | head -n 1 || true)"
    if [ -n "$found" ]; then
        printf '%s\n' "$found"
        return 0
    fi
    return 1
}

SIDE_BIN="$(find_binary side || true)"
if [ -z "$SIDE_BIN" ]; then
    echo "error: side binary not found in $ARCHIVE_PATH" >&2
    exit 1
fi
PACK_BIN="$(find_binary pack || true)"

mkdir -p "$INSTALL_DIR"
install_binary() {
    source_path="$1"
    target_path="$2"
    if command -v install >/dev/null 2>&1; then
        install -m 755 "$source_path" "$target_path"
    else
        cp "$source_path" "$target_path"
        chmod 755 "$target_path"
    fi
}

install_binary "$SIDE_BIN" "$INSTALL_DIR/side"
if [ -n "$PACK_BIN" ]; then
    install_binary "$PACK_BIN" "$INSTALL_DIR/pack"
fi

echo "Installed side to $INSTALL_DIR/side"
if [ -n "$PACK_BIN" ]; then
    echo "Installed pack to $INSTALL_DIR/pack"
fi

case ":$PATH:" in
    *":$INSTALL_DIR:"*) ;;
    *)
        echo
        echo "Add Side to PATH (then restart your terminal):"
        echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
        ;;
esac

if [ -x "$INSTALL_DIR/side" ]; then
    echo
    "$INSTALL_DIR/side" --version || true
fi
