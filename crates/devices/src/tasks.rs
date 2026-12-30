// Developed by @davdxpx
//! Tasks (docs/specs/tasks.md): the plan of Bring it up to date, its top line, which device task may start, and the work each
//! device task does on a thread. The Tasks list itself keeps its rows as `base::Task`, as queue.json holds them.

use crate::transfers::{self, Confirmed, CopyOptions, MoveOptions, Progress};
use crate::{Adb, Error, Result, list, num, obj, s, saves, truthy};
use adb::control;
use base::Task;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub use base::DEVICE_KINDS;

/// The inventory's states a plan brings; newer starts unticked.
pub const BRING: [&str; 3] = ["build", "update_pc", "newer"];
pub const SETTLED: [&str; 6] = ["ready", "copied", "done", "stopped", "failed", "skipped"];
/// Seconds between two looks at a device whose game runs.
pub const RECHECK: f64 = 10.0;
pub const DEVICES_AT_ONCE: usize = 2;

pub fn gb(n: f64) -> String {
    format!("{:.1} GB", n / (1u64 << 30) as f64)
}

pub fn minutes(seconds: f64) -> String {
    let m = ((seconds / 60.0).round_ties_even() as u64).max(1);
    if m < 90 {
        format!("about {m} min")
    } else {
        format!("about {} h {} min", m / 60, m % 60)
    }
}

/// What a copy of this pack and its game sends at most: the pack folder and the .nup with its icon.
pub fn size_of(record: &Map<String, Value>) -> u64 {
    fn tree(p: &Path) -> u64 {
        std::fs::read_dir(p)
            .map(|r| {
                r.flatten()
                    .map(|e| {
                        let p = e.path();
                        if p.is_dir() {
                            tree(&p)
                        } else {
                            std::fs::metadata(&p).map_or(0, |m| m.len())
                        }
                    })
                    .sum()
            })
            .unwrap_or(0)
    }
    let mut total = 0;
    let pack = Path::new(s(record, "pack"));
    if !s(record, "pack").is_empty() && pack.is_dir() {
        total += tree(pack);
    }
    if !s(record, "game").is_empty() {
        let game = PathBuf::from(s(record, "game"));
        for p in [game.clone(), game.with_extension("png")] {
            if p.is_file() {
                total += std::fs::metadata(&p).map_or(0, |m| m.len());
            }
        }
    }
    total
}

/// The library's pack for a game: the newest of that game at least as new as the device's, a ready one before an old one.
pub fn best<'a>(
    records: &'a [Map<String, Value>],
    app: &str,
    version: Option<u64>,
) -> Option<&'a Map<String, Value>> {
    let mut mine: Vec<&Map<String, Value>> = records
        .iter()
        .filter(|r| s(r, "app").to_uppercase() == app)
        .filter(
            |r| match (version, r.get("number").and_then(Value::as_u64)) {
                (Some(v), Some(n)) => n >= v,
                _ => true,
            },
        )
        .collect();
    let key = |r: &Map<String, Value>| {
        (
            r.get("number").and_then(Value::as_u64).unwrap_or(0),
            s(r, "state") == "ready",
        )
    };
    mine.sort_by_key(|r| std::cmp::Reverse(key(r)));
    mine.first().copied()
}

/// A device as the plan sheet sees it.
#[derive(Clone, Debug, Default)]
pub struct PlanDevice {
    pub serial: String,
    pub name: String,
    pub picture: String,
    pub package: String,
    pub free: u64,
    /// Bytes per second of its last big copy.
    pub speed: Option<f64>,
    pub connected: bool,
    /// The inventory's findings' games: title_id, name, state, version.
    pub games: Vec<Value>,
    /// The inventory's findings' leftovers.
    pub leftovers: Vec<Value>,
    /// Bytes the ticked games must leave free, in the order the games come.
    pub keep: u64,
}

/// One file of a clean or move line.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FileLine {
    pub path: String,
    pub size: u64,
    pub mtime: u64,
    pub words: String,
}

