// Developed by @davdxpx
//! Set up a device in one go (docs/plan/setup.md): the official Peanuts Native, its first start, the games that fit and the saves,
//! in one sheet; and the device card's Update Peanuts Native, which is the app step alone. Through adb only.
//!
//! The work of steps 4 and 5 runs as tasks (kinds copy and saves), so it waits for a device that was unplugged. The download of the
//! APK is the self-update's: this crate gets it through [`Get`] and [`Download`] and checks its SHA-256 itself, right before the
//! install. Nothing here uninstalls the app.

use crate::devices::{self, Hub, app_state, choose_app, picture, version_of};
use crate::tasks::{self, Line, Plan, PlanDevice};
use crate::{Adb, Error, Result, list, num, obj, s, saves, sha256_file};
use adb::{control, words};
use base::signature::{self, Key};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// FontGate upstream: these stop at startup without the firmware's own fonts.
pub const NEED_FONTS: [&str; 2] = ["01008CF01BAAC000", "01006B601380E000"];
/// A template leaves this share of the new device's space free.
pub const KEEP: f64 = 0.10;
/// Seconds between two looks at the app's first start.
pub const EVERY: f64 = 3.0;
pub const UPSTREAM_REPO: &str = "igawa6/peanuts-native";
pub const LATEST: &str =
    "https://github.com/davdxpx/peanuts-native-builder/releases/latest/download/release.json";
static RE_APK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^PeanutsNative-(\d+\.\d+\.\d+(?:\.\d+)?)\.apk$").unwrap());
static RE_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^v[0-9A-Za-z.-]{1,40}$").unwrap());
static RE_SHA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());

pub const NO_APK: &str = "This builder's release names no Peanuts Native app to install. Install it on the device yourself, then plug it in again.";
pub const OTHER_KEY: &str = "The Peanuts Native on the device was signed with another key, so it cannot be updated in place. Nothing was \
     changed. The PC never uninstalls it: that would delete its saves and packs.";
pub const OFFLINE: &str = "Could not reach GitHub. Check the internet connection, then try again.";
pub const UNREADABLE: &str = "The newest release could not be read. Try again later.";
pub const MISMATCH: &str = "The download did not match the release, so it was thrown away. Nothing was changed. Try again.";
pub const UNSIGNED: &str = "This builder's release is not signed, so the app it names was not installed. Nothing was changed.";
pub const NOT_OURS: &str = "This builder's release is not signed with the builder's key, so the app it names was not installed. \
     Nothing was changed.";
pub const OTHER_RELEASE: &str = "The release found for this builder names another version, so the app it names was not installed. Nothing was changed.";
/// What the app's first start asks, in its order.
pub const PICKS: [&str; 2] = ["Allow access to all files", "Game folder: Peanut Roms"];
pub const TITLES: [&str; 6] = [
    "The device is ready",
    "The app",
    "The app's first start",
    "The games",
    "The saves",
    "Done",
];

fn setup(text: impl Into<String>) -> Error {
    Error::Setup(text.into())
}

// ---- Step 2: the app ----

/// release.json's peanuts_apk, every field checked, with its version and its download address (always the upstream release).
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ApkEntry {
    pub name: String,
    pub tag: String,
    pub sha256: String,
    pub version: String,
    pub url: String,
}

/// release.json's peanuts_apk; None when anything fails.
pub fn apk_entry(release: &Value) -> Option<ApkEntry> {
    let e = release.get("peanuts_apk")?.as_object()?;
    let (name, tag, sha) = (
        e.get("name")?.as_str()?,
        e.get("tag")?.as_str()?,
        e.get("sha256")?.as_str()?,
    );
    let version = RE_APK.captures(name)?[1].to_string();
    if !RE_TAG.is_match(tag) || !RE_SHA.is_match(sha) {
        return None;
    }
    Some(ApkEntry {
        name: name.into(),
        tag: tag.into(),
        sha256: sha.into(),
        version,
        url: format!("https://github.com/{UPSTREAM_REPO}/releases/download/{tag}/{name}"),
    })
}

/// What a GET of a small file gave.
pub enum Got {
    Body(Vec<u8>),
    NotFound,
    /// Any other HTTP answer.
    Refused,
    /// No connection.
    Offline,
}

/// A GET of a small file (release.json), by the self-update's HTTP client.
pub type Get<'a> = &'a dyn Fn(&str) -> Got;
/// Downloads `url` to `dest`, checks it against `sha256` and gives the file, or the words of what went wrong.
pub type Download<'a> = &'a dyn Fn(&str, &Path, &str) -> std::result::Result<PathBuf, String>;

