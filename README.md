# Parvaz · پرواز

**A fast, modern, keyboard-first file manager for Wayland desktops — built with Rust, GTK 4 and libadwaita.**

**پرواز** یک پرونده‌گردان (فایل‌منیجر) مدرن، تندرو و صفحه‌کلیدمحور برای میزکارهای وایلند است که با Rust، GTK 4 و libadwaita ساخته شده است.

---

## English

### Features

- **Tabs** — `Ctrl+T` for a new tab, `Ctrl+W` to close, `Ctrl+Shift+T` to reopen, `Ctrl+Tab` / `Ctrl+Shift+Tab` to cycle, `Ctrl+Return` to open the selection in a new tab.
- **Navigation** — clickable breadcrumb path, `Ctrl+L` location entry (supports paths, `~/…`, `file://` URIs, and `..`), back/forward/up history (`Alt+Left` / `Alt+Right` / `Alt+Up`), `Alt+Home` for your home folder, sidebar with common places, pinned folders, devices, and Trash.
- **Devices, partitions and phones** — the sidebar lists USB flash drives, external and internal hard drives, every filesystem partition (including partitions GIO hides), and MTP/PTP phones as soon as you plug them in. Unmounted volumes are shown dimmed with an accent icon: click one to mount it and jump straight into its files; right-click for **Mount**, **Unmount** or **Open**. Phones and removable media are mounted through GIO/GVfs (gvfs-mtp, gvfs-gphoto2, gvfs-udisks2), partitions through UDisks2. Hot-plug events and mount changes appear live.
- **Views** — detailed list view and icon grid view (`Ctrl+1` / `Ctrl+2`) with small/medium/large grid icons; sortable columns (Name, Size, Type, Modified) by clicking headers, with optional folders-first ordering; hidden files toggle (`Ctrl+H`); live preview pane (`F3`) for text, images, and file info.
- **Preferences window** (`Ctrl+,`) — a full settings page with General, Views, Appearance and Files & Tools pages: theme source (follow Noctalia / built-in dark / built-in light), language, default view, show hidden files, folders-first sorting, single-click activation, confirm before moving to Trash, restore previous session tabs, preview pane, grid icon size, recursive-search default, custom terminal command, pinned-folder management, shortcuts and About. Everything applies live and is saved to `~/.config/parvaz/settings.ini`; the language preference takes effect on the next start.
- **Pinned folders & Properties** — right-click any folder and choose *Pin to Sidebar* to keep it in a Pinned section (manage them in Preferences or unpin from the same menu). *Properties* (`Alt+Return`) shows type, location, permissions, modification time, link target, and — for folders — recursive size and item counts calculated in the background.
- **Search** — `Ctrl+F` filters the current folder instantly, with an optional recursive search through subfolders; simply start typing while the file list is focused to begin filtering. Matching is case-insensitive and understands Persian text (ی/ي، ک/ك، diacritics, ZWNJ, Persian/Arabic digits).
- **File operations** — new folder (`Ctrl+Shift+N`), new file (`Ctrl+Alt+N`), rename preserving the extension (`F2`), copy/cut/paste (`Ctrl+C` / `Ctrl+X` / `Ctrl+V`), duplicate (`Ctrl+Shift+D`), copy path (`Ctrl+Shift+C`), Move to Trash (`Delete`), permanent delete with confirmation (`Shift+Delete`), restore from Trash, and Empty Trash.
  - Copy/move conflicts show a dialog with **Skip Existing** / **Replace** / **Cancel**.
  - Long operations run in the background with a progress window and a Cancel button.
  - The clipboard understands the GNOME/KDE format (`copy`/`cut` followed by `file://` URIs), so files copied in Nautilus, Dolphin or Parvaz can be pasted into each other.
