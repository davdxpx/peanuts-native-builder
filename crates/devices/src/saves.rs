// Developed by @davdxpx
//! Saves (docs/plan/saves.md): every device's saves backed up on the PC, any backup put back on a device, through adb only.
//!
//! The store, in the data folder's `saves/`:
//! - `objects/<sha256>`: each file once, by its content;
//! - `<TITLE ID>/<serial>/<time>.json`: one backup of a game on a device, `{"files": {path: {sha256, size, time}}, ...}`;
//! - `seen.json`: `{serial: {title_id: {"id": the backup the PC last saw on the device or gave it, "no": a save from another device
//!   the user did not want there}}}`.
//!
//! A path is relative to the app's saves/ folder: `<TITLE ID>/...`, `<TITLE ID>_device/...` (the device save),
//! `<TITLE ID>_user_<uid>/...` (the app's other users). These are the save's parts; each is backed up and put back whole.
//!
//! Nothing here deletes anything on a device but a save part it replaces, after backing it up, and its own `<part>.tmp`.

use crate::transfers::{cmd, device_path, sh, sha_on_device, tree};
use crate::{Adb, Error, Result, devices, list, num, obj, s, sha256_file, tasks, truthy};
use adb::{Sync, control, words};
use base::{SavesIndex, Seen};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Duration;

/// Every backup of the last 7 days, then one a day up to 30 days, then one a month.
pub const DAYS_ALL: f64 = 7.0;
pub const DAYS_DAILY: f64 = 30.0;
/// As the app makes its own folders and files: the app reaches them through the group.
pub const DIR_MODE: &str = "2770";
pub const FILE_MODE: u32 = 0o660;
/// A save part: no . in the name, unlike the app's .lock, .old, .pend1, .restore ...
static RE_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9A-Fa-f]{16})(_[\w-]+)?$").unwrap());
static RE_IDENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w.-]+/[\w-]+$").unwrap());
static RE_OBJECT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());

/// One change of the store at a time: a backup never meets a clean-up of unused files.
static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- The store ----

pub fn store(data: &Path) -> PathBuf {
    data.join("saves")
}

pub fn objects(data: &Path) -> PathBuf {
    store(data).join("objects")
}

/// One backup: its record as the file holds it, and its id (`<serial>/<time>`).
#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub id: String,
    pub rec: Map<String, Value>,
}

impl Backup {
    pub fn files(&self) -> &Map<String, Value> {
        obj(&self.rec, "files")
    }

    pub fn made(&self) -> f64 {
        num(&self.rec, "made")
    }

    pub fn changed(&self) -> f64 {
        num(&self.rec, "changed")
    }

    /// {path: sha256}.
    fn content(&self) -> BTreeMap<String, String> {
        self.files()
            .iter()
            .map(|(p, f)| {
                (
                    p.clone(),
                    f.as_object().map_or("", |f| s(f, "sha256")).to_string(),
                )
            })
            .collect()
    }

    /// {path: (size, time)}.
    fn stats(&self) -> BTreeMap<String, (u64, u64)> {
        self.files()
            .iter()
            .map(|(p, f)| {
                let f = f.as_object().cloned().unwrap_or_default();
                (p.clone(), (num(&f, "size") as u64, num(&f, "time") as u64))
            })
            .collect()
    }
}

fn read_rec(path: &Path) -> Option<Map<String, Value>> {
    match base::read_json::<Value>(path)? {
        Ok(Value::Object(m)) if m.get("files").is_some_and(Value::is_object) => Some(m),
        _ => None,
    }
}

fn write_rec(path: &Path, rec: &Map<String, Value>) -> Result<()> {
    base::write_json(path, rec, 1)
        .map_err(|e| Error::Save(format!("The backup could not be written ({e})")))
}

