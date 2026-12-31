// Developed by @davdxpx
//! Copies to and from devices (docs/plan/transfers.md), through adb only: call these on a thread.
//!
//! - [`copy_game`]: the pack, and the game (.nup with its icon, or a dump's base/exefs, newest updates/<V> and dlc) to the places the
//!   app reads, which it asks the app for first (status). Nothing the app reads is ever half written: each folder is filled as
//!   `<name>.tmp` and swapped in one shell call; a .tmp a stopped copy left is picked up again.
//! - [`remove`]: confirmed items, each by its exact path and only while it is still exactly as it was.
//! - [`move_to_pc`]: pulls game files and checks each one's SHA-256 on both sides. Removes nothing on the device: the caller asks
//!   [`removal_question`] and then calls [`remove`] with the files whose `ok` is true.
//! - [`forget`]: drops a game's copy record (the inventory calls it when the game is gone from the device).
//!
//! Progress gets [`Progress`]; `stop()` true ends the copy with [`Error::Stopped`] at the next block.

use crate::{Adb, Error, Result, device_dir, obj, s, sha256_file};
use adb::{Sync, control, words};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

static COPIES_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// The app's game folder when it names none, as push-pack.py.
pub const DEVICE_ROOT: &str = "/sdcard/Peanut Roms";
pub const GAME_FILES: [&str; 4] = [".nsp", ".xci", ".nsz", ".xcz"];
/// The space a copy needs: what it writes plus 5 %.
pub const ROOM: f64 = 1.05;
/// A copy above this asks first on a low battery.
pub const BIG: u64 = 1 << 30;
pub const LOW: u32 = 20;
/// A copy sending less measures adb's start and the checks more than the cable: it keeps the speed it had.
pub const SPEED_FROM: u64 = 64 << 20;

const SH: Duration = Duration::from_secs(120);

pub fn size_words(n: u64) -> String {
    if n >= 107_374_182 {
        format!("{:.1} GB", n as f64 / 1_073_741_824.0)
    } else {
        format!(
            "{} MB",
            ((n as f64 / 1_048_576.0).round_ties_even() as u64).max(1)
        )
    }
}

pub(crate) fn no_room(needed: u64, where_: &str) -> Error {
    Error::NoRoom {
        needed,
        text: format!("Needs {} more on {where_}", size_words(needed)),
    }
}

