<!-- Developed by @davdxpx -->
<!-- The text of every release; the workflow fills in the builder version, the Peanuts Native version, the upstream commit and the checksums. -->
**Peanuts Native Builder {builder}**, based on **Peanuts Native {version}**. It builds Peanuts Native packs on a Windows or Linux PC. The download is the builder with adb; the packer and each game's build kit are fetched when a build needs them, after you allowed it. You bring your own `prod.keys` and your own game files.

## Download

| File | What it is |
|---|---|
| **PeanutsBuilder-Setup-{builder}.exe** | Installs for your user only, no admin rights needed, with a Start menu entry and a desktop icon. Over an older version it replaces the program and keeps your settings. |
| **PeanutsBuilder-Windows-Portable-{builder}.zip** | Nothing to install: unpack it into its own folder and start `PeanutsBuilder.exe`. |
| **PeanutsBuilder-Linux-x86_64-{builder}.AppImage** | Linux: one file, nothing to install and no root. Make it executable (its Properties, or `chmod +x`), then start it. It updates itself where it is. |

Windows 10 or 11, 64-bit, or Linux on 64-bit x86 with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and newer), X11 or Wayland. The space a game needs is shown before a build starts.

The files are not signed. If Windows says "Windows protected your PC", choose **More info**, then **Run anyway**. On Linux, a device plugged in by USB needs the udev rules for Android (`android-sdk-platform-tools-common` on Debian and Ubuntu, `android-udev` on Arch); the device's card says so when they are missing.

## New in 1.4

- **Linux.** The builder runs on a Linux PC as one AppImage, with the same window, devices, saves, tasks, kits and self-update. Its packer kit is made for Linux and brings the importer and the parts upstream's Linux builder would compile, so the PC needs no compiler, Python or .NET of its own.
- **Your folders, the Linux way.** The data lives in `~/.local/share/PeanutsNativeBuilder`, the settings in `~/.config/PeanutsNativeBuilder`. At the first start the builder asks once whether to go into the app menu; **Settings › App** changes the answer.

## New in 1.3

- **A download of 35 MB instead of 245 MB.** The builder is now one Rust program with the same window. Python, the packer and the tables of all 223 games are no longer part of it.
- **Kits, fetched when needed.** Before the first build the builder asks once, then fetches the packer kit (about 110 MB) and, for each game you build, its build kit of a few hundred KB, checked against upstream's signature. **Settings › Kits** shows what is on the PC and removes what you no longer build. With kits on the PC, building works offline, and **Import kits** takes kit files you brought.
- **Faster start.** The window is there at once: no Python to load first.
- **Coming from 1.2.** An installed builder updates itself as before, and the files of the Python builder are removed at its first start. A portable copy of 1.2 downloads the update and closes, but cannot replace its own folder: the new version waits beside it, in the folder whose name ends in `.new`. Start `PeanutsBuilder.exe` in that folder (rename the folder as you like first), or unpack this zip into a new folder, then delete the old folder. Either way, your library, devices, saves, tasks and settings stay as they are.

## New in 1.2.2

| The update a game is missing | Continue on another device |
|---|---|
| ![An update found next to the game, with Add it](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-update-found.png) | ![Continue a game where you left it on another device](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-continue.png) |

- **The update a game is missing.** Chose only the base game? The Build page names the update the game needs, finds it next to the file, in your watched folders or in the library, and adds it with one click. **Add update or DLC** adds one by hand, and **In this game** shows every file and takes one out again.
- **Continue on another device.** Played on one device and plugged in another? The builder offers to put the newer save on it, and asks which one when both changed. Nothing is put without your yes, and the device's own save is backed up first.
- **The PC link.** While a device is plugged in, the builder tells its Peanuts Native what the PC is doing for it and which games it can fetch from the PC, once the app supports it.
- **File names with the version**, such as `PeanutsBuilder-Setup-1.2.2.exe`. Release titles are just the builder's version.

## New in 1.2

| Every save backed up | When a game stops | An update you downloaded |
|---|---|---|
| ![The backups of a game from two devices](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-saves.png) | ![A game that stopped, with Make a report](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-report-stopped.png) | ![An update found in a watched folder, offered for two devices](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-watch-notice.png) |

