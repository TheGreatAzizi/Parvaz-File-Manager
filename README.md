<div align="center">

<img src="data/parvaz.svg" width="112" height="112" alt="Parvaz logo" />

# Parvaz · پرواز

**A fast, modern, keyboard-first file manager for Wayland desktops.**
Built with **Rust**, **GTK 4** and **libadwaita** — with live Noctalia / Material You theming and a full English & Persian (RTL) interface.

[![Latest release](https://img.shields.io/github/v/release/TheGreatAzizi/Parvaz-File-Manager?style=flat-square&color=8b5cf6)](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases/latest)
[![Release workflow](https://github.com/TheGreatAzizi/Parvaz-File-Manager/actions/workflows/release.yml/badge.svg)](https://github.com/TheGreatAzizi/Parvaz-File-Manager/actions/workflows/release.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-8b5cf6?style=flat-square)](LICENSE)
[![Rust 2021](https://img.shields.io/badge/Rust-2021-dea584?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![GTK 4.14+ · libadwaita 1.6+](https://img.shields.io/badge/GTK%204.14%2B%20%C2%B7%20libadwaita%201.6%2B-8b5cf6?style=flat-square)](https://gtk.org/)
[![Wayland](https://img.shields.io/badge/Wayland-ready-ff9d7a?style=flat-square&logo=wayland&logoColor=white)](https://wayland.freedesktop.org/)

<p><strong>English</strong> · <a href="README.fa.md">فارسی</a></p>

</div>

## Overview

**Parvaz** (پرواز, “flight”) is a GTK 4 / libadwaita file manager for Wayland desktops such as Hyprland. It brings together tabs, type-to-search, live previews, conflict-aware file operations, UDisks2/GVfs device mounting and a fully mirrored Persian right-to-left interface — in a clean, calm window that takes its colours live from your Noctalia wallpaper palette.

## Screenshots

![Parvaz main window — list view with live image preview, pinned folders, places and devices](docs/screenshots/main.png)

<p align="center"><sub>List view with the live preview pane, pinned folders, places and devices.</sub></p>

<p align="center">
  <img src="docs/screenshots/preferences.png" width="560" alt="Parvaz Preferences — Appearance page with live Noctalia palette and language options" />
</p>

<p align="center"><sub>Preferences → Appearance: follow the live Noctalia palette, choose a theme mode and change the interface language.</sub></p>

![Parvaz in Persian — the entire interface mirrored right-to-left](docs/screenshots/persian.png)

<p align="center"><sub>The same view in Persian — sidebar, table columns, preview pane and menus mirror for RTL.</sub></p>

## Features

### Navigation and workspace

- **Tabs** — new tab (`Ctrl+T`), close (`Ctrl+W`), reopen closed tab (`Ctrl+Shift+T`), cycle with `Ctrl+Tab` / `Ctrl+Shift+Tab`, and open the selection in a new tab (`Ctrl+Return`).
- **Address and history** — clickable breadcrumb path; `Ctrl+L` opens a location entry that accepts paths, `~/…`, `file://` URIs and `..`; back, forward and parent history on `Alt+Left` / `Alt+Right` / `Alt+Up`, plus `Alt+Home` for your home folder.
- **Sidebar and pinned folders** — common places, pinned folders, devices and Trash. Right-click any folder and choose *Pin to Sidebar*; manage pins in Preferences or remove them from the same menu.
- **Split view** (`F8`) — open a second panel beside the current one, each with its own location, history and search. Drag files between the panels to copy or move them; shortcuts and menus act on the panel you last clicked or typed in.
- **Search** — `Ctrl+F` filters the current folder instantly, or simply start typing while the file list is focused. An optional recursive search includes subfolders. Matching is case-insensitive and understands Persian text (`ی`/`ي`, `ک`/`ك`, diacritics, ZWNJ and Persian/Arabic digits).
- **Session restore** — optionally reopens the tabs and folders that were open when Parvaz last closed.

### Views, previews and properties

- **List, icon and column views** — detailed list with sortable **Name**, **Size**, **Type** and **Modified** columns, an icon grid with small, medium or large icons (`Ctrl+1` / `Ctrl+2`) plus live image thumbnails, and a macOS-style **column view** (`Ctrl+3`): pick a folder and the next column opens beside it, with breadcrumbs, history and file operations all following your deepest selection. Click column headers to sort; folders-first ordering is optional.
- **Live preview pane** (`F3`) — shows text, images and file information beside the listing, including kind, size, modification time and location.
- **Hidden files** — show or hide dotfiles with `Ctrl+H`.
- **Properties** (`Alt+Return`) — type, location, permissions, modification time and link target; for folders, recursive size and item counts are calculated in the background.

### File operations

- **Create, rename, duplicate** — new folder (`Ctrl+Shift+N`), new file (`Ctrl+Alt+N`), rename while preserving the extension (`F2`) and duplicate (`Ctrl+Shift+D`).
- **Copy, cut, paste** — `Ctrl+C` / `Ctrl+X` / `Ctrl+V`, plus copy path (`Ctrl+Shift+C`). The clipboard understands the GNOME/KDE `copy`/`cut` + `file://` URI format, so files copied in Nautilus, Dolphin or Parvaz can be pasted into each other.
- **Copy to… / Move to…** — right-click the selection and pick *Copy to…* or *Move to…* to send files straight into another folder, without touching the clipboard.
- **Batch rename** — select several files, right-click and choose *Batch Rename…* to edit all their names at once in a single window.
- **Drag & drop** — drag items onto a folder row to **move** them there (hold **Ctrl** to copy instead), or onto empty space to drop them into the current folder. Name collisions ask the usual Skip/Replace question; dragging files out of Parvaz to another application works through the standard `text/uri-list` format.
- **Conflict handling** — name collisions offer **Skip Existing**, **Replace** or **Cancel**.
- **Background progress** — long operations run with a progress window and a Cancel button.
- **Trash** — Move to Trash (`Delete`), restore from Trash, Empty Trash, or permanently delete with confirmation (`Shift+Delete`).
- **Context menus** — right-click any row or the empty area; menus are fully keyboard navigable (`Up` / `Down` / `Return` / `Escape`).

### Devices, partitions and phones

- **Live device list** — the sidebar lists USB flash drives, external and internal drives, every filesystem partition (including partitions GIO hides) and MTP/PTP phones as soon as they are plugged in.
- **Mount and unmount** — unmounted volumes appear dimmed with an accent icon. Click one to mount it and jump straight into its files, or right-click for **Mount**, **Unmount** or **Open**.
- **Backends** — phones and removable media are mounted through GIO/GVfs (`gvfs-mtp`, `gvfs-gphoto2`, `gvfs-udisks2`), and partitions through UDisks2. Hot-plug and mount changes appear live.

### Terminal

- **Open Terminal Here** (`F4`) opens a terminal in the current folder. Parvaz auto-detects kitty, alacritty, foot, wezterm, konsole, gnome-terminal and xterm.
- Set a custom command in Preferences (use `{dir}` for the folder path) or override it with `PARVAZ_TERMINAL`.

### Theming and personalization

- **Live Noctalia palette** — Parvaz reads Noctalia's generated GTK palette and derives its surfaces, selection containers and borders from it. When the wallpaper or colours change in Noctalia, Parvaz restyles live — dark or light — without a restart.
- **Built-in fallback** — without Noctalia, a built-in Material dark/light palette is used. The theme source can be set to *Follow Noctalia (live)*, *Built-in dark* or *Built-in light* in Preferences.
- **Preferences** (`Ctrl+,`) — General, Views, Appearance and Files & Tools pages cover behaviour, view defaults, preview pane, grid icon size, recursive search default, theme mode, language, terminal command, pinned folders, shortcuts and About. Changes are saved to `~/.config/parvaz/settings.ini`; the interface language takes effect on the next start.

### Bilingual interface (English & Persian)

- **Full right-to-left layout** — in Persian mode the sidebar, preview pane, table columns, menus and dialogs are mirrored.
- **Language selection** — choose System language, English or فارسی in Preferences, or force a language with `PARVAZ_LANG=en` / `PARVAZ_LANG=fa`. Otherwise the system locale decides (for example `LANG=fa_IR.UTF-8` selects Persian).

## Installation

Parvaz is distributed as a prebuilt x86_64 Linux tarball through [GitHub Releases](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases) and can also be built locally on Arch Linux / Parch Linux.

### Prebuilt release

Every tagged release is built and tested on Arch Linux by GitHub Actions ([`.github/workflows/release.yml`](.github/workflows/release.yml)) and published with a SHA-256 checksum. Download `parvaz-<version>-x86_64-linux.tar.gz` and `parvaz-<version>-x86_64-linux.tar.gz.sha256` from [Releases](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases/latest), then install per-user:

```sh
sudo pacman -S --needed gtk4 libadwaita
sha256sum -c parvaz-<version>-x86_64-linux.tar.gz.sha256
tar -xzf parvaz-<version>-x86_64-linux.tar.gz -C ~/.local --strip-components=1
```

Replace `<version>` with the release number (for example `0.2.0`). The archive contains `bin/parvaz`, the desktop entry, the scalable icon, `LICENSE` and this README. Make sure `~/.local/bin` is in your `PATH`, then launch **Parvaz** from your application launcher or run `parvaz`.

For USB drives, partitions and phones in the sidebar, also install the optional device stack:

```sh
sudo pacman -S --needed udisks2 gvfs gvfs-mtp gvfs-gphoto2 libmtp
```

### Build and install from source

Install the build dependencies on Arch Linux / Parch Linux, then clone, test and install per-user:

```sh
sudo pacman -S --needed rust gtk4 libadwaita pkgconf
git clone https://github.com/TheGreatAzizi/Parvaz-File-Manager.git parvaz
cd parvaz
cargo test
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
| Open terminal here | `F4` |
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

- **Desktop:** Wayland compositor — developed and tested on Hyprland
- **Runtime:** GTK 4.14+ and libadwaita 1.6+ (Arch packages: `gtk4`, `libadwaita`)
- **Build:** Rust toolchain, edition 2021 (Arch packages: `rust`, `pkgconf`)
- **Optional devices:** `udisks2`, `gvfs`, `gvfs-mtp`, `gvfs-gphoto2` and an MTP helper such as `libmtp`; mounted volumes are still listed without them

## Theming and icon

### Live theme

The interface palette is generated at runtime by `src/theme.rs` from Noctalia's generated `~/.config/gtk-4.0/noctalia.css` (falling back to `~/.config/gtk-3.0/noctalia.css` and `~/.local/state/noctalia/settings.toml`). Those files are watched, so changes made by Noctalia apply live to every open window and dark/light mode follows the palette automatically. Widgets are styled in `data/style.css` through the `@parvaz_*` tokens emitted by the theme engine. If Noctalia has not generated a palette, a built-in Material dark/light palette is used, and `GTK_THEME` is still respected.

### Icon attribution

The dove glyph in `data/parvaz.svg` is [“dove” from Font Awesome Free 6 (Solid)](https://fontawesome.com/icons/dove), © Fonticons, Inc., licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The rounded dark tile, gradient and placement are original to Parvaz and licensed with the project under GPL-3.0-or-later.

## Releasing

The [Release workflow](.github/workflows/release.yml) runs on tags matching `v*` and on manual `workflow_dispatch`. To publish a release:

1. Bump `version` in `Cargo.toml` and commit the change.
2. Push a matching tag, for example `git tag v0.2.0 && git push origin v0.2.0` — the tag must equal `v<version>`.
3. The workflow validates the desktop entry, runs the unit tests and builds the release binary inside an Arch Linux container, packages `parvaz-<version>-x86_64-linux.tar.gz` with its `.sha256`, and publishes a GitHub Release with bilingual install notes.

Running the workflow manually from the Actions tab does the same using the version currently in `Cargo.toml`, creating the tag and release for you.

## Contributing

Bug reports, feature ideas and pull requests are welcome in the [issue tracker](https://github.com/TheGreatAzizi/Parvaz-File-Manager/issues). Please run `cargo test` (and `cargo build --release`) before opening a pull request.

## License

Parvaz is free software: you can redistribute it and/or modify it under the terms of the **GNU General Public License, version 3 or (at your option) any later version** (`GPL-3.0-or-later`), as published by the Free Software Foundation. See [LICENSE](LICENSE) for the full license text.

- **Developer:** M.M.Azizi ([TheGreatAzizi](https://github.com/TheGreatAzizi))
- **Repository:** [github.com/TheGreatAzizi/Parvaz-File-Manager](https://github.com/TheGreatAzizi/Parvaz-File-Manager)