fn dirs(path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fn jsons(path: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(path)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

fn stem(p: &Path) -> String {
    p.file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The backups of a game (of one device, or of all for ""), newest made first. A file that cannot be read is left out.
pub fn records(data: &Path, title_id: &str, serial: &str) -> Vec<Backup> {
    let top = store(data).join(title_id.to_uppercase());
    let folders = if serial.is_empty() {
        dirs(&top)
    } else {
        vec![top.join(base::serial_dir(serial))]
    };
    let mut found: Vec<Backup> = folders
        .iter()
        .flat_map(|f| jsons(f))
        .filter_map(|path| {
            let rec = read_rec(&path)?;
            Some(Backup {
                id: format!("{}/{}", file_name(path.parent()?), stem(&path)),
                rec,
            })
        })
        .collect();
    found.sort_by(|a, b| {
        (b.made(), &b.id)
            .partial_cmp(&(a.made(), &a.id))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    found
}

fn load(data: &Path, title_id: &str, ident: &str) -> Result<Backup> {
    if !RE_IDENT.is_match(ident) || ident.contains("..") {
        return Err(Error::Save("That backup is not known".into()));
    }
    let rec = read_rec(
        &store(data)
            .join(title_id.to_uppercase())
            .join(format!("{ident}.json")),
    )
    .ok_or_else(|| Error::Save("That backup is no longer on the PC".into()))?;
    Ok(Backup {
        id: ident.into(),
        rec,
    })
}

fn index_file(data: &Path) -> PathBuf {
    store(data).join("seen.json")
}

/// {title_id: {"id", "no"}}: the backup the PC last saw on the device or gave it, and the other device's save the user turned down.
pub fn seen(data: &Path, serial: &str) -> BTreeMap<String, Seen> {
    SavesIndex::load(&index_file(data)).seen(serial)
}

fn see_now(data: &Path, serial: &str, title_id: &str, ident: Option<&str>, no: Option<&str>) {
    let mut index = SavesIndex::load(&index_file(data));
    index.see(serial, title_id, ident, no);
    let _ = index.save(&index_file(data));
}

/// Notes the backup the device holds now (`ident`) or the save the user did not want on it (`no`).
pub fn see(data: &Path, serial: &str, title_id: &str, ident: Option<&str>, no: Option<&str>) {
    let _held = lock();
    see_now(data, serial, title_id, ident, no);
}

/// The backup times the rule keeps: all of the last 7 days, then the newest of each day up to 30 days, then the newest of each
/// month.
pub fn keep(times: &[f64], now: f64) -> Vec<f64> {
    let mut sorted = times.to_vec();
    sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let (mut kept, mut days, mut months) = (Vec::new(), HashSet::new(), HashSet::new());
    for t in sorted {
        let (age, day) = (now - t, crate::local_date(t));
        if age < DAYS_ALL * 86400.0 {
            kept.push(t);
        } else if age < DAYS_DAILY * 86400.0 {
            if days.insert(day) {
                kept.push(t);
            }
        } else {
            use chrono::Datelike;
            if months.insert((day.year(), day.month())) {
                kept.push(t);
            }
        }
    }
    kept
}

/// The keep rule for one game on one device, then the files no backup names any more. Only on the PC.
pub fn prune(data: &Path, title_id: &str, serial: &str, now: f64) {
    let _held = lock();
    prune_now(data, title_id, serial, now);
}

fn prune_now(data: &Path, title_id: &str, serial: &str, now: f64) {
    let tid = title_id.to_uppercase();
    let recs = records(data, &tid, serial);
    let kept = keep(&recs.iter().map(Backup::made).collect::<Vec<_>>(), now);
    // the save a device holds now stays, whatever its age: "Continue on another device" compares with it
    let index = SavesIndex::load(&index_file(data));
    let held: HashSet<String> = index
        .0
        .keys()
        .flat_map(|serial| index.seen(serial).into_iter())
        .filter(|(t, _)| *t == tid)
        .filter_map(|(_, e)| e.id)
        .collect();
    for r in &recs {
        if !kept.contains(&r.made()) && !held.contains(&r.id) {
            let _ = std::fs::remove_file(store(data).join(&tid).join(format!("{}.json", r.id)));
        }
    }
    let mut used = HashSet::new();
    for game in dirs(&store(data)) {
        for device in dirs(&game) {
            for path in jsons(&device) {
                if let Some(rec) = read_rec(&path) {
                    used.extend(
                        obj(&rec, "files")
                            .values()
                            .filter_map(|f| f.get("sha256")?.as_str().map(str::to_string)),
                    );
                }
            }
        }
    }
    for o in std::fs::read_dir(objects(data))
        .map(|r| r.flatten().collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let name = o.file_name().to_string_lossy().into_owned();
        if RE_OBJECT.is_match(&name) && !used.contains(&name) {
            let _ = std::fs::remove_file(o.path());
        }
    }
}

/// The store's size, its backups and the games they are of.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Space {
    pub size: u64,
    pub backups: usize,
    pub games: usize,
}

pub fn space(data: &Path) -> Space {
    fn walk(
        p: &Path,
        depth: usize,
        game: Option<&str>,
        out: &mut Space,
        games: &mut HashSet<String>,
    ) {
        let Ok(entries) = std::fs::read_dir(p) else {
            return;
        };
        for e in entries.flatten() {
            let path = e.path();
            let Ok(ft) = e.file_type() else {
                continue;
            };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if depth == 0 {
                    let g = (name != "objects").then_some(name.as_str());
                    walk(&path, 1, g, out, games);
                } else if depth == 1 && game.is_some() {
                    walk(&path, 2, game, out, games);
                } else {
                    walk(&path, depth + 1, None, out, games);
                }
            } else {
                out.size += e.metadata().map_or(0, |m| m.len());
                if depth == 2
                    && name.ends_with(".json")
                    && let Some(g) = game
                {
                    out.backups += 1;
                    games.insert(g.to_string());
                }
            }
        }
    }
    let mut out = Space::default();
    let mut games = HashSet::new();
    walk(&store(data), 0, None, &mut out, &mut games);
    out.games = games.len();
    out
}

/// A backup as the Saves list shows it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct BackupRow {
    pub id: String,
    pub title_id: String,
    pub serial: String,
    /// Its name on this PC.
    pub device: String,
    pub made: f64,
    /// When the save last changed.
    pub changed: f64,
    pub size: u64,
    /// Files.
    pub count: usize,
    /// "" or "before": made before a save was put on it.
    pub why: String,
}

/// The backups of a game from every device, newest save first.
pub fn backups(data: &Path, title_id: &str) -> Vec<BackupRow> {
    let names: HashMap<String, String> = devices::load(&devices::devices_file(data))
        .into_iter()
        .map(|d| {
            let name = if s(&d, "name").is_empty() {
                s(&d, "serial")
            } else {
                s(&d, "name")
            };
            (s(&d, "serial").to_string(), name.to_string())
        })
        .collect();
    let mut out: Vec<BackupRow> = records(data, title_id, "")
        .into_iter()
        .map(|r| {
            let serial = s(&r.rec, "serial").to_string();
            BackupRow {
                title_id: title_id.to_uppercase(),
                device: names
                    .get(&serial)
                    .cloned()
                    .unwrap_or_else(|| serial.clone()),
                made: r.made(),
                changed: r.changed(),
                size: r
                    .files()
                    .values()
                    .map(|f| f.get("size").and_then(Value::as_u64).unwrap_or(0))
                    .sum(),
                count: r.files().len(),
                why: s(&r.rec, "why").into(),
                serial,
                id: r.id,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        (b.changed, b.made)
            .partial_cmp(&(a.changed, a.made))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out
}

/// {title_id: when its save last changed} on the device, from its backups.
pub fn last_played(data: &Path, serial: &str) -> HashMap<String, f64> {
    let mut out: HashMap<String, f64> = HashMap::new();
    for game in dirs(&store(data)) {
        let tid = file_name(&game);
        if !RE_PART.is_match(&tid) {
            continue;
        }
        for path in jsons(&game.join(base::serial_dir(serial))) {
            if let Some(rec) = read_rec(&path) {
                let e = out.entry(tid.to_uppercase()).or_insert(0.0);
                *e = e.max(num(&rec, "changed"));
            }
        }
    }
    out
}

// ---- The device ----

pub fn saves_dir(package: &str) -> String {
    format!("{}/saves", control::app_dir(package))
}

/// The device's own serial (ro.serialno): a device over Wi-Fi has its address as adb's name.
pub fn serial_of(adb: &Adb, transport: &str) -> Result<String> {
    let out = adb
        .shell(transport, "getprop ro.serialno", crate::SHELL)?
        .out;
    Ok(if out.trim().is_empty() {
        transport.to_string()
    } else {
        out.trim().to_string()
    })
}

/// status.json says the app builds or prepares a game.
pub fn app_builds(status: &Map<String, Value>) -> bool {
    truthy(obj(status, "build"), "running")
        || s(obj(status, "job"), "state") == "running"
        || list(status, "library")
            .iter()
            .filter_map(Value::as_object)
            .any(|r| s(r, "state") == "building")
}

/// The games whose save is in a folder picked in the app, as the app reports it (a library row's "picked"). Without the report the
/// PC knows only the app's own saves/ folder: it never looks for a save anywhere else.
pub fn picked(status: &Map<String, Value>) -> HashSet<String> {
    list(status, "library")
        .iter()
        .filter_map(Value::as_object)
        .filter(|r| r.get("picked") == Some(&Value::Bool(true)))
        .map(|r| {
            r.get("title_id")
                .map_or_else(String::new, |t| {
                    t.as_str().map_or_else(|| t.to_string(), str::to_string)
                })
                .to_uppercase()
        })
        .collect()
}

fn building() -> Error {
    Error::AppBuilding(
        "The app is building a game on the device. The PC waits until it is done.".into(),
    )
}

/// status.json, when no game runs and the app does not build. `fresh`: the app writes it anew first (a command, sent only when no
/// game runs).
fn ready(adb: &Adb, transport: &str, package: &str, fresh: bool) -> Result<Map<String, Value>> {
    if tasks::game_busy(adb, transport, package)? {
        return Err(Error::game(
            "A game is running on the device. The PC waits until it is closed.",
        ));
    }
    if fresh {
        // no answer: the file as it is
        if let Err(e @ adb::Error::GameRunning(_)) = control::send(
            adb,
            transport,
            package,
            "status",
            &[],
            Duration::from_secs(15),
        ) {
            return Err(e.into());
        }
    }
    let status = control::read_status(adb, transport, package)?.unwrap_or_default();
    if app_builds(&status) {
        return Err(building());
    }
    Ok(status)
}

/// {title_id: the names of its save parts} in the app's saves/ folder.
fn parts(sync: &mut Sync, package: &str) -> Result<BTreeMap<String, Vec<String>>> {
    let mut found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for e in sync.listdir(&saves_dir(package))? {
        if let Some(c) = RE_PART.captures(&e.name)
            && e.stat.is_dir()
        {
            found
                .entry(c[1].to_uppercase())
                .or_default()
                .push(e.name.clone());
        }
    }
    Ok(found)
}

fn files(sync: &mut Sync, package: &str, names: &[String]) -> Result<BTreeMap<String, (u64, u64)>> {
    let root = saves_dir(package);
    let mut sorted = names.to_vec();
    sorted.sort();
    let mut out = BTreeMap::new();
    for n in sorted {
        for (rel, v) in tree(sync, &format!("{root}/{n}"))?.unwrap_or_default() {
            out.insert(format!("{n}/{rel}"), v);
        }
    }
    Ok(out)
}

/// The device has a save of the game in the app's folder.
pub fn has_save(adb: &Adb, transport: &str, package: &str, title_id: &str) -> Result<bool> {
    let mut sync = adb.sync(transport, Duration::from_secs(60), true)?;
    let names = parts(&mut sync, package)?
        .remove(&title_id.to_uppercase())
        .unwrap_or_default();
    Ok(!files(&mut sync, package, &names)?.is_empty())
}

/// What a backup did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BackedUp {
    /// The new backups (a save as it was at the last backup makes none).
    pub made: Vec<Backup>,
    /// {title_id: why}: games left out because adb may not read their save.
    pub left: BTreeMap<String, String>,
    /// {title_id: the id of the backup that holds the device's save now}.
    pub looked: BTreeMap<String, String>,
}

/// The saves that changed since the last backup. Fails with a game running while one runs and [`Error::AppBuilding`] while the app
/// builds, before anything is read. A game whose save is in a folder picked in the app is left out, and so is one adb may not read.
/// `title_ids`: only these games; `why`: "" or "before".
pub fn backup(
    adb: &Adb,
    data: &Path,
    transport: &str,
    package: &str,
    title_ids: Option<&[&str]>,
    why: &str,
) -> Result<BackedUp> {
    let serial = serial_of(adb, transport)?;
    backup_as(adb, data, transport, package, &serial, title_ids, why)
}

/// [`backup`] for a device whose own serial is known.
pub fn backup_as(
    adb: &Adb,
    data: &Path,
    transport: &str,
    package: &str,
    serial: &str,
    title_ids: Option<&[&str]>,
    why: &str,
) -> Result<BackedUp> {
    let _held = lock();
    backup_now(adb, data, transport, package, serial, title_ids, why)
}

fn backup_now(
    adb: &Adb,
    data: &Path,
    transport: &str,
    package: &str,
    serial: &str,
    title_ids: Option<&[&str]>,
    why: &str,
) -> Result<BackedUp> {
    let status = ready(adb, transport, package, false)?;
    let (skip, root) = (picked(&status), saves_dir(package));
    let wanted: Option<HashSet<String>> =
        title_ids.map(|t| t.iter().map(|t| t.to_uppercase()).collect());
    let mut out = BackedUp::default();
    let mut sync = adb.sync(transport, Duration::from_secs(60), true)?;
    for (tid, names) in parts(&mut sync, package)? {
        if wanted.as_ref().is_some_and(|w| !w.contains(&tid)) || skip.contains(&tid) {
            continue;
        }
        let found = files(&mut sync, package, &names)?;
        if found.is_empty() {
            continue;
        }
        match backup_one(
            adb, data, transport, &mut sync, &root, serial, package, &tid, &found, why,
        ) {
            Err(Error::Unreadable(why)) => {
                out.left.insert(tid, why); // the other games are still backed up
            }
            Err(e) => return Err(e),
            Ok((rec, ident)) => {
                see_now(data, serial, &tid, Some(&ident), None);
                out.looked.insert(tid, ident);
                out.made.extend(rec);
            }
        }
    }
    Ok(out)
}

/// (the new backup or None, the id of the backup that holds the save now).
#[allow(clippy::too_many_arguments)]
fn backup_one(
    adb: &Adb,
    data: &Path,
    transport: &str,
    sync: &mut Sync,
    root: &str,
    serial: &str,
    package: &str,
    tid: &str,
    found: &BTreeMap<String, (u64, u64)>,
    why: &str,
) -> Result<(Option<Backup>, String)> {
    let recs = records(data, tid, serial);
    // size and time first: a save as one of the device's backups holds it (also one put back on it) makes no new backup, and a file
    // as a backup knew it keeps its hash; only the others are hashed on the device
    if let Some(held) = recs.iter().find(|r| r.stats() == *found) {
        return Ok((None, held.id.clone()));
    }
    let mut known: HashMap<String, Map<String, Value>> = HashMap::new();
    for r in recs.iter().rev() {
        // the newest backup's word wins
        for (p, f) in r.files() {
            if let Some(f) = f.as_object() {
                known.insert(p.clone(), f.clone());
            }
        }
    }
    let mut shas: BTreeMap<String, String> = found
        .iter()
        .filter_map(|(p, v)| {
            let k = known.get(p)?;
            ((num(k, "size") as u64, num(k, "time") as u64) == *v)
                .then(|| (p.clone(), s(k, "sha256").to_string()))
        })
        .collect();
    let ask: Vec<String> = found
        .keys()
        .filter(|p| !shas.contains_key(*p))
        .cloned()
        .collect();
    let theirs = sha_on_device(
        adb,
        transport,
        &ask.iter()
            .map(|p| format!("{root}/{p}"))
            .collect::<Vec<_>>(),
    )?;
    if let Some(missing) = ask
        .iter()
        .find(|p| !theirs.contains_key(&format!("{root}/{p}")))
    {
        let said = adb
            .shell(
                transport,
                &words::join(&["sha256sum", &format!("{root}/{missing}")]),
                crate::SHELL,
            )?
            .err;
        if said.contains("Permission denied") {
            return Err(Error::Unreadable(format!(
                "adb may not read {missing} on the device (Permission denied)"
            )));
        }
        return Err(Error::Save(format!(
            "{missing} could not be read on the device"
        )));
    }
    let _ = std::fs::create_dir_all(objects(data));
    for p in &ask {
        let sha = theirs[&format!("{root}/{p}")].clone();
        let object = objects(data).join(&sha);
        if !object.is_file() {
            let new = objects(data).join(format!("{sha}.new"));
            sync.pull(&format!("{root}/{p}"), &new, None)?;
            if sha256_file(&new, None)? != sha {
                let _ = std::fs::remove_file(&new);
                return Err(Error::Save(format!(
                    "{p} changed while it was read. It is backed up next time"
                )));
            }
            crate::set_mtime(&new, found[p].1 as f64); // put back on a device, it keeps the time it had
            std::fs::rename(&new, &object)
                .map_err(|e| Error::Save(format!("The backup could not be kept ({e})")))?;
        }
        shas.insert(p.clone(), sha);
    }
    let entry: Map<String, Value> = found
        .iter()
        .map(|(p, (size, time))| {
            (
                p.clone(),
                json!({"sha256": shas[p], "size": size, "time": time}),
            )
        })
        .collect();
    if control::game_running(adb, transport, package)? {
        // a game started meanwhile: what was read may be half a save
        return Err(Error::game(
            "A game started on the device. The PC backs up its save after it is closed.",
        ));
    }
    if let Some(same) = recs.iter().find(|r| r.content() == shas) {
        // touched, not changed: no new backup, the files' new times are noted in the backup that holds it
        let mut rec = same.rec.clone();
        rec.insert("files".into(), Value::Object(entry));
        write_rec(
            &store(data).join(tid).join(format!("{}.json", same.id)),
            &rec,
        )?;
        return Ok((None, same.id.clone()));
    }
    let now = crate::now();
    let stamp = crate::local(now, "%Y%m%d-%H%M%S");
    let folder = store(data).join(tid).join(base::serial_dir(serial));
    let (mut n, mut name) = (1, stamp.clone());
    while folder.join(format!("{name}.json")).exists() {
        n += 1;
        name = format!("{stamp}-{n}");
    }
    let changed = found.values().map(|v| v.1).max().unwrap_or(0);
    let mut rec = Map::new();
    for (k, v) in [
        ("title_id", json!(tid)),
        ("serial", json!(serial)),
        ("package", json!(package)),
        ("made", json!(now)),
        ("changed", json!(changed)),
        ("why", json!(why)),
        ("files", Value::Object(entry)),
    ] {
        rec.insert(k.into(), v);
    }
    write_rec(&folder.join(format!("{name}.json")), &rec)?;
    let ident = format!("{}/{name}", file_name(&folder));
    see_now(data, serial, tid, Some(&ident), None); // before the keep rule, which spares the save a device holds
    prune_now(data, tid, serial, now);
    Ok((
        Some(Backup {
            id: ident.clone(),
            rec,
        }),
        ident,
    ))
}

/// What a restore did.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Put {
    pub title_id: String,
    /// The backup put.
    pub from: String,
    /// The backup of the device's save made first, "" when that save was backed up already or there was none.
    pub before: String,
    pub parts: Vec<String>,
}

/// The device's save is backed up, then the backup (its id) is written to `<part>.tmp`, checked and swapped in.
pub fn put(
    adb: &Adb,
    data: &Path,
    transport: &str,
    package: &str,
    title_id: &str,
    ident: &str,
) -> Result<Put> {
    let serial = serial_of(adb, transport)?;
    put_as(adb, data, transport, package, &serial, title_id, ident)
}

/// [`put`] for a device whose own serial is known.
pub fn put_as(
    adb: &Adb,
    data: &Path,
    transport: &str,
    package: &str,
    serial: &str,
    title_id: &str,
    ident: &str,
) -> Result<Put> {
    let tid = title_id.to_uppercase();
    let _held = lock();
    let rec = load(data, &tid, ident)?;
    let status = ready(adb, transport, package, true)?;
    if picked(&status).contains(&tid) {
        return Err(Error::Save(
            "This game's save is in a folder picked in the app. The PC does not write there".into(),
        ));
    }
    let root = saves_dir(package);
    let part_names: BTreeSet<String> = rec
        .files()
        .keys()
        .map(|p| p.split('/').next().unwrap_or("").to_string())
        .collect();
    for (p, f) in rec.files() {
        let (part, rel) = p.split_once('/').unwrap_or((p, ""));
        let ok = RE_PART
            .captures(part)
            .is_some_and(|c| c[1].to_uppercase() == tid)
            && p.contains('/');
        if !ok {
            return Err(Error::Save(format!(
                "The backup holds {p}, which is not a save of this game"
            )));
        }
        device_path(&format!("{root}/{part}.tmp/{rel}"), 9)?;
        let sha = f.get("sha256").and_then(Value::as_str).unwrap_or("");
        let object = objects(data).join(sha);
        if sha.is_empty() || !object.is_file() || sha256_file(&object, None)? != sha {
            return Err(Error::Save(
                "This backup is damaged on the PC. Pick another one".into(),
            ));
        }
    }
    let (had_root, names) = {
        let mut sync = adb.sync(transport, Duration::from_secs(60), true)?;
        let had = sync.stat(&root)?.is_some();
        let names: Vec<String> = if had {
            sync.listdir(&root)?.into_iter().map(|e| e.name).collect()
        } else {
            vec![]
        };
        (had, names)
    };
    // the app's own unfinished change to this save (its journal beside it): the game's next start finishes it, over what the PC
    // would put
    if names.iter().any(|n| {
        n.to_uppercase().starts_with(&tid)
            && n.contains('.')
            && !n.ends_with(".lock")
            && !n.ends_with(".tmp")
    }) {
        return Err(Error::Save(
            "The app did not finish its last change to this save. Start the game once on the device, then try again".into(),
        ));
    }

    // the device's save first: if that fails, nothing is put
    let before = backup_now(
        adb,
        data,
        transport,
        package,
        serial,
        Some(&[tid.as_str()]),
        "before",
    )?;
    if let Some(why) = before.left.get(&tid) {
        return Err(Error::Save(format!(
            "The device's save could not be backed up first, so nothing was put on it. {why}"
        )));
    }

    let tmps: Vec<String> = part_names
        .iter()
        .map(|part| format!("{root}/{part}.tmp"))
        .collect();
    let mut made: BTreeSet<String> = tmps.iter().cloned().collect(); // every folder the copy makes, each given the app's mode
    for p in rec.files().keys() {
        let pieces: Vec<&str> = p.split('/').collect();
        let (part, sub) = (pieces[0], &pieces[1..pieces.len() - 1]);
        for i in 1..=sub.len() {
            made.insert(format!("{root}/{part}.tmp/{}", sub[..i].join("/")));
        }
    }
    let mut rm = cmd(&["rm", "-rf"]);
    rm.extend(tmps.iter().cloned());
    let mut mkdir = cmd(&["mkdir", "-p"]);
    mkdir.extend(made.iter().cloned());
    let mut chmod = cmd(&["chmod", DIR_MODE]);
    if !had_root {
        chmod.push(root.clone());
    }
    chmod.extend(made.iter().cloned());
    sh(adb, transport, &[rm, mkdir, chmod])?;
    // where each file is written
    let at: BTreeMap<String, String> = rec
        .files()
        .keys()
        .map(|p| {
            let (part, rel) = p.split_once('/').unwrap_or((p, ""));
            (p.clone(), format!("{root}/{part}.tmp/{rel}"))
        })
        .collect();
    let mut there: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    {
        let mut sync = adb.sync(transport, Duration::from_secs(60), true)?;
        for (p, remote) in &at {
            let sha = rec.files()[p]
                .get("sha256")
                .and_then(Value::as_str)
                .unwrap_or("");
            sync.push(&objects(data).join(sha), remote, FILE_MODE, None)?;
        }
        for part in &part_names {
            for (rel, v) in tree(&mut sync, &format!("{root}/{part}.tmp"))?.unwrap_or_default() {
                there.insert(format!("{part}/{rel}"), v);
            }
        }
    }
    let remotes: Vec<String> = at.values().cloned().collect();
    for chunk in remotes.chunks(40) {
        // adbd leaves a pushed file 644 on shared storage: the app could not write it in place
        let mut chmod = cmd(&["chmod", "660"]);
        chmod.extend(chunk.iter().cloned());
        sh(adb, transport, &[chmod])?;
    }
    let want: BTreeSet<&String> = rec.files().keys().collect();
    let have: BTreeSet<&String> = there.keys().collect();
    let mut wrong: BTreeSet<String> = want
        .symmetric_difference(&have)
        .map(|p| p.to_string())
        .collect();
    for (p, f) in rec.files() {
        if there
            .get(p)
            .is_some_and(|t| Some(t.0) != f.get("size").and_then(Value::as_u64))
        {
            wrong.insert(p.clone());
        }
    }
    let sums = sha_on_device(adb, transport, &remotes)?;
    for (p, f) in rec.files() {
        if sums.get(&at[p]).map(String::as_str) != f.get("sha256").and_then(Value::as_str) {
            wrong.insert(p.clone());
        }
    }
    let drop_tmps = |tmps: &[String]| {
        if !tmps.is_empty() {
            let rm: Vec<Vec<String>> = tmps.iter().map(|t| cmd(&["rm", "-rf", t])).collect();
            let _ = sh(adb, transport, &rm);
        }
    };
    if !wrong.is_empty() {
        drop_tmps(&tmps);
        let named: Vec<&str> = wrong.iter().take(3).map(String::as_str).collect();
        return Err(Error::Save(format!(
            "The copy on the device is not right ({}). Nothing was replaced",
            named.join(", ")
        )));
    }
    if tasks::game_busy(adb, transport, package)? {
        drop_tmps(&tmps);
        return Err(Error::game(
            "A game started on the device. Nothing was replaced.",
        ));
    }
    for part in &part_names {
        let (live, tmp) = (format!("{root}/{part}"), format!("{root}/{part}.tmp"));
        if names.contains(part) {
            sh(
                adb,
                transport,
                &[cmd(&["rm", "-rf", &live]), cmd(&["mv", &tmp, &live])],
            )?;
        } else {
            sh(adb, transport, &[cmd(&["mv", &tmp, &live])])?;
        }
    }
    see_now(data, serial, &tid, Some(&rec.id), None); // the device holds the given save now
    Ok(Put {
        title_id: tid,
        from: rec.id,
        before: before
            .made
            .first()
            .map(|b| b.id.clone())
            .unwrap_or_default(),
        parts: part_names.into_iter().collect(),
    })
}

/// "Continue on another device" for one game.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Offer {
    pub title_id: String,
    pub serial: String,
    /// "one" when the device's save is still the one the PC knew, "both" when it changed too.
    pub kind: String,
    pub theirs: BackupRow,
    /// For "both": the device's own save.
    pub mine: Option<BackupRow>,
}

/// "Continue on another device" for a game whose save on the device is held by backup `now`, the PC having known `was` (its
/// [`seen`] entry from before this look). Another device moved on: its save (the backup the PC last saw there or gave it) differs
/// from the one the PC knew here and changed after it. Nothing is offered without a save the PC knew here, nor for a save the user
/// turned down there.
pub fn offer(
    data: &Path,
    serial: &str,
    title_id: &str,
    was: Option<&Seen>,
    now: &str,
) -> Option<Offer> {
    let tid = title_id.to_uppercase();
    let was = was?;
    let was_id = was.id.as_deref().filter(|i| !i.is_empty())?;
    let rows: HashMap<String, BackupRow> = backups(data, &tid)
        .into_iter()
        .map(|b| (b.id.clone(), b))
        .collect();
    let recs: HashMap<String, Backup> = records(data, &tid, "")
        .into_iter()
        .map(|r| (r.id.clone(), r))
        .collect();
    let (known, mine) = (recs.get(was_id)?, recs.get(now)?);
    let index = SavesIndex::load(&index_file(data));
    let theirs: Vec<&Backup> = index
        .0
        .keys()
        .filter(|s| *s != serial)
        .flat_map(|s| index.seen(s).into_iter())
        .filter(|(t, _)| *t == tid)
        .filter_map(|(_, e)| recs.get(e.id.as_deref()?))
        .filter(|r| {
            r.content() != known.content()
                && r.content() != mine.content()
                && r.changed() > known.changed()
        })
        .collect();
    let newest = theirs.into_iter().max_by(|a, b| {
        (a.changed(), a.made())
            .partial_cmp(&(b.changed(), b.made()))
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    if was.no.as_deref() == Some(newest.id.as_str()) {
        return None;
    }
    let moved = mine.content() != known.content();
    Some(Offer {
        title_id: tid,
        serial: serial.into(),
        kind: (if moved { "both" } else { "one" }).into(),
        theirs: rows.get(&newest.id)?.clone(),
        mine: if moved { rows.get(now).cloned() } else { None },
    })
}

// ---- Words ----

/// "Today 14:02", "Yesterday 21:10", "3 Dec 14:02", "3 Dec 2025 14:02".
pub fn when(t: f64, now: Option<f64>) -> String {
    let (day, today) = (
        crate::local_date(t),
        crate::local_date(now.unwrap_or_else(crate::now)),
    );
    let hm = crate::local(t, "%H:%M");
    if day == today {
        return format!("Today {hm}");
    }
    if (today - day).num_days() == 1 {
        return format!("Yesterday {hm}");
    }
    use chrono::Datelike;
    let year = if day.year() == today.year() {
        String::new()
    } else {
        format!(" {}", day.year())
    };
    format!("{} {}{year} {hm}", day.day(), day.format("%b"))
}

fn low(t: f64, now: Option<f64>) -> String {
    let w = when(t, now);
    let mut c = w.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_lowercase().collect::<String>() + c.as_str()
    })
}

pub fn size_words(n: u64) -> String {
    if n >= 1_048_576 {
        format!("{:.1} MB", n as f64 / 1_048_576.0)
    } else {
        format!(
            "{} KB",
            ((n as f64 / 1024.0).round_ties_even() as u64).max(1)
        )
    }
}

/// The restore question. `current`: when the device's save last changed (None: it has none).
pub fn question(
    device: &str,
    game: &str,
    current: Option<f64>,
    chosen: &BackupRow,
    now: Option<f64>,
) -> String {
    let source = format!("the {}'s", chosen.device);
    match current {
        None => format!(
            "Put {source} save of {game} from {} on the {device}?",
            low(chosen.changed, now)
        ),
        Some(c) => format!(
            "Replace the {device}'s save of {game} (changed {}) with {source} from {}? The {device}'s save stays in the backups.",
            low(c, now),
            low(chosen.changed, now)
        ),
    }
}

/// One choice of the "Which save" question.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub title: String,
    pub value: String,
}

/// The words of an [`offer`].
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct OfferWords {
    pub title: String,
    pub detail: String,
    pub rows: Vec<Choice>,
}

pub fn continue_words(device: &str, game: &str, o: &Offer, now: Option<f64>) -> OfferWords {
    let theirs = &o.theirs;
    match (&o.mine, o.kind.as_str()) {
        (Some(mine), "both") => OfferWords {
            title: format!("Which save of {game} goes on the {device}?"),
            detail: "It was played on both since the PC last saw it. The other one stays a backup."
                .into(),
            rows: vec![
                Choice {
                    id: theirs.id.clone(),
                    title: format!("The {}'s", theirs.device),
                    value: format!("Changed {}", low(theirs.changed, now)),
                },
                Choice {
                    id: mine.id.clone(),
                    title: format!("The {device}'s own"),
                    value: format!("Changed {} · Stays as it is", low(mine.changed, now)),
                },
            ],
        },
        _ => OfferWords {
            title: format!(
                "Continue {game} where you left it on the {} ({})?",
                theirs.device,
                low(theirs.changed, now)
            ),
            detail: format!("The {device}'s save is backed up first and stays in the backups."),
            rows: vec![],
        },
    }
}

// ---- The window's side ----

/// A backup when a device settled, to run on a thread with [`backup_settled`].
#[derive(Clone, Debug, PartialEq)]
pub struct BackupJob {
    pub serial: String,
    pub transport: String,
    pub package: String,
    /// Settings › Devices › Continue on another device.
    pub carry_on: bool,
}

/// What a settled device's backup found.
#[derive(Clone, Debug, PartialEq)]
pub struct Settled {
    pub backed: BackedUp,
    pub picked: HashSet<String>,
    pub offers: Vec<Offer>,
}

/// On a thread: the backup, and the questions due for the games it looked at.
pub fn backup_settled(adb: &Adb, data: &Path, job: &BackupJob) -> Result<Settled> {
    let device = if job.carry_on {
        serial_of(adb, &job.transport)?
    } else {
        String::new()
    };
    let was = if device.is_empty() {
        BTreeMap::new()
    } else {
        seen(data, &device)
    };
    let backed = backup(adb, data, &job.transport, &job.package, None, "")?;
    let offers = if device.is_empty() {
        Vec::new()
    } else {
        backed
            .looked
            .iter()
            .filter_map(|(tid, ident)| offer(data, &device, tid, was.get(tid), ident))
            .collect()
    };
    let status = control::read_status(adb, &job.transport, &job.package)?.unwrap_or_default();
    Ok(Settled {
        backed,
        picked: picked(&status),
        offers,
    })
}

/// A "Continue on another device" question waiting.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Question {
    #[serde(flatten)]
    pub words: OfferWords,
    /// The device asked about.
    pub serial: String,
    /// The device's own serial, as seen.json names it.
    pub device: String,
    pub title_id: String,
    pub kind: String,
    /// The other device's backup.
    pub theirs: String,
    pub name: String,
}