fn repr(p: &str) -> String {
    let mut out = String::from("'");
    for c in p.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\'' => out.push_str("\\'"),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 32 || c as u32 == 127 => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// `p` when the PC may write or remove it: absolute, at least `depth` names deep, no empty, . or .. part, no control character
/// (push-pack.py's rules).
pub fn device_path(p: &str, depth: usize) -> Result<String> {
    let parts: Vec<&str> = p.split('/').collect();
    if !p.starts_with('/')
        || parts.len() < depth + 1
        || parts[1..]
            .iter()
            .any(|x| x.is_empty() || *x == "." || *x == "..")
        || p.chars().any(|c| (c as u32) < 32 || c as u32 == 127)
    {
        return Err(Error::Transfer(format!(
            "The device path {} is refused: it must be absolute, at least {depth} names deep, with no empty, . or .. part",
            repr(p)
        )));
    }
    Ok(p.into())
}

fn is_tid(t: &str) -> bool {
    t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The pack's title ID: its pack.tsv's title_id row, else the <TITLE ID>-work folder it is in.
pub fn title_of(pack: &Path) -> Result<String> {
    let text = std::fs::read(pack.join("pack.tsv"))
        .map_err(|_| Error::Transfer(format!("{} has no pack.tsv", pack.display())))?;
    for line in String::from_utf8_lossy(&text).lines() {
        if let Some((key, val)) = line.split_once('\t')
            && key == "title_id"
            && is_tid(val.trim())
        {
            return Ok(val.trim().to_uppercase());
        }
    }
    let real = pack.canonicalize().unwrap_or_else(|_| pack.to_path_buf());
    if let Some(tid) = real
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix("-work"))
        .filter(|t| is_tid(t))
    {
        return Ok(tid.to_uppercase());
    }
    Err(Error::Transfer(format!(
        "{}: the game's title ID is not known",
        pack.display()
    )))
}

// -- records: devices/<serial>/copies.json --------------------------------------------------------------------------------

pub fn records_file(data: &Path, serial: &str) -> PathBuf {
    device_dir(data, serial).join("copies.json")
}

/// copies.json: {"games": {title_id: {"files": {device path: {size, time, sha256}}, "copied"}}, "speed"}.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Copies {
    pub games: Map<String, Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Copies {
    /// The bytes per second of the last big copy.
    pub fn speed(&self) -> Option<u64> {
        self.extra.get("speed").and_then(Value::as_u64)
    }

    fn files(&self, title: &str) -> Map<String, Value> {
        obj(obj(&self.games, title), "files").clone()
    }
}

/// The copy records of a device; a broken file is set aside.
pub fn read_records(data: &Path, serial: &str) -> Copies {
    let path = records_file(data, serial);
    match base::read_json::<Copies>(&path) {
        None => Copies::default(),
        Some(Ok(c)) => c,
        Some(Err(_)) => {
            base::set_aside(&path);
            Copies::default()
        }
    }
}

fn write_records(data: &Path, serial: &str, records: &Copies) -> Result<()> {
    base::write_json(&records_file(data, serial), records, 1)
        .map_err(|e| Error::Transfer(format!("The copy record could not be written ({e})")))
}

pub fn forget(data: &Path, serial: &str, title_id: &str) {
    let _g = COPIES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut records = read_records(data, serial);
    if records.games.remove(&title_id.to_uppercase()).is_some() {
        let _ = write_records(data, serial, &records);
    }
}

// -- the device ---------------------------------------------------------------------------------------------------------------

/// Commands joined with &&, each word quoted. An error when the last one run fails.
pub(crate) fn sh(adb: &Adb, serial: &str, commands: &[Vec<String>]) -> Result<adb::ShellResult> {
    let line = commands
        .iter()
        .map(|c| words::join(c))
        .collect::<Vec<_>>()
        .join(" && ");
    let r = adb.shell(serial, &line, SH)?;
    if !r.ok() {
        let said = if r.err.is_empty() {
            r.out.trim()
        } else {
            r.err.trim()
        };
        return Err(Error::adb(if said.is_empty() {
            format!(
                "{} ended with {}",
                commands
                    .first()
                    .and_then(|c| c.first())
                    .map_or("", String::as_str),
                r.code.map_or("None".into(), |c| c.to_string())
            )
        } else {
            said.to_string()
        }));
    }
    Ok(r)
}

/// Shell words from string slices.
pub(crate) fn cmd(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

/// SHA-256 of device files, 40 to a shell call; a file that cannot be read is left out.
pub(crate) fn sha_on_device(
    adb: &Adb,
    serial: &str,
    paths: &[String],
) -> Result<HashMap<String, String>> {
    let mut found = HashMap::new();
    for chunk in paths.chunks(40) {
        let mut line = vec!["sha256sum".to_string()];
        line.extend(chunk.iter().cloned());
        let r = adb.shell(serial, &words::join(&line), Duration::from_secs(600))?;
        for l in r.out.lines() {
            if let Some((digest, path)) = l.split_once("  ")
                && digest.len() == 64
            {
                found.insert(path.to_string(), digest.to_string());
            }
        }
    }
    Ok(found)
}

/// (bytes free, the volume) for a device folder that exists.
fn free(adb: &Adb, serial: &str, path: &str) -> Result<(u64, String)> {
    let out = sh(adb, serial, &[cmd(&["df", "-k", path])])?.out;
    let last = out.trim().lines().last().unwrap_or("");
    let f: Vec<&str> = last.split_whitespace().collect();
    let k: u64 = f
        .get(3)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| Error::adb(format!("df said nothing useful about {path}")))?;
    Ok((k * 1024, f.last().unwrap_or(&"").to_string()))
}

/// (level, charging or full).
fn battery(adb: &Adb, serial: &str) -> Result<(u32, bool)> {
    let out = adb.shell(serial, "dumpsys battery", crate::SHELL)?.out;
    let field = |name: &str| {
        out.lines().find_map(|l| {
            let v = l.trim_start().strip_prefix(name)?.strip_prefix(':')?.trim();
            v.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| v.to_string())
                .filter(|v| !v.is_empty())
        })
    };
    let level = field("level").and_then(|l| l.parse().ok()).unwrap_or(100);
    let charging = field("status").is_none_or(|st| st == "2" || st == "5");
    Ok((level, charging))
}

/// {relative path: (size, mtime)} of every file under a device folder; None when it is not there.
pub(crate) fn tree(sync: &mut Sync, top: &str) -> Result<Option<BTreeMap<String, (u64, u64)>>> {
    if sync.stat(top)?.is_none() {
        return Ok(None);
    }
    let (mut found, mut todo) = (BTreeMap::new(), vec![String::new()]);
    while let Some(rel) = todo.pop() {
        let at = if rel.is_empty() {
            top.to_string()
        } else {
            format!("{top}/{rel}")
        };
        for e in sync.listdir(&at)? {
            let sub = if rel.is_empty() {
                e.name.clone()
            } else {
                format!("{rel}/{}", e.name)
            };
            if e.stat.is_dir() {
                todo.push(sub);
            } else if e.stat.is_file() {
                found.insert(sub, (e.stat.size, e.stat.mtime));
            }
        }
    }
    Ok(Some(found))
}

// -- the PC -------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct LocalFile {
    path: PathBuf,
    size: u64,
    mtime: u64,
}

impl LocalFile {
    fn of(path: PathBuf) -> Self {
        let meta = std::fs::metadata(&path).ok();
        let size = meta.as_ref().map_or(0, |m| m.len());
        let mtime = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs());
        Self { path, size, mtime }
    }
}

/// {relative path: file with cached size/mtime} of a PC folder, without macOS's ._ files.
fn local_tree(folder: &Path) -> BTreeMap<String, LocalFile> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, LocalFile>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for e in read.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.is_file() && !e.file_name().to_string_lossy().starts_with("._") {
                let rel = p.strip_prefix(base).unwrap_or(&p);
                let rel: Vec<String> = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                out.insert(rel.join("/"), LocalFile::of(p));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(folder, folder, &mut out);
    out
}

fn never() -> bool {
    false
}

fn size_of(p: &Path) -> u64 {
    std::fs::metadata(p).map_or(0, |m| m.len())
}

