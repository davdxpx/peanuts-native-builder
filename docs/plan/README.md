<!-- Developed by @davdxpx -->
# The PC that looks after your devices: plan after 1.0

After 1.0 the builder does more than build packs on a PC. It looks after every device that plays Peanuts Native. When you plug in a phone or a handheld, the PC sees what is on it, builds what it needs, copies it over and cleans up. The device keeps only what it plays: each game's `.nup`, its pack and its saves. Each device you set up makes the next one quicker.

Each file in this folder is one spec, and each spec is one pull request unless it says otherwise. The 1.0 specs are in [../specs](../specs).

## Who does what

- **The PC is the workshop and the archive.** Game files, `prod.keys`, built packs, save backups and the record of every device live here. Building happens here.
- **A device is a console.** It keeps the `.nup`, the pack and the saves of the games it plays. It needs no `prod.keys`: only the app's own import and build read them, and a pack built on the PC needs neither on the device. The app brings a stand-in for the console's fonts. Two games stop at startup without the firmware's own fonts (Echoes of Wisdom and `01006B601380E000`, `FontGate` upstream); for those the app asks for the firmware itself.
- **The PC remembers each device while it is unplugged.** It keeps what was on the device, its app and its free space. Work you plan for an unplugged device waits until it is back.

## The app already has a door for this

Since Peanuts Native 0.1.10 the app has a control interface over adb, described in `peanuts/docs/CONTROL.md` upstream:

- **Commands:** `adb shell am start -n <package>/dev.peanuts.ctl.Command -e cmd …`, guarded by Android's `DUMP` permission, so only adb gets in.
- **Status:** a `files/ctl/status.json` the app keeps current. It holds:
  - the app's version and folders, and whether keys and firmware are there;
  - its library: every game, its `.nup` or dump, the pack it uses, and whether that pack really starts (the check Play makes);
  - whether a game runs now.

The plan builds on that door instead of a new one. 1.1 and 1.2 need nothing new in the app. 1.3 proposes a few additions to that interface ([app-additions.md](app-additions.md)), and the app's maintainers decide on those.

## Milestones

