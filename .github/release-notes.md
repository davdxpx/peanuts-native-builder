<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit, whether the files are signed and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows or Linux PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.4.4

### Peanuts Native 0.2.0 "Peanut Butter"

The builder now builds with Peanuts Native 0.2.0 and sets up new devices with its app.

- **Build kits from the 0.2 line.** From 0.2.0 on, each line of Peanuts Native has its own kits release (`kits-0.2` for every 0.2.x). The builder takes the kits of the version it builds with, so new games and kit fixes for 0.2 reach it without a builder release.
- **Oodle games on the PC.** 0.2.0 keeps what a PC does with a game's Oodle or Unreal shaders beside each game. The builder reads it there, so such games are still built on the PC where they can be, and refused with the reason where they cannot.

### Ready for Peanuts Native's tidied-up folders

Peanuts Native 0.2.1 gives its files a tidier place: the packer's scripts and its build data move out of the old `peanuts/` folder. The builder now finds them in both places, so it keeps building with the packer of 0.2.0 and with every release after the move. Nothing changes for your games, packs or settings.

### Licence

From 1.4.4 the builder is released under the GNU General Public License v3.0 (GPL-3.0-only), copyright davdxpx. Releases up to 1.4.3 stay under the MIT License.

Since 1.4 the builder also runs on Linux as one AppImage, `PeanutsBuilder-Linux-x86_64-{builder}.AppImage`, with nothing to install, and it updates itself like the Windows builder.

## Download

| File | What it is |
|---|---|
| **PeanutsBuilder-Setup-{builder}.exe** | Installs for your user only, no admin rights needed, with a Start menu entry and a desktop icon. Over an older version it replaces the program and keeps your settings. |
| **PeanutsBuilder-Windows-Portable-{builder}.zip** | Nothing to install: unpack it into its own folder and start `PeanutsBuilder.exe`. |
| **PeanutsBuilder-Linux-x86_64-{builder}.AppImage** | Linux: one file, nothing to install and no root. Make it executable (its Properties, or `chmod +x`), then start it. It updates itself where it is. |

Windows 10 or 11, 64-bit, or Linux on 64-bit x86 with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and newer), X11 or Wayland. The space a game needs is shown before a build starts.

{signing} On Linux, a device plugged in by USB needs the udev rules for Android (`android-sdk-platform-tools-common` on Debian and Ubuntu, `android-udev` on Arch). The checksums below match the files the builder's own update checks.

## Three steps

| Drop a game | Ready to build | Building |
|---|---|---|
| ![The start](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-start.png) | ![A game recognised from its files](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-ready.png) | ![A build with its steps](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-building.png) |

1. Drop your game files on the window (or **Choose files**). Several games go into **Tasks**.
2. Check what it says about the game, then **Build**. The builder asks once before it fetches the kits.
3. Copy the pack to your device, or export it. Later, find it again in **Library**.

What came before 1.4.4 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
