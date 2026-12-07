<!-- Developed by @davdxpx -->
# Self-update

**What the user gains:** the builder notices a new version by itself, downloads it, checks it and installs it. No trip to the releases page, no unpacking by hand.

`base::update` does it; `Updates` is what the window shows and starts.

## Looking for a new version

- On start, at most once a day, and with **Look for updates** in Settings › Updates. Settings › Updates also has a switch **Look for updates on start** (on by default) and shows the version and when it last looked.
- It reads `release.json` of the latest release (see [versioning.md](versioning.md)) from `https://github.com/davdxpx/peanuts-native-builder/releases/latest/download/release.json`, and `release.json.sig` beside it. Nothing else is sent; no other host is asked.
- From the first release after 1.3.0, `release.json` is taken only when it is signed with the builder's update key ([signing.md](signing.md)); an unsigned file, or one whose signature does not check out, changes nothing, and **Look for updates** says so.
- `release.json` comes from the network: check every field (versions `MAJOR.MINOR.PATCH`, the two known file names only, SHA-256 as 64 hex characters) and ignore a file that does not pass.
- Newer means a higher builder version. No network, a timeout (10 s) or a broken file: nothing is shown at start; the button in Settings says what went wrong in words.

## Showing it

- A quiet notice on the Build page: "Builder 1.0.1 is ready, based on Peanuts Native 0.1.12", with **Update** and **What's new** (opens the release page). It can be put away for this version.
- While a build or the queue runs, **Update** reads "Update when the builds are done" and waits for them.

## Updating

- Installed copy (`unins000.exe` next to `PeanutsBuilder.exe`): download `PeanutsBuilder-Setup-<version>.exe` (up to 1.2.1 `PeanutsBuilder-Setup.exe`) into `update/` in the data folder (`base::data_dir()`), check its SHA-256 against `release.json`, start it with `/SILENT /SUPPRESSMSGBOXES /NORESTART`, close the window. The installer starts the builder again when it is done (an `[Run]` entry for silent installs).
- Portable copy: download the zip, check it, unpack it next to the program folder, then a small helper (`crates/base/src/update_swap.ps1`, written into `update/` and started with a hidden console of its own, since PowerShell started without any console runs nothing) first moves to the folder beside the program folder, since it starts in the program folder and Windows renames no folder a process works in, then waits for the builder to close, swaps the old folder for the new one (the old one kept as `<folder>.old` until the new one starts) and starts the new builder. Settings live outside the program folder and stay. A portable copy whose data folder sits inside its own folder is not swapped, since its data would go with the old folder: the notice says so and to unpack the new version into a new folder, and nothing is downloaded.
- Linux AppImage (`APPIMAGE` names the running file): download `PeanutsBuilder-Linux-x86_64-<version>.AppImage` from `release.json` › `linux` into `update/`, check it, write it beside the running file as `<name>.new`, make it executable and rename it over the AppImage, then start it once this builder has closed ([../plan/linux.md](../plan/linux.md)). A folder that cannot be written changes nothing. A Linux copy not started from its AppImage says to download the new version by hand.
- Download progress in the notice (MB of MB), with **Cancel**. A download is resumed when possible and is deleted after the update or when it fails its check.
- A failed check or a failed start changes nothing: the old builder keeps running and says what happened.

## After an update

At its start the builder tidies up (`base::update::tidy`):

- the old portable folder `<folder>.old` the swap left;
- the downloads in `update/` of versions not newer than its own;
- coming from 1.2, the Python builder's own folders in the program folder: `env` (Python, with Qt for Python), `gui` and `upstream`, each only when it holds the file only 1.2 put there (`python.exe`, `peanuts_gui_win.py`, `.builder_upstream.json`) and only when the program folder has a `VERSION`, so a copy run from source is left alone. The setup removes the same folders when it installs over 1.2.

The data folder is never touched, also when it sits inside the program folder (the installed copy's `data`). The packer the builder fetched lives in the data folder (`packer/`), not in the program folder.

## From 1.2 to 1.3

1.2.2's self-update takes 1.3 as any other release: `release.json` names the two files with the version, and the new `packer` entry is not one it checks. The setup has the same `AppId` and installs over 1.2. A portable 1.2 downloads the zip, unpacks it beside its folder as `<folder>.new` and closes, but its helper never runs: 1.2 starts it without any console, and PowerShell then exits at once. Nothing is swapped and 1.2 does not start again (checked with 1.2.2 on Windows 11). A portable copy of 1.2 moves to 1.3 by starting the builder in `<folder>.new`, or by unpacking the zip into a new folder.

## Done when

- Tests cover: version comparison; a release.json that fails each check; the installed and the portable path chosen right; a download whose hash does not match is thrown away; no update starts while a build runs. Tests use a local test server or a stand-in for the download, never the real installer, and never replace a real program folder.
- Pictures for the pull request: the notice, the download in progress, Settings › Updates.
