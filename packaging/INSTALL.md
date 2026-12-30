# Installing Parvaz

Parvaz is a GTK 4 + libadwaita application. The interface font (Vazirmatn) is
built into the binary, so no font package is required.

## Linux: AppImage (any recent distribution)

`Parvaz-<version>-x86_64.AppImage` bundles GTK 4, libadwaita and most libraries.
It does not bundle glibc, so the system needs **glibc 2.39 or newer**:
Ubuntu 24.04+, Debian 13+, Fedora 40+, and current Arch / openSUSE Tumbleweed.
Ubuntu 22.04 (glibc 2.35) was tested and does **not** run it.

```sh
chmod +x Parvaz-<version>-x86_64.AppImage
./Parvaz-<version>-x86_64.AppImage
```

If FUSE is not available, run it with `APPIMAGE_EXTRACT_AND_RUN=1`.
Build it with `packaging/build-appimage.sh` on Ubuntu 24.04.

Optional helpers used by some features: `udisks2` (mounting devices and LUKS
unlock/lock), `gvfs` with the SMB and MTP backends (network shares and phones
over USB), `poppler-utils` (PDF preview) and `ffmpeg` (video preview).

## Linux: build from source

Debian / Ubuntu (24.04 or newer):

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libfontconfig1-dev
./install.sh
```

Fedora (40 or newer):

```sh
sudo dnf install gcc pkgconf-pkg-config gtk4-devel libadwaita-devel fontconfig-devel
./install.sh
```

Arch Linux / Parch:

```sh
sudo pacman -S --needed base-devel rust gtk4 libadwaita fontconfig pkgconf
./install.sh
```

`install.sh` installs into `~/.local` without root.

## Windows (experimental)

- Portable: extract `parvaz-<version>-windows-x86_64.zip` and run `parvaz.exe`.
- Installer: run `parvaz-<version>-windows-x86_64-setup.exe`. It installs per
  user into `%LOCALAPPDATA%\Programs\Parvaz` and adds Start menu and desktop
  shortcuts. It is not code-signed.

Build both with `packaging/windows/build-windows.sh` (MinGW-w64 plus the MSYS2
GTK 4 / libadwaita packages) and `makensis packaging/windows/parvaz.nsi`.

Known Windows limitations:

- The embedded terminal (F4) is not available; the menu can still open an
  external terminal.
- Device detection that reads `/proc`, `/sys`, UDisks2 and GVfs is Linux-only.
  Drives come from GLib's Windows volume monitor.
- Undo uses `cp`, and archives use `tar` / `python3`; these were not checked on
  Windows.
- PDF and video previews need `pdftoppm` and `ffmpeg` on PATH.
- Only tested under Wine on Linux, not on a real Windows machine.
