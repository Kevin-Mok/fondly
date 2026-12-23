#!/usr/bin/env bash
# Build Fondly and install it for the current user.
#
# The binary goes into the user's XDG bin directory and the desktop entry into
# the user's XDG applications directory. Default applications are never
# changed: the xdg-mime command to opt in is printed instead.
#
# With --portal, the system file picker backend is installed too: the D-Bus
# bridge, its D-Bus service file, and the portal description. The description
# belongs to root, so the script prints the one sudo command instead of running
# it.
#
# Usage: scripts/install.sh [--help] [--portal]

set -euo pipefail

SCRIPT_NAME=${0##*/}
REPO_ROOT=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
DESKTOP_SRC="$REPO_ROOT/packaging/fondly.desktop"
DESKTOP_NAME=fondly.desktop
BINARY_NAME=fondly
PORTAL_DESC_SRC="$REPO_ROOT/packaging/fondly.portal"
PORTAL_SERVICE_SRC="$REPO_ROOT/packaging/fondly-portal.service.in"
PORTAL_BRIDGE_SRC="$REPO_ROOT/packaging/fondly-portal"
PORTAL_BRIDGE_NAME=fondly-portal
PORTAL_SERVICE_NAME=org.freedesktop.impl.portal.desktop.fondly.service
PORTAL_DESC_NAME=fondly.portal

usage() {
    cat <<EOF
Usage: $SCRIPT_NAME [--help] [--portal]

Build the release binary with cargo and install it for the current user:
  binary        \$HOME/.local/bin/$BINARY_NAME
  desktop entry \$HOME/.local/share/applications/$DESKTOP_NAME

Fondly is not made the default application for any file type. The matching
xdg-mime default command is printed at the end for you to run yourself.

Options:
  --portal    Also install the system file picker backend for this user:
              \$HOME/.local/bin/$PORTAL_BRIDGE_NAME
              \$HOME/.local/share/dbus-1/services/$PORTAL_SERVICE_NAME
              The portal description itself belongs to root; the script
              prints the sudo command to copy it, then how to undo.
  -h, --help  Show this help and exit.

The script never runs sudo and never restarts the running portal services.

Requirements: Rust (see rust-toolchain.toml) and ${DESKTOP_NAME}.
EOF
}

die() {
    printf 'error: %s\n' "$*" >&2
    exit 1
}

PORTAL=0

while (($# > 0)); do
    case $1 in
        --portal)
            PORTAL=1
            ;;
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
    shift
done

: "${HOME:?HOME must be set}"

BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
SERVICE_DIR="$HOME/.local/share/dbus-1/services"

[[ -f $DESKTOP_SRC ]] || die "missing desktop entry: $DESKTOP_SRC"

if ((PORTAL)); then
    [[ -f $PORTAL_DESC_SRC ]] || die "missing portal description: $PORTAL_DESC_SRC"
    [[ -f $PORTAL_SERVICE_SRC ]] || die "missing D-Bus service file: $PORTAL_SERVICE_SRC"
    [[ -f $PORTAL_BRIDGE_SRC ]] || die "missing portal bridge: $PORTAL_BRIDGE_SRC"
fi

command -v cargo >/dev/null 2>&1 || die "cargo not found; install Rust first (see rust-toolchain.toml)"

printf 'Building Fondly (release)...\n'
cd -- "$REPO_ROOT"
cargo build --release --locked

install -d -m 0755 "$BIN_DIR" "$APP_DIR"
install -m 0755 "$REPO_ROOT/target/release/$BINARY_NAME" "$BIN_DIR/$BINARY_NAME"
install -m 0644 "$DESKTOP_SRC" "$APP_DIR/$DESKTOP_NAME"

printf '\nInstalled:\n  %s\n  %s\n' "$BIN_DIR/$BINARY_NAME" "$APP_DIR/$DESKTOP_NAME"

if ((PORTAL)); then
    install -d -m 0755 "$SERVICE_DIR"
    install -m 0755 "$PORTAL_BRIDGE_SRC" "$BIN_DIR/$PORTAL_BRIDGE_NAME"

    # Fill in the absolute bin directory, never a shell or a relative path.
    service_tmp=$(mktemp)
    trap 'rm -f -- "$service_tmp"' EXIT
    service_text=$(<"$PORTAL_SERVICE_SRC")
    printf '%s\n' "${service_text//@BIN@/$BIN_DIR}" >"$service_tmp"
    install -m 0644 "$service_tmp" "$SERVICE_DIR/$PORTAL_SERVICE_NAME"

    printf '  %s\n  %s\n' "$BIN_DIR/$PORTAL_BRIDGE_NAME" "$SERVICE_DIR/$PORTAL_SERVICE_NAME"

    printf '\nThe portal description belongs to root and is not installed. Copy it\n'
    printf 'with:\n\n'
    printf '  sudo install -m 0644 %s /usr/share/xdg-desktop-portal/portals/%s\n' \
        "$PORTAL_DESC_SRC" "$PORTAL_DESC_NAME"
    printf '\nUntil ~/.config/xdg-desktop-portal/i3-portals.conf lists fondly for\n'
    printf 'FileChooser, xdg-desktop-portal keeps using the GTK dialog. See the\n'
    printf 'README section "System file picker".\n'

    printf '\nTo undo (and get the GTK dialog back at once):\n'
    printf '  rm -f ~/.config/xdg-desktop-portal/i3-portals.conf  # and its dotfiles source\n'
    printf '  systemctl --user restart xdg-desktop-portal\n'
    printf '  rm -f %s %s\n' "$SERVICE_DIR/$PORTAL_SERVICE_NAME" "$BIN_DIR/$PORTAL_BRIDGE_NAME"
    printf '  sudo rm -f /usr/share/xdg-desktop-portal/portals/%s\n' "$PORTAL_DESC_NAME"
    printf '\nRemoving only the config is enough: the root-owned description does\n'
    printf 'nothing without it.\n'
fi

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
