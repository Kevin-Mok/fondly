#!/usr/bin/env bash
# Build Fondly and install it for the current user.
#
# The binary goes into the user's XDG bin directory and the desktop entry into
# the user's XDG applications directory. Default applications are never
# changed: the xdg-mime command to opt in is printed instead.
#
# Usage: scripts/install.sh [--help]

set -euo pipefail

SCRIPT_NAME=${0##*/}
REPO_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
DESKTOP_SRC="$REPO_ROOT/packaging/fondly.desktop"
DESKTOP_NAME=fondly.desktop
BINARY_NAME=fondly

usage() {
    cat <<EOF
Usage: $SCRIPT_NAME [--help]

Build the release binary with cargo and install it for the current user:
  binary        \$HOME/.local/bin/$BINARY_NAME
  desktop entry \$HOME/.local/share/applications/$DESKTOP_NAME

Fondly is not made the default application for any file type. The matching
xdg-mime default command is printed at the end for you to run yourself.

Options:
  -h, --help  Show this help and exit.

Requirements: Rust (see rust-toolchain.toml) and ${DESKTOP_NAME}.
EOF
}

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

while (($# > 0)); do
    case $1 in
        -h | --help)
            usage
            exit 0
            ;;
        *)
            printf 'error: unknown argument: %s\n\n' "$1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

: "${HOME:?HOME must be set}"

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"

[[ -f $DESKTOP_SRC ]] || die "missing desktop entry: $DESKTOP_SRC"

command -v cargo >/dev/null 2>&1 || die "cargo not found; install Rust first (see rust-toolchain.toml)"

printf 'Building Fondly (release)...\n'
cd -- "$REPO_ROOT"
cargo build --release --locked

install -d -m 0755 "$BIN_DIR" "$APP_DIR"
install -m 0755 "$REPO_ROOT/target/release/$BINARY_NAME" "$BIN_DIR/$BINARY_NAME"
install -m 0644 "$DESKTOP_SRC" "$APP_DIR/$DESKTOP_NAME"

printf '\nInstalled:\n  %s\n  %s\n' "$BIN_DIR/$BINARY_NAME" "$APP_DIR/$DESKTOP_NAME"

case ":${PATH:-}:" in
    *":$BIN_DIR:"*) ;;
    *) printf '\nnote: %s is not in PATH; add it to launch fondly by name.\n' "$BIN_DIR" ;;
esac

# Offer the opt-in instead of changing defaults behind the user's back.
mime_types=$(sed -n 's/^MimeType=//p' "$DESKTOP_SRC" | tr ';' ' ' | sed 's/ *$//')
if [[ -n $mime_types ]]; then
    printf '\nFondly is not the default viewer. To make it the default for the\n'
    printf 'file types in its desktop entry, run:\n\n'
    printf '  xdg-mime default %s %s\n' "$DESKTOP_NAME" "$mime_types"
fi