/// The answer to the question shown.
#[derive(Clone, Debug, PartialEq)]
pub enum CarryOn {
    /// Put this save on the device (its id), after the user's yes.
    Put {
        serial: String,
        title_id: String,
        ident: String,
    },
    /// Not now, or the device's own save: the other device's save is not offered there again until it changes.
    No {
        device: String,
        title_id: String,
        theirs: String,
    },
}

/// A game's Saves list.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GameSaves {
    pub rows: Vec<Choice>,
    /// The save is in a folder picked in the app.
    pub picked: bool,
    /// Why adb may not read the device's save ("" when it can).
    pub unreadable: String,
}

/// Backups when the hub says a device settled, a game's Saves list, the restore and Settings › Saves.
#[derive(Default)]
pub struct SavesModel {
    /// Devices with a backup or a restore running.
    pub working: HashSet<String>,
    /// Devices whose backup waits for the app's build or a game to end (tried again at each read of the device).
    pub waiting: HashSet<String>,
    pub picked: HashMap<String, HashSet<String>>,
    pub unreadable: HashMap<String, BTreeMap<String, String>>,
    /// "Continue on another device" questions waiting, the first one shown.
    pub offers: Vec<Question>,
    /// "put" while a save is put on a device.
    pub busy: String,
}

impl SavesModel {
    /// [`HubEvent::Settled`](crate::devices::HubEvent::Settled): a backup to run when Back up saves is on.
    pub fn settled(
        &mut self,
        serial: &str,
        transport: &str,
        package: &str,
        backup_on: bool,
        carry_on: bool,
    ) -> Option<BackupJob> {
        if !backup_on || !self.working.insert(serial.into()) {
            return None;
        }
        Some(BackupJob {
            serial: serial.into(),
            transport: transport.into(),
            package: package.into(),
            carry_on,
        })
    }

