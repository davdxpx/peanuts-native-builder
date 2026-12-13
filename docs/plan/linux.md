<!-- Developed by @davdxpx -->
# Linux: the builder as an AppImage

**What the user gains:** the builder runs on a Linux PC. One file, `PeanutsBuilder-Linux-x86_64-<version>.AppImage`, needs no install and no root, and brings the same window, the devices, the saves, the tasks, the kits and the self-update the Windows builder has. Builds run upstream's own packer from a packer kit made for Linux, so the PC needs no compiler, no Python and no .NET of its own.

One pull request, after 1.3. The app needs nothing new.

## Which PCs

- **64-bit x86 (x86_64) with glibc 2.35 or newer:** Ubuntu 22.04, Debian 12, Fedora 36, Linux Mint 21 and newer, and rolling releases such as Arch. The AppImage is built on Ubuntu 22.04, the oldest of these, so its program and libraries ask for nothing newer than that system has.
- **X11 and Wayland.** The AppImage carries Qt's platform plugins for both, and Qt takes the one of the session.
- **Checked in WSLg** (Ubuntu 24.04 on Windows 11): the AppImage starts with its own FUSE runtime, draws its window and asks about the app menu; Qt took xcb there because that session's Wayland socket was not reachable. Through the adb server running on Windows it found an AYN Thor and only read it. In CI it also starts under Xvfb and on a bare Ubuntu 22.04 with nothing of Qt installed.
- **arm64 is not built yet.** The crates and upstream's packer build for it (upstream's Oodle worker has arm64 code), but every release would need a second AppImage and a second packer kit. It follows the same steps on GitHub's arm64 runners once someone asks for it.

## The download

| File | Size | What it holds |
|---|---|---|
| `PeanutsBuilder-Linux-x86_64-<version>.AppImage` | 51 MB | the program, the Qt runtime and the QML modules of its window, adb, the importer |
| `packer-<upstream commit>-linux-x86_64.zip` | 132 MB, once | the packer kit for Linux: Python, .NET, upstream's tools, no game tables |

Measured in CI with Qt 6.10.1 and Peanuts Native 0.1.11. The program alone is 15 MB, the unpacked AppImage 159 MB.

One AppImage and no tar.gz. An AppImage runs on most systems without installing anything, without root and without the system's Qt, and self-update swaps one file. A folder is still at hand: `--appimage-extract` unpacks the same files, and a system without FUSE starts the AppImage with `--appimage-extract-and-run`.

