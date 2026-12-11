<!-- Developed by @davdxpx -->
<h1 align="center">Peanuts Native Builder</h1>

<p align="center">
  Builds <a href="https://github.com/igawa6/peanuts-native">Peanuts Native</a> packs on a Windows or Linux PC and looks after the Android devices that play them.
</p>

<p align="center">
  <a href="https://github.com/davdxpx/peanuts-native-builder/releases/latest"><img alt="latest release" src="https://img.shields.io/github/v/release/davdxpx/peanuts-native-builder?label=release&color=brightgreen"></a>
  <a href="https://github.com/davdxpx/peanuts-native-builder/releases"><img alt="downloads" src="https://img.shields.io/github/downloads/davdxpx/peanuts-native-builder/total"></a>
  <a href="LICENSE"><img alt="license" src="https://img.shields.io/github/license/davdxpx/peanuts-native-builder?color=blue"></a>
  <img alt="platform" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64%20%7C%20Linux%20x86__64-0078D6">
</p>

<p align="center">
  <img src="docs/builder-tasks.png" alt="Tasks: a game building, its copies to an AYN Thor and a Pixel 8 waiting beside it" width="760">
</p>

A PC builds a game much faster than a phone. Drop your game on the window, build it, and the builder copies it to
every device that should have it, keeps their saves backed up and tells you when a game stopped.

## Download

Get the newest version from the **[latest release](https://github.com/davdxpx/peanuts-native-builder/releases/latest)**.
Take the file for your PC:

| File | Take it if |
|---|---|
| **Setup** (`.exe`) | You want it installed on Windows. It installs for your user only, no admin rights needed, with a Start menu entry and a desktop icon, and keeps itself up to date. |
| **Portable** (`.zip`) | You want nothing installed on Windows. Unpack it into a folder anywhere, also on a USB stick, and start `PeanutsBuilder.exe`. It updates itself in that folder. |
| **AppImage** (`.AppImage`) | You use Linux. Make the file executable (its Properties, or `chmod +x`) and start it: nothing to install, no root. It updates itself where it is, and asks once whether to go into the app menu. |

- **Windows 10 or 11, 64-bit, or Linux on 64-bit x86** with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and
  newer), X11 or Wayland. The download is small: the builder, its window and adb. Before the first build it
  asks to fetch the packer kit (the packer, the shader translator, Python and .NET) once, and each game's build kit
  when you build that game. **Settings › Kits** shows them and removes the ones you no longer need.
- **The files are not signed.** If Windows says "Windows protected your PC", choose **More info**, then **Run anyway**.
- **USB on Linux** needs the udev rules for Android: `android-sdk-platform-tools-common` on Debian and Ubuntu,
  `android-udev` on Arch. Without them the device's card says so. On Linux the builder keeps its data in
  `~/.local/share/PeanutsNativeBuilder` and its settings in `~/.config/PeanutsNativeBuilder`.
- **Bring your own `prod.keys` and game dumps.** The builder contains no keys, firmware or game files and never
  downloads any. It only builds games you dumped from your own console.

## What it does

### Build

<img src="docs/builder-ready.png" alt="A game recognised from its files, ready to build" width="560">

- **Drop a game.** Drop `.nsp`, `.xci`, `.nsz`, `.xcz` or `.nup` files, or a dump folder, on the window.
- **See it before you build.** Its picture, version and DLC, whether that version is supported and whether there is
  enough space.
- **The update it is missing.** When a version is not supported, the Build page names the update it needs and
  finds it next to the game, in your watched folders or in the library. **Add update or DLC** adds it by hand.
- **Several in a row.** Drop five games, or a folder of them, and they build one after another in **Tasks**. The list
  is still there after a restart.
- **Library.** Every pack you built, with what made it and whether it is out of date. Copy, export or build it again
  from its card.

### Devices

<img src="docs/builder-plan.png" alt="Bring all devices up to date: what to build and copy for an AYN Thor and a Pixel 8" width="560">

- **Know every device.** Plug in a phone or a handheld, or pair it over Wi-Fi. For each game on it you see whether it
  is ready, has an update waiting or needs a build, also while the device is away.
- **Bring it up to date.** One button plans what to build and copy, what fits and how long it takes. Each game is
  built once and copied to every device that needs it.
- **Copies that resume.** Only what changed is sent, a pulled cable is no problem, and no game is left half copied.
- **On the device.** While a device is plugged in, its Peanuts Native can show what the PC is doing for it and
  fetch games from the PC with one tap, once the app supports it.

### Saves and setup

<img src="docs/builder-saves.png" alt="The save backups of a game from an AYN Thor and a Pixel 8" width="560">

- **Backups.** Each time a device connects, and after a game on it is closed, the saves that changed are backed up on
  the PC.
- **Restore.** Put an earlier save back, or take one to another device. The device's own save is backed up first.
- **Continue on another device.** Played on the Thor, now the Pixel is plugged in? The builder offers to put the
  newer save on it, and asks which one when both changed.