/// One line of the plan sheet.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Line {
    pub key: String,
    /// game, clean, move or saves.
    pub kind: String,
    pub serial: String,
    pub device: String,
    pub picture: String,
    pub package: String,
    pub title_id: String,
    pub name: String,
    pub state: String,
    pub ticked: bool,
    pub can: bool,
    pub why: String,
    /// The library's pack is built first.
    pub build: bool,
    /// The library's id.
    pub record: String,
    pub size: u64,
    pub took: Option<f64>,
    pub version: String,
    pub files: Vec<FileLine>,
    /// For saves: the backup to put.
    pub backup: String,
    pub words: String,
}

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct DeviceSummary {
    pub name: String,
    pub free: u64,
    pub speed: Option<f64>,
}

/// The plan of Bring it up to date.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub lines: Vec<Line>,
    pub notes: Vec<String>,
    pub devices: HashMap<String, DeviceSummary>,
}

fn file_lines(found: &[&Map<String, Value>]) -> Vec<FileLine> {
    found
        .iter()
        .map(|x| {
            let st = obj(x, "stat");
            FileLine {
                path: s(x, "path").into(),
                size: num(st, "size") as u64,
                mtime: num(st, "mtime") as u64,
                words: s(x, "sizeWords").into(),
            }
        })
        .collect()
}

/// One line per game to bring, one for the leftovers to clean and one for the game files to move, each with `ticked`.
pub fn plan(devices: &[PlanDevice], records: &[Map<String, Value>]) -> Plan {
    let (mut lines, mut notes) = (Vec::new(), Vec::new());
    for d in devices {
        let mut room = d.free as f64 - d.keep as f64;
        let games: Vec<&Map<String, Value>> = d.games.iter().filter_map(Value::as_object).collect();
        if games.iter().any(|g| s(g, "state") == "update_app") {
            notes.push(format!(
                "Update Peanuts Native on the {} first. Until then the PC builds nothing for it.",
                d.name
            ));
        } else if games.iter().any(|g| s(g, "state") == "update_builder") {
            notes.push(format!(
                "The {} has a newer Peanuts Native. Update the builder first. Until then the PC builds nothing for it.",
                d.name
            ));
        }
        let picture = if d.picture.is_empty() {
            "phone".to_string()
        } else {
            d.picture.clone()
        };
        let base = |key: String, kind: &str, name: &str| Line {
            key,
            kind: kind.into(),
            serial: d.serial.clone(),
            device: d.name.clone(),
            picture: picture.clone(),
            package: d.package.clone(),
            name: name.into(),
            can: true,
            ..Line::default()
        };
        for g in &games {
            let state = s(g, "state");
            if !BRING.contains(&state) {
                continue;
            }
            let tid = s(g, "title_id").to_uppercase();
            let name = if s(g, "name").is_empty() {
                tid.clone()
            } else {
                s(g, "name").to_string()
            };
            let mut line = Line {
                title_id: tid.clone(),
                state: state.into(),
                ticked: state != "newer",
                ..base(format!("{}/{tid}", d.serial), "game", &name)
            };
            match best(records, &tid, g.get("version").and_then(Value::as_u64)) {
                None => {
                    line.ticked = false;
                    line.can = false;
                    line.why = if state == "update_pc" && best(records, &tid, None).is_some() {
                        "The PC has no newer version than the device's".into()
                    } else {
                        "The PC has no files of this game. Build it once on the Build page".into()
                    };
                }
                Some(r) => {
                    line.build = s(r, "state") != "ready";
                    line.record = s(r, "id").into();
                    line.size = num(r, "copySize") as u64;
                    line.took = r.get("took").and_then(Value::as_f64);
                    line.version = s(r, "version").into();
                    if line.build && !truthy(r, "inputsOk") {
                        line.ticked = false;
                        line.can = false;
                        line.why = "The files it was built from are gone".into();
                    } else if state == "newer" {
                        line.why = "A newer build is possible. The game runs as it is".into();
                    }
                }
            }
            if line.ticked {
                let needs = line.size as f64 * transfers::ROOM;
                if needs > room {
                    line.ticked = false;
                    line.why = format!("Needs {} more", gb(needs - room));
                } else {
                    room -= needs;
                }
            }
            lines.push(line);
        }
        let leftovers: Vec<&Map<String, Value>> =
            d.leftovers.iter().filter_map(Value::as_object).collect();
        let cleans: Vec<&Map<String, Value>> = leftovers
            .iter()
            .copied()
            .filter(|x| truthy(x, "clean") && truthy(x, "stat"))
            .collect();
        if !cleans.is_empty() {
            lines.push(Line {
                size: cleans.iter().map(|x| num(x, "size") as u64).sum(),
                files: file_lines(&cleans),
                ..base(format!("{}/clean", d.serial), "clean", "Leftovers")
            });
        }
        let moves: Vec<&Map<String, Value>> = leftovers
            .iter()
            .copied()
            .filter(|x| s(x, "action") == "move" && truthy(x, "stat"))
            .collect();
        if !moves.is_empty() {
            lines.push(Line {
                size: moves.iter().map(|x| num(x, "size") as u64).sum(),
                files: file_lines(&moves),
                ..base(
                    format!("{}/move", d.serial),
                    "move",
                    "Game files the device no longer needs",
                )
            });
        }
    }
    for line in &mut lines {
        line.words = line_words(line);
    }
    Plan {
        lines,
        notes,
        devices: devices
            .iter()
            .map(|d| {
                (
                    d.serial.clone(),
                    DeviceSummary {
                        name: d.name.clone(),
                        free: d.free,
                        speed: d.speed,
                    },
                )
            })
            .collect(),
    }
}

