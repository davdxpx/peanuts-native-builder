<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows or Linux PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.4

### The builder on Linux

- **One AppImage.** `PeanutsBuilder-Linux-x86_64-{builder}.AppImage` runs on a Linux PC with nothing to install and no root: the same window, devices, save backups, tasks, kits and updates as on Windows.
- **No compiler needed.** Its packer kit is made for Linux. It brings the importer and the parts Peanuts Native's own Linux builder would compile, so the PC needs no gcc, Python or .NET of its own. It is fetched once, like the Windows one, after you allowed it.
- **Your folders, the Linux way.** The data lives in `~/.local/share/PeanutsNativeBuilder`, the settings in `~/.config/PeanutsNativeBuilder`.
- **Asked once about the app menu.** At the first start the builder asks whether to go into the app menu; **Settings › App** changes the answer.
- **USB needs Android's udev rules.** Without them a plugged-in device's card says so and names the package to install.

## Download

| File | What it is |
|---|---|
| **PeanutsBuilder-Setup-{builder}.exe** | Installs for your user only, no admin rights needed, with a Start menu entry and a desktop icon. Over an older version it replaces the program and keeps your settings. |
| **PeanutsBuilder-Windows-Portable-{builder}.zip** | Nothing to install: unpack it into its own folder and start `PeanutsBuilder.exe`. |
| **PeanutsBuilder-Linux-x86_64-{builder}.AppImage** | Linux: one file, nothing to install and no root. Make it executable (its Properties, or `chmod +x`), then start it. It updates itself where it is. |

Windows 10 or 11, 64-bit, or Linux on 64-bit x86 with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and newer), X11 or Wayland. The space a game needs is shown before a build starts.

The files are not signed. If Windows says "Windows protected your PC", choose **More info**, then **Run anyway**. On Linux, a device plugged in by USB needs the udev rules for Android (`android-sdk-platform-tools-common` on Debian and Ubuntu, `android-udev` on Arch). The checksums below match the files the builder's own update checks.

## Three steps

| Drop a game | Ready to build | Building |
|---|---|---|
| ![The start](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-start.png) | ![A game recognised from its files](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-ready.png) | ![A build with its steps](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-building.png) |

1. Drop your game files on the window (or **Choose files**). Several games go into **Tasks**.
2. Check what it says about the game, then **Build**. The first build asks before it fetches the kits.
3. Copy the pack to your device, or export it. Later, find it again in **Library**.

What came before 1.4 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