- **Set up a new device.** Plug it in and press **Set up**: it installs the official Peanuts Native, then copies the
  games that fit and your saves. **Like my Thor** takes the games you played last on another device.

### When something goes wrong

<img src="docs/builder-report-stopped.png" alt="A game that stopped on an AYN Thor, with Make a report" width="560">

- **Problem report.** When a game stopped, the builder fetches its log the next time the device is plugged in.
  **Make a report** puts the log, the device, the app and the pack in one folder, with your folder names and the
  serial number left out.
- **Live log.** Follow what Peanuts Native and its game write on the device, as it comes.

### Watched folders

<img src="docs/builder-watch-notice.png" alt="An update found in a watched folder, offered for an AYN Thor and a Pixel 8" width="560">

Add your Downloads folder, or any other. When an update or DLC for a game in your library lands there, the builder
offers to build it and copy it to every device that has the game. A new game gets a **Build** offer.

## How it works

The PC is the workshop: game files, `prod.keys`, built packs and save backups live there, and building happens there.
A device is the console: it keeps only the games it plays, their packs and their saves.

- The builder talks only to the adb server and to the app's own control interface. It starts an adb server only when
  none runs, and never stops one.
- It never deletes anything on a device without asking first, naming the files and their size.
- It never uninstalls the app, and it does nothing on a device while a game runs there.

## Development

The builder is a Rust program with a Qt Quick window ([docs/plan/rust.md](docs/plan/rust.md)). The Cargo workspace is
at the repository root, one crate per job in `crates/`:

| Path | What it is |
|---|---|
| `crates/base` | The data folder, the versions, the settings and the files the builder keeps. |
| `crates/adb` | The adb server's protocol and the app's control interface. |
| `crates/devices` | Devices, copies, saves, problem reports, set up and the PC link. |
| `crates/kits` | The packer kit and the build kits. |
| `crates/build` | Reading game files, builds through the packer kit, watched folders. |
| `crates/app` | The program: it drives the window in `gui/qml` through cxx-qt. |
| `gui/qml/` | What the window draws. `Look.qml` has the colours, type and motion. |
| `tests/` | The tests of the release scripts in `.github/scripts`. |
| `installer/` | The Windows setup (Inno Setup) and the Linux AppImage's menu entry. |

With Rust stable ([rustup](https://rustup.rs)) and Qt 6 (with `qmake` on the PATH) installed, on Windows or Linux (there
also `libgl1-mesa-dev`, `libxkbcommon-dev` and `libfontconfig1-dev` on Debian and Ubuntu):

```sh
cargo build
cargo test
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
```

The tests of `base` and `devices` read files the 1.2 Python builder wrote, kept in their `tests/fixtures/`.

## Roadmap

What is planned is in [docs/plan](docs/plan/README.md).

## Privacy

The builder sends nothing about you, your PC or your games anywhere. It connects to:

- **GitHub**, to look for a new builder version, at most once a day when it starts (**Settings › Updates › Look for
  updates on start** turns that off) and when you press **Look for updates**; to download an update you chose to
  install; to fetch the packer and the games' build kits, only after you allowed kit downloads (**Settings › Kits**);
  and to download the official Peanuts Native app when you set up a device. These are plain downloads: no account and
  nothing of yours is sent.
- **Your devices**, through adb on this PC.

A problem report is written into a folder on your PC for you to read; the builder never sends it.

## Code signing policy

The builder's own release files are to be signed through [SignPath Foundation](https://signpath.org)'s free code signing
for open source projects, once the project is accepted. Until then they are not signed. Signed releases say:
free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **What is signed:** `PeanutsBuilder.exe`, the setup and the setup's uninstaller, built from this repository by GitHub
  Actions on GitHub-hosted runners ([build-windows.yml](.github/workflows/build-windows.yml)). Files of other projects
  that come with the builder (Qt, adb, the Visual C++ runtime, Peanuts Native's importer) are not signed by this project.
- **Committers and reviewers:** [davdxpx](https://github.com/davdxpx). Changes from anyone else come as pull requests
  and are reviewed before they are merged.
- **Approvers:** [davdxpx](https://github.com/davdxpx) approves every signing request.
- The data the builder updates itself from (`release.json`, `packers.json`) carries a signature of the project's own,
  made on the maintainer's PC and checked by the builder ([docs/specs/signing.md](docs/specs/signing.md)).

## Credits and licence

- The window is made with [Qt](https://www.qt.io) 6, licensed under the LGPL-3.0, and driven from Rust with
  [CXX-Qt](https://github.com/KDAB/cxx-qt).
- The icons and the peanut come from [Peanuts Native](https://github.com/igawa6/peanuts-native).
- Copyright (C) 2026 davdxpx. The builder is released under the [GNU General Public License v3.0](LICENSE) (GPL-3.0-only).
  Releases up to 1.4.3 were published under the MIT License. The parts first written by Alliance-Sky keep their MIT
  notice ([NOTICE](NOTICE)).

Not affiliated with Nintendo.