/// Where a copy is.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Progress {
    /// check, then copy.
    pub step: String,
    pub done: u64,
    pub total: u64,
    /// Bytes per second over the last seconds.
    pub speed: f64,
    /// Seconds left, None while unknown.
    pub left: Option<f64>,
    pub file: String,
}

/// Bytes sent against the whole, the speed over the last seconds and the time left.
struct Meter<'a> {
    total: u64,
    done: u64,
    progress: Option<&'a mut dyn FnMut(&Progress)>,
    stop: &'a dyn Fn() -> bool,
    marks: Vec<(Instant, u64)>,
    base: u64,
    file: String,
}

impl<'a> Meter<'a> {
    fn new(
        total: u64,
        progress: Option<&'a mut dyn FnMut(&Progress)>,
        stop: &'a dyn Fn() -> bool,
    ) -> Self {
        Self {
            total,
            done: 0,
            progress,
            stop,
            marks: vec![(Instant::now(), 0)],
            base: 0,
            file: String::new(),
        }
    }

    fn at(&mut self, file: &str) {
        self.file = file.into();
        self.base = self.done;
    }

    fn step(&mut self, got: u64) -> adb::Result<()> {
        if (self.stop)() {
            return Err(adb::Error::Stopped);
        }
        self.done = self.base + got;
        let now = Instant::now();
        self.marks
            .retain(|m| now.duration_since(m.0) < Duration::from_secs(5));
        self.marks.push((now, self.done));
        let (t0, d0) = self.marks[0];
        let span = now.duration_since(t0).as_secs_f64();
        let speed = if span > 0.2 {
            (self.done - d0) as f64 / span
        } else {
            0.0
        };
        if let Some(p) = self.progress.as_mut() {
            p(&Progress {
                step: "copy".into(),
                done: self.done,
                total: self.total,
                speed,
                left: (speed > 0.0).then(|| (self.total.saturating_sub(self.done)) as f64 / speed),
                file: self.file.clone(),
            });
        }
        Ok(())
    }
}

// -- copying ------------------------------------------------------------------------------------------------------------------

