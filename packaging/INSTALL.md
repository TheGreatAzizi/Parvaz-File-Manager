# Installing Parvaz

Parvaz is a **Linux-only** GTK 4 + libadwaita application. The **Inter** (Latin)
and **Vazirmatn** (Persian) interface fonts are built into the binary, so no
font package is required.

## Prebuilt packages

Every tagged GitHub Release publishes x86_64 Linux packages, each with a
`.sha256` checksum:

| Package | Target |
| --- | --- |
| `parvaz-<version>-x86_64-linux.tar.gz` | Arch Linux / Parch (extract to `~/.local`) |
| `parvaz_<version>_amd64.deb` | Debian 13 / Ubuntu 24.04 or newer |
| `parvaz-<version>-1.x86_64.rpm` | Current Fedora |
| `Parvaz-<version>-x86_64.AppImage` | Recent distributions (glibc 2.39+) |

### Arch Linux / Parch (tarball)

```sh
sudo pacman -S --needed gtk4 libadwaita
sha256sum -c parvaz-<version>-x86_64-linux.tar.gz.sha256
tar -xzf parvaz-<version>-x86_64-linux.tar.gz -C ~/.local --strip-components=1
```

Make sure `~/.local/bin` is in `PATH`. The archive includes the binary, desktop
entry, scalable icon, `LICENSE`, both READMEs and the font licenses.

### Debian / Ubuntu (24.04 or newer)

```sh
sha256sum -c parvaz_<version>_amd64.deb.sha256
sudo apt install ./parvaz_<version>_amd64.deb
```

The package needs glibc 2.39+, GTK 4.14+ and libadwaita 1.5+ (installable on
Ubuntu 24.04+ and Debian 13+). It depends on `libgtk-4-1`, `libadwaita-1-0`,
`libfontconfig1` and `libc6`.

### Fedora (current release)

```sh
sha256sum -c parvaz-<version>-1.x86_64.rpm.sha256
sudo dnf install ./parvaz-<version>-1.x86_64.rpm
```

The RPM is built against the current Fedora release's GTK 4 and libadwaita and
requires `gtk4`, `libadwaita` and `fontconfig`. Older Fedora releases may have
older libraries and are not guaranteed.

### AppImage (recent distributions)

```sh
sha256sum -c Parvaz-<version>-x86_64.AppImage.sha256
chmod +x Parvaz-<version>-x86_64.AppImage
./Parvaz-<version>-x86_64.AppImage
```

The AppImage bundles GTK 4, libadwaita and most libraries, but not glibc, so
the system needs **glibc 2.39 or newer**: Ubuntu 24.04+, Debian 13+, Fedora 40+,
and current Arch / openSUSE Tumbleweed. Ubuntu 22.04 (glibc 2.35) does **not**
run it. If FUSE is not available, run it with `APPIMAGE_EXTRACT_AND_RUN=1`.

### Optional helpers

- Devices and LUKS: `udisks2`, plus `gvfs` with its UDisks2 backend.
- Network shares: `gvfs` with SMB/SFTP/FTP/WebDAV backends (`gvfs-smb`, on
  Debian/Ubuntu `gvfs-backends`).
- Phones: `gvfs-mtp`, `gvfs-gphoto2` and an MTP helper such as `libmtp`.
- Local network discovery: `avahi-daemon` and `avahi-utils` (`avahi-browse`).
- Previews: `poppler-utils` (`pdftoppm`) for PDFs and `ffmpeg` for videos.
- Archives: Python 3.

### Building packages locally

Build the `.deb` on Debian/Ubuntu with `packaging/build-deb.sh`, the RPM on
Fedora with `packaging/build-rpm.sh`, and the AppImage on Ubuntu 24.04 (or a
distribution with the same GTK 4 / glibc baseline) with
`packaging/build-appimage.sh`. Each script writes its output to `dist/` with a
`.sha256` file.

## Build from source

