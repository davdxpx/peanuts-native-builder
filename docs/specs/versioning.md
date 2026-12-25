<!-- Developed by @davdxpx -->
# Versioning

**What the user gains:** the builder has a version of its own, and every release says which Peanuts Native it builds for: "Peanuts Native Builder 1.0.0, based on Peanuts Native 0.1.11". When Peanuts Native releases a new version, the files of a builder release for it are built by themselves, and the release follows from the owner's account.

## Numbers

- `VERSION` at the repository root holds the next builder version, `MAJOR.MINOR.PATCH` (now `1.0.0`).
- New builder features raise MINOR (`1.1.0`), fixes and a new Peanuts Native base raise PATCH (`1.0.1`). MAJOR changes only when old packs or settings stop working.
- The release tag is `v<builder version>` (`v1.0.0`). The old tags (`v0.1.9-1`, `v0.1.10-1`, `v0.1.11-1`) stay as they are.

## Which version a release gets

CI works out the version of a release:

1. If no release `v<VERSION>` exists yet, the release is `VERSION`.
2. Otherwise (a new Peanuts Native base and no new `VERSION` committed), it is the highest existing `v<MAJOR>.<MINOR>.x` with PATCH one higher.

CI writes the result into the bundle's own `VERSION` (`dist/PeanutsBuilder/VERSION`), which `base::builder_version()` reads beside the program. The repository's `VERSION` is not changed by CI.

## When CI builds, and how a release is published

CI never publishes. Every build uploads the artifact `release-<version>`, which holds the zip, Setup.exe, the packer kit `packer-<upstream commit>.zip`, from 1.4 on the Linux AppImage and its packer kit `packer-<upstream commit>-linux-x86_64.zip` ([../plan/linux.md](../plan/linux.md)), `release.json`, the filled-in `release-notes.md` and `release-meta.json` (tag, title, commit). A release is published from the owner's account with `python .github/scripts/publish_release.py <run id>`. The script checks that the run succeeded, that every file matches its SHA-256 (and the packer kit its size) in `release.json`, that the commit is the run's, that the tag is new and that each packers list (`packers.json`, `packers-linux-x86_64.json`) is signed. It then signs `release.json` with the builder's update key, which lives only on the owner's PC ([signing.md](signing.md)), and runs `gh release create` with `release.json.sig` among the files. `--dry-run` checks, signs and shows the command.

| Event | Builds and tests | Release files |
|---|---|---|
| Pull request | yes | kept 7 days |
| Push to `main` | yes | kept 7 days |
| Run by hand (`workflow_dispatch`, input `release`, default off; input `windows_only`, default off, makes them without the Linux files when the Linux build fails) | yes | kept 30 days with `release` on, and the run's summary names the publish command |
| Nightly | only when Peanuts Native's latest release is a different version than the one the latest builder release is based on | kept 30 days, summary as above |

The nightly run reads the base of the latest builder release from its `release.json` (below).

Both this workflow and `packer-kit.yml` build for Peanuts Native's latest release, which is never a pre-release. Run by hand, the input `peanuts_tag` names another release (`v0.2.3-1`), so the files are ready before a pre-release becomes the latest.

## What a release carries

- Title: `Peanuts Native Builder <builder>`. The Peanuts Native version it is based on is the text's first line.
- Files: `PeanutsBuilder-Setup-<builder>.exe`, `PeanutsBuilder-Windows-Portable-<builder>.zip` (up to 1.2.1 without the version), from 1.3 on the packer kit `packer-<upstream commit>.zip` ([../plan/rust.md](../plan/rust.md)), from 1.4 on `PeanutsBuilder-Linux-x86_64-<builder>.AppImage` and `packer-<upstream commit>-linux-x86_64.zip` ([../plan/linux.md](../plan/linux.md)), and a small `release.json`:

