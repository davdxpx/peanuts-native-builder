<!-- Developed by @davdxpx -->
# Library

**What the user gains:** every pack you built in one place. You see which builder and which Peanuts Native made it, whether it is out of date, and you copy it to the phone or build it again with one click.

## Where

A new tab **Library**, second in the top bar (Build, Library, Games, Tools, Settings; Ctrl+1 to Ctrl+5 follow the order).

## What it shows

- Wide window: a grid of cards; at 900 px: a list. Each shows the game's picture, name, version, when it was built and a state:
  - **Ready**
  - **New kit**: a build would take another version of the game's build kit than the pack has ("Kit 1.2.4 is there, this pack has 1.2.3"). A notice builds all of them again in the Tasks list.
  - **Out of date**: the pack was built for an older Peanuts Native ("Built for Peanuts Native 0.1.10").
  - **Missing**: the pack folder is gone (moved or deleted outside the builder).
- Sort by last built (default) or by name; a search field filters by name.
- Selecting a pack opens its details (right column when wide, its own view with a back button at 900 px): picture, name, version, update and DLC, "Built with Peanuts Native Builder 1.0.0 for Peanuts Native 0.1.11", date, build time, size on disk, where it is.
- Empty: "Packs you build show up here" and a button to the Build page.

## Actions

- **Copy to the phone**: the same copy as after a build (adb), with the phone picker the Build page uses.
- **Export**: the same export as after a build.
- **Show in folder**.
- **Build again**: puts the files it was built from on the Build page (or in the queue when one runs). If those files are gone it says which and lets you choose them again.
- **Remove**: asks "Remove from the library" (the pack stays on disk) or "Remove and delete the pack (2.1 GB)". Deleting needs a second confirmation and never touches the game files the pack was built from.

## Records

- Kept in `library.json` in `core.data_dir()`; covers as PNG in `covers/<app>.png` there (the Build page's covers live in a temporary folder that goes away).
- A record is made from `Backend.packBuilt` and adds what the library needs to judge it later: the version and SHA-256 of its build kit (`kit`, since 1.4.8), and for a copy run from source the hash of the game's profile files.
- A pack built with a kit names it in its `pnk.tsv`: `kit`, a tab, the kit's id, version and the SHA-256 the app works out for it (`PnkFeed::identity`), then the row `made`, `pc`. Peanuts Native 0.2.3 reads it, asks for another build only when the device has a newer or another kit for the game, and puts the kit's version in a test report. It is written before the pack is copied, and removed when the pack is built again without a kit.
- A collection makes one record for each game in it.
- Building the same game (same app, version and DLC) into the same pack folder again replaces its record; a different folder is a second record.
- Size is worked out on a thread when the tab opens and kept until the pack changes.
- Out of date is checked when the tab opens and after the kits changed.
- Packs built before the library existed: on the first start the library looks for `*-work/android-pack` folders in the save folder (Settings › Build) and lists the ones it can name, marked "Built before the library".

## Done when

- Tests cover: a record from `packBuilt`; out of date after a profile change and after a new Peanuts Native; missing; build again with files gone; remove with and without delete (in a temporary folder only); a broken `library.json` set aside.
- Pictures for the pull request: the grid (wide), the list (900 px), details, the empty state, light and dark.
