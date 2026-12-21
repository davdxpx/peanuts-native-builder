<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit, whether the files are signed and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows or Linux PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.4.7

### Reliability fixes for ADB transfers and the Library

- **Copying games larger than 4 GiB works properly.** The builder now uses 64-bit ADB sync (`LST2` and `LIS2`) when the device offers it, gives slow SD cards more time to finish writing a large file, and records the device's actual file time so copying again does not re-hash an unchanged `.nup`.
- **Portable builds let go of their folder on exit.** When the builder started the bundled `adb` server itself, closing the window stops it cleanly so the unpacked folder can be deleted right away. Any `adb` server that was already running before the builder opened is left alone, and reconnecting after a server restart refreshes cached device state.
- **Library actions and disk size.** Copy to the phone, Export, and Show in folder now open the pack folder shown in the Library instead of an empty path. Size on disk shows the pack and the game file separately (for example `35 MB pack, 5.8 GB game`), while Remove still shows only the pack folder size that gets deleted. Ongoing Library copies can now be stopped, and closing the window asks before cutting off a running Library copy or export.

Builder 1.5.0 will follow alongside Peanuts Native 0.3.0.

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

What came before 1.4.7 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
