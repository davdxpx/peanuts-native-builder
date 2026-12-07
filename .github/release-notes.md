<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit, whether the files are signed and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows or Linux PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.4.1

### The PC link on the device

With the device plugged in, a Peanuts Native app that has the PC bar and the "On your PC" shelf now sees everything the builder does for it. An app without them works as before.

- **Progress.** The PC bar shows how far a copy is, and so do the game's card on the shelf and **Get the update from the PC**.
- **When it is done.** The bar says "1 game updated" for a few seconds, and a copied game leaves the shelf at once.
- **What failed.** When the PC cannot bring a game, or a copy fails, the bar says why for half a minute.
- **A request waits for the PC.** A copy asked for on the device starts without the kit question. While the PC still waits for Start or for an answer, the app keeps saying that the PC is getting it ready, and the bar says what the PC waits for.
- **It reaches more devices.** The builder's note gets into the app's folder where adb could not write before, and also before the app has had its first command. Its time follows the device's clock, so a PC clock that is off does not hide the bar.
- **Versions players know.** An offer names the version as players know it (1.2.0), or none when the PC has no name for it.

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

What came before 1.4.1 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