    /// [`HubEvent::Found`](crate::devices::HubEvent::Found): the backup that waited, tried again.
    pub fn found(&mut self, hub: &devices::Hub, serial: &str, carry_on: bool) -> Option<BackupJob> {
        let transport = hub.transport(serial);
        let package = hub
            .record(serial)
            .map(|r| s(r, "app").to_string())
            .unwrap_or_default();
        if !self.waiting.contains(serial) || transport.is_empty() || package.is_empty() {
            return None;
        }
        self.settled(serial, &transport, &package, true, carry_on)
    }

    /// The backup's answer. Returns a line for the log when it failed.
    pub fn backed_up(
        &mut self,
        hub: &devices::Hub,
        job: &BackupJob,
        got: Result<Settled>,
    ) -> Option<String> {
        self.working.remove(&job.serial);
        match got {
            Err(e) if e.game_running() || matches!(e, Error::AppBuilding(_)) => {
                self.waiting.insert(job.serial.clone());
                None
            }
            Err(e) => {
                self.waiting.remove(&job.serial);
                let name = hub
                    .record(&job.serial)
                    .map_or(job.serial.as_str(), |r| s(r, "name"));
                Some(format!("[ERROR] Save backup of {name}: {e}"))
            }
            Ok(got) => {
                self.waiting.remove(&job.serial);
                self.picked.insert(job.serial.clone(), got.picked);
                self.unreadable.insert(job.serial.clone(), got.backed.left);
                self.ask(hub, &job.serial, &got.offers);
                None
            }
        }
    }