/// What goes to the device, in the order it goes: (PC folder or file, device path, is a folder). The first is the pack, whose PC
/// folder the caller fills in.
pub fn places(
    status: Option<&Map<String, Value>>,
    title_id: &str,
    game: Option<&Path>,
) -> Result<Vec<(PathBuf, String, bool)>> {
    let empty = Map::new();
    let status = status.unwrap_or(&empty);
    let folder = obj(obj(status, "app"), "folders").get("game");
    let root = match folder {
        Some(Value::Object(f)) => s(f, "path").to_string(),
        Some(Value::String(f)) => f.clone(),
        _ => String::new(),
    };
    let root = if root.is_empty() {
        DEVICE_ROOT.to_string()
    } else {
        root
    };
    let root = root.trim_end_matches('/').to_string();
    let row = crate::list(status, "library")
        .iter()
        .filter_map(Value::as_object)
        .find(|r| {
            r.get("title_id")
                .map(|t| t.as_str().map_or_else(|| t.to_string(), str::to_string))
                .is_some_and(|t| t.to_uppercase() == title_id)
        })
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    let beside = match game {
        Some(game)
            if game
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("nup")) =>
        {
            let there = s(&row, "game");
            let name = game
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let remote = if there.to_lowercase().ends_with(".nup") {
                there.to_string()
            } else {
                format!("{root}/{name}")
            };
            out.push((game.to_path_buf(), remote.clone(), false));
            let icon = game.with_extension("png");
            if icon.is_file() && size_of(&icon) > 0 {
                out.push((icon, format!("{}.png", &remote[..remote.len() - 4]), false));
            }
            crate::inventory::parent(&remote)
        }
        Some(game) => {
            if !game.join("base").join("exefs").is_dir() {
                return Err(Error::Transfer(format!(
                    "{} has no base/exefs: give the game folder the dump made",
                    game.display()
                )));
            }
            let name = game
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let there = format!("{root}/{name}");
            out.push((
                game.join("base").join("exefs"),
                format!("{there}/base/exefs"),
                true,
            ));
            let mut updates: Vec<(u64, PathBuf)> = std::fs::read_dir(game.join("updates"))
                .map(|r| {
                    r.flatten()
                        .filter(|e| e.path().is_dir())
                        .filter_map(|e| {
                            Some((e.file_name().to_str()?.parse::<u64>().ok()?, e.path()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            updates.sort();
            if let Some((n, newest)) = updates.last() {
                out.push((newest.clone(), format!("{there}/updates/{n}"), true));
            }
            if game.join("dlc").is_dir() {
                out.push((game.join("dlc"), format!("{there}/dlc"), true));
            }
            root.clone()
        }
        None => root.clone(),
    };
    // the app starts its own pack before one beside the game: replace the folder its row names
    let target = if s(&row, "pack").is_empty() {
        format!("{beside}/{title_id}-work/android-pack")
    } else {
        s(&row, "pack").to_string()
    };
    out.insert(0, (PathBuf::new(), target, true));
    Ok(out)
}

/// What one folder or file needs.
struct Plan {
    remote: String,
    folder: bool,
    tmp: String,
    /// The device folder or file it starts from: the .tmp a stopped copy left, or what is there.
    base: String,
    mine: BTreeMap<String, LocalFile>,
    send: Vec<String>,
    drop: Vec<String>,
    shas: HashMap<String, String>,
    times: HashMap<String, u64>,
    bytes: u64,
    whole: u64,
}

impl Plan {
    fn at(&self, rel: &str) -> String {
        if rel.is_empty() {
            self.tmp.clone()
        } else {
            format!("{}/{rel}", self.tmp)
        }
    }
}

fn plan(
    adb: &Adb,
    serial: &str,
    sync: &mut Sync,
    (local, remote, folder): &(PathBuf, String, bool),
    known: &Map<String, Value>,
    stop: &dyn Fn() -> bool,
) -> Result<Plan> {
    device_path(remote, 3)?;
    let tmp = format!("{remote}.tmp");
    let mine = if *folder {
        local_tree(local)
    } else {
        BTreeMap::from([(String::new(), LocalFile::of(local.clone()))])
    };
    let (base, there) = if *folder {
        match tree(sync, &tmp)? {
            Some(on_tmp) => (tmp.clone(), on_tmp),
            None => (remote.clone(), tree(sync, remote)?.unwrap_or_default()),
        }
    } else {
        let (s_tmp, s_old) = (sync.stat(&tmp)?, sync.stat(remote)?);
        let local_size = mine[""].size;
        match s_tmp {
            Some(t) if t.size == local_size => (
                tmp.clone(),
                BTreeMap::from([(String::new(), (t.size, t.mtime))]),
            ),
            _ => (
                remote.clone(),
                s_old.map_or_else(BTreeMap::new, |o| {
                    BTreeMap::from([(String::new(), (o.size, o.mtime))])
                }),
            ),
        }
    };
    let at = |rel: &str| {
        if rel.is_empty() {
            base.clone()
        } else {
            format!("{base}/{rel}")
        }
    };
    let fin = |rel: &str| {
        if rel.is_empty() {
            remote.clone()
        } else {
            format!("{remote}/{rel}")
        }
    };
    let (mut same, mut send, mut ask, mut shas) =
        (Vec::new(), Vec::new(), Vec::new(), HashMap::new());
    for (rel, lf) in &mine {
        let (size, mtime) = (lf.size, lf.mtime);
        let d = there.get(rel);
        let r = known.get(&fin(rel)).and_then(Value::as_object);
        match d {
            Some(d) if d.0 == size => {
                let r_at = r.map(|r| {
                    (
                        r.get("size").and_then(Value::as_u64),
                        r.get("time").and_then(Value::as_u64),
                    )
                });
                if let Some(r) = r.filter(|_| r_at == Some((Some(d.0), Some(d.1)))) {
                    // the device file is the one the PC copied
                    let theirs = s(r, "sha256").to_string();
                    if r.get("local_time")
                        .or_else(|| r.get("time"))
                        .and_then(Value::as_u64)
                        == Some(mtime)
                        || sha256_file(&lf.path, Some(stop))? == theirs
                    {
                        same.push(rel.clone());
                        shas.insert(rel.clone(), theirs);
                    } else {
                        send.push(rel.clone());
                    }
                } else {
                    ask.push(rel.clone());
                }
            }
            _ => send.push(rel.clone()),
        }
    }
    if !ask.is_empty() {
        let theirs = sha_on_device(
            adb,
            serial,
            &ask.iter().map(|rel| at(rel)).collect::<Vec<_>>(),
        )?;
        for rel in ask {
            let sha = sha256_file(&mine[&rel].path, Some(stop))?;
            if theirs.get(&at(&rel)) == Some(&sha) {
                same.push(rel.clone());
            } else {
                send.push(rel.clone());
            }
            shas.insert(rel, sha);
        }
    }
    let times = same.iter().map(|rel| (rel.clone(), there[rel].1)).collect();
    send.sort();
    let drop = if *folder {
        there
            .keys()
            .filter(|k| !mine.contains_key(*k))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    Ok(Plan {
        remote: remote.clone(),
        folder: *folder,
        bytes: send.iter().map(|rel| mine[rel].size).sum(),
        whole: mine.values().map(|f| f.size).sum(),
        tmp,
        base,
        mine,
        send,
        drop,
        shas,
        times,
    })
}

/// How a copy goes.
pub struct CopyOptions<'a> {
    pub progress: Option<&'a mut dyn FnMut(&Progress)>,
    pub stop: Option<&'a dyn Fn() -> bool>,
    /// A low battery was accepted.
    pub battery_ok: bool,
    /// Tell the app to look for new games afterwards.
    pub scan: bool,
    /// Open Peanuts Native on the device when starting a copy (only when no game runs).
    pub open_app: bool,
    /// "the Thor", for the words.
    pub name: String,
    pub compress: bool,
    /// A copy above this asks first on a low battery ([`BIG`]).
    pub big: u64,
    /// A copy sending at least this sets the device's speed ([`SPEED_FROM`]).
    pub speed_from: u64,
    /// The device serial (`ro.serialno`) under which `copies.json` is stored; empty uses the ADB transport.
    pub record_serial: String,
}

impl Default for CopyOptions<'_> {
    fn default() -> Self {
        Self {
            progress: None,
            stop: None,
            battery_ok: false,
            scan: true,
            open_app: true,
            name: "the device".into(),
            compress: true,
            big: BIG,
            speed_from: SPEED_FROM,
            record_serial: String::new(),
        }
    }
}

/// What a copy did.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Copied {
    pub title_id: String,
    /// Bytes sent.
    pub sent: u64,
    /// Files sent.
    pub files: usize,
    /// Seconds it took.
    pub took: f64,
    pub speed: f64,
    pub places: Vec<String>,
    pub scanned: bool,
    /// The app answered status.
    pub asked: bool,
    /// Words for the screen: "" or why the pack went beside the game.
    pub note: String,
}

/// The app's status, and whether it is fresh. The app writes status.json only after a command of its process, so a file may be
/// missing or old: ask for it with status first. While a game is in front, or for an app without the control interface, the file
/// as it is (None when there is none).
fn app_status(
    adb: &Adb,
    serial: &str,
    package: &str,
) -> Result<(Option<Map<String, Value>>, bool)> {
    match control::send(adb, serial, package, "status", &[], crate::SHELL) {
        Ok(_) => Ok((control::read_status(adb, serial, package)?, true)),
        Err(_) => Ok((control::read_status(adb, serial, package)?, false)), // GameRunning, NoControl, no answer
    }
}

/// See the module's text.
pub fn copy_game(
    adb: &Adb,
    data: &Path,
    serial: &str,
    package: &str,
    pack: &Path,
    game: Option<&Path>,
    opts: CopyOptions<'_>,
) -> Result<Copied> {
    let stop: &dyn Fn() -> bool = opts.stop.unwrap_or(&never);
    let mut progress = opts.progress;
    if !pack.join("pack.tsv").is_file() {
        return Err(Error::Transfer(format!(
            "{} has no pack.tsv",
            pack.display()
        )));
    }
    if control::game_running(adb, serial, package)? {
        return Err(Error::game(
            "A game is running on the device. The PC waits until it is closed.",
        ));
    }
    let title = title_of(pack)?;
    let (status, asked) = app_status(adb, serial, package)?;
    let mut goes = places(status.as_ref(), &title, game)?;
    goes[0].0 = pack.to_path_buf();
    for (_, remote, _) in &goes {
        device_path(remote, 3)?;
    }
    let record_serial = if opts.record_serial.is_empty() {
        serial
    } else {
        opts.record_serial.as_str()
    };
    let mut records = {
        let _g = COPIES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        read_records(data, record_serial)
    };
    let known = records.files(&title);
    let started = Instant::now();
    if let Some(p) = progress.as_mut() {
        p(&Progress {
            step: "check".into(),
            ..Progress::default()
        });
    }

    let mut plans = Vec::new();
    {
        let mut sync = adb.sync(serial, Duration::from_secs(60), opts.compress)?;
        for g in &goes {
            plans.push(plan(adb, serial, &mut sync, g, &known, stop)?);
        }
    }

    // the space, on each volume: a new folder needs its whole size (the old one stays until the swap), a .tmp only what is sent
    let dirs: BTreeSet<String> = plans
        .iter()
        .map(|p| crate::inventory::parent(&p.remote))
        .collect();
    let mut mkdir = vec!["mkdir".to_string(), "-p".into()];
    mkdir.extend(dirs);
    sh(adb, serial, &[mkdir])?;
    let mut need: Vec<(String, u64, u64)> = Vec::new();
    for p in &plans {
        let (free, volume) = free(adb, serial, &crate::inventory::parent(&p.remote))?;
        let writes = if p.base == p.tmp || !p.folder {
            p.bytes
        } else {
            p.whole
        };
        match need.iter_mut().find(|(v, _, _)| *v == volume) {
            Some(n) => n.2 += writes,
            None => need.push((volume, free, writes)),
        }
    }
    for (_, free, writes) in &need {
        let wants = *writes as f64 * ROOM;
        if *writes > 0 && wants > *free as f64 {
            return Err(no_room((wants - *free as f64) as u64, &opts.name));
        }
    }
    let total: u64 = plans.iter().map(|p| p.bytes).sum();
    if total > opts.big && !opts.battery_ok {
        let (level, charging) = battery(adb, serial)?;
        if level < LOW && !charging {
            return Err(Error::LowBattery(format!(
                "The battery of {} is at {level} % and it is not charging. Plug it in to copy {}",
                opts.name,
                size_words(total)
            )));
        }
    }

    if asked && total > 0 && opts.open_app {
        let _ = control::send(adb, serial, package, "nav", &[("to", "home")], crate::SHELL);
    }

    let mut meter = Meter::new(total, progress, stop);
    let mut sent_files = 0;
    if !records.games.contains_key(&title) {
        records.games.insert(title.clone(), json!({"files": {}}));
    }
    {
        let mut sync = adb.sync(serial, Duration::from_secs(60), opts.compress)?;
        for p in &mut plans {
            if stop() {
                return Err(Error::Stopped);
            }
            if p.send.is_empty() && p.drop.is_empty() && p.base == p.remote {
                remember(&mut records, &title, p);
                continue;
            }
            let tmp = p.tmp.clone();
            if p.folder {
                if p.base == p.remote {
                    if sync.stat(&p.remote)?.is_some() {
                        sh(
                            adb,
                            serial,
                            &[
                                cmd(&["rm", "-rf", &tmp]),
                                cmd(&["cp", "-a", &p.remote, &tmp]),
                            ],
                        )?;
                    } else {
                        sh(adb, serial, &[cmd(&["mkdir", "-p", &tmp])])?;
                    }
                }
                // shortcut: a folder emptied this way stays, empty; nothing reads it
                for chunk in p.drop.chunks(40) {
                    let mut rm = cmd(&["rm", "-f"]);
                    rm.extend(chunk.iter().map(|rel| format!("{tmp}/{rel}")));
                    sh(adb, serial, &[rm])?;
                }
                let dirs: BTreeSet<String> = p
                    .send
                    .iter()
                    .map(|rel| crate::inventory::parent(&format!("{tmp}/{rel}")))
                    .filter(|d| *d != tmp)
                    .collect();
                if !dirs.is_empty() {
                    let mut mkdir = cmd(&["mkdir", "-p"]);
                    mkdir.extend(dirs);
                    sh(adb, serial, &[mkdir])?;
                }
            }
            for rel in p.send.clone() {
                let lf = &p.mine[&rel];
                let local = lf.path.clone();
                let shown = if rel.is_empty() {
                    local
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    rel.clone()
                };
                meter.at(&shown);
                let mut step = |n: u64| meter.step(n);
                sync.push(&local, &p.at(&rel), 0o644, Some(&mut step))?;
                p.shas.insert(rel.clone(), sha256_file(&local, Some(stop))?);
                p.times.insert(rel, lf.mtime);
                sent_files += 1;
            }
            if let Err(e) = check(adb, serial, &mut sync, p) {
                if !stop() {
                    let _ = sh(
                        adb,
                        serial,
                        &[cmd(&["rm", if p.folder { "-rf" } else { "-f" }, &tmp])],
                    );
                }
                return Err(e);
            }
            if stop() {
                return Err(Error::Stopped);
            }
            if p.folder {
                sh(
                    adb,
                    serial,
                    &[
                        cmd(&["rm", "-rf", &p.remote]),
                        cmd(&["mv", &tmp, &p.remote]),
                    ],
                )?;
            } else {
                sh(adb, serial, &[cmd(&["mv", "-f", &tmp, &p.remote])])?;
            }
            remember(&mut records, &title, p);
            let _g = COPIES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            write_records(data, record_serial, &records)?;
        }
    }

    let took = started.elapsed().as_secs_f64();
    if let Some(Value::Object(g)) = records.games.get_mut(&title) {
        g.insert(
            "copied".into(),
            json!(crate::local(crate::now(), "%Y-%m-%dT%H:%M:%S")),
        );
    }
    if total >= opts.speed_from && took > 0.0 {
        records
            .extra
            .insert("speed".into(), json!((total as f64 / took) as u64));
    }
    {
        let _g = COPIES_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        write_records(data, record_serial, &records)?;
    }
    let scanned = opts.scan
        && control::send(adb, serial, package, "scan", &[], crate::SHELL)
            .is_ok_and(|last| crate::truthy(&last, "ok")); // the copy is done; the app finds it at its next scan otherwise
    Ok(Copied {
        title_id: title,
        sent: total,
        files: sent_files,
        took,
        speed: if took > 0.0 { total as f64 / took } else { 0.0 },
        places: plans.iter().map(|p| p.remote.clone()).collect(),
        scanned,
        asked,
        note: if status.is_some() {
            String::new()
        } else {
            "The app did not say where it keeps its packs, so the pack went beside the game".into()
        },
    })
}

/// Every file's size, and the SHA-256 of the files that were sent, on the device before the swap.
fn check(adb: &Adb, serial: &str, sync: &mut Sync, p: &mut Plan) -> Result<()> {
    let there: BTreeMap<String, (u64, u64)> = if p.folder {
        tree(sync, &p.tmp)?.unwrap_or_default()
    } else {
        let at = if !p.send.is_empty() || p.base == p.tmp {
            &p.tmp
        } else {
            &p.remote
        };
        sync.stat(at)?
            .map(|st| BTreeMap::from([(String::new(), (st.size, st.mtime))]))
            .unwrap_or_default()
    };
    let mut wrong: BTreeSet<String> = p
        .mine
        .iter()
        .filter(|(rel, local)| there.get(*rel).map(|t| t.0) != Some(local.size))
        .map(|(rel, _)| rel.clone())
        .collect();
    if p.folder {
        wrong.extend(
            there
                .keys()
                .filter(|rel| !p.mine.contains_key(*rel))
                .cloned(),
        );
    }
    let sums = sha_on_device(
        adb,
        serial,
        &p.send.iter().map(|rel| p.at(rel)).collect::<Vec<_>>(),
    )?;
    wrong.extend(
        p.send
            .iter()
            .filter(|rel| sums.get(&p.at(rel)) != p.shas.get(*rel))
            .cloned(),
    );
    if !wrong.is_empty() {
        let named: Vec<&str> = wrong.iter().take(3).map(String::as_str).collect();
        let named = named.join(", ");
        return Err(Error::Transfer(format!(
            "The copy on the device is not right ({}). Copy it again",
            if named.is_empty() {
                p.remote.as_str()
            } else {
                named.as_str()
            }
        )));
    }
    for (rel, &(_, dev_mtime)) in &there {
        if p.mine.contains_key(rel) {
            p.times.insert(rel.clone(), dev_mtime);
        }
    }
    Ok(())
}

fn remember(records: &mut Copies, title: &str, p: &Plan) {
    let game = records
        .games
        .entry(title.to_string())
        .or_insert_with(|| json!({"files": {}}));
    if !game.is_object() {
        *game = json!({"files": {}});
    }
    let game = game.as_object_mut().expect("an object");
    let files = game.entry("files").or_insert_with(|| json!({}));
    if !files.is_object() {
        *files = json!({});
    }
    let files = files.as_object_mut().expect("an object");
    let inside = format!("{}/", p.remote);
    files.retain(|k, _| *k != p.remote && !k.starts_with(&inside));
    for (rel, local) in &p.mine {
        let key = if rel.is_empty() {
            p.remote.clone()
        } else {
            format!("{}/{rel}", p.remote)
        };
        files.insert(
            key,
            json!({
                "size": local.size,
                "time": p.times.get(rel).copied().unwrap_or(0),
                "local_time": local.mtime,
                "sha256": p.shas.get(rel).cloned().unwrap_or_default(),
            }),
        );
    }
}

// -- removing -----------------------------------------------------------------------------------------------------------------

/// A device path the user confirmed for removal, as stat gave it when they did.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Confirmed {
    pub path: String,
    pub size: u64,
    pub mtime: u64,
}

/// The folders the PC may remove in: the app's game folder and the app's own folder.
pub fn managed(package: &str, status: Option<&Map<String, Value>>) -> Vec<String> {
    let folder = status
        .map(|st| obj(obj(st, "app"), "folders"))
        .and_then(|f| f.get("game"));
    let root = match folder {
        Some(Value::Object(f)) => s(f, "path").to_string(),
        Some(Value::String(f)) => f.clone(),
        _ => String::new(),
    };
    let root = if root.is_empty() {
        DEVICE_ROOT.to_string()
    } else {
        root
    };
    vec![crate::inventory::norm(&root), control::app_dir(package)]
}

/// Removes confirmed items, each by its exact path and only while it is still exactly as it was. Never a save, never the app's
/// folder as a whole, never outside the managed folders. `status`: the app's status.json, None to read it. Returns the paths
/// removed.
pub fn remove(
    adb: &Adb,
    serial: &str,
    package: &str,
    items: &[Confirmed],
    status: Option<&Map<String, Value>>,
) -> Result<Vec<String>> {
    if control::game_running(adb, serial, package)? {
        return Err(Error::game(
            "A game is running on the device. The PC waits until it is closed.",
        ));
    }
    let read;
    let status = match status {
        Some(st) => Some(st),
        None => {
            read = control::read_status(adb, serial, package)?;
            read.as_ref()
        }
    };
    let inside = managed(package, status);
    let saves = format!("{}/saves", control::app_dir(package));
    let mut gone = Vec::new();
    for item in items {
        let path = device_path(&item.path, 3)?;
        let norm_path = crate::inventory::norm(&path);
        if !inside
            .iter()
            .any(|top| norm_path.starts_with(&format!("{top}/")))
            || norm_path == saves
            || norm_path.starts_with(&format!("{saves}/"))
        {
            return Err(Error::Transfer(format!(
                "{path} is outside the folders the PC looks after: it is not removed"
            )));
        }
        let Some(now) = adb.stat(serial, &path)? else {
            continue;
        };
        if now.mtime != item.mtime || (now.is_file() && now.size != item.size) {
            continue; // changed since it was confirmed: left as it is
        }
        sh(
            adb,
            serial,
            &[cmd(&["rm", if now.is_dir() { "-rf" } else { "-f" }, &path])],
        )?;
        gone.push(path);
    }
    Ok(gone)
}

// -- moving to the PC ---------------------------------------------------------------------------------------------------------

/// One file moved to the PC.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Moved {
    pub device: String,
    pub pc: PathBuf,
    pub size: u64,
    pub mtime: u64,
    pub sha256: String,
    /// The PC's copy checked out; a file whose check failed is deleted on the PC (the copy, never the original).
    pub ok: bool,
}

/// How a move goes.
#[derive(Default)]
pub struct MoveOptions<'a> {
    pub progress: Option<&'a mut dyn FnMut(&Progress)>,
    pub stop: Option<&'a dyn Fn() -> bool>,
    /// "the Thor", for the words; "the device" when empty.
    pub name: String,
    /// The PC's free bytes where the files go; None to ask the PC.
    pub free: Option<u64>,
}

