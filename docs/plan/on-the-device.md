<!-- Developed by @davdxpx -->
# On the device

**What the user gains:** while the device is plugged in, it shows what the PC is doing for it. Games that are on the PC but not on the device show up in the app's library, and one tap brings them over.

Part of 1.3. Needs the app additions in [app-additions.md](app-additions.md). The builder's side is listed at the end.

## The PC bar

- **Where.** A slim bar at the top of the app's library, in the app's own look.
  - Its text comes from `pc.json` › `bar`, for example "Copying Zelda (2 of 5)" with a progress line.
  - With `hold`, it adds "Do not unplug".
- **When it is done.** It says "3 games updated" for 5 s, then goes.
- **On devices with two screens** (AYN Thor), the bar is a card on the bottom screen, and the top screen stays as it is.
- **While a game runs.** Nothing shows. The PC waits anyway.
- **Not over other apps.** It shows only inside the app. A window over every app needs Android's "display over other apps" permission, which this plan does not ask for.

## On your PC

- **The shelf.** A shelf at the end of the library, "On your PC", shows the offers of kind `new`: each game's cover, name and size, and **Get it**.
  - **Get it** adds a request. The card then shows "The PC is getting it ready", and progress once the copy runs.
- **Updates.** An offer of kind `update` shows on that game's page as **Get the update from the PC**.
- **When it shows.** The shelf shows only while `pc.json` is fresh, that is, while the PC is connected. It does not show at other times, and it does not ask the user to plug the device in.

## The builder's side

- **Writing `pc.json`.** While a device is connected and no game runs on it, the builder writes it at least every 30 s, and at once when something changes. While a game runs it writes nothing, following the rule in [README.md](README.md#rules-for-every-change); the file goes stale and the bar goes away, which is what a player wants. What it writes:
  - the bar: the running device task, or the build a copy waits on; once the device's tasks of a run ended, "3 games updated" for 5 s, or what failed ("Could not copy Zelda: needs 2 GB more") for 30 s; while the device's tasks wait for the PC, "Waiting for Start on the PC" or "Waiting for an answer on the PC". `progress` is left out where there is none (Tell the app);
  - the offers: games in the library that are not on this device and fit, plus updates the PC has (from the inventory), each with its version as players know it (from the game tables; null when the PC has no words for it) and, while it is built or copied for the device, its `progress`. They are made again when the device connects, after each read of its inventory (so after a copy's Tell the app, and when an update shows up) and when the list starts or ends; a game copied in this run is offered no more at once;
  - the handled requests.
- **How it gets there.** The file is pushed to `/data/local/tmp`, then the device's shell copies it into `ctl/` as `pc.json.tmp`, makes it readable for all and renames it over `pc.json`. A push straight into `ctl/` fails where adb's shell made that folder ("remote fchown failed"). Its `written` is the device's clock (read once a connection), so a PC clock that is off does not hide the bar. It is written while `status.json` is not there yet too (a new app process starts `status.json` on the first `pc.json` that counts), but not while `status.json` cannot be read, since requests would never reach the PC. The builder never makes the `ctl` folder: until the app made it, nothing is written. A write that fails is said once in the log.
- **Taking requests.** It reads `pc_requests` from `status.json` and plans them as tasks for that device ([tasks.md](tasks.md)). A request is listed as handled once its tasks run (at once when the list runs by itself); while the list waits, for Start or for the kit-download question, the app goes on saying that the PC is getting it ready. A plan of copies alone never waits on the kit-download question. A request the PC cannot bring is handled at once, and the bar says why for 30 s. An update request needs a newer version than the device's. It never deletes anything for a request.
- **Ignore PCs.** While the app's Settings › Library › Ignore PCs is on, its `status.json` says `"pc_ignored": true`: the builder then writes no `pc.json` for that device and takes no request, and goes on once it is false again. The app writes `status.json` at once when the switch changes; an app without the field, or an older `status.json`, is written to as before (the app ignores the file anyway).
- **Leaving.** When the device leaves, the builder writes nothing more, and the file goes stale by itself.
- **Older apps.** With an app that does not read `pc.json`, the builder still writes it, and nothing happens.

## Done when

- **In the app:** pictures of the bar (phone portrait, phone landscape, the AYN Thor's bottom screen), the shelf, and a game's page with the update button. The bar's states are tested.
- **In the builder:**
  - tests: `pc.json` is written whole, with every field;
  - a request becomes a task;
  - nothing is written once the device has left.
- **Together on a device:** **Get it** on the phone leads to a build on the PC, a copy, and the game in the library.
