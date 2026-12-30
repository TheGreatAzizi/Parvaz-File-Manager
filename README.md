<div align="center">

<img src="data/parvaz.svg" width="112" height="112" alt="Parvaz logo" />

# Parvaz · پرواز

**A fast, modern, keyboard-first file manager for Wayland desktops.**
Built with **Rust**, **GTK 4** and **libadwaita** — with live Noctalia / Material You theming and a full English & Persian (RTL) interface.

[![Latest release](https://img.shields.io/github/v/release/TheGreatAzizi/Parvaz-File-Manager?style=flat-square&color=8b5cf6)](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases/latest)
[![Release workflow](https://github.com/TheGreatAzizi/Parvaz-File-Manager/actions/workflows/release.yml/badge.svg)](https://github.com/TheGreatAzizi/Parvaz-File-Manager/actions/workflows/release.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-8b5cf6?style=flat-square)](LICENSE)
[![Rust 2021](https://img.shields.io/badge/Rust-2021-dea584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GTK 4.14+ · libadwaita 1.5+](https://img.shields.io/badge/GTK%204.14%2B%20%C2%B7%20libadwaita%201.5%2B-8b5cf6?style=flat-square)](https://gtk.org/)
[![Wayland](https://img.shields.io/badge/Wayland-ready-ff9d7a?style=flat-square&logo=wayland&logoColor=white)](https://wayland.freedesktop.org/)

<p><strong>English</strong> · <a href="README.fa.md">فارسی</a></p>

</div>

## Overview

**Parvaz** (پرواز, “flight”) is a Linux GTK 4 / libadwaita file manager for Wayland desktops such as Hyprland. It brings together tabs, type-to-search, indexed home-folder search, live previews, undo and redo, archives, an embedded terminal, conflict-aware file operations, devices, LAN discovery, network connections and a fully mirrored Persian right-to-left interface. Interface text uses the bundled **Inter** (Latin) and **Vazirmatn** (Persian) fonts — in a clean, calm window with a polished sidebar that takes its colours live from your Noctalia wallpaper palette.

## Screenshots

![Parvaz main window — list view with live image preview, pinned folders, places and devices](docs/screenshots/main.png)

<p align="center"><sub>List view with the live preview pane, pinned folders, places and devices.</sub></p>

![Local Network page — discovered services, saved connections and empty state](docs/screenshots/network.png)

<p align="center"><sub>Local Network: Avahi/DNS-SD discovery for SMB/Samba, SFTP, FTP and WebDAV, saved connections and empty/scanning/unavailable states.</sub></p>

<p align="center">
  <img src="docs/screenshots/preferences.png" width="560" alt="Parvaz Preferences — Appearance page with live Noctalia palette and language options" />
</p>

<p align="center"><sub>Preferences → Appearance: follow the live Noctalia palette, choose a theme mode and change the interface language.</sub></p>

![Parvaz in Persian — the entire interface mirrored right-to-left](docs/screenshots/persian.png)

<p align="center"><sub>The same view in Persian — sidebar, table columns, preview pane and menus mirror for RTL.</sub></p>

![Parvaz with the bundled Vazirmatn interface font](docs/screenshots/vazirmatn.png)

<p align="center"><sub>Persian list view using the Vazirmatn font bundled with Parvaz.</sub></p>

![Embedded terminal panel](docs/screenshots/terminal.png)

<p align="center"><sub>The embedded terminal (<code>F4</code>) under the file list. The indexed home-folder search is open beside it.</sub></p>

![Optional Permissions, Owner and Tags columns](docs/screenshots/columns-details.png)

<p align="center"><sub>Optional Permissions, Owner and Tags columns in list view. Permissions and a saved tag are visible; the owner cells in this capture show a dash.</sub></p>

![Indexed search of the home folder](docs/screenshots/indexed-search.png)

<p align="center"><sub>Indexed search (<code>Ctrl+Shift+F</code>) matching file names under the home folder.</sub></p>

![PDF preview](docs/screenshots/pdf-preview.png)

<p align="center"><sub>PDF preview: the first page is rendered in the preview pane.</sub></p>

![Tags and rating saved on a PDF](docs/screenshots/tags.png)

<p align="center"><sub>Tags and a star rating saved for a file, shown in the preview pane.</sub></p>

![AppImage running on Debian 13](docs/screenshots/appimage-debian13.png)

<p align="center"><sub>The locally built AppImage running on Debian 13.</sub></p>


## Features

### Navigation and workspace

- **Tabs** — new tab (`Ctrl+T`), close (`Ctrl+W`), reopen closed tab (`Ctrl+Shift+T`), cycle with `Ctrl+Tab` / `Ctrl+Shift+Tab`, and open the selection in a new tab (`Ctrl+Return`).
- **Address and history** — clickable breadcrumb path; `Ctrl+L` opens a location entry that accepts paths, `~/…`, `file://` URIs and `..`; back, forward and parent history on `Alt+Left` / `Alt+Right` / `Alt+Up`, plus `Alt+Home` for your home folder.
- **Sidebar and pinned folders** — **This PC**, common places, pinned folders, devices and Trash. Right-click any folder and choose *Pin to Sidebar*; manage pins in Preferences or remove them from the same menu.
- **Split view** (`F8`) — open a second panel beside the current one, each with its own location, history and search. Drag files between the panels to copy or move them; shortcuts and menus act on the panel you last clicked or typed in.
- **Search** — `Ctrl+F` filters the current folder instantly, or simply start typing while the file list is focused. An optional recursive search includes subfolders. Matching is case-insensitive and understands Persian text (`ی`/`ي`, `ک`/`ك`, diacritics, ZWNJ and Persian/Arabic digits).
- **Indexed search** (`Ctrl+Shift+F`) — searches file names across your home folder. A background walk builds the index, caches it in `~/.cache/parvaz/home-index.txt`, and skips caches and directories such as `.git` and `node_modules`. This is a name index of the home folder, not a full-disk content search.
- **Session restore** — optionally reopens the tabs and folders that were open when Parvaz last closed.

### Views, previews and properties

- **List, icon and column views** — detailed list with sortable **Name**, **Size**, **Type** and **Modified** columns, an icon grid with small, medium or large icons (`Ctrl+1` / `Ctrl+2`) plus live image thumbnails, and a macOS-style **column view** (`Ctrl+3`): pick a folder and the next column opens beside it, with breadcrumbs, history and file operations all following your deepest selection. Click column headers to sort; folders-first ordering is optional.
- **Live preview pane** (`F3`) — shows text, images and file information beside the listing, including kind, size, modification time and location. PDF files show the first page when `pdftoppm` (poppler-utils) is installed, and video files show a frame when `ffmpeg` is installed. Saved tags and ratings also appear here.
- **Permissions, owner and tags columns** — the View menu can add **Permissions**, **Owner** and **Tags** columns to list view. They are off by default and are hidden in column view. Owner is shown as `user:group`.
- **Hidden files** — show or hide dotfiles with `Ctrl+H`.
- **Properties** (`Alt+Return`) — type, location, permissions, modification time and link target; for folders, recursive size and item counts are calculated in the background.

### File operations

- **Create, rename, duplicate** — new folder (`Ctrl+Shift+N`), new file (`Ctrl+Alt+N`), rename while preserving the extension (`F2`) and duplicate (`Ctrl+Shift+D`).
- **Open With…** — right-click a file (or a multi-file selection) and pick *Open With…* to choose any installed application registered for its file type. Enable *Always use this application for this type of file* to make it the default for that type from then on.
- **Copy, cut, paste** — `Ctrl+C` / `Ctrl+X` / `Ctrl+V`, plus copy path (`Ctrl+Shift+C`). The clipboard understands the GNOME/KDE `copy`/`cut` + `file://` URI format, so files copied in Nautilus, Dolphin or Parvaz can be pasted into each other.
- **Copy to… / Move to…** — right-click the selection and pick *Copy to…* or *Move to…* to send files straight into another folder, without touching the clipboard.
- **Batch rename** — select several files, right-click and choose *Batch Rename…* to edit all their names at once in a single window.
- **Drag & drop** — drag items onto a folder row to **move** them there (hold **Ctrl** to copy instead), or onto empty space to drop them into the current folder. Name collisions ask the usual Skip/Replace question; dragging files out of Parvaz to another application works through the standard `text/uri-list` format.
- **Conflict handling** — name collisions offer **Skip Existing**, **Replace** or **Cancel**.
- **Background progress** — long operations run with a progress window and a Cancel button.
- **Trash** — Move to Trash (`Delete`), restore from Trash, Empty Trash, or permanently delete with confirmation (`Shift+Delete`).
- **Context menus** — right-click any row or the empty area; menus are fully keyboard navigable (`Up` / `Down` / `Return` / `Escape`).
- **Undo and redo** — `Ctrl+Z` undoes, and `Ctrl+Shift+Z` or `Ctrl+Y` redoes. Copy, paste, duplicate, move, rename, creating a file or folder, moving to the Trash, and creating or extracting an archive can be undone when the operation did not destroy data. Permanent deletion is not undoable, and neither is a copy or move that replaced an existing item. History lasts only while Parvaz is open and keeps at most 50 entries.
- **Archives** — *Compress…* writes a ZIP of the selection. *Extract Here* opens ZIP, tar, tar.gz, tar.bz2 and tar.xz into a new folder beside the archive. Both need Python 3. Unsafe paths inside an archive are rejected.
- **SHA-256 checksum** — shows the SHA-256 digest of the selected file via `sha256sum`.
- **Symbolic links** — *Create symbolic link* makes a link beside each selected item.
- **Copy file name** — copies the selected file names, without the full path.
- **Selection tools** — *Invert selection* (`Ctrl+Shift+A`) and *Select by pattern…* (`Ctrl+Shift+S`, with `*` and `?` wildcards).
- **Tags and ratings** (`Ctrl+Shift+G`) — assign comma-separated tags and a 1–5 star rating. They are stored in `~/.local/share/parvaz/tags.tsv`, not inside the files. *Tagged files…* lists items that already have tags.

### Devices, partitions, phones and network shares

- **Live device list** — the sidebar lists USB flash drives, external and internal drives, every filesystem partition (including partitions GIO hides), locked and unlocked encrypted volumes, and MTP/PTP phones as soon as they are plugged in.
- **This PC overview** — the **This PC** entry opens a card-based overview of the machine: quick folder tiles plus sections for drives and partitions, removable drives, optical drives, phones and cameras, network locations and other devices. Click a card to open it (mounting first if needed); right-click for **Mount**, **Unmount**, **Open**, **Lock**/**Unlock** or **Eject** where applicable. Network shares and GVfs phones appear here too, even when not mounted by the kernel.
- **Disk usage bars** — mounted drives show a thin usage bar with a free-space caption (for example *45 GB free of 128 GB*) in the sidebar and on the overview cards; unmounted drives show their capacity and *Not mounted*. Usage is also in the device tooltip with the used percentage.
- **Mount, unmount and eject** — unmounted volumes appear dimmed with an accent icon. Click one to mount it and jump straight into its files, or right-click for **Mount**, **Unmount**, **Open** or **Eject**. Eject first unmounts a mounted filesystem and then asks GIO or UDisks2 to eject the drive/media; failures (for example a busy device) are shown as a toast without touching the data. System partitions are never offered for unmount.
- **Encrypted volumes (LUKS)** — UDisks2 encrypted devices appear with a lock icon, even while locked. Click or choose **Unlock** to enter the passphrase in a masked dialog; Parvaz calls UDisks2 `Encrypted.Unlock`, refreshes the device list and tries to mount the cleartext filesystem. Unlocked cleartext devices offer **Lock** in the context menu; locking is refused with a reminder until the filesystem has been unmounted. Passphrases are only passed to UDisks2 in memory and are never stored or logged; wrong passphrases and D-Bus errors appear as toasts.
- **Local network discovery** — **Local Network** in the sidebar (or the card in **This PC**) opens a dedicated page that scans the LAN with Avahi/DNS-SD (`avahi-browse`) in the background. It lists advertised **SMB/Samba**, **SFTP**, **FTP** and **WebDAV** computers as clickable cards, with scanning, empty, unavailable (Avahi missing) and error states, plus a **Refresh** button. IPv4 addresses are preferred over IPv6, SMB and workstation records are deduplicated, and non-default ports are kept. Discovered services also appear under the sidebar’s **Network** section. Discovery is passive: only services that devices advertise via mDNS appear; you can always connect directly.
- **Network connections** — the main menu’s **Connect to Server…** (also on the Local Network page) opens a dialog for **SMB/Samba shares, SFTP, FTP and WebDAV (HTTP/HTTPS)** with server, optional port, share/path, username and SMB domain fields. Saved connections appear in the sidebar’s **Network** section, on the Local Network page and in the **This PC** overview; click to connect/open, or right-click for **Connect** / **Disconnect**, **Edit…** and **Remove**. The location bar (`Ctrl+L`) also accepts `smb://…`, `sftp://…`, `ftp://…`, `dav://…` and `davs://…` URIs (plus GIO-supported `nfs://`/`afp://`), including IPv6 literals in brackets. Filesystem opening goes through GIO/GVfs; passwords are requested by the system mount dialog and are not stored by Parvaz. Only connection metadata is saved in `~/.config/parvaz/connections.conf` (mode `0600`), and passwords included in a typed URI are stripped from the URI shown in notifications.
- **Backends** — phones and removable media are mounted through GIO/GVfs (`gvfs-mtp`, `gvfs-gphoto2`, `gvfs-udisks2`), network shares through `gvfs` with its SMB/SFTP/FTP/WebDAV backends, and partitions and LUKS volumes through UDisks2. Hot-plug, mount and encryption changes appear live. LAN discovery needs `avahi-daemon` and `avahi-utils`; without them the Local Network page explains how to enable it.
- **Kernel fallback (Linux)** — if UDisks2 or GVfs does not report a volume, Parvaz also looks at sysfs, `/proc/self/mountinfo` and USB device descriptors. That path is meant to surface partitions, removable disks, optical drives that contain a disc, and phones or cameras connected over USB, including MTP/PTP devices that are plugged in but not mounted. Mounting a block device found this way uses `udisksctl` when it is available; mounting a phone uses GVfs MTP, then PTP.
- **Not verified on real hardware** — device detection, LUKS unlock/lock, eject, live network connections and LAN discovery were developed without a physical USB flash drive, CD, external disk, phone, LUKS volume, LAN peer or SMB/SFTP/FTP/WebDAV server attached to the development machine. They are covered by automated unit tests with synthetic UDisks2/GVfs replies, Avahi record-parser tests and URI tests, and error/unavailable states are surfaced in the UI, but real hardware, LAN peers and server credentials were not available for end-to-end verification. Treat these features as implemented and unit-tested, not hardware- or server-proven.

### Terminal

- **Embedded terminal** (`F4`) opens a terminal panel inside the window, in the current folder. It runs a shell on a pseudo-terminal and draws a simple VT100-style screen. Colours and text attributes are not shown. *Terminal: go to current folder* in the menu changes the panel's directory.
- **Open Terminal Here** (`Shift+F4`) opens a separate terminal in the current folder. Parvaz auto-detects kitty, alacritty, foot, wezterm, konsole, gnome-terminal and xterm.
- Set a custom command in Preferences (use `{dir}` for the folder path) or override it with `PARVAZ_TERMINAL`.

### Theming and personalization

- **Live Noctalia palette** — Parvaz reads Noctalia's generated GTK palette and derives its surfaces, selection containers and borders from it. When the wallpaper or colours change in Noctalia, Parvaz restyles live — dark or light — without a restart.
- **Built-in fallback** — without Noctalia, a built-in Material dark/light palette is used. The theme source can be set to *Follow Noctalia (live)*, *Built-in dark* or *Built-in light* in Preferences.
- **Preferences** (`Ctrl+,`) — General, Views, Appearance and Files & Tools pages cover behaviour, view defaults, preview pane, grid icon size, recursive search default, theme mode, language, terminal command, pinned folders, shortcuts and About. Changes are saved to `~/.config/parvaz/settings.ini`; the interface language takes effect on the next start.

### Bundled Inter and Vazirmatn fonts

- **Inter 4.1** (Regular, Medium, SemiBold, Bold) is bundled for English/Latin text, and **Vazirmatn** (Regular, Bold) for Persian/Arabic-script text. Both are under the SIL Open Font License 1.1 (`data/fonts/Inter-OFL.txt` and `data/fonts/Vazirmatn-OFL.txt`).
- At startup the files are written to the user cache (`~/.cache/parvaz/fonts`) and registered with fontconfig for this process only. They are not installed into the user's or the system's font directories.
- The interface uses **Inter** as its primary family in English and **Vazirmatn** as its primary family in Persian, with the other family as fallback for mixed-script file names. The embedded terminal stays monospace.

### Bilingual interface (English & Persian)

- **Full right-to-left layout** — in Persian mode the sidebar, preview pane, table columns, menus and dialogs are mirrored.
- **Language selection** — choose System language, English or فارسی in Preferences, or force a language with `PARVAZ_LANG=en` / `PARVAZ_LANG=fa`. Otherwise the system locale decides (for example `LANG=fa_IR.UTF-8` selects Persian).

## Installation

Parvaz is a **Linux-only** application. Every tagged release is built and tested by GitHub Actions on Arch Linux, Ubuntu 24.04 and current Fedora ([`.github/workflows/release.yml`](.github/workflows/release.yml)) and published under [Releases](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases/latest) with SHA-256 checksums:

- `parvaz-<version>-x86_64-linux.tar.gz` — Arch Linux / Parch tarball
- `parvaz_<version>_amd64.deb` — Debian 13 / Ubuntu 24.04 and newer
- `parvaz-<version>-1.x86_64.rpm` — current Fedora
- `Parvaz-<version>-x86_64.AppImage` — portable build for recent distributions
- matching `.sha256` files for every download

Replace `<version>` with the release number (for example `0.2.3`). See also [packaging/INSTALL.md](packaging/INSTALL.md).

### Arch Linux / Parch (tarball)

```sh
sudo pacman -S --needed gtk4 libadwaita
sha256sum -c parvaz-<version>-x86_64-linux.tar.gz.sha256
tar -xzf parvaz-<version>-x86_64-linux.tar.gz -C ~/.local --strip-components=1
```

The archive contains `bin/parvaz`, the desktop entry, the scalable icon, `LICENSE`, both READMEs and the font licenses. Make sure `~/.local/bin` is in your `PATH`, then launch **Parvaz** from your application launcher or run `parvaz`.

For USB drives, partitions, phones and network browsing, also install the optional stack (`gvfs-smb` adds SMB/Samba shares and `avahi` provides `avahi-browse` for LAN discovery):

```sh
sudo pacman -S --needed udisks2 gvfs gvfs-smb gvfs-mtp gvfs-gphoto2 libmtp avahi
```

### Debian / Ubuntu (24.04 or newer)

The `.deb` is built on Ubuntu 24.04 against GTK 4.14 and libadwaita 1.5; it requires glibc 2.39 or newer, so it installs on Ubuntu 24.04+ and Debian 13+.

```sh
sha256sum -c parvaz_<version>_amd64.deb.sha256
sudo apt install ./parvaz_<version>_amd64.deb
```

Optional device, network and discovery helpers:

```sh
sudo apt install udisks2 gvfs gvfs-backends gvfs-fuse avahi-daemon avahi-utils
```

### Fedora (current release)

The RPM is built on the current Fedora release against that release's GTK 4 and libadwaita; use a current Fedora rather than an older release with older libraries.

```sh
sha256sum -c parvaz-<version>-1.x86_64.rpm.sha256
sudo dnf install ./parvaz-<version>-1.x86_64.rpm
```

Optional device, network and discovery helpers:

```sh
sudo dnf install udisks2 gvfs gvfs-fuse gvfs-smb gvfs-mtp gvfs-gphoto2 avahi avahi-tools
```

### AppImage (recent distributions, not only Arch)

`Parvaz-<version>-x86_64.AppImage` bundles GTK 4, libadwaita and most libraries, but not glibc, so the system needs **glibc 2.39 or newer**: Ubuntu 24.04+, Debian 13+, Fedora 40+, and current Arch or openSUSE Tumbleweed. Ubuntu 22.04 (glibc 2.35) does **not** run it.

```sh
sha256sum -c Parvaz-<version>-x86_64.AppImage.sha256
chmod +x Parvaz-<version>-x86_64.AppImage
./Parvaz-<version>-x86_64.AppImage
```

If FUSE is not available, run it with `APPIMAGE_EXTRACT_AND_RUN=1`. Build one locally on Ubuntu 24.04 (or a distribution with the same baseline) with `packaging/build-appimage.sh`; `packaging/build-deb.sh` and `packaging/build-rpm.sh` build the `.deb` and `.rpm` locally on Debian/Ubuntu and Fedora respectively.

### Build and install from source

Clone the repository, then install the build dependencies for your distribution. Rust needs to be new enough for the GTK 4 crates (1.92 was used for this tree).

Debian / Ubuntu (24.04 or newer):

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libfontconfig1-dev
```

Fedora (40 or newer):

```sh
sudo dnf install gcc pkgconf-pkg-config gtk4-devel libadwaita-devel fontconfig-devel
```

Arch Linux / Parch:

```sh
sudo pacman -S --needed base-devel rust gtk4 libadwaita fontconfig pkgconf
```

Then:

```sh
git clone https://github.com/TheGreatAzizi/Parvaz-File-Manager.git parvaz
cd parvaz
cargo test --locked
./install.sh
```

`install.sh` builds the release binary and installs, without root:

- `~/.local/bin/parvaz`
- `~/.local/share/applications/ir.parvaz.Parvaz.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/parvaz.svg`

Set `PREFIX=/some/prefix` to install elsewhere, or run `./install.sh --uninstall` to remove the installed files. To build and run directly without installing:

```sh
cargo build --release
./target/release/parvaz
```

## Usage

```sh
parvaz                   # open with the restored session or last folder
parvaz ~/Downloads       # open a folder
parvaz ~/Music ~/Videos  # open multiple paths in tabs
PARVAZ_LANG=fa parvaz    # force the Persian interface
```

### Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| New tab / close / reopen | `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Location entry | `Ctrl+L` |
| Search / filter | `Ctrl+F` |
| Show hidden files | `Ctrl+H` |
| Toggle preview pane | `F3` |
| List view / icon view / column view | `Ctrl+1` / `Ctrl+2` / `Ctrl+3` |
| Toggle sidebar | `F9` |
| Toggle split view (two panels) | `F8` |
| Refresh | `F5` |
| Preferences | `Ctrl+,` |
| Back / forward / parent folder / home | `Alt+Left` / `Alt+Right` / `Alt+Up` / `Alt+Home` |
| Open / open folder in new tab | `Return` / `Ctrl+Return` |
| Embedded terminal | `F4` |
| Open terminal here | `Shift+F4` |
| Indexed search | `Ctrl+Shift+F` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Shift+Z` or `Ctrl+Y` |
| Invert selection | `Ctrl+Shift+A` |
| Select by pattern | `Ctrl+Shift+S` |
| Tags and rating | `Ctrl+Shift+G` |
| New folder / new file | `Ctrl+Shift+N` / `Ctrl+Alt+N` |
| Rename | `F2` |
| Properties | `Alt+Return` |
| Copy / cut / paste | `Ctrl+C` / `Ctrl+X` / `Ctrl+V` |
| Duplicate / copy path | `Ctrl+Shift+D` / `Ctrl+Shift+C` |
| Move to Trash / delete permanently | `Delete` / `Shift+Delete` |
| Select all | `Ctrl+A` |
| Keyboard shortcuts / quit | `F1` / `Ctrl+Q` |

## Configuration

Most settings live in **Preferences** (`Ctrl+,`) and are saved to `~/.config/parvaz/settings.ini`. Changes are saved as you make them and apply immediately; the interface language and session restore take effect on the next start.

Saved values include view mode, hidden files, preview pane, sort column and direction, folders-first ordering, sidebar visibility, window size, last folder, pinned folders, theme mode, language, terminal command, recursive-search default and (optionally) session tabs.

### Environment variables

| Variable | Purpose |
| --- | --- |
| `PARVAZ_LANG=fa` / `en` | Force the interface language (overrides the saved preference and locale) |
| `PARVAZ_TERMINAL=command` | Command for *Open Terminal Here*, started in the target folder (for example `PARVAZ_TERMINAL=kitty`); overrides Preferences |
| `PARVAZ_DEBUG_ACTIONS=1` | Developer aid: log activated actions to stderr |

## Requirements

- **System:** Linux only (packages built for x86_64; source builds on other Linux architectures)
- **Desktop:** Wayland compositor — developed and tested on Hyprland
- **Runtime:** GTK 4.14+ and libadwaita 1.5+ (Arch packages: `gtk4`, `libadwaita`)
- **Build:** Rust toolchain, edition 2021 (Arch packages: `rust`, `pkgconf`)
- **Optional devices and network:** `udisks2`, `gvfs` with SMB/SFTP/FTP/WebDAV backends (`gvfs-smb`, on Debian/Ubuntu `gvfs-backends`), `gvfs-mtp`, `gvfs-gphoto2` and an MTP helper such as `libmtp`; mounted volumes are still listed without them
- **Optional LAN discovery:** `avahi-daemon` and `avahi-utils` (`avahi-browse`); without them the Local Network page shows an explanation and direct server connections still work
- **Optional previews:** `poppler-utils` (`pdftoppm`) for PDF preview and `ffmpeg` for video preview
- **Optional archives:** Python 3, for creating and extracting archives
- **Fonts:** none to install; Inter and Vazirmatn are bundled

## Theming and icon

### Live theme

The interface palette is generated at runtime by `src/theme.rs` from Noctalia's generated `~/.config/gtk-4.0/noctalia.css` (falling back to `~/.config/gtk-3.0/noctalia.css` and `~/.local/state/noctalia/settings.toml`). Those files are watched, so changes made by Noctalia apply live to every open window and dark/light mode follows the palette automatically. Widgets are styled in `data/style.css` through the `@parvaz_*` tokens emitted by the theme engine. If Noctalia has not generated a palette, a built-in Material dark/light palette is used, and `GTK_THEME` is still respected.

### Icon attribution

Vazirmatn, in `data/fonts/`, is © The Vazirmatn Project Authors and licensed under the [SIL Open Font License 1.1](data/fonts/Vazirmatn-OFL.txt). Inter 4.1, in `data/fonts/`, is © The Inter Project Authors and licensed under the [SIL Open Font License 1.1](data/fonts/Inter-OFL.txt).

The dove glyph in `data/parvaz.svg` is [“dove” from Font Awesome Free 6 (Solid)](https://fontawesome.com/icons/dove), © Fonticons, Inc., licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The rounded dark tile, gradient and placement are original to Parvaz and licensed with the project under GPL-3.0-or-later.

## Releasing

The [Release workflow](.github/workflows/release.yml) runs on tags matching `v*` and on manual `workflow_dispatch`. To publish a release:

1. Bump `version` in `Cargo.toml` and commit the change.
2. Push a matching tag, for example `git tag v0.2.0 && git push origin v0.2.0` — the tag must equal `v<version>`.
3. The workflow validates the desktop entry and runs the unit tests on Arch Linux, Ubuntu 24.04 and current Fedora. It builds the Arch tarball (`parvaz-<version>-x86_64-linux.tar.gz`), the Debian/Ubuntu package (`parvaz_<version>_amd64.deb`), the Fedora RPM (`parvaz-<version>-1.x86_64.rpm`) and the AppImage (`Parvaz-<version>-x86_64.AppImage`), each with a `.sha256` checksum, then publishes them together with bilingual install notes on the GitHub Release.

Running the workflow manually from the Actions tab does the same using the version currently in `Cargo.toml`, creating the tag and release for you.

## Contributing

Bug reports, feature ideas and pull requests are welcome in the [issue tracker](https://github.com/TheGreatAzizi/Parvaz-File-Manager/issues). Please run `cargo test` (and `cargo build --release`) before opening a pull request.

## License

Parvaz is free software: you can redistribute it and/or modify it under the terms of the **GNU General Public License, version 3 or (at your option) any later version** (`GPL-3.0-or-later`), as published by the Free Software Foundation. See [LICENSE](LICENSE) for the full license text.

- **Developer:** M.M.Azizi ([TheGreatAzizi](https://github.com/TheGreatAzizi))
- **Repository:** [github.com/TheGreatAzizi/Parvaz-File-Manager](https://github.com/TheGreatAzizi/Parvaz-File-Manager)