/// The peanuts_apk of this builder's own release.json; a copy run from source, whose version has no release, reads the latest one.
/// The file is taken only when one of `keys` (the builder's update keys) signed it (`release.json.sig` beside it), and the one of
/// this builder's release only when it is this version's: an older signed release.json put there names an older app.
pub fn fetch_entry(builder: &str, get: Get<'_>, keys: &[Key]) -> Result<ApkEntry> {
    let mut urls = Vec::new();
    if base::version_key(builder).is_some() {
        urls.push((
            format!("https://github.com/davdxpx/peanuts-native-builder/releases/download/v{builder}/release.json"),
            Some(builder),
        ));
    }
    urls.push((LATEST.to_string(), None));
    for (url, version) in urls {
        let raw = match get(&url) {
            Got::Body(raw) => raw,
            Got::NotFound => continue,
            Got::Refused => return Err(setup(UNREADABLE)),
            Got::Offline => return Err(setup(OFFLINE)),
        };
        let sig = match get(&format!("{url}.sig")) {
            Got::Body(sig) => sig,
            Got::NotFound => return Err(setup(UNSIGNED)),
            Got::Refused => return Err(setup(UNREADABLE)),
            Got::Offline => return Err(setup(OFFLINE)),
        };
        if raw.len() > base::update::MAX_RELEASE {
            return Err(setup(UNREADABLE));
        }
        if !signature::check(keys, &raw, &sig) {
            return Err(setup(NOT_OURS));
        }
        // read as the Windows builder reads it: every release carries the Windows files, a Linux builder's too
        if let Some(want) = version
            && base::update::parse_release_for(&raw, false).is_none_or(|r| r.builder != want)
        {
            return Err(setup(OTHER_RELEASE));
        }
        let entry = std::str::from_utf8(&raw)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(t).ok())
            .and_then(|v| apk_entry(&v));
        return entry.ok_or_else(|| setup(NO_APK));
    }
    Err(setup(NO_APK))
}

/// The APK in the data folder's setup/, downloaded once. A download that does not match its SHA-256 is thrown away.
pub fn get_apk(entry: &ApkEntry, folder: &Path, download: Download<'_>) -> Result<PathBuf> {
    let dest = folder.join(&entry.name);
    if dest.is_file() && sha256_file(&dest, None).ok().as_deref() == Some(entry.sha256.as_str()) {
        return Ok(dest);
    }
    download(&entry.url, &dest, &entry.sha256).map_err(setup)
}

/// The package manager's Failure [...] in words.
pub fn refusal(answer: &str) -> String {
    if answer.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE") {
        return OTHER_KEY.into();
    }
    if answer.contains("NO_MATCHING_ABIS") {
        return "Peanuts Native does not run on this device: it is made for 64-bit ARM processors, and this one is not. Nothing was installed."
            .into();
    }
    if answer.contains("USER_RESTRICTED") {
        return "The device did not allow the install. On Xiaomi devices, turn on Developer options › Install via USB, then try again."
            .into();
    }
    if answer.contains("INSUFFICIENT_STORAGE") {
        return "The device has no room for the app. Free some space on it, then try again.".into();
    }
    if answer.contains("VERSION_DOWNGRADE") {
        return "The device has a newer Peanuts Native. Nothing was changed.".into();
    }
    format!("Peanuts Native was not installed. The device said: {answer}")
}

/// Fails with a game running while one runs and [`Error::AppBuilding`] while the app builds (build.running, a running job).
pub fn wait_free(adb: &Adb, transport: &str, package: &str) -> Result<()> {
    if tasks::game_busy(adb, transport, package)? {
        return Err(Error::game(
            "A game is running on the device. The PC waits until it is closed.",
        ));
    }
    if saves::app_builds(&control::read_status(adb, transport, package)?.unwrap_or_default()) {
        return Err(Error::AppBuilding(
            "The app is building a game on the device. The PC waits until it is done.".into(),
        ));
    }
    Ok(())
}

/// What step 2 did: "installed", "updated" or "already", and the version on the device now.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AppStep {
    pub done: String,
    pub version: String,
}

