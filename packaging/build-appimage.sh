#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build a portable Linux AppImage of Parvaz.
#
# Run this on Ubuntu 24.04 (glibc 2.39, GTK 4.14, libadwaita 1.5) or another
# distribution with a similar baseline. The AppImage bundles GTK 4, libadwaita
# and most libraries, but not glibc, so it needs glibc 2.39 or newer on the
# target system (Ubuntu 24.04+, Debian 13+, Fedora 40+ and current rolling
# releases). Older systems such as Ubuntu 22.04 (glibc 2.35) cannot run it.
#
# Needs: cargo, pkg-config, GTK 4 / libadwaita development files, curl or
# already downloaded tools, squashfs tools are bundled in the AppImage tools.
#
# Environment:
#   TOOLS_DIR   where linuxdeploy and appimagetool are stored/downloaded
#               (default: ./target/appimage-tools)
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")/.."

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
tools="${TOOLS_DIR:-$PWD/target/appimage-tools}"
mkdir -p "$tools"

fetch() {
    local url="$1" dest="$tools/$2"
    if [[ ! -x "$dest" ]]; then
        curl -fL --retry 3 -o "$dest" "$url"
        chmod +x "$dest"
    fi
}

fetch https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage linuxdeploy
fetch https://github.com/linuxdeploy/linuxdeploy-plugin-gtk/raw/master/linuxdeploy-plugin-gtk.sh linuxdeploy-plugin-gtk.sh
fetch https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage appimagetool

# Newer GTK 4 releases no longer install a gtk-4.0 modules directory, but the
# plugin unconditionally tries to copy it. Make that copy conditional so the
# AppImage can be built on newer distributions too.
sed -i 's|^        copy_lib_tree "$gtk4_libdir" "$APPDIR/"$|        if [ -d "$gtk4_libdir" ]; then copy_lib_tree "$gtk4_libdir" "$APPDIR/"; fi|' \
    "$tools/linuxdeploy-plugin-gtk.sh"

if [[ "${PARVAZ_SKIP_BUILD:-0}" != "1" ]]; then
    cargo build --release --locked
fi
if [[ ! -x target/release/parvaz ]]; then
    echo "error: target/release/parvaz not found; build it first or unset PARVAZ_SKIP_BUILD" >&2
    exit 1
fi

appdir="$PWD/target/AppDir"
rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" "$appdir/usr/share/applications" \
    "$appdir/usr/share/icons/hicolor/scalable/apps"
install -m755 target/release/parvaz "$appdir/usr/bin/parvaz"
install -m644 data/ir.parvaz.Parvaz.desktop "$appdir/usr/share/applications/"
# The desktop file uses Icon=parvaz.
install -m644 data/parvaz.svg "$appdir/usr/share/icons/hicolor/scalable/apps/parvaz.svg"

export PATH="$tools:$PATH"
export APPIMAGE_EXTRACT_AND_RUN=1
export DEPLOY_GTK_VERSION=4
export ARCH=x86_64
"$tools/linuxdeploy" --appdir "$appdir" --plugin gtk

# linuxdeploy leaves out libraries it assumes every desktop has, and does not
# see libfontconfig because Parvaz links it directly for the bundled font.
# Copy them so the AppImage also starts on systems without those packages.
libdir="$(dirname "$(ldconfig -p | awk '/libfontconfig\.so\.1 /{print $NF; exit}')")"
for lib in libfontconfig.so.1 libfreetype.so.6 libexpat.so.1 libfribidi.so.0 \
    libharfbuzz.so.0 libX11.so.6 libX11-xcb.so.1 libxcb.so.1 libwayland-client.so.0; do
    if [[ -e "$libdir/$lib" && ! -e "$appdir/usr/lib/$lib" ]]; then
        cp -L "$libdir/$lib" "$appdir/usr/lib/$lib"
    fi
done

mkdir -p dist
out="dist/Parvaz-${version}-x86_64.AppImage"
rm -f "$out"
"$tools/appimagetool" "$appdir" "$out"
(cd dist && sha256sum "$(basename "$out")" > "$(basename "$out").sha256")
echo "Built $out"