/// See the module's text.
pub fn move_to_pc(
    adb: &Adb,
    serial: &str,
    paths: &[String],
    folder: &Path,
    opts: MoveOptions<'_>,
) -> Result<Vec<Moved>> {
    let stop: &dyn Fn() -> bool = opts.stop.unwrap_or(&never);
    let name = if opts.name.is_empty() {
        "the device"
    } else {
        opts.name.as_str()
    };
    let mut out = Vec::new();
    {
        let mut sync = adb.sync(serial, Duration::from_secs(60), true)?;
        let mut found = Vec::new();
        for path in paths {
            match sync.stat(path)? {
                Some(st) if st.is_file() => found.push((path.clone(), st.size, st.mtime)),
                _ => return Err(Error::Transfer(format!("{path} is not on {name}"))),
            }
        }
        let total: u64 = found.iter().map(|f| f.1).sum();
        std::fs::create_dir_all(folder)
            .map_err(|e| Error::Transfer(format!("{} cannot be made ({e})", folder.display())))?;
        let free = match opts.free {
            Some(f) => f,
            None => fs4::available_space(folder).unwrap_or(u64::MAX),
        };
        if total as f64 * ROOM > free as f64 {
            return Err(no_room(
                (total as f64 * ROOM - free as f64) as u64,
                "the PC",
            ));
        }
        let mut meter = Meter::new(total, opts.progress, stop);
        for (path, size, mtime) in found {
            let target = folder.join(crate::inventory::name(&path));
            if target.exists() {
                return Err(Error::Transfer(format!(
                    "{} is already on the PC",
                    target.display()
                )));
            }
            meter.at(&target
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default());
            let mut step = |n: u64| meter.step(n);
            sync.pull(&path, &target, Some(&mut step))?;
            crate::set_mtime(&target, mtime as f64);
            out.push(Moved {
                device: path,
                sha256: sha256_file(&target, Some(stop))?,
                pc: target,
                size,
                mtime,
                ok: false,
            });
        }
    }
    let theirs = sha_on_device(
        adb,
        serial,
        &out.iter().map(|o| o.device.clone()).collect::<Vec<_>>(),
    )?;
    for o in &mut out {
        o.ok = theirs.get(&o.device) == Some(&o.sha256) && size_of(&o.pc) == o.size;
        if !o.ok {
            let _ = std::fs::remove_file(&o.pc);
        }
    }
    Ok(out)
}