/// Step 2. Installs only the APK of `entry`, after its SHA-256 matched right before the install. Fails with the device's refusal
/// (another key: nothing changed, nothing uninstalled), and with a game running or [`Error::AppBuilding`] before an update that
/// would close the app during a game or a build. `apk` gets the file ([`get_apk`]); `say` gets words for the sheet.
pub fn app_step(
    adb: &Adb,
    transport: &str,
    entry: &ApkEntry,
    apk: &dyn Fn(&ApkEntry) -> Result<PathBuf>,
    say: &mut dyn FnMut(&str),
) -> Result<AppStep> {
    let pkg = control::RELEASE;
    let have = if control::packages(adb, transport)?.iter().any(|p| p == pkg) {
        devices::app_version(adb, transport, pkg)?
    } else {
        String::new()
    };
    if !have.is_empty() && version_of(&have) >= version_of(&entry.version) {
        return Ok(AppStep {
            done: "already".into(),
            version: have,
        });
    }
    if !have.is_empty() {
        wait_free(adb, transport, pkg)?;
    }
    say(&format!(
        "Getting Peanuts Native {}",
        base::shown(&entry.version)
    ));
    let path = apk(entry)?;
    if sha256_file(&path, None).ok().as_deref() != Some(entry.sha256.as_str()) {
        let _ = std::fs::remove_file(&path);
        return Err(setup(MISMATCH));
    }
    if !have.is_empty() {
        wait_free(adb, transport, pkg)?; // once more: the download may have taken a while
    }
    say(&format!(
        "{} Peanuts Native {}",
        if have.is_empty() {
            "Installing"
        } else {
            "Updating"
        },
        base::shown(&entry.version)
    ));
    match adb.install(transport, &path, Duration::from_secs(300)) {
        Ok(_) => {}
        Err(adb::Error::InstallFailed(answer)) => return Err(setup(refusal(&answer))),
        Err(e) => return Err(e.into()),
    }
    Ok(AppStep {
        done: (if have.is_empty() {
            "installed"
        } else {
            "updated"
        })
        .into(),
        version: entry.version.clone(),
    })
}

// ---- Step 3: the app's first start ----

pub fn game_folder(status: &Map<String, Value>) -> String {
    s(obj(obj(obj(status, "app"), "folders"), "game"), "path").into()
}

/// The app's own screen is in front: not Android's (the permission's), not a game.
pub fn in_front(adb: &Adb, transport: &str, package: &str) -> Result<bool> {
    let r = adb.shell(
        transport,
        "dumpsys activity activities | grep -m1 topResumedActivity",
        crate::SHELL,
    )?;
    Ok(r.out.contains(&format!(" {package}/")) && !r.out.contains("GameActivity"))
}

/// Step 3: opens the app when it has no game folder yet and waits until its first start on the device set one; then opens Settings
/// › Library for a check. Returns the folder. The app writes status.json only after a command, so the PC sends status, but only while
/// the app's own screen is in front: never over Android's permission screen, which it would push aside. Fails when the device goes
/// away, and with [`Error::Setup`]("Stopped") when `stop()` is true.
pub fn first_start(
    adb: &Adb,
    transport: &str,
    package: &str,
    stop: &dyn Fn() -> bool,
    every: Duration,
) -> Result<String> {
    let mut status = control::read_status(adb, transport, package)?.unwrap_or_default();
    if game_folder(&status).is_empty() {
        let launched = adb.shell(
            transport,
            &format!(
                "monkey -p {} -c android.intent.category.LAUNCHER 1",
                words::quote(package)
            ),
            crate::SHELL,
        )?;
        if !launched.ok()
            || launched.out.contains("No activities found")
            || launched.err.contains("No activities found")
        {
            return Err(setup(
                "Could not launch Peanuts Native automatically. Open it on the device to finish setup.",
            ));
        }
    }
    while game_folder(&status).is_empty() {
        if stop() {
            return Err(setup("Stopped"));
        }
        std::thread::sleep(every);
        if in_front(adb, transport, package)? {
            // no answer in time: asked again; a device that went away fails the read below
            let _ = control::send(
                adb,
                transport,
                package,
                "status",
                &[],
                Duration::from_secs(10),
            );
        }
        status = control::read_status(adb, transport, package)?.unwrap_or_default();
    }
    control::send(
        adb,
        transport,
        package,
        "nav",
        &[("to", "settings"), ("section", "Library")],
        crate::SHELL,
    )?;
    Ok(game_folder(&status))
}

// ---- Steps 4 and 5: the games and the saves ----

/// A choice of the sheet's step 4.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Template {
    pub key: String,
    pub label: String,
}

