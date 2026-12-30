#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a Debian/Ubuntu .deb package for Parvaz.
#
# Run this on Ubuntu 24.04 (glibc 2.39, GTK 4.14, libadwaita 1.5) or a newer
# Debian/Ubuntu release. The resulting package targets the same baseline.
#
# Needs: cargo (unless PARVAZ_SKIP_BUILD=1), dpkg-deb, dpkg, coreutils.
# Environment:
#   PARVAZ_SKIP_BUILD=1   reuse an existing target/release/parvaz
#   ARCH=amd64            override the package architecture
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")/.."

for cmd in dpkg-deb dpkg install sha256sum find sort xargs md5sum du; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "error: '$cmd' is required to build the .deb package (run this on Debian/Ubuntu)" >&2
        exit 1
    fi
done

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
    echo "error: could not read the version from Cargo.toml" >&2
    exit 1
fi
arch="${ARCH:-$(dpkg --print-architecture)}"

if [[ "${PARVAZ_SKIP_BUILD:-0}" != "1" ]]; then
    cargo build --release --locked
fi
binary="target/release/parvaz"
if [[ ! -x "$binary" ]]; then
    echo "error: $binary not found; build it first or unset PARVAZ_SKIP_BUILD" >&2
    exit 1
fi

pkg="target/deb-parvaz_${version}_${arch}"
rm -rf "$pkg"
mkdir -p \
    "$pkg/DEBIAN" \
    "$pkg/usr/bin" \
    "$pkg/usr/share/applications" \
    "$pkg/usr/share/icons/hicolor/scalable/apps" \
    "$pkg/usr/share/doc/parvaz"

install -m 0755 "$binary" "$pkg/usr/bin/parvaz"
install -m 0644 data/ir.parvaz.Parvaz.desktop "$pkg/usr/share/applications/ir.parvaz.Parvaz.desktop"
install -m 0644 data/parvaz.svg "$pkg/usr/share/icons/hicolor/scalable/apps/parvaz.svg"
install -m 0644 LICENSE "$pkg/usr/share/doc/parvaz/copyright"
install -m 0644 README.md "$pkg/usr/share/doc/parvaz/README.md"
install -m 0644 README.fa.md "$pkg/usr/share/doc/parvaz/README.fa.md"

installed_kb="$(du -sk "$pkg/usr" | cut -f1)"
cat > "$pkg/DEBIAN/control" <<EOF
Package: parvaz
Version: ${version}
Section: utils
Priority: optional
Architecture: ${arch}
Maintainer: M.M.Azizi (TheGreatAzizi) <121211931+TheGreatAzizi@users.noreply.github.com>
Installed-Size: ${installed_kb}
Depends: libgtk-4-1 (>= 4.14), libadwaita-1-0 (>= 1.5), libfontconfig1, libc6 (>= 2.39)
Recommends: udisks2, gvfs, gvfs-backends, avahi-daemon, avahi-utils, poppler-utils, ffmpeg
Homepage: https://github.com/TheGreatAzizi/Parvaz-File-Manager
Description: Modern GTK4/libadwaita file manager for Wayland
 Parvaz (Persian for "flight") is a keyboard-friendly file manager built with
 GTK 4 and libadwaita for Linux Wayland desktops such as Hyprland. It includes
 tabs, split view, list/grid/column views, devices and partitions, LUKS unlock
 and lock, safe eject, MTP/PTP phones, SMB/SFTP/FTP/WebDAV connections, Avahi
 LAN discovery, tags, undo/redo, previews and an embedded terminal. English
 and Persian (RTL) interfaces ship with bundled Inter and Vazirmatn fonts.
EOF

(
    cd "$pkg"
    find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums
)

mkdir -p dist
out="dist/parvaz_${version}_${arch}.deb"
rm -f "$out"
dpkg-deb --build --root-owner-group "$pkg" "$out"
(
    cd dist
    sha256sum "$(basename "$out")" > "$(basename "$out").sha256"
)
echo "Built $out"
