<!-- Developed by @davdxpx -->
<!-- The text of every release. "What's new" is written fresh for each release; earlier releases keep their own text on GitHub. The workflow fills in the builder version, the Peanuts Native version, the upstream commit, whether the files are signed and the checksums. -->
**Peanuts Native Builder {builder}** builds Peanuts Native packs on a Windows PC and looks after the phones and handhelds that play them. It is based on **Peanuts Native {version}**. You bring your own `prod.keys` and your own game files.

## What's new in 1.3.1

1.3.1 is the builder rebuilt from the ground up: one Rust program instead of Python, with the same window. Everything 1.2 does is still here, with the same look: building, Tasks, Library, devices, save backups, watched folders, problem reports and setting up a new device. What changes is what you download, how fast it starts, how new games reach you, and that updates are signed.

### 35 MB instead of 245 MB

- The setup is 30 MB, the portable zip 35 MB. Until now every download carried Python, Qt for Python, .NET and the tables of all 223 games, including the many you will never build.
- The window is there as soon as you start the builder. There is no Python to load first.

### Kits: only what your games need

- The packer and each game's build kit are fetched when a build needs them. The packer takes about 110 MB, once for each Peanuts Native release. A game's build kit takes a few hundred KB.
- Nothing is fetched before you allow it. The builder asks once, on the game's card or on the Games page, and keeps your answer. **Settings › Kits** can turn it off again.
- Every game Peanuts Native has a build kit for is known before its first build: the Games page lists them all with **Get kit**, and a game you add shows which versions build.
- Every build kit is checked against Peanuts Native's own signature before it is used, the same check the app makes.
- With the kits on your PC, building works offline. **Import kits** takes kit files you brought from another PC and checks them the same way.
- **Settings › Kits** shows the packer and every build kit on this PC, with its size and what is new in it. It removes the kits of games you no longer build. Removing a kit never touches a pack you built.

### New games without waiting for a builder update

- Every Peanuts Native release gets its own packer kit, published on this repository. Before a build the builder takes the newest packer it can drive. A game that Peanuts Native supports after this release can be built without a new builder.
- If a newer packer needs a newer builder, **Settings › Kits** says so.

### Packs that match the app you have

- The packer always comes from a published Peanuts Native release ({version} to begin with, newer ones as they come out), the version players have on their devices. Until now packs were built from Peanuts Native's development line, which could be ahead of the app you have.

### Signed updates

- From 1.3.1 on, the builder takes an update only when the release's list of files is signed with the builder's own key. The key is kept on the maintainer's PC, never on GitHub, so someone who gets into the GitHub account or a release still cannot send code to your builder.
- The same signature covers the list of packer kits and the Peanuts Native app the builder installs when it sets up a new device. A list that is not signed is not used, and the builder says why.

### Updates that finish

- Portable copies now update themselves: the new version takes the old folder's place and starts. In 1.2 the portable update downloaded the new version but never put it in place.
- A portable copy that keeps its data inside its own folder is never swapped, so the data cannot go with the old folder. The builder says so instead, and you unpack the new version into a new folder.

### Coming from 1.2

- **Installed with the setup:** 1.2.2 updates itself to 1.3.1 as usual. Your library, devices, save backups, tasks, watched folders and settings stay as they are. The Python files of the old version are removed at the first start.
- **Your devices** keep the Peanuts Native app you chose for each. When that app is missing on a device, the builder asks which one to use instead of switching by itself, and it touches no other app before you answer.
- **Portable copy of 1.2:** its update downloads 1.3.1 and closes, but cannot put it in place. The new version waits next to the old folder, in a folder whose name ends in `.new`. Start `PeanutsBuilder.exe` there (rename the folder first if you like), or unpack the zip below into a new folder. Then delete the old folder. Your data is kept apart from both folders and stays as it is.

## Download

| File | What it is |
|---|---|
| **PeanutsBuilder-Setup-{builder}.exe** | Installs for your user only, no admin rights needed, with a Start menu entry and a desktop icon. Over an older version it replaces the program and keeps your settings. |
| **PeanutsBuilder-Windows-Portable-{builder}.zip** | Nothing to install: unpack it into its own folder and start `PeanutsBuilder.exe`. |

Windows 10 or 11, 64-bit. The space a game needs is shown before a build starts.

{signing} The checksums below match the files the builder's own update checks.

## Three steps

| Drop a game | Ready to build | Building |
|---|---|---|
| ![The start](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-start.png) | ![A game recognised from its files](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-ready.png) | ![A build with its steps](https://raw.githubusercontent.com/davdxpx/peanuts-native-builder/main/docs/builder-building.png) |

1. Drop your game files on the window (or **Choose files**). Several games go into **Tasks**.
2. Check what it says about the game, then **Build**. The builder asks once before it fetches the kits.
3. Copy the pack to your device, or export it. Later, find it again in **Library**.

What came before 1.3 is in the notes of the [earlier releases](https://github.com/davdxpx/peanuts-native-builder/releases).

Built from [igawa6/peanuts-native@{sha}](https://github.com/igawa6/peanuts-native/commit/{sha}), the Peanuts Native {version} release.

SHA-256:

```text
{sums}
```