```json
{
  "builder": "1.0.1",
  "peanuts": "0.1.12",
  "upstream": "abd711af",
  "files": {
    "PeanutsBuilder-Setup-<builder>.exe": "<sha256, lower-case hex>",
    "PeanutsBuilder-Windows-Portable-<builder>.zip": "<sha256, lower-case hex>"
  },
  "packer": {
    "name": "packer-abd711af.zip",
    "sha256": "<sha256, lower-case hex>",
    "size": 115343360
  },
  "peanuts_apk": {
    "name": "PeanutsNative-0.1.12.apk",
    "tag": "v0.1.12-1",
    "sha256": "<sha256, lower-case hex>"
  },
  "linux": {
    "files": { "PeanutsBuilder-Linux-x86_64-<builder>.AppImage": "<sha256, lower-case hex>" },
    "packer": { "name": "packer-abd711af-linux-x86_64.zip", "sha256": "<sha256, lower-case hex>", "size": 162178847 }
  }
}
```

  `peanuts` is always `MAJOR.MINOR.PATCH`, which builders up to 1.4.5 require. A Peanuts Native fix release numbers itself with a hotfix number behind that (`0.2.2.1`: above 0.2.2, below 0.2.3); its full version goes into `peanuts_full` (`"peanuts": "0.2.2", "peanuts_full": "0.2.2.1"`), which builders from 1.4.6 read in place of `peanuts`. The window shows `MAJOR.MINOR.PATCH` only; logs and files keep the full version.

  `peanuts_apk` is the app of that Peanuts Native release in `igawa6/peanuts-native` (its tag and file name). Setup installs it on a device after checking it against this SHA-256 ([../plan/setup.md](../plan/setup.md)). A Peanuts Native release without that APK gives a `release.json` without the entry.

  `files` names only the setup and the zip; the packer kit has its own entry `packer`, which the builder reads before the first build and 1.2's self-update leaves alone. `linux` holds the Linux builder's files: only the Linux builder reads it, and the Windows builders (1.2's Python one too) leave it alone.

  Self-update reads this file from `https://github.com/davdxpx/peanuts-native-builder/releases/latest/download/release.json`; keep its shape. From the first release after 1.3.0, `release.json.sig` beside it signs its exact bytes ([signing.md](signing.md)).
- The text from `.github/release-notes.md`, with a new `{builder}` placeholder next to `{version}` (the Peanuts Native version), `{sha}`, `{signing}` (whether the files carry a code signature, and whose) and `{sums}`. The text says the builder version and the base in its first line.
- The installer's `AppVersion` is the builder version. Give `PeanutsBuilder.iss` a fixed `AppId` so an update installs over the old copy (Inno Setup uses the name today; the fixed id must keep finding installs made so far).

## New games without a builder update

From 1.3, a new Peanuts Native release reaches the builder without a builder release. A new game needs that release's packer kit, which holds its `patches.py` and `game.tsv`, and that release's build kits.

- **The packer release.** The release `packer` of this repository holds `packer-<upstream commit>.zip` for each Peanuts Native release and `packers.json`, which lists them, with `packers.json.sig` signing that list ([signing.md](signing.md)). Each entry gives `peanuts` (the version), `upstream` (the commit), `name`, `size`, `sha256` and `format`. Entries are only ever added, so a builder that is offline or pinned keeps its kit.
- **How a kit is added.** The workflow `packer-kit.yml` runs nightly and by hand. When Peanuts Native's latest release has a `kits-<version>.tsv` on its line's kits release (`kits` for 0.1.x, `kits-0.2` for every 0.2.x), signed with its key, and `packers.json` has no entry for it, the workflow builds the packer kit from that release's commit with `packer_kit.py` and keeps it in its artifact. It is published from the owner's PC with `python .github/scripts/publish_packer.py <run id>`, which signs the new `packers.json`; it uploads the kit first, then `packers.json` naming it.
- **The builder follows the newest.** Before a build, with kit downloads allowed, the builder reads `packers.json`, from the first release after 1.3.0 only when it is signed with the builder's update key. It takes the newest entry whose `format` it drives and whose `kits-<version>.tsv` checks out with upstream's key. It fetches that packer kit, checked by size and SHA-256, and builds with that version's manifest, index and history. Offline, or with downloads not allowed, it uses the packer kit it followed last while that kit is on the PC. Otherwise it uses the one `release.json` › `packer` names, the floor a builder release starts from.
- **`format`** is raised only when the builder must change to drive the packer: its command line or its folder layout. A builder skips kits of a newer format. While one exists, Settings › Kits says "A builder update is needed for newer games".

## In the window

- The chip in the top bar shows the builder version (`1.0.0`); its tooltip says "Based on Peanuts Native 0.1.11".
- Settings › About shows "Peanuts Native Builder 1.0.0", "Based on Peanuts Native 0.1.11 (`<commit>`)".

## Done when

- No run publishes anything; the nightly check skips when the base is unchanged. `tests/test_publish_release.py` and `tests/test_publish_packer.py` cover the publish scripts' checks.
- The version rule is a small script with its own test (no release exists, `VERSION` already released, a higher `VERSION` committed, two patch releases in a row).
- The README's download section names the new title.
