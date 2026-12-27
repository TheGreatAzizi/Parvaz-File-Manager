#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Cross-build Parvaz for 64-bit Windows from Linux and collect a portable folder.
#
# Needs:
#   rustup target add x86_64-pc-windows-gnu
#   mingw-w64 (x86_64-w64-mingw32-gcc)
#   GTK 4 and libadwaita for MinGW-w64, e.g. the MSYS2 mingw64 packages,
#   extracted somewhere. Point MINGW_PREFIX at that mingw64 directory.
#
# Output: dist/parvaz-<version>-windows-x86_64/ and a .zip next to it.
# The folder contains parvaz.exe plus the GTK/libadwaita DLLs it loads.
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")/../.."

: "${MINGW_PREFIX:?Set MINGW_PREFIX to the extracted MSYS2 mingw64 directory}"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"

export PKG_CONFIG_ALLOW_CROSS=1
export PKG_CONFIG_LIBDIR="$MINGW_PREFIX/lib/pkgconfig"
export RUSTFLAGS="-L $MINGW_PREFIX/lib ${RUSTFLAGS:-}"
cargo build --release --locked --target x86_64-pc-windows-gnu

name="parvaz-${version}-windows-x86_64"
out="dist/$name"
rm -rf "$out"
mkdir -p "$out"
install -m755 target/x86_64-pc-windows-gnu/release/parvaz.exe "$out/parvaz.exe"

# Copy the DLLs the executable needs, recursively.
python3 - "$MINGW_PREFIX/bin" "$out" <<'PY'
import os, shutil, subprocess, sys
bindir, out = sys.argv[1], sys.argv[2]
available = {f.lower(): f for f in os.listdir(bindir) if f.lower().endswith('.dll')}
def imports(path):
    txt = subprocess.run(['x86_64-w64-mingw32-objdump', '-p', path], capture_output=True, text=True).stdout
    return [l.split('DLL Name:')[1].strip() for l in txt.splitlines() if 'DLL Name:' in l]
queue = [os.path.join(out, 'parvaz.exe')]
seen = set()
while queue:
    for dll in imports(queue.pop()):
        key = dll.lower()
        if key in seen or key not in available:
            continue
        seen.add(key)
        src = os.path.join(bindir, available[key])
        shutil.copy2(src, os.path.join(out, available[key]))
        queue.append(src)
print(f'copied {len(seen)} DLLs')
PY

# Fontconfig on Windows looks for its configuration next to the DLLs' prefix.
mkdir -p "$out/etc"
cp -r "$MINGW_PREFIX/etc/fonts" "$out/etc/"
mkdir -p "$out/share"
for d in glib-2.0 icons gtk-4.0; do
    [[ -d "$MINGW_PREFIX/share/$d" ]] && cp -r "$MINGW_PREFIX/share/$d" "$out/share/"
done
mkdir -p "$out/share/doc/parvaz"
cp LICENSE "$out/share/doc/parvaz/"
cp data/fonts/Vazirmatn-OFL.txt "$out/share/doc/parvaz/"

(cd dist && rm -f "$name.zip" && zip -qr "$name.zip" "$name" && sha256sum "$name.zip" > "$name.zip.sha256")
echo "Built dist/$name.zip"