- **Context menus** — right-click any row or the empty area; fully navigable with the keyboard (`Up`/`Down`/`Return`/`Escape`).
- **Terminal** — `F4` or *Open Terminal Here* opens a terminal in the current folder. It auto-detects kitty, alacritty, foot, wezterm, konsole, gnome-terminal or xterm; set a custom command in Preferences (use `{dir}` where the folder path should go) or override with `PARVAZ_TERMINAL`.
- **Bilingual UI, English & Persian** — Persian mode uses a fully mirrored right-to-left layout (sidebar, preview pane, table columns, menus and dialogs). Force a language with `PARVAZ_LANG=en` or `PARVAZ_LANG=fa`; otherwise the system locale decides (e.g. `LANG=fa_IR.UTF-8` selects Persian).
- **Remembers your workspace** — view mode, hidden files, preview pane, sort column/direction, folders-first, sidebar visibility, window size, last folder, pinned folders and (optionally) all open session tabs are saved in `~/.config/parvaz/settings.ini`.
- **Live Noctalia / Material You theme** — Parvaz reads Noctalia's generated GTK palette and derives its own surfaces, selection containers and borders from it. When Noctalia changes wallpaper or colors, Parvaz restyles live (dark or light) without a restart. Without Noctalia, a built-in Material palette is used.
- **Help** — `F1` shows the keyboard shortcut reference; *About Parvaz* is in the main menu.

### Keyboard shortcuts