Debian / Ubuntu (24.04 or newer):

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libfontconfig1-dev
./install.sh
```

Fedora (current release):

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

---

<div dir="rtl">

# نصب پرواز

پرواز برنامه‌ای **فقط برای لینوکس** است و با GTK 4 و libadwaita ساخته شده.
فونت‌های رابط **Inter** (لاتین) و **وزیرمتن** (فارسی) داخل خود برنامه قرار
دارند؛ پس نیازی به نصب بستهٔ فونت نیست.

## بسته‌های آماده

هر نسخهٔ برچسب‌خورده در GitHub Releases بسته‌های x86_64 لینوکس را همراه با
چکیدهٔ `.sha256` منتشر می‌کند:

- `parvaz-<version>-x86_64-linux.tar.gz` — آرچ لینوکس / پارچ (استخراج در `~/.local`)
- `parvaz_<version>_amd64.deb` — دبیان ۱۳ / اوبونتو ۲۴٫۰۴ یا جدیدتر
- `parvaz-<version>-1.x86_64.rpm` — فدورای جاری
- `Parvaz-<version>-x86_64.AppImage` — توزیع‌های جدید (glibc 2.39 به بالا)

### آرچ لینوکس / پارچ (بستهٔ tar.gz)

```sh
sudo pacman -S --needed gtk4 libadwaita
sha256sum -c parvaz-<version>-x86_64-linux.tar.gz.sha256
tar -xzf parvaz-<version>-x86_64-linux.tar.gz -C ~/.local --strip-components=1
```

مطمئن شوید `~/.local/bin` در `PATH` قرار دارد. بسته شامل برنامه، مدخل میزکار،
شمایل مقیاس‌پذیر، `LICENSE`، هر دو راهنمای README و پروانه‌های فونت است.

### دبیان / اوبونتو (۲۴٫۰۴ یا جدیدتر)

```sh
sha256sum -c parvaz_<version>_amd64.deb.sha256
sudo apt install ./parvaz_<version>_amd64.deb
```

این بسته به glibc 2.39+، GTK 4.14+ و libadwaita 1.5+ نیاز دارد (روی اوبونتو
۲۴٫۰۴ به بالا و دبیان ۱۳ به بالا نصب می‌شود) و به `libgtk-4-1`،
`libadwaita-1-0`، `libfontconfig1` و `libc6` وابسته است.

### فدورا (نسخهٔ جاری)

```sh
sha256sum -c parvaz-<version>-1.x86_64.rpm.sha256
sudo dnf install ./parvaz-<version>-1.x86_64.rpm
```

بستهٔ RPM روی فدورای جاری و در برابر GTK 4 و libadwaita همان نسخه ساخته شده و
به `gtk4`، `libadwaita` و `fontconfig` نیاز دارد. نسخه‌های قدیمی‌تر فدورا ممکن
است کتابخانه‌های قدیمی‌تری داشته باشند و تضمینی برایشان نیست.

### AppImage (توزیع‌های جدید)

```sh
sha256sum -c Parvaz-<version>-x86_64.AppImage.sha256
chmod +x Parvaz-<version>-x86_64.AppImage
./Parvaz-<version>-x86_64.AppImage
```

AppImage کتابخانه‌های GTK 4، libadwaita و بیشتر وابستگی‌ها را همراه دارد ولی
glibc را نه؛ پس سیستم به **glibc 2.39 یا جدیدتر** نیاز دارد: اوبونتو ۲۴٫۰۴ به
بالا، دبیان ۱۳ به بالا، فدورا ۴۰ به بالا و آرچ یا openSUSE Tumbleweed فعلی.
اوبونتو ۲۲٫۰۴ (glibc 2.35) آن را اجرا **نمی‌کند**. اگر FUSE در دسترس نیست، با
`APPIMAGE_EXTRACT_AND_RUN=1` اجرا کنید.

### ابزارهای اختیاری

- افزارها و LUKS: `udisks2` و `gvfs` با پشتوانهٔ UDisks2.
- اشتراک‌های شبکه: `gvfs` با پشتوانه‌های SMB/SFTP/FTP/WebDAV (`gvfs-smb` و در
  دبیان/اوبونتو `gvfs-backends`).
- گوشی‌ها: `gvfs-mtp`، `gvfs-gphoto2` و کتابخانهٔ پشتیبان MTP مانند `libmtp`.
- کشف شبکهٔ محلی: `avahi-daemon` و `avahi-utils` (`avahi-browse`).
- پیش‌نمایش: `poppler-utils` (`pdftoppm`) برای PDF و `ffmpeg` برای ویدیو.
- بایگانی: پایتون ۳.

### ساخت محلی بسته‌ها

ساخت `.deb` روی دبیان/اوبونتو با `packaging/build-deb.sh`، ساخت `.rpm` روی
فدورا با `packaging/build-rpm.sh` و ساخت AppImage روی اوبونتو ۲۴٫۰۴ (یا
توزیعی با همان حداقل GTK 4 و glibc) با `packaging/build-appimage.sh` انجام
می‌شود. هر سه خروجی را همراه با پروندهٔ `.sha256` در `dist/` می‌نویسند.

## ساخت از کد

دبیان / اوبونتو (۲۴٫۰۴ یا جدیدتر):

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libfontconfig1-dev
./install.sh
```

فدورا (نسخهٔ جاری):

```sh
sudo dnf install gcc pkgconf-pkg-config gtk4-devel libadwaita-devel fontconfig-devel
./install.sh
```

آرچ لینوکس / پارچ:

```sh
sudo pacman -S --needed base-devel rust gtk4 libadwaita fontconfig pkgconf
./install.sh
```

`install.sh` بدون دسترسی ریشه در `~/.local` نصب می‌کند.

</div>
