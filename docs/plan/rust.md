<!-- Developed by @davdxpx -->
# 1.3: a small builder in Rust, with kits

**What the user gains:** the download shrinks from about 245 MB to about 35 MB. The builder starts at once, and it fetches only what the games you build need: the packer once, then each game's build kit when you build that game. Everything 1.2 does stays: the look, the devices, the saves, the tasks, the reports and the watched folders.

Part of 1.3, as several pull requests in the order below. The app needs nothing new.

## Where the 245 MB go today

| Part | Zip | What it is for |
|---|---|---|
| `upstream/dm/games` | 85 MB | the tables of all 223 games, whether you have them or not |
| Python, its DLLs and libraries | about 90 MB | the window (Qt for Python, 42 MB) and the upstream packer, which is Python |
| .NET | 35 MB | the upstream shader translator |
| the rest | about 35 MB | `adb`, the importer, the upstream tools |

The window stays the Qt Quick window of 1.2 (`gui/qml`), driven by a Rust program instead of Python, so Python and Qt for Python leave the download and only the Qt libraries and QML modules the window uses stay. The game tables come as build kits. The packer and the shader translator stay what upstream ships, but they come as one kit that is fetched once, so they are no longer part of the download.

## What 1.3 downloads

| File | Size | What it holds |
|---|---|---|
| `PeanutsBuilder-Windows-Portable-<version>.zip` | 35 MB | the program (12 MB), the Qt runtime and the QML modules of its window, adb, the importer, the Visual C++ runtime (87 MB unpacked) |
| `PeanutsBuilder-Setup-<version>.exe` | 30 MB | the same, as a setup |
| `packer-<upstream commit>.zip` | 108 MB, once | the packer kit: Python, .NET, upstream's tools, no game tables |

Measured on Windows with Qt 6.10.1.

## What is downloaded

- **The builder:** one Rust program, the Qt runtime of its window (deployed with `windeployqt`, only the QML modules `gui/qml` imports), adb and the importer, `PeanutsBuilder-Setup-<version>.exe` or `PeanutsBuilder-Windows-Portable-<version>.zip`, about 35 MB. It reads game files, lists devices, keeps the library, saves and tasks, and talks to devices on its own.
- **The packer kit:** Python, .NET, the importer and upstream's tools and scripts without the games' tables (`games/` or `dm/games/`). A builder release names the one it starts from in `release.json` (`packer`), built from the Peanuts Native release the builder is based on, the one its build kits are signed for. Each Peanuts Native release also gets its packer kit on this repository's `packer` release, listed in `packers.json`. Before a build the builder takes the newest one it can drive whose build kits are signed, so new games arrive without a builder update ([../specs/versioning.md](../specs/versioning.md#new-games-without-a-builder-update)). The download is about 110 MB, once for each Peanuts Native release you build with.
- **The kit's `native/` folder** (`.github/scripts/native_passes.sh`) holds upstream's two slow passes compiled from C and, on Windows, the shader check as a library. Upstream compiles the passes on the computer itself and runs them in Python where there is no compiler. The builder names the files to the packer (`tool_env`: `DMSH_VK_SPVN`, `DM_REWRITE_NATIVE`, `SPIRV_VAL`); a kit without the folder builds as before, and the packs are the same.
- **Build kits:** the per-game tables, exactly as Peanuts Native's app gets them (`peanuts-docs/development/BUILD-KITS.md` upstream). They come from the signed kits release of `igawa6/peanuts-native` for the app's line (`kits` for 0.1.x, `kits-0.2` for 0.2.x), a few hundred KB each. A kit is taken only when its SHA-256 is the one a manifest names whose signature checks out with the key in `kits/signing-key.pub` (`peanuts/kits/` before 0.2.1). It is put where the packer reads the game's tables (`games/<title ID>/` in the B layout, `dm/games/<title ID>/` before it), before the build of that game.

## Asking first

- **Nothing is fetched before the user allows it.** The first build asks: "The packer (110 MB) and this game's build kit (300 KB) are fetched from GitHub. Allow kit downloads?" The answer is kept, and Settings › Kits can turn it off again.
- **The list of games comes first.** Whether a game builds, its versions and the Games page come from the signed game index of the kits release (`kits-index-<version>.tsv`), the rows Peanuts Native's app reads, not from the packer kit, which is not there before the first build. Until the index is on the PC, a game's card says whether it builds is not known yet and offers **Allow kit downloads**, and the Games page asks right there. Once allowed, the index comes at once; the packer and a game's kit come when it is built, or with **Get kit** on the Games page. **Update profiles** refreshes the index and brings the kits on this PC up to the newest; the PC keeps one kit per game.
- **Everything is shown in one place.** Settings › Kits shows the packer and every build kit on this PC, their size, what's new in each (the kit notes upstream), and **Remove** for kits of games you no longer build. Removing never touches a pack you built.
- **Offline works.** With kits already on the PC, building needs no network. **Import kits** takes kit files you picked, checked against a signed manifest the same way.

## The program

A Cargo workspace at the repository root replaces the Python in `gui/`; the QML in `gui/qml` stays. Each crate does one job, and the window crate is the only one that knows Qt:

| Crate | Job |
|---|---|
| `base` | data folder, versions, settings, the library, the task list, storage |
| `adb` | the adb server's protocol and the app's control interface, never the adb program |
| `devices` | the hub, inventory, copies, saves, problem reports, set up, the PC link |
| `kits` | the packer kit and the build kits: fetch, check, place, remove |
| `build` | reading game files with the importer, builds through the packer kit, watched folders |
| `app` | the program: it loads the Qt Quick window of `gui/qml` through cxx-qt and gives it the objects 1.2's Python gave it, so the look, `Look.qml` and the motion stay as they are |

## Nothing is lost on the way

- **Same data.** The Rust builder reads everything 1.2 keeps in `core.data_dir()` as it is: `devices.json`, `devices/<serial>/`, `queue.json`, the library, `saves/`, `watched.json` and the settings. Coming from 1.2, the first start is like any other.
- **The update comes by itself.** 1.2.1 already takes the version in the file names. Its self-update installs the Rust setup over the Python one, or swaps the portable folder. At its first start the builder removes the Python files of the old version (`env`, `gui`, `upstream` in the program folder), never anything the user made ([../specs/self-update.md](../specs/self-update.md)).
- **Same behaviour.** Every spec in [../specs](../specs) and this folder still holds. The Rust crates carry the tests the Python builder had.

## Order of landing

1. **Foundation:** the workspace, `base`, the data folder read as 1.2 writes it, CI building and testing the Rust program, and the release workflow writing the new file names.
2. Then four changes side by side, each with its tests:
   - `adb` with `devices`;
   - `kits`;
   - `build`;
   - `app`.
3. **The switch:** the release that ships the Rust builder, the packer kit and the move from 1.2. The Python files of `gui/` and their tests leave the repository with it; `gui/qml` stays.

## Not in 1.3

- New features: they come after the switch.
- Linux: the same crates build for Linux, and its packaging follows 1.3 ([linux.md](linux.md)).