| Action | Shortcut |
| --- | --- |
| New tab / close / reopen | `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Location entry | `Ctrl+L` |
| Search / filter | `Ctrl+F` |
| Show hidden files | `Ctrl+H` |
| Toggle preview pane | `F3` |
| List view / icon view | `Ctrl+1` / `Ctrl+2` |
| Toggle sidebar | `F9` |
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

### Prebuilt releases

Every release is built and tested on Arch Linux by GitHub Actions (`.github/workflows/release.yml`) and published on the [Releases](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases) page with a SHA-256 checksum. To install the latest binary tarball per-user:

```sh
sudo pacman -S --needed gtk4 libadwaita
tar -xzf parvaz-<version>-x86_64-linux.tar.gz -C ~/.local --strip-components=1
```

Make sure `~/.local/bin` is in your `PATH`, then launch **Parvaz** from your application launcher or run `parvaz`.

**Cutting a new release:** bump `version` in `Cargo.toml`, commit, then push a matching tag — for example `git tag v0.2.0 && git push origin v0.2.0` — or run the **Release** workflow manually from the Actions tab (it reads the version from `Cargo.toml` and creates the tag and release for you).

### Build from source

On Arch Linux install the prerequisites, then build:

```sh
sudo pacman -S --needed rust gtk4 libadwaita pkgconf
git clone https://github.com/TheGreatAzizi/Parvaz-File-Manager.git parvaz && cd parvaz
cargo build --release
./target/release/parvaz
```

Run the unit tests with `cargo test`.

### Install

```sh
./install.sh
```

This builds a release binary and installs (per-user, no root needed):

- `~/.local/bin/parvaz`
- `~/.local/share/applications/ir.parvaz.Parvaz.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/parvaz.svg`

Set `PREFIX=/some/prefix` to install elsewhere. After installation, *Parvaz* appears in your application launcher, or run `parvaz` from a terminal. If `~/.local/bin` is not in your `PATH`, add it (e.g. `export PATH="$HOME/.local/bin:$PATH"` in your shell profile).

### Environment variables

| Variable | Purpose |
| --- | --- |
| `PARVAZ_LANG=fa` / `en` | Force the interface language (overrides the locale) |
| `PARVAZ_TERMINAL=command` | Command used for *Open Terminal Here* (started in the target folder), e.g. `PARVAZ_TERMINAL=kitty` |
| `PARVAZ_DEBUG_ACTIONS=1` | Developer aid: log activated actions to stderr |

### Requirements

- Wayland (developed on Hyprland); GTK 4.14+ and libadwaita 1.6+
- Rust toolchain (edition 2021) for building
- For devices and phones (recommended): `udisks2`, `gvfs`, `gvfs-mtp`, `gvfs-gphoto2` and an MTP helper such as `libmtp`; Parvaz still lists mounted volumes without them

### Theme & icon

- **Theme** — the interface palette is generated at runtime by `src/theme.rs` from Noctalia's generated `~/.config/gtk-4.0/noctalia.css` (falling back to `~/.config/gtk-3.0/noctalia.css` and `~/.local/state/noctalia/settings.toml`). Palette files are watched, so changes from Noctalia apply live to every open window; dark/light mode follows the palette automatically. All widgets are styled in `data/style.css` through the derived `@parvaz_*` tokens. If Noctalia has not generated a palette, a built-in Material dark/light palette is used and `GTK_THEME` is still respected.
- **Icon** — the dove glyph in `data/parvaz.svg` is [“dove” from Font Awesome Free 6 (Solid)](https://fontawesome.com/icons/dove), © Fonticons, Inc., licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The rounded dark tile, gradient and placement are original to Parvaz.

### License

Parvaz is free software: you can redistribute it and/or modify it under the terms of the **GNU General Public License, version 3 or (at your option) any later version** (`GPL-3.0-or-later`), as published by the Free Software Foundation. See [LICENSE](LICENSE) for the full license text.

- **Developer:** M.M.Azizi ([TheGreatAzizi](https://github.com/TheGreatAzizi))
- **Repository:** [github.com/TheGreatAzizi/Parvaz-File-Manager](https://github.com/TheGreatAzizi/Parvaz-File-Manager)

---

## فارسی

### ویژگی‌ها

- **زبانه‌ها** — `Ctrl+T` زبانهٔ تازه، `Ctrl+W` بستن، `Ctrl+Shift+T` بازگرداندن زبانهٔ بسته‌شده، `Ctrl+Tab` / `Ctrl+Shift+Tab` جابه‌جایی میان زبانه‌ها و `Ctrl+Return` باز کردن پوشه در زبانهٔ تازه.
- **پیمایش** — مسیر راهنمای کلیک‌پذیر، کادر ورود نشانی با `Ctrl+L` (پشتیبانی از مسیر، `~/…`، نشانی‌های `file://` و `..`)، تاریخچهٔ بازگشت/پیش‌روی/پوشهٔ بالاتر (`Alt+Left` / `Alt+Right` / `Alt+Up`)، `Alt+Home` برای پوشهٔ خانه، کناربرگ با جای‌های پرکاربرد، پوشه‌های سنجاق‌شده، افزارها و زباله‌دان.
- **افزارها، پارتیشن‌ها و گوشی‌ها** — کناربرگ فلش‌مموری‌ها، هاردهای اکسترنال و اینترنال، همهٔ پارتیشن‌های دارای فایل‌سیستم (حتی پارتیشن‌هایی که GIO پنهان می‌کند) و گوشی‌های MTP/PTP را به‌محض اتصال نشان می‌دهد. افزارهای متصل‌نشده کم‌رنگ با نشان ویژه دیده می‌شوند: با کلیک روی آن‌ها سوار (mount) شده و بی‌درنگ محتویاتشان باز می‌شود؛ با کلیک راست می‌توانید **اتصال**، **قطع اتصال** یا **باز کردن** را برگزینید. گوشی‌ها و حافظه‌های جداشدنی از راه GIO/GVfs (مانند gvfs-mtp، gvfs-gphoto2 و gvfs-udisks2) و پارتیشن‌ها از راه UDisks2 سوار می‌شوند و رویدادهای اتصال/جداشدن و تغییر وضعیت سوار شدن بی‌درنگ به‌روز می‌شوند.
- **نماها** — نمای فهرست با ستون‌های جزئی و نمای شمایلی (`Ctrl+1` / `Ctrl+2`) با اندازه‌های کوچک/متوسط/بزرگ برای شمایل‌ها؛ مرتب‌سازی با کلیک روی سرستون‌ها (نام، اندازه، گونه، تغییر) با امکان «پوشه‌ها همیشه اول»؛ نمایش/پنهان‌سازی پرونده‌های پنهان (`Ctrl+H`)؛ پیش‌نمایش زنده (`F3`) برای متن، تصویر و اطلاعات پرونده.
- **پنجرهٔ تنظیمات** (`Ctrl+,`) — صفحهٔ کامل تنظیمات با بخش‌های عمومی، نماها، ظاهر و پرونده‌ها و ابزارها: منبع پوسته (پیروی از Noctalia / تیرهٔ درون‌ساخت / روشنِ درون‌ساخت)، زبان، نمای پیش‌فرض، نمایش پرونده‌های پنهان، اول بودن پوشه‌ها، باز کردن با یک کلیک، تأیید پیش از انتقال به زباله‌دان، بازگرداندن زبانه‌های نشست پیشین، قاب پیش‌نمایش، اندازهٔ شمایل‌ها، جستجوی زیرپوشه‌ها به‌صورت پیش‌فرض، فرمان پایانهٔ دلخواه، مدیریت پوشه‌های سنجاق‌شده، میان‌برها و درباره. همهٔ گزینه‌ها بی‌درنگ اعمال و در `~/.config/parvaz/settings.ini` ذخیره می‌شوند؛ تغییر زبان با اجرای بعدی برنامه فعال می‌شود.
- **پوشه‌های سنجاق‌شده و ویژگی‌ها** — روی هر پوشه کلیک راست کنید و «سنجاق به کناربرگ» را برگزینید تا در بخش «سنجاق‌شده» بماند (مدیریت از تنظیمات یا حذف از همان فهرست). «ویژگی‌ها» (`Alt+Return`) گونه، مکان، مجوزها، زمان تغییر، هدف پیوند و برای پوشه‌ها اندازه و شمارش بازگشتی اقلام را در پس‌زمینه نشان می‌دهد.
- **جستجو** — `Ctrl+F` برای پالایش بی‌درنگ پوشهٔ جاری و گزینهٔ جستجوی بازگشتی در زیرپوشه‌ها؛ تایپ مستقیم در فهرست نیز جستجو را آغاز می‌کند. جستجو به بزرگی/کوچکی حروف حساس نیست و متن فارسی را می‌فهمد (ی/ي، ک/ك، اعراب، نیم‌فاصله و رقم‌های فارسی/عربی).
- **کارهای پرونده‌ای** — ساخت پوشه (`Ctrl+Shift+N`)، ساخت پرونده (`Ctrl+Alt+N`)، تغییر نام با حفظ پسوند (`F2`)، رونوشت/برش/چسباندن (`Ctrl+C` / `Ctrl+X` / `Ctrl+V`)، تکثیر (`Ctrl+Shift+D`)، رونوشت مسیر (`Ctrl+Shift+C`)، انتقال به زباله‌دان (`Delete`)، حذف همیشگی با تأیید (`Shift+Delete`)، بازگردانی از زباله‌دان و خالی کردن زباله‌دان.
  - در صورت هم‌نامی هنگام رونوشت/انتقال، گفت‌وگویی با گزینه‌های **نادیده گرفتن موجود** / **جایگزینی** / **لغو** نمایش داده می‌شود.
  - کارهای طولانی در پس‌زمینه با پنجرهٔ پیشرفت و دکمهٔ لغو انجام می‌شوند.
  - تخته‌شیر بریده‌های GNOME/KDE (سطر `copy`/`cut` و سپس نشانی‌های `file://`) را می‌شناسد؛ پرونده‌های رونوشت‌شده در Parvaz، Nautilus یا Dolphin را می‌توان در یکدیگر چسباند.