/// "Like my Thor" for every other known device whose games were read, the one seen last first.
pub fn templates(records: &Map<String, Value>, serial: &str) -> Vec<Template> {
    let mut known: Vec<&Map<String, Value>> = records
        .iter()
        .filter(|(s, _)| *s != serial)
        .filter_map(|(_, r)| r.as_object())
        .filter(|r| !list(obj(r, "inventory"), "games").is_empty())
        .collect();
    known.sort_by(|a, b| {
        num(b, "lastSeen")
            .partial_cmp(&num(a, "lastSeen"))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    known
        .into_iter()
        .map(|r| {
            let name = if s(r, "name").is_empty() {
                s(r, "serial")
            } else {
                s(r, "name")
            };
            Template {
                key: s(r, "serial").into(),
                label: format!("Like my {name}"),
            }
        })
        .collect()
}

fn game(tid: &str, name: &str) -> Value {
    serde_json::json!({"title_id": tid.to_uppercase(), "name": if name.is_empty() { tid } else { name }, "state": "build", "version": null})
}

/// The games of a template (its last inventory), the one whose save changed last first; games without a backup after, as listed.
pub fn template_games(
    record: &Map<String, Value>,
    played: &std::collections::HashMap<String, f64>,
) -> Vec<Value> {
    let mut games: Vec<&Map<String, Value>> = list(obj(record, "inventory"), "games")
        .iter()
        .filter_map(Value::as_object)
        .collect();
    games.sort_by(|a, b| {
        let p = |g: &Map<String, Value>| {
            played
                .get(&s(g, "title_id").to_uppercase())
                .copied()
                .unwrap_or(0.0)
        };
        p(b).partial_cmp(&p(a)).unwrap_or(std::cmp::Ordering::Equal)
    });
    games
        .into_iter()
        .map(|g| game(s(g, "title_id"), s(g, "name")))
        .collect()
}

/// Every game the PC has a pack or files of, by name: for picking by hand.
pub fn library_games(records: &[Map<String, Value>]) -> Vec<Value> {
    let mut seen: BTreeMap<String, Value> = BTreeMap::new();
    for r in records {
        let app = s(r, "app").to_uppercase();
        if !app.is_empty() && !seen.contains_key(&app) {
            seen.insert(app.clone(), game(&app, s(r, "name")));
        }
    }
    let mut out: Vec<Value> = seen.into_values().collect();
    out.sort_by_key(|g| g["name"].as_str().unwrap_or("").to_lowercase());
    out
}

/// Step 4: the plan for the new device. `ticked`: in the order given, each game that fits while [`KEEP`] of the device's space
/// stays free (a template); otherwise none (picked by hand). A game that needs the firmware's fonts gets a note.
pub fn games_plan(
    device: &PlanDevice,
    whole: u64,
    games: Vec<Value>,
    records: &[Map<String, Value>],
    ticked: bool,
) -> Plan {
    let d = PlanDevice {
        games,
        leftovers: vec![],
        keep: (whole as f64 * KEEP) as u64,
        ..device.clone()
    };
    let mut p = tasks::plan(&[d], records);
    for line in &mut p.lines {
        if line.why.starts_with("Needs ") {
            line.why = if ticked {
                "Would leave less than 10 % free".into()
            } else {
                String::new()
            };
        }
        line.ticked = line.ticked && ticked;
        let size = if line.size > 0 {
            crate::transfers::size_words(line.size)
        } else {
            String::new()
        };
        let doing = if line.build { "Build and copy" } else { "Copy" };
        line.words = [
            line.why.as_str(),
            if line.can { doing } else { "" },
            if line.can { size.as_str() } else { "" },
        ]
        .into_iter()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    }
    p.notes = fonts_notes(&p.lines);
    p
}

pub fn fonts_notes(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .filter(|l| l.kind == "game" && l.ticked && NEED_FONTS.contains(&l.title_id.as_str()))
        .map(|l| format!("{} needs the console's own fonts. The app asks for the firmware when you start it.", l.name))
        .collect()
}

/// Step 5, on a thread: Bring my saves for each ticked game with a backup on the PC, the newest save of any device. Ticked only when
/// the device has no save of that game; one it has can not be ticked at all, so it is never replaced.
pub fn saves_lines(
    adb: &Adb,
    data: &Path,
    transport: &str,
    package: &str,
    lines: &[Line],
) -> Result<Vec<Line>> {
    let mut out = Vec::new();
    for line in lines
        .iter()
        .filter(|l| l.kind == "game" && l.ticked && l.can)
    {
        let found = saves::backups(data, &line.title_id);
        let Some(b) = found.first() else { continue };
        let has = saves::has_save(adb, transport, package, &line.title_id)?;
        let own = "The device has a save of its own. It stays as it is";
        let when = saves::when(b.changed, None);
        let mut low = when.chars();
        let low = low.next().map_or_else(String::new, |f| {
            f.to_lowercase().collect::<String>() + low.as_str()
        });
        out.push(Line {
            key: format!("{}/saves/{}", line.serial, line.title_id),
            kind: "saves".into(),
            serial: line.serial.clone(),
            device: line.device.clone(),
            picture: line.picture.clone(),
            package: package.into(),
            title_id: line.title_id.clone(),
            name: line.name.clone(),
            backup: b.id.clone(),
            ticked: !has,
            can: !has,
            why: if has { own.into() } else { String::new() },
            words: if has {
                own.into()
            } else {
                format!("From the {}, {low}", b.device)
            },
            ..Line::default()
        });
    }
    Ok(out)
}

pub fn saves_top(lines: &[Line]) -> String {
    let n = lines.iter().filter(|l| l.ticked && l.can).count();
    if n > 0 {
        format!("Bring {n} save{}", if n != 1 { "s" } else { "" })
    } else if lines.is_empty() {
        String::new()
    } else {
        "No saves to bring".into()
    }
}

/// A setup task's row, as step 6 follows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub kind: String,
    pub state: String,
    pub size: u64,
}

/// Step 6: "The Pixel is ready: 6 games, 41.0 GB", from the setup's tasks once they settled.
pub fn done_words(name: &str, rows: &[TaskRow]) -> String {
    let copies: Vec<&TaskRow> = rows.iter().filter(|r| r.kind == "copy").collect();
    let ok: Vec<&&TaskRow> = copies.iter().filter(|r| r.state == "copied").collect();
    if ok.len() < copies.len() {
        return format!(
            "The {name} is set up with {} of {} games. The Tasks list says why the others did not finish",
            ok.len(),
            copies.len()
        );
    }
    let n = ok.len();
    if n == 0 {
        return format!("The {name} is ready");
    }
    format!(
        "The {name} is ready: {n} game{}, {}",
        if n != 1 { "s" } else { "" },
        tasks::gb(ok.iter().map(|r| r.size).sum::<u64>() as f64)
    )
}

// ---- The window's side ----

/// Device work the open sheet asks for; its answer goes back to the [`Sheet`] method of the same name.
#[derive(Clone, Debug, PartialEq)]
pub enum SheetJob {
    /// [`app_step`], then [`Sheet::app_done`].
    App { transport: String },
    /// [`first_start`], then [`Sheet::first_start_done`].
    FirstStart { transport: String },
    /// [`saves_lines`], then [`Sheet::saves_done`].
    Saves { transport: String, lines: Vec<Line> },
}

/// One step's row on the sheet.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Step {
    pub n: u8,
    pub title: String,
    pub words: String,
    /// done, now, bad or next.
    pub state: String,
}