- **Saves.** Each time a device connects, and after a game on it is closed, the saves that changed are backed up on the PC. Next to each game, **Saves** lists the backups from every device: put an earlier save back, or take one to another device. The device's own save is backed up first, and the new one is checked before it is swapped in. Backups stay on the PC; **Settings › Saves** shows their space and what is kept.
- **When a game stops.** The next time the device is plugged in, the builder fetches the game's log, and the game's row says when it stopped. **Make a report** puts the log, the device, the app and the pack into one folder, with your folder names and the device's serial number left out, for you to read and post yourself. Testers can follow the device's live log.
- **Set up a device.** Plug in a new phone or handheld and press **Set up**. The builder installs the official Peanuts Native (checked against its SHA-256), shows what to pick in the app's first start, then copies the games that fit and brings your saves. Pick **Like my Thor** to take the games you played last from another device. A save the device already has is never replaced, and an app signed with another key is left as it is, never uninstalled. **Update Peanuts Native** on a device's card updates the app in place, once no game runs and the app is not building.
- **Watched folders.** Add your Downloads folder, or any other, in **Settings › Library › Watched folders**. When an update or DLC for a game in your library lands there, the builder offers to build it and copy it to every device that has the game. A new game gets a **Build** offer. Files still downloading are left alone.

## New in 1.1

| Bring a device up to date | Builds and copies in one list |
|---|---|
| ![The plan for two devices](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-plan.png) | ![Tasks: a build, copies beside it and a device that waits](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-tasks.png) |

- **Devices.** A new **Devices** tab. Plug in a phone or a handheld, or pair it over Wi-Fi, and the builder knows it, also while it is away. For every game on it you see whether it is ready to play, has an update waiting on the PC, needs a build or could get a newer one, and what takes up space for nothing. Copies send only what changed, carry on after a pulled cable and never leave a game half copied.
- **Bring it up to date.** One button on a device, or **Bring all devices up to date**, makes a plan from what each device has: which games need a build, which only a copy, what does not fit, and how long it takes. You tick what you want and press **Start**. Each game is built once, however many devices need it, and copied to each of them.
- **Tasks.** **Up next** is now **Tasks**: builds and device work in one list. Copies run beside the build, two devices at a time. A device that is not plugged in, or whose game is running, waits its turn, and the app on it is told to look for the new games when the copies are done. Clean-ups and moves to the PC take only what you ticked, and only while it is still as it was.

## New in 1.0

| Several games in a row | Every pack you built |
|---|---|
| ![Up next: one game built, one building, two waiting](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-queue.png) | ![The library with a pack's details](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-library.png) |

- **Its own version.** The builder now has version numbers of its own. This is 1.0.0, and every release says which Peanuts Native it is based on. Every new Peanuts Native version gets a builder release of its own.
- **Several games in a row.** Drop five games, or a folder full of them, and they build one after another, overnight if need be. **Up next** shows what waits: move a game up or down, take one out, or stop them all. Each build keeps its own log, the taskbar button shows how far the list is, a card at the end says what was built, and the list is still there after a restart.
- **Library.** Every pack you build, in one place. You see which builder and which Peanuts Native made it, how big it is, and whether it is out of date because the game's profile or Peanuts Native moved on. Copy it to the phone, export it, build it again or remove it from its card. Packs you built before 1.0 are found in your save folder.
- **Storage.** **Tools › Storage** shows what the builder's imports, work folders, caches and logs take on disk, and frees it with one click. It never touches your game files or `prod.keys`, and it asks before it deletes anything.
- **Updates by itself.** From this version on, the builder looks for a new version once a day, downloads it, checks it and installs it: the setup over itself, the portable copy in its own folder. Never while a build runs. Coming from 0.1.x, install this one by hand once; **PeanutsBuilder-Setup.exe** over the old version keeps your settings.

The look of Peanuts Native, the game shown before the build and the step-by-step build from 0.1.x stay as they were.

| Drop a game | Ready to build | Building |
|---|---|---|
| ![The start](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-start.png) | ![A game recognised from its files](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-ready.png) | ![A build with its steps](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-building.png) |

## Three steps

1. Drop your game files on the window (or **Choose files**). Several games go into **Tasks**.
2. Check what it says about the game, then **Build**.
3. Copy the pack to the phone, or export it. Later, find it again in **Library**.

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