- **فهرست‌های زمینه** — با کلیک راست روی هر سطر یا فضای خالی؛ کاملاً با صفحه‌کلید (`Up`/`Down`/`Return`/`Escape`) قابل استفاده‌اند.
- **پایانه** — `F4` یا گزینهٔ «باز کردن پایانه در اینجا» پایانه را در پوشهٔ جاری باز می‌کند. برنامه‌های kitty، alacritty، foot، wezterm، konsole، gnome-terminal و xterm خودکار شناسایی می‌شوند؛ می‌توانید فرمان دلخواه را در تنظیمات بنویسید (برای مسیر پوشه از `{dir}` بهره بگیرید) یا با `PARVAZ_TERMINAL` آن را تعیین کنید.
- **رابط دوزبانه با چیدمان راست‌به‌چپ** — در حالت فارسی کناربرگ، پیش‌نمایش، ستون‌های جدول، فهرست‌ها و گفت‌وگوها کاملاً آینه‌ای می‌شوند. برای انتخاب زبان `PARVAZ_LANG=fa` یا `PARVAZ_LANG=en` را تنظیم کنید؛ در غیر این صورت زبان از محیط سیستم (مثلاً `LANG=fa_IR.UTF-8`) گرفته می‌شود.
- **ذخیرهٔ تنظیمات** — نما، نمایش پرونده‌های پنهان، پیش‌نمایش، ستون و جهت مرتب‌سازی، اول بودن پوشه‌ها، نمایش کناربرگ، اندازهٔ پنجره، آخرین پوشه، پوشه‌های سنجاق‌شده و (در صورت انتخاب) همهٔ زبانه‌های نشست در `~/.config/parvaz/settings.ini` نگه داشته می‌شوند.
- **پوستهٔ زندهٔ Noctalia / Material You** — پرواز پوستهٔ GTK تولیدشدهٔ Noctalia را می‌خواند و رنگ سطح‌ها، زمینهٔ گزینش و حاشیه‌های خود را از آن می‌سازد. با تغییر پس‌زمینه یا رنگ‌ها در Noctalia، پوستهٔ پرواز بی‌درنگ و بدون نیاز به اجرای دوباره، میان حالت روشن و تیره هم‌گام می‌شود. بدون Noctalia از پوستهٔ درون‌ساخت Material استفاده می‌شود.
- **راهنما** — `F1` پنجرهٔ کلیدهای میان‌بر و «دربارهٔ پرواز» در فهرست اصلی برنامه است.

