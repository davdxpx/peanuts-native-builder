<!-- Developed by @davdxpx -->
# Tasks

**What the user gains:** **Bring it up to date** on a device builds what is missing, once, and copies it to every device that needs it. The plan comes first, with sizes and times. Then it runs by itself, also for devices that are not plugged in yet.

Tasks grow out of the build queue ([build-queue.md](build-queue.md)): the 1.0 **Up next** list is now **Tasks**, and builds and device work share it. The plan and the run rules are in `crates/devices/src/tasks.rs`, the list in `crates/build/src/queue.rs` (`backend.upNext`).

## Kinds of task

| Kind | What it does |
|---|---|
| Build | As in 1.0. |
| Copy to a device | The game's `.nup` with its icon and its pack, through `transfers.copy_game`, to the places the app names. Only what changed is sent, and nothing the app reads is ever half written. |
| Clean up on a device | The leftovers ticked in the plan, through `transfers.remove`, each with the size and time it had when the device was read. |
| Move to the PC | Game files the device no longer needs, pulled into **Moved from devices** beside the library's packs and checked on both sides, then removed from the device. |
| Tell the app | The app's `scan` command after the copies to a device, so the new games show up in its library without a tap. It runs once after the last copy to that device. |

Each device task shows the device's name and picture.

## Bring it up to date

- **Where.** **Bring it up to date** in a device's details on the Devices tab and in the panel that comes when a device connects; **Bring all devices up to date** above the device cards (when the PC knows more than one device). Settings › Devices › When a device connects has a third choice, **Bring it up to date without asking**: once the device is read, what its plan ticks goes on the list and runs.
- **The plan.** It is made from what the device's last read found, so a device that is away gets a plan too. For each game that is not Ready:
  - **Needs a build** and **Update on the PC**: the newest pack in the library of that game, at least as new as the game on the device. When that pack is out of date or gone, a build from the files it was built from comes first. A plan for several devices builds each game once.
  - **A newer build is possible**: in the plan, unticked.
  - No pack and no files of the game on the PC, the files a pack was built from gone, or only an older version on the PC: the line says why and cannot be ticked.
  - A game that does not fit on the device (its pack and game plus 5 %, against the free space the device had when it was last read) is unticked, with "Needs 2.1 GB more".
  - Leftovers to clean up and game files to move to the PC have a line each per device, unticked, with their size and every file by its path.
  - A device whose app is older than the PC's Peanuts Native gets a note: update the app on it first.
- **The plan sheet.** It opens over the window. The top line sums up what is ticked, for example "Build 1 game (about 14 min) · Copy 3 games (9.0 GB, about 4 min) · Free afterwards: 34.8 GB on the AYN Thor, 6.2 GB on the Pixel 8". The build time is the sum of the games' last build times in the library, the copy time comes from each device's last copy speed (`devices/<serial>/copies.json`, `speed`), taken only from a copy that sent at least 64 MB: a smaller one measures adb's start more than the cable. Without a time for every build, or a speed for every device, that part shows no time.
- **Start.** The ticked lines go on the list in the order they run: each build once, then each device's copies, clean-up and move, then its Tell the app. The Build page's own game stays where it is.

## The list

- **One build at a time**, as in 1.0.
- **Copies beside a build**: one task per device at a time, and up to two devices at once.
- **A copy waits for its build** ("Waits for its build"). When the build ends, its copies take the pack it made and keep it themselves, so Clear finished or a restart before the device comes does not lose it. When the build fails, its copies end with "Not copied: the build failed" (or "the build was stopped") and the list goes on; a build taken off the list before it ran ends them with "Not copied: its build was taken off the list". Tell the app remembers that a copy to its device landed, also across a restart; with none, it ends with "Nothing new to tell the app".
- **A device that is not connected**: its tasks wait with "Waits for the Pixel 8" and start when it connects (`hub.deviceReady`). A device that goes away during a copy waits again; the next copy picks up what the first one sent.
- **A game running on the device**: right before each task the builder looks at the game's process (`pidof <package>:game`), the activity in front and `status.json` › `game.running`. While a game runs the task waits with "Waits until the game is closed" and looks again every 10 s. A `status.json` that says a game runs while neither of the others does is refreshed with a `status` command first.
- **Endings.** Not enough room ("Not copied: Needs 2.1 GB more on the AYN Thor"), a low battery ("Not copied: the battery is low and it is not charging") and a stop ("Stopped. Nothing is left half done") end a task with its line; the list goes on.
- **Removing.** A clean-up or a move removes only what the plan sheet showed, and only while each file is still exactly as it was then (same size and time). A move removes a file only once the PC's copy checked out. The row says how many stayed.
- **Stopping.** Stop on a running device task stops it at its next block. Stop on the Build page and Stop all work as in 1.0; Stop all also stops the device tasks that run. The tasks that wait stay on the list.
- **Progress.** The taskbar button counts every task of the run: those finished, plus the share of the build and of each copy that runs.
- **After Tell the app** the device is read again, so its games show their new state.
- **Self-update and storage clean-up** wait while the list runs, and it runs while any of its tasks runs or waits, a task waiting for an away device included.
- **Saved across restarts.** `queue.json` keeps device tasks with their kind, device serial and app. A `queue.json` from 1.0 reads as builds. As in 1.0, a restored list starts only when Start is pressed.
- At the end, the card says how it went, for example "6 done, 1 failed".