| Version | Spec | What the user gains | Needs the app changed |
|---|---|---|---|
| 1.1 Devices | [devices.md](devices.md) | Plug in a device and the PC knows it by name. A panel says what it needs. | no |
| | [inventory.md](inventory.md) | For every game on the device: ready, update waiting on the PC, needs a build, and the leftovers that waste space. | no |
| | [tasks.md](tasks.md) | One button, **Bring it up to date**, builds each missing pack once and copies it to every device that needs it. | no |
| | [transfers.md](transfers.md) | Copies send only what changed, carry on after a pulled cable and never leave a game half copied. | no |
| 1.2 Setup | [setup.md](setup.md) | A new device ready in one go, with the app, the games that fit and your saves. | no |
| | [saves.md](saves.md) | Every time you plug a device in, its saves are backed up. Go back to an earlier save or take it to another device. | no |
| | [watch-folders.md](watch-folders.md) | Download an update and the PC offers it to every device that has the game. | no |
| | [problem-report.md](problem-report.md) | A game stopped on the device: the PC fetches its log and puts the report together. | no |
| Together, with the app | [app-additions.md](app-additions.md) | Small additions to the app's control interface: a bar for the PC's work, games on the PC in the app's library, picked save folders. | yes |
| | [on-the-device.md](on-the-device.md) | The device shows what the PC is doing for it, and you can fetch a game from the PC with one tap. | yes |
| | [saves.md](saves.md#continue-on-another-device-13) | Continue a game on another device. | no |
| 1.3 Small | [rust.md](rust.md) | A download of about 20 MB instead of 245: the builder in Rust, the packer and each game's tables fetched as kits when they are needed. | no |
| 1.4 Linux | [linux.md](linux.md) | The builder on a Linux PC: one AppImage with the same window, devices, saves and kits, and a packer kit made for Linux, so no compiler is needed. | no |
| later | [later.md](later.md) | Settings and mods per device, Wi-Fi without developer options, shared pipeline caches. | partly |

## Rules for every change

The rules in [../specs/README.md](../specs/README.md#rules-for-every-10-change) still apply: the look, the words, every window size, work off the window's thread, never losing the user's data, tests, and marking new files. For devices, add these:

- **The device belongs to the user.** The PC deletes nothing on a device without asking first, and it names the files and their size when it asks.
  - It writes only in the folders it manages: the app's game folder, where it copies games, and the app's own folder, for packs and saves.
  - It checks every device path before it writes, as `push-pack.py` does: absolute, deep enough, no `.` or `..` part.
- **Nothing while a game runs.** While a game runs (`status.json` › `game.running`), the PC reads `status.json` and nothing else: no command, no copy, no restore. Those wait, and the device's card says why.
- **Never uninstall the app.** Uninstalling also deletes the app's folder, with its saves and packs. If the app cannot be updated in place, for example because another key signed it, the PC says so and leaves it as it is.
- **Do not disturb other adb users.** The PC talks to the adb server that is already running. It starts its own only when none runs, and it never stops one.
- **Without a device, nothing changes.** Everything that works today without a device works the same.

## What the 1.1 changes share

These are on `main` already, so every change builds on the same names:

- **`crates/adb`** is the only way to a device. It talks to the adb server's own protocol: `running()`, `start_server(adb_exe)`, `devices()`, `track(on_change, stop)`, `shell(serial, command) -> Result(out, err, code)`, and the files with `stat`, `listdir`, `push` and `pull`. Nothing in the builder starts the `adb` program for anything else.
- **`crates/adb/src/control.rs`** is the app's control interface:
  - `packages(serial)`, with the release app first;
  - `game_running(serial, package)`;
  - `read_status(serial, package)`, which sends nothing;
  - `send(serial, package, cmd, **args) -> last_result`. It refuses with `GameRunning` while a game runs and with `NoControl` for an app older than 0.1.10.
- **`crates/adb/src/fake.rs`** is a stand-in adb server for tests. A temporary folder stands for the device's storage, and a function answers shell commands. Its stand-in app answers `am start` the way the app does. A change that needs more of the fake adds it to the fake rather than keeping a copy of its own.
- **What each change owns:**
  - [devices.md](devices.md): `crates/devices/src/devices.rs`, with its object on the Backend as `backend.hub`; `devices.json`; `devices/<serial>/`; the Devices tab; the panel.
  - [inventory.md](inventory.md): `crates/devices/src/inventory.rs`, whose `read(serial, package) -> dict` runs on a thread and does not need Qt.
  - [transfers.md](transfers.md): `crates/devices/src/transfers.rs`, with `copy_game`, `remove` and `move_to_pc`, and `devices/<serial>/copies.json`.
  - [tasks.md](tasks.md): the 1.0 queue grows device tasks.

  `backend.devices`, the 1.0 phone picker, moves onto `adb.devices()` in the devices change.

## Order of landing

1. devices
2. inventory (fills the panel and the device's games)
3. transfers
4. tasks (needs inventory and transfers)

The pull requests land in this order as merge commits, and conflicts are solved in the merge. A branch that was pushed is never rebased or force-pushed. Release 1.1.0 follows once all four have landed, and 1.2 starts after that.

## What the 1.2 changes share

These are on `main` already:

- **`Hub.settled(serial, transport, package)`** fires when the inventory has read a device and no game runs on it: after it came, after Look again, and when the game on it was closed (seen by the status read every 2 minutes). Save backups and log fetches start from it, so they never run during a game and never before the inventory.
- **What each change owns:**
  - [saves.md](saves.md): `crates/devices/src/saves.rs` and `saves/` in `base::data_dir()`; Settings › Saves; a game's **Saves** list and the restore question. [setup.md](setup.md) uses it through `saves.backups(title_id)`, `saves.has_save(transport, package, title_id)`, `saves.put(transport, package, title_id, backup)` and `saves.last_played(serial) -> {title_id: time}`.
  - [problem-report.md](problem-report.md): `crates/devices/src/reports.rs`; `devices/<serial>/logs/` and `reports/`; the game row's "Stopped on…"; the live log panel.
  - [watch-folders.md](watch-folders.md): `crates/build/src/watched.rs` and `watched.json`; Settings › Library › Watched folders; the notice on the Build page and the Devices tab.
  - [setup.md](setup.md): `crates/devices/src/setup.rs`; `adb.install(serial, apk)`; the `peanuts_apk` entry the release workflow writes into `release.json`; the setup sheet; the card's **Update Peanuts Native**; and **Bring my saves** as a task kind.
- **Settings › Devices** gets one row from saves (Back up saves when a device connects) and one from the problem report (Show the device's live log). Each is its own row, so the two changes meet only there.

Landing order: saves, problem report, watched folders, setup. Setup comes last because its **Bring my saves** and its templates use the saves. The same rules as for 1.1 apply: merge commits, no rebase or force-push of a pushed branch. Release 1.2.0 follows once all four have landed.

## Not planned, and why

- **Copying `prod.keys` or firmware to devices:** a device that plays packs built on the PC needs neither, and both live in the app's private storage, which adb cannot write. A device that builds a game itself needs both, and the user adds them in the app once ([inventory.md](inventory.md)).
- **A window over other apps on the device** (Android's "display over other apps"): it needs a special permission for little gain. A bar inside the app does the job ([on-the-device.md](on-the-device.md)).
- **A room server on the PC for Peanuts Local:** on a home network the devices already find each other, and a PC in the middle only adds a hop.
- **macOS:** the Peanuts Native repository has its own launchers for building on a Mac. Linux has its AppImage ([linux.md](linux.md)).
- **Running only at night, or pausing on a laptop's battery:** the task list already runs for as long as it needs. A battery rule is a setting to add when someone asks for it.
- **Settings suggested from frame-rate logs:** there is no data to base them on yet.
