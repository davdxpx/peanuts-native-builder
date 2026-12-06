<!-- Developed by @davdxpx -->
# Peanuts Native Builder 1.0: specs

The builder becomes the central place to build Peanuts Native packs on a Windows PC. It gets its own version (1.0.0) and names the Peanuts Native version it is based on.

| Spec | What the user gains |
|---|---|
| [versioning.md](versioning.md) | The builder has its own version number. Every release says which Peanuts Native it is based on. A new Peanuts Native release brings a new builder release by itself. |
| [build-queue.md](build-queue.md) | Drop five games and they build one after another, overnight if need be. |
| [library.md](library.md) | Every pack you built in one place, with the version it was built with, whether it is out of date, and a button to copy it to the phone or build it again. |
| [self-update.md](self-update.md) | The builder notices a new version, downloads it, checks it and installs it. |
| [storage.md](storage.md) | See what the builder's imports, work folders and caches take on disk, and free it with one click. |
| [tasks.md](tasks.md) | 1.1: **Bring it up to date** builds what a device is missing once and copies it to every device that needs it, from one list. |
| [build-page.md](build-page.md) | 1.2.2: the Build page names the update a game is missing, finds it next to the base file, in the watched folders or the library, and adds or removes a game's files without starting over. |
| [signing.md](signing.md) | An update reaches the builder only when it was signed on the owner's PC, so a break-in on GitHub cannot send code to every builder; and, once the code signing account exists, Windows names the publisher instead of "Unknown publisher". |

Each spec is one pull request. What comes after 1.0, with devices at the centre, is in [../plan](../plan/README.md). Not planned yet: profile and mod kits like the app, winget, more languages.

## Rules for every 1.0 change

- **The look stays.** Use the components in `gui/qml` (Card, Section, Push, Toggle, Setting, Notice, Strip, Chip, Cover, Pic, Words, Scroller, Split, Segmented, Choice, Mark, the Ring item) and the colours, type sizes and motion in `Look.qml`. No new design system and no new dependencies. Motion honours `backend.reduced`.
- **Words a player uses.** Plain screen words ("Copy to the phone", "Out of date"), never code words ("record", "sha", "artifact"). Short sentences. English.
- **Every window size.** Each screen works at the window's smallest size (900 × 600, `Main.qml`) and when wide. Light and dark. Keyboard: every action can be reached with Tab and Enter, and has a visible focus ring.
- **Work stays off the window's thread.** Long work runs through `Backend._work` (a thread) and comes back with its result; nothing blocks the window.
- **Never lose the user's data.** Nothing the user brought (game files, `prod.keys`, their own folders) is ever deleted or changed. Deleting what the builder made always asks first and says what goes and how big it is.
- **Tests.** Each change adds tests in `tests/` (unittest, without a visible window: `QT_QPA_PLATFORM=offscreen`, `QT_QUICK_BACKEND=software`). Tests never touch the real settings or data: patch `core.CONFIG_PATH` and set `PEANUTS_BUILDER_DATA` to a temporary folder.
- **New files** start with a `Developed by @davdxpx` comment.

## What the 1.0 changes share

These are on `main` already, so every change builds on the same names:

- `VERSION` at the repository root: the builder's version (`1.0.0`). `core.builder_version()` reads it; `backend.builderVersion` shows it. `backend.version` stays the Peanuts Native version.
- `core.data_dir()`: where the builder keeps what it records, `%LOCALAPPDATA%\PeanutsNativeBuilder\data` (`PEANUTS_BUILDER_DATA` moves it). Each feature owns its own file or folder in it: `library.json` and `covers/` (library), `queue.json` and `logs/` (queue), `update/` (self-update). Write JSON files whole to a temporary file next to them, then replace (`os.replace`), so a crash never leaves half a file. A file that cannot be read is set aside as `<name>.broken` and the feature starts empty; it never stops the window.
- `Backend.packBuilt(QVariantMap)`: sent once for every pack a build made (not for a dry run or a failed build). It carries `app`, `name`, `version`, `kind` (`files`, `nup`, `dump`), `inputs` (what was dropped), `pack`, `game`, `options`, `took` (seconds), `finished` (local time, ISO), `builder`, `peanuts`. It describes the game that was built, not whatever the Build page shows now; the queue keeps that true. The library listens to it.

## Order of landing

1. versioning (its workflow change makes a push to `main` build without releasing)
2. build queue
3. library
4. storage
5. self-update

Each pull request is rebased on `main` after the one before it lands (rebase, never a merge of `main`). Release 1.0.0 is made by hand once all five have landed.