### میان‌برهای صفحه‌کلید

| کار | میان‌بر |
| --- | --- |
| زبانهٔ تازه / بستن / بازگرداندن | `Ctrl+T` / `Ctrl+W` / `Ctrl+Shift+T` |
| زبانهٔ بعدی / پیشین | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| ورود نشانی | `Ctrl+L` |
| جستجو / پالایش | `Ctrl+F` |
| نمایش پرونده‌های پنهان | `Ctrl+H` |
| پیش‌نمایش | `F3` |
| نمای فهرست / شمایلی | `Ctrl+1` / `Ctrl+2` |
| نمایش/پنهان‌سازی کناربرگ | `F9` |
| نوسازی | `F5` |
| تنظیمات | `Ctrl+,` |
| بازگشت / پیش‌روی / پوشهٔ بالاتر / خانه | `Alt+Left` / `Alt+Right` / `Alt+Up` / `Alt+Home` |
| باز کردن / باز کردن پوشه در زبانهٔ تازه | `Return` / `Ctrl+Return` |
| باز کردن پایانه | `F4` |
| پوشهٔ تازه / پروندهٔ تازه | `Ctrl+Shift+N` / `Ctrl+Alt+N` |
| تغییر نام | `F2` |
| ویژگی‌ها | `Alt+Return` |
| رونوشت / برش / چسباندن | `Ctrl+C` / `Ctrl+X` / `Ctrl+V` |
| تکثیر / رونوشت مسیر | `Ctrl+Shift+D` / `Ctrl+Shift+C` |
| انتقال به زباله‌دان / حذف همیشگی | `Delete` / `Shift+Delete` |
| گزینش همه | `Ctrl+A` |
| راهنمای میان‌برها / خروج | `F1` / `Ctrl+Q` |

### نسخه‌های آماده (Releases)