/// The setup sheet of one device. A step that loses the device goes back to step 1 and carries on when it comes back.
#[derive(Clone, Debug, Default)]
pub struct Sheet {
    pub serial: String,
    pub name: String,
    pub step: u8,
    pub busy: bool,
    /// Why a step did not happen; Try again clears it.
    pub bad: String,
    pub words: BTreeMap<u8, String>,
    pub templates: Vec<Template>,
    /// The template picked ("" to pick by hand).
    pub template: String,
    pub lines: Vec<Line>,
    pub saves: Vec<Line>,
    pub notes: Vec<String>,
    pub top: String,
    pub done: String,
    /// The tasks Start put on the list.
    pub ids: Vec<String>,
    pub plan: Option<Plan>,
    rows: BTreeMap<String, TaskRow>,
}

impl Sheet {
    pub fn open(hub: &Hub, serial: &str) -> Option<Self> {
        let record = hub.record(serial)?;
        let name = if s(record, "name").is_empty() {
            serial.to_string()
        } else {
            s(record, "name").to_string()
        };
        let mut picks = templates(&hub.records, serial);
        let template = picks.first().map(|t| t.key.clone()).unwrap_or_default();
        picks.push(Template {
            key: String::new(),
            label: "Pick by hand".into(),
        });
        Some(Self {
            serial: serial.into(),
            name,
            step: 1,
            templates: picks,
            template,
            ..Self::default()
        })
    }

