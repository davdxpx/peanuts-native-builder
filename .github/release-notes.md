<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit, whether the files are signed and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows or Linux PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.4.8

This builder goes with Peanuts Native 0.2.3 and its new build kits from [peanuts-kits](https://github.com/davdxpx/peanuts-kits).

### Games: build kits with their versions

- **Every version of a game's build kit**, what changed in it and who made it. You can go back to an earlier one, and builds stay on it until you update.
- **Downloads you can follow.** They run one after another, with a bar for each and for all of them. Stop works, and when one fails you see why and can try again.
- **How far a game was tried on your device.** Test reports from players say whether a game was tested, played, only started or does not run, by GPU and driver. **All tests** lists them by game version.
- **Games that only build on the device** say so in the list.

### Devices: your sessions

- **The sessions you played**, with the frame rate over time, 1% low, stutters, power, energy and heat.
- **The session card**, the same one as in the app, to save or copy as a picture.
- **Report how it runs** fills in a test report from a session. You look at it and send it yourself.

### Library and builds

- **A pack knows its build kit.** A new kit shows on the pack, and you can build all of them again at once. Peanuts Native 0.2.3 reads it too: it asks for another build only when the device has a newer or a different kit for the game.
- **Collections** build every game in them, each with its own pack.
- **Bring it up to date without asking** works again.
- **Builds are faster on Windows**, most of all for games with many shaders. The packs are the same.
- **The taskbar shows how far a build is**, the PC stays awake while something runs, and packers you no longer need are removed.

### Fixed

- Files with ™, é, ü or Japanese in their name can be read ([#88](https://github.com/davdxpx/peanuts-native-builder/issues/88)). Before, the builder blamed `prod.keys`.
- A `.nup` without the title ID in its name builds. The builder reads it from the file.
- A DLC that cannot be read is named. Before, it was missing from the pack without a word.
- **Build and copy** copies. Before, it always ended with "the build failed".
- A task that waits for a game to close goes on by itself.
- The builder's update no longer gives up on a slow connection.
- A missing ticket, a damaged compressed file and a kit that does not fit are explained in words.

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

What came before 1.4.8 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