هر نسخه توسط GitHub Actions روی آرچ لینوکس ساخته و آزموده می‌شود (`.github/workflows/release.yml`) و همراه با چکیدهٔ SHA-256 در صفحهٔ [Releases](https://github.com/TheGreatAzizi/Parvaz-File-Manager/releases) منتشر می‌شود. برای نصب بستهٔ دودویی آخرین نسخه به‌صورت کاربری:

```sh
sudo pacman -S --needed gtk4 libadwaita
tar -xzf parvaz-<version>-x86_64-linux.tar.gz -C ~/.local --strip-components=1
```

مطمئن شوید `~/.local/bin` در `PATH` شما قرار دارد، سپس **پرواز** را از فهرست برنامه‌ها اجرا کنید یا در پایانه `parvaz` را بزنید.

**انتشار نسخهٔ تازه:** مقدار `version` را در `Cargo.toml` بالا ببرید، کامیت کنید و برچسب متناظر را push کنید — مثلاً `git tag v0.2.0 && git push origin v0.2.0` — یا از زبانهٔ Actions گردش‌کار **Release** را دستی اجرا کنید (نسخه را از `Cargo.toml` می‌خواند و برچسب و انتشار را خودش می‌سازد).

### ساخت از کد

روی آرچ لینوکس پیش‌نیازها را نصب و سپس بسازید:

```sh
sudo pacman -S --needed rust gtk4 libadwaita pkgconf
git clone https://github.com/TheGreatAzizi/Parvaz-File-Manager.git parvaz && cd parvaz
cargo build --release
./target/release/parvaz
```

آزمون‌های واحد با `cargo test` اجرا می‌شوند.

### نصب

```sh
./install.sh
```

این اسکریپت نسخهٔ انتشار را می‌سازد و بدون نیاز به دسترسی ریشه نصب می‌کند:

- `~/.local/bin/parvaz`
- `~/.local/share/applications/ir.parvaz.Parvaz.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/parvaz.svg`

با تنظیم `PREFIX` می‌توانید جای نصب را تغییر دهید. پس از نصب، «پرواز» در فهرست برنامه‌ها ظاهر می‌شود یا می‌توانید از پایانه `parvaz` را اجرا کنید. اگر `~/.local/bin` در `PATH` شما نیست، آن را به پروفایل پوسته بیفزایید.

### متغیرهای محیطی

| متغیر | کاربرد |
| --- | --- |
| `PARVAZ_LANG=fa` یا `en` | تعیین اجباری زبان رابط (بر locale اولویت دارد) |
| `PARVAZ_TERMINAL=command` | فرمانی که برای «باز کردن پایانه در اینجا» اجرا می‌شود (در پوشهٔ مقصد)، مثلاً `PARVAZ_TERMINAL=kitty` |
| `PARVAZ_DEBUG_ACTIONS=1` | ابزار توسعه‌دهنده: ثبت Actionهای فعال‌شده روی stderr |

### پیش‌نیازها

- وایلند (توسعه و آزمون روی Hyprland)؛ GTK 4.14+ و libadwaita 1.6+
- زنجیرهٔ ابزار Rust (ویرایش ۲۰۲۱) برای ساخت
- برای افزارها و گوشی‌ها (پیشنهادی): `udisks2`، `gvfs`، `gvfs-mtp`، `gvfs-gphoto2` و کتابخانهٔ پشتیبان MTP مانند `libmtp`؛ بدون آن‌ها هم افزارهای سوارشده نمایش داده می‌شوند

### پوسته و نشان

- **پوسته** — پوستهٔ رنگ رابط در زمان اجرا توسط `src/theme.rs` از پروندهٔ `~/.config/gtk-4.0/noctalia.css` (و در نبود آن `~/.config/gtk-3.0/noctalia.css` و `~/.local/state/noctalia/settings.toml`) ساخته می‌شود. پرونده‌های پوسته پایش می‌شوند تا تغییرات Noctalia بی‌درنگ روی همهٔ پنجره‌ها اعمال شوند و حالت روشن/تیره به‌طور خودکار از پوسته پیروی کند. همهٔ ابزارها در `data/style.css` از نشانه‌های `@parvaz_*` بهره می‌گیرند. اگر Noctalia پوسته‌ای نساخته باشد، پوستهٔ درون‌ساخت Material (تیره/روشن) به کار می‌رود و `GTK_THEME` نیز محترم می‌ماند.
- **نشان** — نقش کبوتر در `data/parvaz.svg` برگرفته از [«dove» در Font Awesome Free 6 (Solid)](https://fontawesome.com/icons/dove)، © Fonticons, Inc. و زیر پروانهٔ [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) است. زمینهٔ تیرهٔ گردگوشه، رنگ‌آمیزی و چیدمان از خود پرواز است.

### پروانه

پرواز نرم‌افزار آزاد است؛ می‌توانید آن را تحت شرایط **پروانهٔ عمومی همگانی گنو، نسخهٔ ۳ یا (به انتخاب خود) هر نسخهٔ بالاتر** (`GPL-3.0-or-later`) که بنیاد نرم‌افزار آزاد منتشر کرده است، بازتوزیع و/یا تغییر دهید. متن کامل پروانه در [LICENSE](LICENSE) موجود است.

- **توسعه‌دهنده:** M.M.Azizi ([TheGreatAzizi](https://github.com/TheGreatAzizi))
- **مخزن پروژه:** [github.com/TheGreatAzizi/Parvaz-File-Manager](https://github.com/TheGreatAzizi/Parvaz-File-Manager)