    pub fn steps(&self) -> Vec<Step> {
        TITLES
            .iter()
            .enumerate()
            .map(|(i, title)| {
                let n = i as u8 + 1;
                let state = if n < self.step || (n == 6 && !self.done.is_empty()) {
                    "done"
                } else if n == self.step {
                    if self.bad.is_empty() { "now" } else { "bad" }
                } else {
                    "next"
                };
                Step {
                    n,
                    title: (*title).into(),
                    words: self.words.get(&n).cloned().unwrap_or_default(),
                    state: state.into(),
                }
            })
            .collect()
    }

    /// Runs the step the sheet is at, when it runs by itself (1 to 3) and nothing runs yet. Call it whenever the hub's devices
    /// changed, and after a wait.
    pub fn go(&mut self, hub: &Hub) -> Option<SheetJob> {
        if self.busy || !self.bad.is_empty() || self.step > 3 {
            return None;
        }
        let transport = hub.transport(&self.serial);
        if transport.is_empty() {
            if self.step > 1 {
                self.step = 1;
                self.words.insert(
                    1,
                    format!(
                        "Plug the {} in again. The setup carries on from here",
                        self.name
                    ),
                );
            } else if !self.words.contains_key(&1) {
                self.words.insert(
                    1,
                    format!("Plug the {} in and allow USB debugging on it", self.name),
                );
            }
            return None;
        }
        if self.step == 1 {
            self.step = 2;
            self.words
                .insert(1, "USB debugging is on and this PC is allowed".into());
        }
        self.busy = true;
        if self.step == 2 {
            Some(SheetJob::App { transport })
        } else {
            self.words.insert(
                3,
                format!("On the {}, go through the app's first start", self.name),
            );
            Some(SheetJob::FirstStart { transport })
        }
    }

    /// The device went away during a step: back to step 1, which carries on when it comes back.
    fn gone(&self, hub: &Hub, e: &Error) -> bool {
        e.is_adb() && !matches!(e, Error::Setup(_)) && hub.transport(&self.serial).is_empty()
    }

    /// Step 2's answer. Returns true when the device's apps should be read again ([`refresh`]); a wait (a game, the app's build) is
    /// tried again after [`tasks::RECHECK`] s with [`Sheet::go`].
    pub fn app_done(&mut self, hub: &Hub, got: Result<AppStep>) -> bool {
        self.busy = false;
        match got {
            Err(e) if e.game_running() || matches!(e, Error::AppBuilding(_)) => {
                self.words.insert(2, e.to_string());
                false
            }
            Err(e) if self.gone(hub, &e) => false,
            Err(e) => {
                self.bad = e.to_string();
                self.words.insert(2, e.to_string());
                false
            }
            Ok(got) => {
                let words = match got.done.as_str() {
                    "installed" => {
                        format!("Peanuts Native {} is installed", base::shown(&got.version))
                    }
                    "updated" => format!("Updated to Peanuts Native {}", base::shown(&got.version)),
                    _ => format!(
                        "Peanuts Native {} is on it already",
                        base::shown(&got.version)
                    ),
                };
                self.words.insert(2, words);
                self.step = 3;
                got.done != "already"
            }
        }
    }

    /// Step 3's answer; on to step 4, whose plan the window makes with [`Sheet::make_plan`].
    pub fn first_start_done(&mut self, hub: &Hub, got: Result<String>) {
        self.busy = false;
        match got {
            Err(e) if self.gone(hub, &e) => {}
            Err(e) => {
                self.bad = e.to_string();
                self.words.insert(
                    3,
                    format!(
                        "The app's first start could not be followed. {}",
                        e.text().trim_end_matches('.')
                    ),
                );
            }
            Ok(folder) => {
                let name = folder
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_string();
                self.words.insert(3, format!("Game folder: {name}"));
                self.step = 4;
            }
        }
    }

    /// Try again, after a step said why it did not happen.
    pub fn retry(&mut self, hub: &Hub) -> Option<SheetJob> {
        if self.bad.is_empty() {
            return None;
        }
        self.bad.clear();
        self.go(hub)
    }

