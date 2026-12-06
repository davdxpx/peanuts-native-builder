<!-- Developed by @davdxpx -->
# Signing

**What the user gains:** an update reaches the builder only when it was signed on the owner's PC with the builder's own key, so whoever gets into the GitHub account or a release can no longer send code to every builder. And once SignPath Foundation has accepted the project, the builder and its setup carry a code signature, so Windows shows a named publisher instead of "Unknown publisher".

There are two kinds of signature. The **update signature** covers the files that tell the builder what to download (`release.json`, `packers.json`); the builder checks it itself. The **code signature** (Authenticode) covers the program, the setup and the uninstaller; Windows checks it.

## The update signature

### What is signed

- `release.json` of every builder release, and `packers.json` of the `packer` release.
- Each gets a detached signature beside it, `release.json.sig` and `packers.json.sig`: ECDSA P-256 over the SHA-256 of the file's exact bytes, DER-encoded, as `openssl dgst -sha256 -sign` writes it. That is the form Peanuts Native's build kits are signed in, and the builder checks both with the same code.
- What these files name is bound by them: the setup, the portable zip and the packer kits by their SHA-256, the Peanuts Native app by its SHA-256. So one signature covers every download of an update.

### The keys

- The builder carries the public keys in `keys/update-<n>.pub`: the current key and the next one. A file is taken when one of them checks out against its signature.
- The private keys are never on GitHub: not in the repository, not a CI secret, not in a log. The current key lives on the owner's PC, outside the repository and readable only by the owner's account, with a copy in the owner's password manager. The next key lives only in the password manager and is used only when the current one is lost or exposed.
- A release that drops a key or adds a new next key changes `keys/`; builders follow with their next update.

### What the builder checks

- **Self-update.** With `release.json` the builder fetches `release.json.sig` from the same release. It takes the release only when the signature checks out against the exact bytes it fetched (at most 64 KB), and only then reads the fields. A missing signature: "The newest release is not signed, so it was not taken. Nothing was changed." A signature that does not check out: "The newest release is not signed with the builder's key, so it was not taken. Nothing was changed." As with any other failure, a look on start shows nothing, and **Look for updates** says it.
- **Setting up a device.** The Peanuts Native app the PC installs is named in `release.json` (`peanuts_apk`). That file is checked the same way before the app is downloaded. A file that fails stops the step with "This builder's release is not signed, so the app it names was not installed. Nothing was changed." (or "…is not signed with the builder's key, …"), and nothing is installed.
- **Packer kits.** With `packers.json` the builder fetches `packers.json.sig`. A list that is not signed, or whose signature does not check out, is not used: the builder keeps the packer kit it follows now, else the one its own release names, and downloads nothing new. Settings › Kits shows "Newer packers were not taken" with why, for example "The list of newer packers is not signed with the builder's key. The builder keeps the packer it has." Games › Update profiles writes the same into the log. No network is no refusal: the builder then keeps its packer without a word, as before.
- What the signature cannot stop: someone with access to a release can still serve an older, signed file. The builder then sees no newer version, which changes nothing on the PC.

### From 1.3.x to the first signed release

Builders 1.3.x, the ones released before this change, check no signature: they keep reading `release.json` and `packers.json` as they did, unsigned, until they update, and they never ask for a `.sig` file. The signatures change neither file: `release.json` and `packers.json` keep their bytes and their shape, and the `.sig` files are separate files beside them that those builders leave alone. So signing, `--adopt` included, changes nothing for them.

The first release with this change is the first one that signs and checks: 1.3.x updates to it as to any release, and from it on an unsigned `release.json` or `packers.json` is refused. `packers.json` is signed before that release is published, so the new builder finds a signed list from its first start; the publish script refuses to publish a builder while a published `packers.json` is not signed.

### Publishing