fn line_words(line: &Line) -> String {
    let size = if line.size > 0 {
        transfers::size_words(line.size)
    } else {
        String::new()
    };
    let n = line.files.len();
    let doing = match line.kind.as_str() {
        "game" if line.build => "Build and copy".to_string(),
        "game" => "Copy".into(),
        "clean" => format!("Remove {n} file{}", if n != 1 { "s" } else { "" }),
        "move" => format!(
            "Move {n} file{} to the PC, checked, then remove {} from the device",
            if n != 1 { "s" } else { "" },
            if n != 1 { "them" } else { "it" }
        ),
        _ => String::new(),
    };
    [
        line.why.as_str(),
        if line.can { doing.as_str() } else { "" },
        if line.can { size.as_str() } else { "" },
    ]
    .into_iter()
    .filter(|w| !w.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

fn plural(n: usize) -> &'static str {
    if n != 1 { "s" } else { "" }
}

/// The plan sheet's top line for what is ticked.
pub fn summary(p: &Plan) -> String {
    let on: Vec<&Line> = p.lines.iter().filter(|l| l.ticked && l.can).collect();
    let games: Vec<&Line> = on.iter().copied().filter(|l| l.kind == "game").collect();
    let mut builds: Vec<(&str, Option<f64>)> = Vec::new();
    for l in games.iter().filter(|l| l.build) {
        match builds.iter_mut().find(|(r, _)| *r == l.record) {
            Some(b) => b.1 = l.took,
            None => builds.push((&l.record, l.took)),
        }
    }
    let mut parts = Vec::new();
    if !builds.is_empty() {
        let n = builds.len();
        let took: Option<f64> = builds.iter().map(|b| b.1).sum();
        parts.push(format!(
            "Build {n} game{}{}",
            plural(n),
            took.map_or_else(String::new, |t| format!(" ({})", minutes(t)))
        ));
    }
    if !games.is_empty() {
        let size: u64 = games.iter().map(|l| l.size).sum();
        let speeds: Vec<Option<f64>> = games
            .iter()
            .map(|l| {
                p.devices
                    .get(&l.serial)
                    .and_then(|d| d.speed)
                    .filter(|s| *s != 0.0)
            })
            .collect();
        let time = if speeds.iter().all(Option::is_some) {
            let t: f64 = games
                .iter()
                .zip(&speeds)
                .map(|(l, s)| l.size as f64 / s.unwrap())
                .sum();
            format!(", {}", minutes(t))
        } else {
            String::new()
        };
        parts.push(format!(
            "Copy {} game{} ({}{time})",
            games.len(),
            plural(games.len()),
            gb(size as f64)
        ));
    }
    let n = on.iter().filter(|l| l.kind == "saves").count();
    if n > 0 {
        parts.push(format!("Bring {n} save{}", plural(n)));
    }
    for (kind, verb) in [("clean", "Clean up"), ("move", "Move to the PC")] {
        if on.iter().any(|l| l.kind == kind) {
            let size: u64 = on.iter().filter(|l| l.kind == kind).map(|l| l.size).sum();
            parts.push(format!("{verb} {}", transfers::size_words(size)));
        }
    }
    if parts.is_empty() {
        return "Nothing ticked".into();
    }
    let mut serials: Vec<&str> = Vec::new();
    for l in &on {
        if !serials.contains(&l.serial.as_str()) {
            serials.push(&l.serial);
        }
    }
    let mut after = Vec::new();
    for serial in serials {
        let Some(d) = p.devices.get(serial).filter(|d| d.free > 0) else {
            continue;
        };
        let mine = on.iter().filter(|l| l.serial == serial);
        let used: u64 = mine
            .clone()
            .filter(|l| l.kind == "game")
            .map(|l| l.size)
            .sum();
        let freed: u64 = mine
            .filter(|l| l.kind == "clean" || l.kind == "move")
            .map(|l| l.size)
            .sum();
        after.push((
            d.name.clone(),
            (d.free as f64 - used as f64 + freed as f64).max(0.0),
        ));
    }
    match after.len() {
        0 => {}
        1 => parts.push(format!("{} free afterwards", gb(after[0].1))),
        _ => parts.push(format!(
            "Free afterwards: {}",
            after
                .iter()
                .map(|(name, n)| format!("{} on the {name}", gb(*n)))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
    parts.join(" · ")
}

fn task(id: String, kind: &str, fields: Value) -> Task {
    Task {
        id,
        kind: kind.into(),
        extra: fields.as_object().cloned().unwrap_or_default(),
    }
}

/// The list's entries for the ticked lines, in the order they run: each build once, then each device's work and its Tell the app.
/// Build entries carry `record` (the library's id): the caller fills in what the build needs.
pub fn entries(p: &Plan, new_id: &mut dyn FnMut() -> String) -> Vec<Task> {
    let (mut out, mut builds) = (Vec::new(), HashMap::new());
    let on: Vec<&Line> = p.lines.iter().filter(|l| l.ticked && l.can).collect();
    for l in on.iter().filter(|l| l.kind == "game" && l.build) {
        if !builds.contains_key(&l.record) {
            let id = new_id();
            builds.insert(l.record.clone(), id.clone());
            out.push(task(
                id,
                "build",
                json!({"record": l.record, "name": l.name, "version": l.version}),
            ));
        }
    }
    let mut serials: Vec<&str> = Vec::new();
    for l in &on {
        if !serials.contains(&l.serial.as_str()) {
            serials.push(&l.serial);
        }
    }
    for serial in serials {
        let mine: Vec<&&Line> = on.iter().filter(|l| l.serial == serial).collect();
        let device = json!({"serial": serial, "device": mine[0].device, "devicePicture": mine[0].picture, "package": mine[0].package});
        let mut copies = Vec::new();
        for l in mine {
            let mut e = device.as_object().cloned().unwrap_or_default();
            e.insert("name".into(), json!(l.name));
            e.insert("size".into(), json!(l.size));
            e.insert("version".into(), json!(l.version));
            let id = new_id();
            let kind = match l.kind.as_str() {
                "game" => {
                    e.insert("title_id".into(), json!(l.title_id));
                    e.insert("record".into(), json!(l.record));
                    e.insert(
                        "after".into(),
                        json!(if l.build {
                            vec![builds[&l.record].clone()]
                        } else {
                            vec![]
                        }),
                    );
                    copies.push(id.clone());
                    "copy"
                }
                "saves" => {
                    e.insert("title_id".into(), json!(l.title_id));
                    e.insert("backup".into(), json!(l.backup));
                    "saves"
                }
                kind => {
                    e.insert(
                        "items".into(),
                        json!(
                            l.files
                                .iter()
                                .map(|f| json!({"path": f.path, "size": f.size, "mtime": f.mtime}))
                                .collect::<Vec<_>>()
                        ),
                    );
                    kind
                }
            };
            out.push(task(id, kind, Value::Object(e)));
        }
        if !copies.is_empty() {
            let mut e = device.as_object().cloned().unwrap_or_default();
            e.insert("name".into(), json!("Peanuts Native"));
            e.insert("after".into(), json!(copies));
            out.push(task(new_id(), "scan", Value::Object(e)));
        }
    }
    for e in &mut out {
        if e.kind != "build" {
            let words = doing(e);
            e.extra.insert("doing".into(), json!(words));
        }
    }
    out
}

/// How a device task that waits for something ends, or carries on.
#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    /// (state, the row's words).
    End(String, String),
    /// A copy takes its finished build's pack and game, and waits for nothing more.
    Takes { pack: String, nup: String },
}

fn field<'a>(t: &'a Task, key: &str) -> &'a str {
    t.extra.get(key).and_then(Value::as_str).unwrap_or("")
}

fn after_of(t: &Task) -> Vec<String> {
    list(&t.extra, "after")
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect()
}

/// What a build that ended means for a copy waiting for it.
pub fn built(build: &Task, copy: &Task) -> Ending {
    let state = field(build, "state");
    let result = obj(&build.extra, "result");
    // a collection's build makes a pack for each game in it
    let own = s(
        obj(result, "packs"),
        &field(copy, "title_id").to_uppercase(),
    );
    let pack = if own.is_empty() {
        s(result, "pack")
    } else {
        own
    };
    if (state == "ready" || state == "copied") && !pack.is_empty() {
        return Ending::Takes {
            pack: pack.into(),
            nup: s(result, "game").into(),
        };
    }
    Ending::End(
        "skipped".into(),
        if state == "stopped" {
            "Not copied: the build was stopped"
        } else {
            "Not copied: the build failed"
        }
        .into(),
    )
}

/// The run rules: one task per device at a time, at most two devices at once, a copy after its build, Tell the app after its copies,
/// nothing for a device that is away and nothing within [`RECHECK`] s of finding its game running. Returns which tasks start, what
/// the others wait for, and which end (or take their finished build's pack).
pub fn next_steps(
    rows: &[Task],
    connected: &HashSet<String>,
    now: f64,
) -> (
    Vec<String>,
    HashMap<String, String>,
    HashMap<String, Ending>,
) {
    let by_id: HashMap<&str, &Task> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let device = |r: &Task| DEVICE_KINDS.contains(&r.kind.as_str());
    let mut busy: HashSet<String> = rows
        .iter()
        .filter(|r| device(r) && field(r, "state") == "running")
        .map(|r| field(r, "serial").to_string())
        .collect();
    let (mut start, mut waits, mut ends) = (Vec::new(), HashMap::new(), HashMap::new());
    for r in rows {
        if !device(r) || field(r, "state") != "waiting" {
            continue;
        }
        let deps: Vec<Option<&&Task>> = after_of(r).iter().map(|i| by_id.get(i.as_str())).collect();
        if r.kind == "copy" && !deps.is_empty() && field(r, "pack").is_empty() {
            // a build that ended already handed its pack over; this one still runs, or is gone
            let Some(dep) = deps[0] else {
                ends.insert(
                    r.id.clone(),
                    Ending::End(
                        "skipped".into(),
                        "Not copied: its build was taken off the list".into(),
                    ),
                );
                continue;
            };
            if !SETTLED.contains(&field(dep, "state")) {
                waits.insert(r.id.clone(), "Waits for its build".to_string());
                continue;
            }
            let got = built(dep, r);
            let ended = matches!(got, Ending::End(..));
            ends.insert(r.id.clone(), got);
            if ended {
                continue;
            }
            // not handed over yet: it takes the pack now and may start in this pass
        }
        if r.kind == "scan" {
            let open = deps.iter().flatten().any(|d| {
                !SETTLED.contains(&field(d, "state"))
                    && !matches!(ends.get(&d.id), Some(Ending::End(..)))
            });
            if open {
                waits.insert(r.id.clone(), "After the copies".to_string());
                continue;
            }
            if !truthy(&r.extra, "new") {
                // set when one of its copies landed; kept in queue.json when the copies' rows are gone
                ends.insert(
                    r.id.clone(),
                    Ending::End("skipped".into(), "Nothing new to tell the app".into()),
                );
                continue;
            }
        }
        let serial = field(r, "serial");
        if !connected.contains(serial) {
            let name = if field(r, "device").is_empty() {
                "device"
            } else {
                field(r, "device")
            };
            waits.insert(r.id.clone(), format!("Waits for the {name}"));
        } else if num(&r.extra, "retry") > now {
            waits.insert(r.id.clone(), "Waits until the game is closed".to_string());
        } else if busy.contains(serial) || busy.len() >= DEVICES_AT_ONCE {
            waits.insert(r.id.clone(), "Waiting".to_string());
        } else {
            start.push(r.id.clone());
            busy.insert(serial.to_string());
        }
    }
    (start, waits, ends)
}

// ---- The work, on a thread ----

/// A game runs on the device: its game process, a game in front, or status.json's game.running. A status.json that says running
/// while neither of the others does may be old: the app is asked for a fresh one, which is safe then.
pub fn game_busy(adb: &Adb, transport: &str, package: &str) -> Result<bool> {
    if control::game_running(adb, transport, package)? || control::game_in_front(adb, transport)? {
        return Ok(true);
    }
    let running =
        |st: Option<Map<String, Value>>| st.is_some_and(|st| truthy(obj(&st, "game"), "running"));
    if !running(control::read_status(adb, transport, package)?) {
        return Ok(false);
    }
    if let Err(adb::Error::GameRunning(_)) = control::send(
        adb,
        transport,
        package,
        "status",
        &[],
        Duration::from_secs(10),
    ) {
        return Ok(true);
    }
    Ok(running(control::read_status(adb, transport, package)?))
}

/// What a device task did.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Ran {
    pub state: String,
    pub note: String,
}