Start it like any program: make it executable (the file's Properties, or `chmod +x`), then open it.

## What is in the AppImage

- **The program**, built from the same crates as on Windows.
- **Qt 6.10 with the QML modules `gui/qml` imports**, put beside it by linuxdeploy and its Qt plugin, with the xcb and Wayland platform plugins. The system's Qt is not used: the window needs Qt 6.9 or newer, and Ubuntu 24.04 and Debian 12 ship Qt 6.4.
- **adb** from Google's platform tools for Linux.
- **The importer** (`nximport_cli`), built on the same system as the program. The builder reads game files with it, as on Windows.
- `VERSION` and `release.json` beside the program, as on Windows.

## Where the files are

| | Windows | Linux |
|---|---|---|
| Data folder (`base::data_dir()`) | `%LOCALAPPDATA%\PeanutsNativeBuilder\data` | `$XDG_DATA_HOME/PeanutsNativeBuilder`, else `~/.local/share/PeanutsNativeBuilder` |
| Settings | `%USERPROFILE%\.peanuts_builder_win.json` | `$XDG_CONFIG_HOME/PeanutsNativeBuilder/settings.json`, else `~/.config/PeanutsNativeBuilder/settings.json` |
| `prod.keys` when none is chosen | `%USERPROFILE%\.switch\prod.keys` | `~/.switch/prod.keys` |
| Menu entry | the setup's Start menu entry | `~/.local/share/applications/io.github.davdxpx.PeanutsNativeBuilder.desktop` |

- Before this change `base::data_dir()` falls back to `~/PeanutsNativeBuilder/data` on Linux, a folder in plain sight in the home folder, and the settings to `~/.peanuts_builder_win.json`. Both follow the XDG base directories now. No Linux builder was released before, so nothing moves.
- An `XDG_*` variable that is empty or not an absolute path is ignored, as the XDG specification says. `PEANUTS_BUILDER_DATA` still moves the data folder.
- Inside the data folder everything has the names and the shape it has on Windows: library, devices, tasks, saves, reports, kits, packer kits, update downloads.

## The window

- The same QML and the same look. Segoe UI and Cascadia Mono are Windows fonts: on Linux the window uses the desktop's sans-serif and monospace fonts.
- **Theme: System** follows the desktop's light or dark setting, which Qt reads from the desktop portal. **Motion: System** follows GNOME's animation setting (`org.gnome.desktop.interface enable-animations`) where the desktop keeps it; elsewhere the peanuts move. The settings say "Follows the desktop" instead of "Follows Windows".
- The window manager draws the title bar. Windows 11 alone takes the window's colours for it.
- Folders and links open with the desktop's own apps. File and folder pickers are Qt's.

## Devices and adb

- **The same rule as on Windows:** the builder talks to the adb server that runs already. It starts the adb it brings only when none runs, and it never stops one. Without its own (run from source), it takes `adb` from `PATH`.
- **USB needs a udev rule.** Linux lets a program open a USB device only when a udev rule allows it. Without one adb lists the device as `no permissions`, and the device's card says "Add the udev rules for Android, then plug it in again"; its details name the packages. The rules come with the distribution: `android-sdk-platform-tools-common` on Debian and Ubuntu, `android-udev` on Arch. The builder installs nothing itself, since that needs root.
- Wi-Fi pairing, inventory, copies, saves, set up and the PC link work as on Windows.

## The packer kit for Linux

- **The same packer, built for Linux:** `packer-<upstream commit>-linux-x86_64.zip` holds
  - Python 3.14 with the packages of upstream's `packer/environment.yml` (`android/environment.yml` before the B layout) for linux-64, and .NET 10 in `env/lib/dotnet`, where upstream's builder looks for it;
  - the importer built for Linux, in `tools/`;
  - `_nxyaz0` and `_nxaes` compiled for the kit's Python, in `upstream/.build/pymod` (`upstream/peanuts/.build/pymod` for a Peanuts Native from before the restructure day of 0.2.1);
  - the Oodle worker `unoodle` in `upstream/.build/ooz` (`peanuts/.build/ooz` before it), with its GPL source in `upstream/third_party/ooz` (`upstream/dm/third_party/ooz` before the B layout);
  - upstream's tools and scripts without the games' tables (`games/` or `dm/games/`), as in the Windows kit.

  What the packer never runs stays out: the environment's headers, pip, the terminal database and the shared `libpython`, which the statically linked `python3.14` does not load. The kit's checks run on what remains.

  Upstream's builder compiles the importer, the two modules and the Oodle worker itself when they are missing. In the kit they are ready and newer than their sources, so a Linux PC builds without gcc, cmake or Python's headers.
- **Checked on a PC in WSL** (Ubuntu 24.04, x86_64): Tomodachi Life with its update 1.0.4, built from its `.nsp` files with the Linux packer kit and the game's signed build kit. Import 414 s (a 6.2 GB `.nup` of 66,347 files, `verify` ok), pack 516 s (14,469 shaders in 16,723 SPIR-V modules, each one valid), a pack of 208 MiB.
- **Links and modes stay.** The kit keeps the environment's symbolic links as links and every file's mode, so its programs run once it is unpacked.
- **Games with Oodle shaders.** The Windows builder leaves them to the device ("Its shaders are packed in a way only the device can read"). On Linux it does not stop them: upstream's builder decodes their shaders with the kit's `unoodle` for the games whose `pc_build.tsv` says `decode oodle` and refuses the others. This is upstream's code; no such game was built with the Linux builder yet.
- **One list per system, each signed.** Windows' kits stay in `packers.json`, which 1.3.0 reads. Linux kits are listed in `packers-linux-x86_64.json` on the same `packer` release, with the same entry shape and the same `format`, and signed the same way: `packers-linux-x86_64.json.sig` beside it, with the builder's update keys ([../specs/signing.md](../specs/signing.md)). The Linux builder takes its list only when that signature checks out. 1.3.0 takes every entry of `packers.json` it can drive, so a Linux entry there would reach Windows builders.
- `packer-kit.yml` builds both kits for each new Peanuts Native release, each on its own system, and keeps each in an artifact of its own (`packer-kit-<version>`, `packer-kit-linux-<version>`). `publish_packer.py <run id>` on the owner's PC handles each system on its own: it checks that system's kit, adds it to its list, signs the list, and uploads the kit, then the list with its signature, only once all of that passed. A kit refused for one system, or a list that is not signed, never stops the other system's kit; the run names what it skipped and why. A kit its list names already, the same file, is done, so a run again after an upload broke off finishes the other system. A list that lacks the release gets its kit on the next run, so the first run after this change also makes the Linux kit of the newest release.

## release.json and self-update

- `release.json` keeps every key it has. A new key `linux` names the Linux files:

  ```json
  "linux": {
    "files": { "PeanutsBuilder-Linux-x86_64-1.4.0.AppImage": "<sha256>" },
    "packer": { "name": "packer-1a2b3c4d-linux-x86_64.zip", "sha256": "<sha256>", "size": 115000000 }
  }
  ```

  The Windows builders, 1.2's Python one too, read `files` and `packer` and leave `linux` alone. The Linux builder reads only `linux`: its `files` must name exactly the AppImage of that version. A release without a `linux` key has nothing for Linux and is not offered. `release.json.sig` signs the whole file, so it covers the Linux files too, and the Linux builder takes a release only when that signature checks out, as the Windows builder does ([../specs/signing.md](../specs/signing.md)).
- The `release.json` beside the program in the AppImage has the same shape as the Windows one, with `packer` naming the Linux kit. It is the floor the Linux builder starts from, and the release carries that kit too.
- **Self-update, started as an AppImage:** once a day, never while a build runs, as on Windows. The builder downloads the new AppImage into `update/` in the data folder and checks its SHA-256. It writes it beside the running file as `<name>.new`, makes it executable and renames it over the AppImage. The running builder keeps its old file open until it closes; once it has closed, the new one starts. The file keeps its name and its place, so menu entries, shortcuts and scripts that start it keep working; the window shows the new version.
- When the AppImage's folder cannot be written (for example `/opt` without root), the update stops before anything changed and says so.
- **Not started as an AppImage** (unpacked with `--appimage-extract`): the builder tells about a new release, and **Update** says to download it from the release page.

## The menu entry and the icon

- The AppImage carries `io.github.davdxpx.PeanutsNativeBuilder.desktop` and the peanut icon (`gui/qml/art/icon.svg`), so AppImage managers such as Gear Lever and AppImageLauncher show both.
- **Asked once.** At the first start as an AppImage the Build page asks: "Add Peanuts Native Builder to the app menu?" with **Add** and **Not now**, and the answer is kept. Like the Windows portable zip, the AppImage puts nothing in the menu without that yes.
- **Add** writes `~/.local/share/applications/io.github.davdxpx.PeanutsNativeBuilder.desktop` and `~/.local/share/icons/hicolor/scalable/apps/io.github.davdxpx.PeanutsNativeBuilder.svg`. The entry's `Exec` and `TryExec` name the AppImage where it is. While the answer is yes, a start from another place puts that place in the entry, so a moved AppImage keeps its entry; once the AppImage is deleted, `TryExec` hides it.
- **Settings › App › In the app menu** adds the entry or removes it, the icon with it.
- When another menu entry starts this AppImage already (an AppImage manager made it), the builder neither asks nor shows the row, and writes nothing.
- The window's app id is the entry's name, so Wayland desktops show the peanut in the dock and the window switcher once the entry is there.

## What stays the same

- Every spec in [../specs](../specs) and this folder, and the rules in [README.md](README.md#rules-for-every-change): the look, the words, every window size, work off the window's thread, never losing the user's data, asking before deleting anything on a device.
- Kits as in [rust.md](rust.md): nothing is fetched before the user allows it, build kits come from upstream's signed kits release of the app's line, Settings › Kits shows and removes them, Import kits works offline.
- Problem reports leave out the PC's folder names: on Linux the home folder `/home/<name>` too.

## How it is built and released

- **CI** builds the AppImage and the Linux packer kit on Ubuntu 22.04 in a job `build-linux`, beside `build-windows`. It checks the kit as the Windows kit is checked (the packer's own self-checks, the importer, the two modules, the Oodle worker), then starts the AppImage under Xvfb and keeps a screenshot. The Rust tests run on Windows and Linux as before.
- **The release artifact** `release-<version>` gains the AppImage and the Linux packer kit. `release.json` gains `linux`, the release notes a Linux row with the AppImage's SHA-256, and `publish_release.py` checks the Linux files against `release.json` like the Windows ones, and that `packers-linux-x86_64.json` is signed, before it signs `release.json` and publishes them.
- **A Windows release never waits on Linux CI.** The release files are made from both builds. When the Linux build fails, a run started by hand with the input `windows_only` still makes them, from the Windows files alone, and its summary says so; the release then has no `linux` key, and Linux builders see no update. Without that input a failed Linux build gives no release files.

## Not in this change

- arm64 (see above).
- Flatpak, Snap and packages for distributions: the AppImage runs on all of them.
- macOS: the Peanuts Native repository has its own launchers for building on a Mac.
