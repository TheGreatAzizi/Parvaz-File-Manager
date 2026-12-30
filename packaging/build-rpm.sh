#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Build an RPM package for Parvaz (Fedora / current RPM distributions).
#
# Run this on a current Fedora release (or another RPM-based distribution with
# GTK 4.14+ and libadwaita 1.5+). The binary is compiled against that system's
# GTK 4/libadwaita, so build one package per distribution generation.
#
# Needs: cargo (unless PARVAZ_SKIP_BUILD=1), rpmbuild, tar, coreutils.
# Environment:
#   PARVAZ_SKIP_BUILD=1   reuse an existing target/release/parvaz
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")/.."

for cmd in rpmbuild tar install sha256sum find; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "error: '$cmd' is required to build the RPM package (run this on Fedora)" >&2
        exit 1
    fi
done

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
    echo "error: could not read the version from Cargo.toml" >&2
    exit 1
fi
arch="x86_64"

if [[ "${PARVAZ_SKIP_BUILD:-0}" != "1" ]]; then
    cargo build --release --locked
fi
binary="target/release/parvaz"
if [[ ! -x "$binary" ]]; then
    echo "error: $binary not found; build it first or unset PARVAZ_SKIP_BUILD" >&2
    exit 1
fi

# Stage a small source tree containing the already-built binary and data files;
# the spec below only installs those files and never recompiles inside rpmbuild.
stage_root="target/rpm-stage"
stage="$stage_root/parvaz-${version}"
top="$PWD/target/rpmbuild"
rm -rf "$stage_root" "$top"
mkdir -p \
    "$stage/bin" \
    "$stage/share/applications" \
    "$stage/share/icons/hicolor/scalable/apps"
install -m 0755 "$binary" "$stage/bin/parvaz"
install -m 0644 data/ir.parvaz.Parvaz.desktop "$stage/share/applications/ir.parvaz.Parvaz.desktop"
install -m 0644 data/parvaz.svg "$stage/share/icons/hicolor/scalable/apps/parvaz.svg"
install -m 0644 LICENSE README.md README.fa.md "$stage/"

mkdir -p "$top/BUILD" "$top/BUILDROOT" "$top/RPMS" "$top/SOURCES" "$top/SPECS" "$top/SRPMS"
tar -C "$stage_root" -czf "$top/SOURCES/parvaz-${version}.tar.gz" "parvaz-${version}"

changelog_date="$(LC_ALL=C date '+%a %b %d %Y')"
spec="$top/SPECS/parvaz.spec"
cat > "$spec" <<EOF
Name:           parvaz
Version:        ${version}
Release:        1
Summary:        Modern GTK4/libadwaita file manager for Wayland
License:        GPL-3.0-or-later
URL:            https://github.com/TheGreatAzizi/Parvaz-File-Manager
Source0:        parvaz-%{version}.tar.gz
BuildArch:      ${arch}
%global debug_package %{nil}

Requires:       gtk4
Requires:       libadwaita
Requires:       fontconfig
Recommends:     udisks2
Recommends:     gvfs
Recommends:     gvfs-fuse
Recommends:     gvfs-smb
Recommends:     gvfs-mtp
Recommends:     gvfs-gphoto2
Recommends:     avahi
Recommends:     avahi-tools
Recommends:     poppler-utils
Recommends:     ffmpeg-free

%description
Parvaz (Persian for "flight") is a keyboard-friendly file manager built with
GTK 4 and libadwaita for Linux Wayland desktops such as Hyprland. It includes
tabs, split view, list/grid/column views, devices and partitions, LUKS unlock
and lock, safe eject, MTP/PTP phones, SMB/SFTP/FTP/WebDAV connections, Avahi
LAN discovery, tags, undo/redo, previews and an embedded terminal. English
and Persian (RTL) interfaces ship with bundled Inter and Vazirmatn fonts.

%prep
%setup -q

%install
install -d %{buildroot}%{_bindir} \\
    %{buildroot}%{_datadir}/applications \\
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps
install -m 0755 bin/parvaz %{buildroot}%{_bindir}/parvaz
install -m 0644 share/applications/ir.parvaz.Parvaz.desktop %{buildroot}%{_datadir}/applications/
install -m 0644 share/icons/hicolor/scalable/apps/parvaz.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/

%files
%{_bindir}/parvaz
%{_datadir}/applications/ir.parvaz.Parvaz.desktop
%{_datadir}/icons/hicolor/scalable/apps/parvaz.svg
%license LICENSE
%doc README.md README.fa.md

%changelog
* ${changelog_date} M.M.Azizi (TheGreatAzizi) <121211931+TheGreatAzizi@users.noreply.github.com> - ${version}-1
- Release ${version}
EOF

rpmbuild --define "_topdir $top" -bb "$spec"
built="$(find "$top/RPMS" -name "parvaz-${version}-1.*.rpm" | head -n 1)"
if [[ -z "$built" ]]; then
    echo "error: rpmbuild did not produce an RPM" >&2
    exit 1
fi

mkdir -p dist
out="dist/$(basename "$built")"
rm -f "$out"
cp "$built" "$out"
(
    cd dist
    sha256sum "$(basename "$out")" > "$(basename "$out").sha256"
)
echo "Built $out"