fn ran(state: &str, note: impl Into<String>) -> Ran {
    Ran {
        state: state.into(),
        note: note.into(),
    }
}

/// One device task. Fails with a game running while one runs (the task waits and tries again), and with the other errors for the
/// caller to put in words ([`ended`]). `folder`: where Move to the PC puts the files.
pub fn run<'a>(
    adb: &Adb,
    data: &Path,
    e: &Task,
    transport: &str,
    progress: Option<&'a mut dyn FnMut(&Progress)>,
    stop: Option<&'a dyn Fn() -> bool>,
    folder: &Path,
) -> Result<Ran> {
    let pkg = field(e, "package");
    let name = format!(
        "the {}",
        if field(e, "device").is_empty() {
            "device"
        } else {
            field(e, "device")
        }
    );
    if e.kind != "scan" && game_busy(adb, transport, pkg)? {
        return Err(Error::game("A game is running on the device"));
    }
    let items = || -> Vec<Confirmed> {
        serde_json::from_value(e.extra.get("items").cloned().unwrap_or(json!([])))
            .unwrap_or_default()
    };
    match e.kind.as_str() {
        "copy" => {
            let nup = PathBuf::from(field(e, "nup"));
            let game = (!field(e, "nup").is_empty() && nup.exists()).then_some(nup.as_path());
            let got = transfers::copy_game(
                adb,
                data,
                transport,
                pkg,
                Path::new(field(e, "pack")),
                game,
                CopyOptions {
                    progress,
                    stop,
                    scan: false,
                    name,
                    record_serial: field(e, "serial").to_string(),
                    ..CopyOptions::default()
                },
            )?;
            let mut note = if got.sent > 0 {
                format!("Copied {}", transfers::size_words(got.sent))
            } else {
                "Already there".into()
            };
            if !got.note.is_empty() {
                note += &format!(". {}", got.note);
            }
            Ok(ran("copied", note))
        }
        "clean" => {
            let items = items();
            let gone = transfers::remove(adb, transport, pkg, &items, None)?;
            let left = items.len() - gone.len();
            let mut note = format!("Removed {}", gone.len());
            if left > 0 {
                note += &format!(". {left} changed since it was read and stayed");
            }
            Ok(ran("done", note))
        }
        "move" => {
            let confirmed = items();
            let paths: Vec<String> = confirmed.iter().map(|x| x.path.clone()).collect();
            let moved = transfers::move_to_pc(
                adb,
                transport,
                &paths,
                folder,
                MoveOptions {
                    progress,
                    stop,
                    name,
                    free: None,
                },
            )?;
            // only what is still exactly as the plan sheet showed it, and only once the PC's copy checked out
            let keep: Vec<Confirmed> = moved
                .iter()
                .filter(|o| o.ok)
                .filter_map(|o| {
                    confirmed
                        .iter()
                        .find(|c| c.path == o.device && c.mtime == o.mtime && c.size == o.size)
                        .cloned()
                })
                .collect();
            let gone = transfers::remove(adb, transport, pkg, &keep, None)?;
            let mut note = format!("Moved {} to {}", gone.len(), folder.display());
            if gone.len() != moved.len() {
                note += &format!(". {} stayed on the device", moved.len() - gone.len());
            }
            Ok(ran("done", note))
        }
        "saves" => {
            // never over a save: one the device has, even one made since the plan, stays as it is
            let tid = field(e, "title_id");
            if saves::has_save(adb, transport, pkg, tid)? {
                return Ok(ran(
                    "skipped",
                    "The device has a save of its own. It stays as it is",
                ));
            }
            saves::put(adb, data, transport, pkg, tid, field(e, "backup"))?;
            Ok(ran("done", "The save is on the device"))
        }
        "scan" => {
            let last = control::send(adb, transport, pkg, "scan", &[], crate::SHELL)?;
            Ok(if truthy(&last, "ok") {
                ran("done", "The app looked for new games")
            } else {
                let m = s(&last, "message");
                ran(
                    "failed",
                    if m.is_empty() {
                        "The app did not scan"
                    } else {
                        m
                    },
                )
            })
        }
        kind => Err(Error::Transfer(format!("{kind} is not a device task"))),
    }
}

/// (state, the row's words) for a device task that did not finish.
pub fn ended(e: &Error, kind: &str) -> (String, String) {
    let what = match kind {
        "copy" => "Not copied",
        "clean" => "Nothing removed",
        "move" => "Not moved",
        "scan" => "Not told",
        _ => "Save not put",
    };
    match e {
        Error::Stopped => (
            "stopped".into(),
            "Stopped. Nothing is left half done".into(),
        ),
        Error::LowBattery(_) => (
            "failed".into(),
            format!("{what}: the battery is low and it is not charging"),
        ),
        e => (
            "failed".into(),
            format!("{what}: {}", e.text().trim_end_matches('.')),
        ),
    }
}

/// "Copy to the Thor" for a device task.
pub fn doing(e: &Task) -> String {
    let device = if field(e, "device").is_empty() {
        "device"
    } else {
        field(e, "device")
    };
    match e.kind.as_str() {
        "copy" => format!("Copy to the {device}"),
        "clean" => format!("Clean up on the {device}"),
        "move" => format!("Move to the PC from the {device}"),
        "scan" => format!("Tell the app on the {device}"),
        _ => format!("Bring my saves to the {device}"),
    }
}