    /// Step 4's plan, from the template picked or the library, with the library's records as the Tasks list judged them.
    pub fn make_plan(&mut self, hub: &Hub, data: &Path, records: &[Map<String, Value>]) {
        let record = hub.record(&self.serial).cloned().unwrap_or_default();
        let device = PlanDevice {
            serial: self.serial.clone(),
            name: self.name.clone(),
            picture: picture(&format!("{} {}", s(&record, "maker"), s(&record, "model"))).into(),
            package: control::RELEASE.into(),
            free: crate::devices::game_storage_free(&record),
            connected: true,
            ..PlanDevice::default()
        };
        let template = (!self.template.is_empty())
            .then(|| hub.record(&self.template).cloned())
            .flatten();
        let games = match &template {
            Some(t) => template_games(t, &saves::last_played(data, &self.template)),
            None => library_games(records),
        };
        let p = games_plan(
            &device,
            num(&record, "whole") as u64,
            games,
            records,
            template.is_some(),
        );
        self.lines = p.lines.clone();
        self.notes = p.notes.clone();
        self.top = tasks::summary(&p);
        self.plan = Some(p);
    }

    /// A template ("Like my Thor") or "" to pick by hand.
    pub fn pick(&mut self, hub: &Hub, data: &Path, records: &[Map<String, Value>], key: &str) {
        if self.step == 4 {
            self.template = key.into();
            self.make_plan(hub, data, records);
        }
    }

    pub fn tick(&mut self, key: &str, on: bool) {
        if self.busy || !(self.step == 4 || self.step == 5) {
            return;
        }
        let which = if self.step == 4 {
            &mut self.lines
        } else {
            &mut self.saves
        };
        for line in which.iter_mut().filter(|l| l.key == key) {
            line.ticked = on && line.can;
        }
        if self.step == 4 {
            self.notes = fonts_notes(&self.lines);
            let mut p = self.plan.clone().unwrap_or_default();
            p.lines = self.lines.clone();
            self.top = tasks::summary(&p);
        } else {
            self.top = saves_top(&self.saves);
        }
    }

    /// Step 4 to 5: the saves of the chosen games, read on the device (None when it is not plugged in: none are brought).
    pub fn next_to_saves(&mut self, hub: &Hub) -> Option<SheetJob> {
        if self.busy || self.step != 4 || self.plan.is_none() {
            return None;
        }
        let on: Vec<&Line> = self.lines.iter().filter(|l| l.ticked && l.can).collect();
        let n = on.len();
        let mut words = format!("{n} game{}", if n != 1 { "s" } else { "" });
        if n > 0 {
            words += &format!(
                ", {}",
                tasks::gb(on.iter().map(|l| l.size).sum::<u64>() as f64)
            );
        }
        self.words.insert(4, words);
        self.step = 5;
        let transport = hub.transport(&self.serial);
        if transport.is_empty() {
            self.saves_done(Err(Error::adb("It is not plugged in")));
            return None;
        }
        self.busy = true;
        Some(SheetJob::Saves {
            transport,
            lines: self.lines.clone(),
        })
    }

    pub fn saves_done(&mut self, got: Result<Vec<Line>>) {
        self.busy = false;
        match got {
            Err(e) => {
                self.saves.clear();
                self.top = format!(
                    "The saves on the {} could not be read, so none are brought. {e}",
                    self.name
                );
            }
            Ok(lines) => {
                self.top = saves_top(&lines);
                self.saves = lines;
            }
        }
    }

    /// Step 5 to 6, Start: the plan to put on the Tasks list. Hand the ids of its tasks to [`Sheet::started`].
    pub fn start(&mut self) -> Option<Plan> {
        if self.busy || self.step != 5 {
            return None;
        }
        let words = saves_top(&self.saves);
        self.words.insert(
            5,
            if words.is_empty() {
                "No saves to bring".into()
            } else {
                words
            },
        );
        let mut p = self.plan.clone().unwrap_or_default();
        p.lines = self.lines.iter().chain(&self.saves).cloned().collect();
        self.step = 6;
        Some(p)
    }

    pub fn started(&mut self, ids: Vec<String>) {
        self.ids = ids;
        self.rows.clear();
    }

    /// Step 6 follows the setup's tasks; once all settled, it says how the device came out. `rows`: the Tasks list's rows by id.
    pub fn tasks_changed(&mut self, rows: &BTreeMap<String, TaskRow>) {
        if self.step != 6 || !self.done.is_empty() {
            return;
        }
        for ident in &self.ids {
            if let Some(r) = rows.get(ident) {
                self.rows.insert(ident.clone(), r.clone());
            }
        }
        let rows: Vec<TaskRow> = self.rows.values().cloned().collect();
        if rows
            .iter()
            .all(|r| tasks::SETTLED.contains(&r.state.as_str()))
        {
            self.done = done_words(&self.name, &rows);
            self.words.insert(6, self.done.clone());
        } else {
            let left = rows
                .iter()
                .filter(|r| !tasks::SETTLED.contains(&r.state.as_str()))
                .count();
            self.words.insert(
                6,
                format!(
                    "{left} task{} to go. The Tasks list carries on when you close this, also after the cable was pulled",
                    if left != 1 { "s" } else { "" }
                ),
            );
        }
    }
}