/// The question after a move, for the files that were checked.
pub fn removal_question(moved: &[Moved], name: &str) -> String {
    let ok: u64 = moved.iter().filter(|o| o.ok).map(|o| o.size).sum();
    format!(
        "Remove {} of game files from {name}? The PC has a checked copy.",
        size_words(ok)
    )
}

// -- the 1.0 Copy to the phone ------------------------------------------------------------------------------------------------

/// "31 MB/s · 2 min left" for a progress; "" before there is a speed.
pub fn speed_words(p: &Progress) -> String {
    if p.step != "copy" || p.speed == 0.0 {
        return String::new();
    }
    let rest = match p.left {
        None => String::new(),
        Some(left) if left >= 60.0 => format!(" · {} min left", (left / 60.0).floor() as u64 + 1),
        Some(left) => format!(" · {} s left", (left.floor() as u64).max(1)),
    };
    format!("{:.0} MB/s{rest}", p.speed / 1_048_576.0)
}

/// The app a copy goes to: the one the PC looks after on the device (`known`); a device the PC does not know yet takes the release
/// app first, and without one the places push-pack.py uses. None while the device's own app is not on it: nothing goes to another
/// app before the user picks one.
pub fn copy_app(apps: &[String], known: Option<&str>) -> Option<String> {
    match known.filter(|a| !a.is_empty()) {
        Some(app) => apps.iter().any(|a| a == app).then(|| app.to_string()),
        None => Some(
            apps.first()
                .cloned()
                .unwrap_or_else(|| control::RELEASE.to_string()),
        ),
    }
}

