<!-- Developed by @davdxpx -->
# Build page: a game's update and DLC

A game chosen from its files often comes without the update its profile wants: the base file alone, or an older update. The Build page says which update is missing, finds it by itself when it is near, and lets the user add it or take a file out again, without starting over.

![A base game whose version is not supported, with Add update or DLC](../builder-add-update-900.png)

## Which update is missing

- When the version of a game is not supported, the verdict names the update the profile wants: its newest supported update, with the version players see and its number, for example "Needs update 1.2.0 (v131072). Add it with Add update or DLC."
- When the files hold a newer update than the profile knows, the words add "The files have a newer one, v<number>."
- When the profile supports only the base game, the words say so and ask to remove the update from the game's files.
- A game from a `.nup` or a dump folder gets the same words, with "Build it from the game files with that update." instead of the button's name.
- A `.nup` whose name has no `[title ID]` or `[v<number>]`, such as one the app saved on a device, is read for them: its first package records name the game and its newest update (`nup_inside`).
- An update's title ID is the base game's title ID with 800 as its last three hex digits.

## Add update or DLC

- Every game read from its files has **Add update or DLC** on its card. It is the main button when the version is not supported, and a quiet one otherwise.
- It opens a picker for `.nsp`, `.xci`, `.nsz` and `.xcz` files, in the base file's folder.
- The picked files are read first. A file joins the game only when it is an update or DLC of this game; then the game is read again with it, the same as files dropped on it.
- A file that does not join is named on the card, with why:
  - a file of another game: "<file> belongs to <other game>, not to <this game>."
  - another base game file of this game: "<file> is the base game, not an update or DLC of <this game>."
  - a file that cannot be read: "<file> could not be read. Check that it is complete and that prod.keys fits it."
  - files already in the game: "These files are in this game already."
- When some picked files join and others do not, the ones that join do, and the others are named.

## Found by itself

![An update found next to the base file, with Add it](../builder-update-found-900.png)

- After a game is read without an update its profile supports, the builder looks for that update in three places:
  - the base file's folder: files whose name has the update's title ID or the base game's title ID;
  - the files the watched folders have seen of this game;
  - the files the library built this game from.
- Only these files are read; a folder is never read as a whole. Files already in the game are left out.
- A file that is an update of this game and that the profile supports is shown in one line, for example "Update 1.2.0 found next to it: <file name>", with **Add it**. The update the profile wants comes first, then the newest. Where it was found says "next to it", "in a watched folder" or "in the library's files".
- Nothing joins without **Add it**. Another game, or the game read again, puts the line away.

## What is in the game

![The game's files, each with a remove button](../builder-game-files-900.png)

- Under the card, **In this game** shows what the files hold in one line, for example "Base v0 · Update 1.2.0 · 2 DLC".
- Opening it lists every file with what it holds: the base first, then updates, then DLC.
- Every file but the base has a remove button. Removing one takes it out of the game and reads the game again; the file itself is not touched. The base stays: **Another game** is for that, and the last file is never removed.

## The Tasks list

- An entry the list skipped with "This version is not supported yet" has **Add update or DLC** too. It takes the game back to the Build page, out of the list, and opens the same picker. Once the update joined, the game can be built or added to the queue again.
- The button waits while the list runs or a build runs.

## Never touched

The user's game files, `prod.keys` and folders are only read, never changed, moved or deleted.
