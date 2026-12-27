#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build and install Parvaz for the current user (no root required).
#
# Usage:
#   ./install.sh                 install into ~/.local
#   PREFIX=/custom/prefix ./install.sh
#   ./install.sh --uninstall     remove installed files

set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")"

PREFIX="${PREFIX:-$HOME/.local}"
BINDIR="$PREFIX/bin"
APPDIR="$PREFIX/share/applications"
ICONDIR="$PREFIX/share/icons/hicolor/scalable/apps"
APP_ID="ir.parvaz.Parvaz"

if [[ "${1:-}" == "--uninstall" ]]; then
    rm -f "$BINDIR/parvaz" "$APPDIR/$APP_ID.desktop" "$ICONDIR/parvaz.svg"
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APPDIR" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
    fi
    echo "Parvaz uninstalled from $PREFIX."
    exit 0
fi

if ! command -v cargo >/dev/null 2>&1; then
    export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! command -v cargo >/dev/null 2>&1; then
    echo "error: cargo was not found. Install Rust first, e.g.:" >&2
    echo "  sudo pacman -S --needed rust gtk4 libadwaita pkgconf" >&2
    exit 1
fi

echo "==> Building Parvaz (release)…"
cargo build --release

echo "==> Installing to $PREFIX…"
install -Dm755 target/release/parvaz "$BINDIR/parvaz"
# Use an absolute Exec path so launchers work even when ~/.local/bin is not in PATH.
tmp_entry="$(mktemp)"
trap 'rm -f "$tmp_entry"' EXIT
sed -e "s|^Exec=parvaz |Exec=$BINDIR/parvaz |" \
    -e "s|^Exec=parvaz\$|Exec=$BINDIR/parvaz|" \
    data/"$APP_ID.desktop" > "$tmp_entry"
install -Dm644 "$tmp_entry" "$APPDIR/$APP_ID.desktop"
install -Dm644 data/parvaz.svg "$ICONDIR/parvaz.svg"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$APPDIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "$PREFIX/share/icons/hicolor" >/dev/null 2>&1 || true
fi

echo
echo "Parvaz installed:"
echo "  binary : $BINDIR/parvaz"
echo "  desktop: $APPDIR/$APP_ID.desktop"
echo "  icon   : $ICONDIR/parvaz.svg"

case ":$PATH:" in
    *":$BINDIR:"*) ;;
    *)
        if ! grep -qs "local/bin" "$HOME/.bashrc" "$HOME/.profile" 2>/dev/null; then
            echo
            echo "Note: $BINDIR is not in your PATH."
            echo "Add it to your shell profile (~/.bashrc, ~/.zshrc):"
            echo "  export PATH=\"$BINDIR:\$PATH\""
            echo "(fish: fish_add_path $BINDIR)"
        fi
        ;;
esac