/// On a thread after an install: the device's apps read again ([`devices::probe`]); hand the answer to [`refreshed`].
pub fn refresh(adb: &Adb, transport: &str) -> Result<devices::Probe> {
    devices::probe(adb, transport, control::RELEASE)
}

/// The device's apps after an install; its games are read once the hub says it is ready.
pub fn refreshed(hub: &mut Hub, serial: &str, transport: &str, got: Result<devices::Probe>) {
    let Ok(got) = got else { return };
    let mut probe = got;
    let Some(mut record) = hub.record(serial).cloned() else {
        return;
    };
    // the device keeps its app; only one that had none (or had lost it before) takes the app just installed
    let stored = s(&record, "app").to_string();
    let listed = |apps: &[devices::App]| apps.iter().any(|a| a.package == stored);
    let had = listed(
        &serde_json::from_value::<Vec<devices::App>>(
            record.get("apps").cloned().unwrap_or_default(),
        )
        .unwrap_or_default(),
    );
    probe.app = if stored.is_empty() || !had && !listed(&probe.apps) {
        choose_app(&probe.apps, control::RELEASE)
    } else {
        stored
    };
    record.insert("apps".into(), serde_json::json!(probe.apps));
    record.insert("free".into(), serde_json::json!(probe.free));
    record.insert("whole".into(), serde_json::json!(probe.whole));
    record.insert("storages".into(), serde_json::json!(probe.storages));
    record.insert("app".into(), serde_json::json!(probe.app));
    record.insert(
        "appVersion".into(),
        serde_json::json!(
            probe
                .apps
                .iter()
                .find(|a| a.package == probe.app)
                .map_or("", |a| a.version.as_str())
        ),
    );
    let ready = app_state(&record) == "ready";
    hub.records.insert(serial.into(), Value::Object(record));
    hub.refresh_record(serial);
    if ready {
        hub.device_ready(serial, transport, &probe.app);
    }
}

/// The cards' Update Peanuts Native: step 2 alone. It waits while a game runs or the app builds, and tries again every
/// [`tasks::RECHECK`] s while the device is plugged in.
#[derive(Default)]
pub struct Updates {
    /// serial → the card's words while it runs or waits.
    pub words: BTreeMap<String, String>,
    waiting: std::collections::HashSet<String>,
}

impl Updates {
    /// The transport to run [`app_step`] on, or None while one runs or the device is away.
    pub fn update(&mut self, hub: &Hub, serial: &str) -> Option<String> {
        if self.words.contains_key(serial) && !self.waiting.contains(serial) {
            return None; // it runs
        }
        self.waiting.remove(serial);
        let transport = hub.transport(serial);
        if transport.is_empty() {
            self.words.remove(serial);
            return None;
        }
        self.words.insert(serial.into(), "Updating".into());
        Some(transport)
    }

    /// The answer: a toast (None while it waits: call [`Updates::update`] again after [`tasks::RECHECK`] s), and whether the
    /// device's apps should be read again.
    pub fn done(
        &mut self,
        hub: &Hub,
        serial: &str,
        got: Result<AppStep>,
    ) -> (Option<String>, bool) {
        match got {
            Err(e) if e.game_running() || matches!(e, Error::AppBuilding(_)) => {
                let words = if e.game_running() {
                    "Waits until the game is closed"
                } else {
                    "Waits until the app's build is done"
                };
                self.words.insert(serial.into(), words.into());
                self.waiting.insert(serial.into());
                (None, false)
            }
            Err(e) => {
                self.words.remove(serial);
                (
                    Some(format!(
                        "Peanuts Native was not updated. {}",
                        e.text().trim_end_matches('.')
                    )),
                    false,
                )
            }
            Ok(got) => {
                self.words.remove(serial);
                let name = hub.record(serial).map_or("device", |r| s(r, "name"));
                (
                    Some(format!(
                        "Peanuts Native {} is on the {name}",
                        base::shown(&got.version)
                    )),
                    got.done != "already",
                )
            }
        }
    }
}
