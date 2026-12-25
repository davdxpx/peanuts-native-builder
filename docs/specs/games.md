<!-- Developed by @davdxpx -->
# Games

**What the user gains:** every game Peanuts Native builds with its build kit: which version is used, how far it was tried on the user's own device, what is new, and a way back.

## Where the list comes from

The signed feed of [peanuts-kits](https://github.com/davdxpx/peanuts-kits) (`kits/src/pnk_feed.rs`), read with the same pnk-crates commit as the app. It is looked at when the user asks, and at the start when the last look is 6 hours old and kit downloads are allowed. A look fetches no kit.

## The table

- All games, My games (a kit or a pack on this PC, or on a device the builder knows), Updates.
- One thing to do for each: **Get kit**, **Update**, or why there is nothing to do: On this PC, Needs 0.2.4, Only on the device (the packer's build script refuses it on this computer).
- **Tests**: how far the kit was tried, for the device that is connected, else the one seen last.

## Versions

- A build takes the newest version its packer can use.
- **Go back** (or a kit from a file) stays in use until the user updates (`pnk/holds.json`). The last four versions stay on the PC (`pnk/kept/<title ID>/`), so going back needs no download.
- A version for a later Peanuts Native can be fetched now. A build takes it once its packer is there.

## Downloads

One after another, with a bar for each and for all of them. Stop takes one off, or all. What did not come says why, and Try again fetches it again (`app/src/games.rs`, `Jobs`).

## Tests

The feed carries, for each game version of a kit, what its test reports say by GPU and driver (peanuts-kits, How far tested). `kits/src/tested.rs` holds the app's words and rules (KitStage, KitRun, KitTestReport), so both say the same: Tested, Played, Experimental, Untested, Does not run, Needs Turnip. The driver of a device comes from its last session. Without one, a run is said with the driver it had ("Played with Turnip"), never as the device's own. With no device known, only how far the kit was tried anywhere is said.

**Report how it runs**, on a session of a device, asks one question and opens peanuts-kits' form with the report in it. What the PC does not know is left out, never guessed. The user sends it, the builder sends nothing.