/// Copy to the phone (Build page and Library): the phone picked, or the only one connected, for the Peanuts Native the PC looks
/// after on it ([`copy_app`]).
pub fn to_phone(
    adb: &Adb,
    data: &Path,
    serial: &str,
    pack: &Path,
    game: Option<&Path>,
    adb_exe: Option<&Path>,
    mut opts: CopyOptions<'_>,
) -> Result<Copied> {
    if !adb.start_server(adb_exe) {
        return Err(Error::Transfer(
            "No phone connection. Check the cable and that USB debugging is allowed".into(),
        ));
    }
    let ready: Vec<_> = adb.devices()?.into_iter().filter(|d| d.ready).collect();
    let phone = match ready.iter().find(|d| d.serial == serial) {
        Some(d) => d.clone(),
        None if ready.len() == 1 => ready[0].clone(),
        None if ready.is_empty() => {
            return Err(Error::Transfer(
                "No phone found. Check the cable and that USB debugging is allowed".into(),
            ));
        }
        None => {
            return Err(Error::Transfer(
                "Several phones are connected: pick one".into(),
            ));
        }
    };
    let apps = control::packages(adb, &phone.serial)?;
    // the device the PC knows by this connection (over Wi-Fi it is named by its address: the device says its serial)
    let records = crate::devices::load(&crate::devices::devices_file(data));
    let mut known = records.iter().find(|r| s(r, "serial") == phone.serial);
    let mut real_serial = phone.serial.clone();
    if known.is_none()
        && let Ok(r) = adb.shell(&phone.serial, "getprop ro.serialno", SH)
    {
        let trimmed = r.out.trim();
        if !trimmed.is_empty() {
            real_serial = trimmed.to_string();
        }
        known = records.iter().find(|k| s(k, "serial") == trimmed);
    }
    let package = copy_app(&apps, known.map(|r| s(r, "app"))).ok_or_else(|| {
        Error::Transfer(format!(
            "The app the PC looks after is not on the {}. Choose its app on the Devices page",
            phone.name
        ))
    })?;
    opts.name = format!("the {}", phone.name);
    if opts.record_serial.is_empty() {
        opts.record_serial = known.map_or(real_serial, |r| s(r, "serial").to_string());
    }
    copy_game(adb, data, &phone.serial, &package, pack, game, opts)
}