    /// Queues the "Continue on another device" questions of a device that settled. Nothing is put until the user says yes.
    fn ask(&mut self, hub: &devices::Hub, serial: &str, offers: &[Offer]) {
        let record = hub.record(serial).cloned().unwrap_or_default();
        let name = if s(&record, "name").is_empty() {
            "device".to_string()
        } else {
            s(&record, "name").to_string()
        };
        let names: HashMap<String, String> = list(obj(&record, "inventory"), "games")
            .iter()
            .filter_map(Value::as_object)
            .map(|g| (s(g, "title_id").to_string(), s(g, "name").to_string()))
            .collect();
        for o in offers {
            if self
                .offers
                .iter()
                .any(|q| q.serial == serial && q.title_id == o.title_id)
            {
                continue;
            }
            let game = names
                .get(&o.title_id)
                .filter(|n| !n.is_empty())
                .cloned()
                .unwrap_or_else(|| o.title_id.clone());
            self.offers.push(Question {
                words: continue_words(&name, &game, o, None),
                serial: serial.into(),
                device: o.serial.clone(),
                title_id: o.title_id.clone(),
                kind: o.kind.clone(),
                theirs: o.theirs.id.clone(),
                name: name.clone(),
            });
        }
    }

    /// Checks whether the next offer can be restored right now without consuming it.
    pub fn can_put(
        &self,
        hub: &devices::Hub,
        ident: &str,
    ) -> std::result::Result<(), &'static str> {
        let Some(q) = self.offers.first() else {
            return Ok(());
        };
        if ident != q.theirs {
            return Ok(());
        }
        let transport = hub.transport(&q.serial);
        if transport.is_empty() {
            return Err("Plug the device in first");
        }
        if !self.busy.is_empty() || self.working.contains(&q.serial) {
            return Err("Wait until the other save finishes");
        }
        Ok(())
    }

    /// The answer to the question shown: `ident` is the save to put on the device; "" (Not now) or the device's own save puts
    /// nothing, and the other device's save is not offered there again until it changes.
    pub fn carry_on(&mut self, ident: &str) -> Option<CarryOn> {
        if self.offers.is_empty() {
            return None;
        }
        let q = self.offers.remove(0);
        Some(if ident == q.theirs {
            CarryOn::Put {
                serial: q.serial,
                title_id: q.title_id,
                ident: ident.into(),
            }
        } else {
            CarryOn::No {
                device: q.device,
                title_id: q.title_id,
                theirs: q.theirs,
            }
        })
    }

    /// The Saves list of a game on a device.
    pub fn for_game(&self, data: &Path, serial: &str, title_id: &str) -> GameSaves {
        let tid = title_id.to_uppercase();
        let rows = backups(data, &tid)
            .into_iter()
            .map(|b| Choice {
                title: format!("{}, {}", when(b.changed, None), b.device),
                value: format!(
                    "{} · {} file{}{}",
                    size_words(b.size),
                    b.count,
                    if b.count != 1 { "s" } else { "" },
                    if b.why == "before" {
                        " · Kept before a save was put on it"
                    } else {
                        ""
                    }
                ),
                id: b.id,
            })
            .collect();
        GameSaves {
            rows,
            picked: self.picked.get(serial).is_some_and(|p| p.contains(&tid)),
            unreadable: self
                .unreadable
                .get(serial)
                .and_then(|u| u.get(&tid))
                .cloned()
                .unwrap_or_default(),
        }
    }

    /// The restore question for one of [`SavesModel::for_game`]'s rows. `save`: when the device's save of the game last changed,
    /// from the inventory (None: it has none).
    pub fn ask_restore(
        &self,
        data: &Path,
        device: &str,
        title_id: &str,
        game: &str,
        ident: &str,
        save: Option<f64>,
    ) -> String {
        backups(data, title_id)
            .into_iter()
            .find(|b| b.id == ident)
            .map_or_else(String::new, |chosen| {
                question(device, game, save, &chosen, None)
            })
    }

    /// Put this save on the device, after its question: (transport, package) to run [`put`] with on a thread.
    pub fn put(&mut self, hub: &devices::Hub, serial: &str) -> Option<(String, String)> {
        let transport = hub.transport(serial);
        let package = hub.record(serial).map(|r| s(r, "app").to_string())?;
        if transport.is_empty() || !self.busy.is_empty() || self.working.contains(serial) {
            return None;
        }
        self.busy = "put".into();
        self.working.insert(serial.into());
        Some((transport, package))
    }

    /// The restore's answer: the toast, and whether the device is read again (its game's save time, and a backup of the save it
    /// has now).
    pub fn put_done(
        &mut self,
        hub: &devices::Hub,
        serial: &str,
        got: &Result<Put>,
    ) -> (String, bool) {
        self.busy.clear();
        self.working.remove(serial);
        let name = hub.record(serial).map_or("device", |r| s(r, "name"));
        match got {
            Err(e) if e.game_running() => (
                "A game is running on the device. Close it first".into(),
                false,
            ),
            Err(Error::AppBuilding(_)) => (
                "The app is building a game. Try again once it is done".into(),
                false,
            ),
            Err(e) => (
                format!(
                    "The save was not put on the {name}. {}",
                    e.text().trim_end_matches('.')
                ),
                false,
            ),
            Ok(_) => (format!("The save is on the {name}"), true),
        }
    }
}

/// Settings › Saves' line.
pub fn summary_words(space: &Space) -> String {
    if space.backups == 0 {
        return "No backups yet".into();
    }
    format!(
        "{} · {} backup{} of {} game{}",
        size_words(space.size),
        space.backups,
        if space.backups != 1 { "s" } else { "" },
        space.games,
        if space.games != 1 { "s" } else { "" }
    )
}