- **A builder release.** `publish_release.py <run id>` runs on the owner's PC. After its checks (the run succeeded, every file matches `release.json`, the commit is the run's, the tag is new, `packers.json` is signed) it signs the exact bytes of `release.json` with the current key, checks the new signature against the keys in `keys/` and refuses a key the builder would not take, and publishes `release.json.sig` with the release. `--dry-run` does all of it, signs into a temporary folder and publishes nothing.
- **Checking a release by hand.** `PeanutsBuilder.exe --check-release [url]` checks a `release.json` (the latest release's when no address is given) exactly as the builder's self-update does: the signature with the keys this builder carries, then every field. It says the result and exits with 0 only when the release is taken.
- **A packer kit.** `packer-kit.yml` still builds the packer kit of each new Peanuts Native release by itself, but it writes to no release any more: the kit and what it is (`packer-meta.json`: Peanuts Native version, tag, upstream commit) stay in the run's artifact `packer-kit-<version>` for 30 days. While such an artifact waits, the nightly run does not build the kit again. `publish_packer.py <run id>`, on the owner's PC, checks that the run of `packer-kit.yml` on `main` succeeded, that the kit is named after its commit, that the Peanuts Native tag it was built from points at that commit upstream, that `packers.json` does not list that version yet, and that the published `packers.json` checks out. It shows what is signed: the kit, the run and commit it was built by, its tag and commit next to upstream's latest release tag. It then adds the kit to the list, signs the list, checks the signature, and uploads the kit first, then `packers.json` with its signature. `--dry-run` shows all of it, signs, and uploads nothing.
- The packer kit is published from the PC because a signature made by CI would need the key on GitHub. A new Peanuts Native release therefore reaches the builders once its packer kit is published from the owner's PC; until then they keep building with the packer they have. The run's summary names the command.
- A `packers.json` that CI published before this change carries no signature. `publish_packer.py --adopt` signs it once: it shows every entry, checks that each kit it names is on the release with the size and SHA-256 listed, and uploads only `packers.json.sig`, the list's bytes as they are.

### A lost or exposed key

- **The current key is lost:** it is restored from the password manager. Without that copy, the next release is signed with the next key, which every builder takes already; that release names a new next key.
- **The current key is exposed:** the next release is signed with the next key and drops the exposed one from `keys/`. A builder that updated to it no longer takes the exposed key; one that did not, still does.
- **Both keys are lost:** builders in the field refuse every later release and packer list. Each user then downloads the new builder once by hand from the releases page; until then their builder keeps working with the packer and kits it has.

## The code signature

- With code signing on, `PeanutsBuilder.exe`, the setup and the setup's uninstaller carry an Authenticode signature from SignPath Foundation, which signs open source projects for free. The publisher Windows shows is "SignPath Foundation", the holder of the certificate. The importer (`tools\nximport_cli.exe`) is built from Peanuts Native's own source, so it is not signed: the Foundation signs only a project's own code, and other projects' files ship unsigned inside the signed setup.
- SmartScreen does not trust new files at once: the warning goes once the signed files have been downloaded and run often enough, which takes weeks.
- Only a release run on `main` signs (a run by hand with `release` on, or the nightly one that releases). It sends two signing requests to SignPath, and each waits until an approver of the project approves it in SignPath, at most two hours: first the program and the setup's uninstaller, then the setup built with both. Pull requests and other runs never sign.
- The files are signed before anything is computed from them. The program is signed before it goes into the portable zip and the setup. Inno Setup takes the signed uninstaller from a folder (`SignedUninstallerDir`): a first compile writes the uninstaller there unsigned and stops, the uninstaller is signed in the first request, and the second compile builds the setup with it. The SHA-256 values in `release.json` and the release text are computed after the setup came back signed, so they name the signed files.
- SignPath takes the files only from this run's own artifacts on GitHub-hosted runners, and checks that origin itself. The run hands them over with an API token (the repository secret `SIGNPATH_API_TOKEN`), which can only ask for a signature: nothing is signed without an approver's yes in SignPath.
- Every signed file names the project in its file properties: product name "Peanuts Native Builder" and the release's version. The SignPath artifact configurations in `.signpath/` (`program`, `setup`) say which files are signed and check those names.
- With code signing on, CI checks every signature (`signtool verify /pa`), the uninstaller's after a silent install of the setup, and that the portable zip holds the signed program; it fails the run when one is missing.
- Code signing is switched on by the repository variable `CODE_SIGNING` (`on`), with the project's details in `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` and `SIGNPATH_POLICY_SLUG`. While it is off, no signing step runs and a build gives the same files as before, unsigned; the build checks that nothing is signed.
- Every pull request runs the whole path once with a throwaway certificate made in the run, standing in for SignPath: the unsigned uninstaller from the first compile, the program and uninstaller signed, the setup built with them and signed, every signature checked. So the path is tested before the project is accepted.
- The release text says whether the files are signed, from the same switch. Signed, it carries the sentence SignPath Foundation asks of every download page, "Free code signing provided by SignPath.io, certificate by SignPath Foundation", with a link to the project's code signing policy in the README, which names who may commit, review and approve, and what the builder sends over the network.
