// Developed by @davdxpx
//! What is on a device (docs/plan/inventory.md): the app's own view of its games, the packs, the leftovers that waste space, free
//! space, saves and the battery. Only reads; nothing on the device changes.
//!
//! A read is a handful of shell commands, each one batched over every game: the app's status.json (after a status command, never
//! while a game runs), one find over the storage, one grep of every pack.tsv, one du of everything measured, one df, the save files'
//! stat and dumpsys battery. A read that fails or takes too long gives back the last inventory, marked "Could not read everything".

use crate::devices::Hub;
use crate::{Adb, Error, Result, list, obj, s, transfers, truthy};
use adb::{ShellResult, control, words};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

/// Not /sdcard: that is a link, and find does not follow it.
pub const INTERNAL: &str = "/storage/emulated/0";
/// Games sat 6 folders deep on an AYN Thor used for play.
pub const DEPTH: u32 = 8;
pub const GAME_FILES: [&str; 4] = [".nsp", ".xci", ".nsz", ".xcz"];
const PACK_ROWS: [&str; 6] = [
    "version", "build", "shaders", "packer", "made_by", "title_id",
];
pub const STALE: &str = "Could not read everything";

pub(crate) static RE_TID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9A-Fa-f]{16}$").unwrap());
static RE_TID_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[([0-9A-Fa-f]{16})\]").unwrap());
pub(crate) static RE_VERSION_TAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[v(\d+)\]").unwrap());

fn q<S: AsRef<str>>(paths: impl IntoIterator<Item = S>) -> String {
    paths
        .into_iter()
        .map(|p| words::quote(p.as_ref()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One spelling of a device path: /sdcard and /storage/self/primary are the internal storage's links.
pub fn norm(path: &str) -> String {
    static SLASHES: LazyLock<Regex> = LazyLock::new(|| Regex::new("/+").unwrap());
    let one = SLASHES.replace_all(path, "/");
    let mut path = one.trim_end_matches('/').to_string();
    if path.is_empty() {
        path = "/".into();
    }
    for link in ["/sdcard", "/storage/self/primary"] {
        if path == link || path.starts_with(&format!("{link}/")) {
            return format!("{INTERNAL}{}", &path[link.len()..]);
        }
    }
    path
}

/// `PurePosixPath(p).parent`.
pub(crate) fn parent(p: &str) -> String {
    match p.trim_end_matches('/').rsplit_once('/') {
        Some(("", _)) => "/".into(),
        Some((head, _)) => head.into(),
        None => ".".into(),
    }
}

/// `PurePosixPath(p).name`.
pub(crate) fn name(p: &str) -> &str {
    let p = p.trim_end_matches('/');
    p.rsplit_once('/').map_or(p, |(_, n)| n)
}

/// The game a pack folder belongs to, by its place: <TID>-work/android-pack, packs/<TID> or <build folder>/<TID>/pack.
fn tid_of_pack(path: &str) -> String {
    let up = parent(path);
    let work = name(&up);
    for part in [work.strip_suffix("-work").unwrap_or(work), name(path), work] {
        if RE_TID.is_match(part) {
            return part.to_uppercase();
        }
    }
    String::new()
}

struct Clock {
    end: Instant,
}

impl Clock {
    fn left(&self) -> Result<Duration> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Error::adb("The device took too long to answer."));
        }
        Ok(left)
    }

    fn sh(&self, adb: &Adb, serial: &str, command: &str) -> Result<ShellResult> {
        Ok(adb.shell(serial, command, self.left()?)?)
    }
}

/// /storage/<id> of each SD card or USB stick (everything in /storage but emulated and self).
pub fn sd_cards(adb: &Adb, serial: &str) -> Result<Vec<String>> {
    Ok(adb
        .listdir(serial, "/storage")?
        .into_iter()
        .filter(|e| e.name != "emulated" && e.name != "self" && e.stat.mode & 0o040000 != 0)
        .map(|e| format!("/storage/{}", e.name))
        .collect())
}

/// One find over the storage roots and the app's folder: *.tmp, *-work folders, game files, .nup files and pack.tsv. Android/ at
/// each storage root and hidden folders are skipped; the app's folder is searched on its own, as it sits inside Android/.
pub fn search_command(roots: &[String], app_dir: &str) -> String {
    let mut prune: Vec<String> = roots
        .iter()
        .map(|r| format!("-path {}", words::quote(&format!("{r}/Android"))))
        .collect();
    prune.push("-name '.*'".into());
    let mut names: Vec<String> = [
        "-name '*.tmp'",
        "-name '*-work'",
        "-iname '*.nup'",
        "-name pack.tsv",
    ]
    .map(String::from)
    .to_vec();
    names.extend(GAME_FILES.iter().map(|e| format!("-iname '*{e}'")));
    let all: Vec<&str> = roots.iter().map(String::as_str).chain([app_dir]).collect();
    format!(
        "find {} -maxdepth {DEPTH} \\( {} \\) -prune -o \\( {} \\) -print 2>/dev/null",
        q(all),
        prune.join(" -o "),
        names.join(" -o ")
    )
}

/// A pack's pack.tsv: its first version, shaders, packer, made_by and title_id rows, and every build row.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct PackInfo {
    pub builds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shaders: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_id: Option<String>,
}

pub fn parse_pack_tsv(text: &str) -> PackInfo {
    let mut info = PackInfo::default();
    for line in text.lines() {
        let (key, value) = line.split_once('\t').unwrap_or((line, ""));
        let slot = match key {
            "build" => {
                info.builds.push(value.into());
                continue;
            }
            "version" => &mut info.version,
            "shaders" => &mut info.shaders,
            "packer" => &mut info.packer,
            "made_by" => &mut info.made_by,
            "title_id" => &mut info.title_id,
            _ => continue,
        };
        debug_assert!(PACK_ROWS.contains(&key));
        if slot.is_none() {
            *slot = Some(value.into());
        }
    }
    info
}

/// {path: bytes} from du -sk.
pub fn parse_du(text: &str) -> HashMap<String, u64> {
    text.lines()
        .filter_map(|line| {
            let (kb, path) = line.split_once('\t')?;
            let kb = kb.trim();
            if kb.is_empty() || !kb.bytes().all(|b| b.is_ascii_digit()) || path.is_empty() {
                return None;
            }
            Some((norm(path), kb.parse::<u64>().ok()? * 1024))
        })
        .collect()
}

/// One storage: its size and free bytes.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Space {
    pub path: String,
    pub size: u64,
    pub free: u64,
}

/// df -k of the paths, in their order (one line each after the header).
pub fn parse_df(text: &str, paths: &[String]) -> Vec<Space> {
    let rows = text
        .lines()
        .skip(1)
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|r| r.len() >= 6);
    paths
        .iter()
        .zip(rows)
        .filter_map(|(p, r)| {
            Some(Space {
                path: p.clone(),
                size: r[1].parse::<u64>().ok()? * 1024,
                free: r[3].parse::<u64>().ok()? * 1024,
            })
        })
        .collect()
}

/// A device path's size and time as stat gave them.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStat {
    pub size: u64,
    pub mtime: u64,
}

/// {path: (size, mtime)} from stat -c '%s %Y %n'.
pub fn parse_stat(text: &str) -> HashMap<String, FileStat> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, ' ');
            let (size, mtime, path) = (parts.next()?, parts.next()?, parts.next()?);
            Some((
                norm(path),
                FileStat {
                    size: size.parse().ok()?,
                    mtime: mtime.parse().ok()?,
                },
            ))
        })
        .collect()
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Battery {
    pub level: Option<u32>,
    pub charging: bool,
}

pub fn parse_battery(text: &str) -> Battery {
    let values: HashMap<&str, &str> = text
        .lines()
        .filter_map(|l| l.trim().split_once(": "))
        .collect();
    let level = values.get("level").and_then(|v| v.parse().ok());
    let charging = values.get("status") == Some(&"2")
        || ["AC", "USB", "Wireless"]
            .iter()
            .any(|k| values.get(format!("{k} powered").as_str()) == Some(&"true"));
    Battery { level, charging }
}

/// One game as the app lists it.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Game {
    pub title_id: String,
    pub name: String,
    /// The app's state: ready, build, building, ...
    pub app_state: String,
    /// Its .nup or dump on the device ("" for none).
    pub game: String,
    /// The pack the app uses ("" for none).
    pub pack: String,
    /// The pack's pack.tsv; None when it was not read.
    pub pack_info: Option<PackInfo>,
    pub version: Option<u64>,
    /// Bytes of the game and of the pack, when du could measure them.
    pub sizes: (Option<u64>, Option<u64>),
    /// The save in the app's folder: its bytes and when it last changed.
    pub save: Option<(u64, u64)>,
}

/// What wastes space.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Leftover {
    pub path: String,
    /// tmp, orphan or second (Clean up); game (Move to the PC, never Clean up).
    pub kind: String,
    pub title_id: String,
    /// clean or move.
    pub action: String,
    pub size: Option<u64>,
    /// As it was when it was read: Clean up removes it only while it is still exactly so.
    pub stat: Option<FileStat>,
}

/// A device's inventory for one app.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Inventory {
    pub serial: String,
    pub package: String,
    pub read: f64,
    /// "" or [`STALE`].
    pub stale: String,
    pub why: String,
    pub note: String,
    pub running: bool,
    /// The app's version, commit, keys, firmware and folders, as status.json says them.
    pub app: Map<String, Value>,
    pub games: Vec<Game>,
    pub leftovers: Vec<Leftover>,
    pub space: Vec<Space>,
    pub battery: Battery,
}

impl Inventory {
    /// The app's game folder, in one spelling.
    pub fn game_dir(&self) -> String {
        norm(s(obj(obj(&self.app, "folders"), "game"), "path"))
    }
}

/// The device's inventory for one app. On a failure or after `timeout`: `last` (or an empty inventory), marked stale.
pub fn read(
    adb: &Adb,
    serial: &str,
    package: &str,
    last: Option<&Inventory>,
    timeout: Duration,
) -> Inventory {
    match read_now(
        adb,
        serial,
        package,
        &Clock {
            end: Instant::now() + timeout,
        },
    ) {
        Ok(inv) => inv,
        Err(e) => {
            let mut inv = last.cloned().unwrap_or_else(|| Inventory {
                serial: serial.into(),
                package: package.into(),
                ..Inventory::default()
            });
            inv.stale = STALE.into();
            inv.why = e.to_string();
            inv
        }
    }
}

fn read_now(adb: &Adb, serial: &str, package: &str, clock: &Clock) -> Result<Inventory> {
    let app_dir = control::app_dir(package);
    let mut inv = Inventory {
        serial: serial.into(),
        package: package.into(),
        read: crate::now(),
        ..Inventory::default()
    };

    // the app's own view; while a game runs nothing is sent and the file is read as it is
    let mut running = control::game_running(adb, serial, package)?;
    let mut unanswered = String::new();
    if !running {
        let wait = Duration::from_secs(15).min(clock.left()? / 2); // the rest of the read keeps its time
        match control::send(adb, serial, package, "status", &[], wait) {
            Ok(_) => {}
            Err(adb::Error::GameRunning(_)) => running = true, // also a game of another Peanuts Native app in front
            Err(e) => unanswered = e.to_string(), // no control interface, or no answer: the file is read as it is
        }
    }
    let status = control::read_status(adb, serial, package)?;
    // "game" is null until the app ran one
    inv.running = running
        || status
            .as_ref()
            .is_some_and(|st| truthy(obj(st, "game"), "running"));
    let status = match status {
        Some(st) => st,
        None => {
            inv.note = if running {
                "A game is running and the app has not written its status yet".into()
            } else if !unanswered.is_empty() {
                unanswered
            } else {
                "The app wrote no status".into()
            };
            Map::new()
        }
    };
    let app = obj(&status, "app");
    inv.app = ["version", "commit", "keys", "firmware", "folders"]
        .iter()
        .map(|k| (k.to_string(), app.get(*k).cloned().unwrap_or(Value::Null)))
        .collect();
    let rows: Vec<&Map<String, Value>> = list(&status, "library")
        .iter()
        .filter_map(Value::as_object)
        .filter(|r| truthy(r, "title_id"))
        .collect();

    // the search, and every pack.tsv it finds or the app names
    let mut roots = vec![INTERNAL.to_string()];
    roots.extend(sd_cards(adb, serial)?);
    let found: Vec<String> = clock
        .sh(adb, serial, &search_command(&roots, &app_dir))?
        .out
        .lines()
        .filter(|p| !p.trim().is_empty())
        .map(norm)
        .collect();
    let packs: BTreeSet<String> = found
        .iter()
        .filter(|p| p.ends_with("/pack.tsv"))
        .map(|p| norm(&parent(p)))
        .chain(
            rows.iter()
                .filter(|r| truthy(r, "pack"))
                .map(|r| norm(s(r, "pack"))),
        )
        .collect();
    let mut tsv: BTreeMap<String, PackInfo> = BTreeMap::new();
    if !packs.is_empty() {
        let text = clock
            .sh(
                adb,
                serial,
                &format!(
                    "grep -H '' {} 2>/dev/null",
                    q(packs.iter().map(|p| format!("{p}/pack.tsv")))
                ),
            )?
            .out;
        let mut lines: BTreeMap<&str, Vec<&str>> =
            packs.iter().map(|p| (p.as_str(), Vec::new())).collect();
        for line in text.lines() {
            for p in &packs {
                if let Some(rest) = line.strip_prefix(&format!("{p}/pack.tsv:")) {
                    lines.get_mut(p.as_str()).unwrap().push(rest);
                    break;
                }
            }
        }
        tsv = lines
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(p, v)| (p.to_string(), parse_pack_tsv(&v.join("\n"))))
            .collect();
    }

    // games, as the app lists them
    for r in &rows {
        let pack = if truthy(r, "pack") {
            norm(s(r, "pack"))
        } else {
            String::new()
        };
        let info = tsv.get(&pack).cloned();
        let tag = RE_VERSION_TAG
            .captures(s(r, "game"))
            .map(|c| c[1].to_string());
        let version = info
            .as_ref()
            .and_then(|i| i.version.clone())
            .filter(|v| !v.is_empty())
            .or(tag)
            .unwrap_or_default();
        let tid = s(r, "title_id");
        inv.games.push(Game {
            title_id: tid.to_uppercase(),
            name: if s(r, "name").is_empty() {
                tid.into()
            } else {
                s(r, "name").into()
            },
            app_state: s(r, "state").into(),
            game: if truthy(r, "game") {
                norm(s(r, "game"))
            } else {
                String::new()
            },
            pack,
            pack_info: info,
            version: version
                .parse()
                .ok()
                .filter(|_| version.bytes().all(|b| b.is_ascii_digit())),
            ..Game::default()
        });
    }
    inv.leftovers = leftovers(&found, &inv.games, &tsv, app, &app_dir);

    // sizes, space, saves, battery
    let measure: BTreeSet<&str> = inv
        .games
        .iter()
        .flat_map(|g| [g.game.as_str(), g.pack.as_str()])
        .filter(|p| !p.is_empty())
        .chain(inv.leftovers.iter().map(|x| x.path.as_str()))
        .collect();
    let sizes = if measure.is_empty() {
        HashMap::new()
    } else {
        parse_du(
            &clock
                .sh(adb, serial, &format!("du -sk {} 2>/dev/null", q(&measure)))?
                .out,
        )
    };
    for g in &mut inv.games {
        g.sizes = (sizes.get(&g.game).copied(), sizes.get(&g.pack).copied());
    }
    for x in &mut inv.leftovers {
        x.size = sizes.get(&x.path).copied();
    }
    // each leftover as it is now: Clean up removes it only while it is still exactly so (transfers::remove)
    if !inv.leftovers.is_empty() {
        let stats = parse_stat(
            &clock
                .sh(
                    adb,
                    serial,
                    &format!(
                        "stat -c '%s %Y %n' {} 2>/dev/null",
                        q(inv.leftovers.iter().map(|x| x.path.as_str()))
                    ),
                )?
                .out,
        );
        for x in &mut inv.leftovers {
            x.stat = stats.get(&x.path).copied();
        }
    }
    inv.space = parse_df(
        &clock.sh(adb, serial, &format!("df -k {}", q(&roots)))?.out,
        &roots,
    );
    let mut saves: HashMap<String, (u64, u64)> = HashMap::new();
    let found_saves = clock
        .sh(
            adb,
            serial,
            &format!(
                "find {} -type f -exec stat -c '%Y %s %n' {{}} + 2>/dev/null",
                words::quote(&format!("{app_dir}/saves"))
            ),
        )?
        .out;
    for line in found_saves.lines() {
        let mut parts = line.splitn(3, ' ');
        let (Some(t), Some(size), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(t), Ok(size)) = (t.parse::<u64>(), size.parse::<u64>()) else {
            continue;
        };
        let tid = path
            .get(app_dir.len() + 7..)
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("")
            .to_uppercase();
        let entry = saves.entry(tid).or_default();
        entry.0 += size;
        entry.1 = entry.1.max(t);
    }
    for g in &mut inv.games {
        g.save = saves.get(&g.title_id).copied();
    }
    inv.battery = parse_battery(&clock.sh(adb, serial, "dumpsys battery")?.out);
    Ok(inv)
}

/// What wastes space. kind tmp, orphan or second goes with Clean up; kind game (game files next to a game the app says is ready)
/// goes with Move to the PC, never with Clean up.
pub fn leftovers(
    found: &[String],
    games: &[Game],
    tsv: &BTreeMap<String, PackInfo>,
    app: &Map<String, Value>,
    app_dir: &str,
) -> Vec<Leftover> {
    let mut out = Vec::new();
    let game_dir = norm(s(obj(obj(app, "folders"), "game"), "path"));
    let managed: Vec<&str> = [game_dir.as_str(), app_dir]
        .into_iter()
        .filter(|d| !d.is_empty())
        .collect();
    let leftover = |path: &str, kind: &str, tid: &str, action: &str| Leftover {
        path: path.into(),
        kind: kind.into(),
        title_id: tid.into(),
        action: action.into(),
        size: None,
        stat: None,
    };
    for p in found {
        // ctl/ is the control interface's (the PC link writes pc.json.tmp there and renames it), and saves/ holds save restores
        if p.ends_with(".tmp")
            && managed.iter().any(|d| p.starts_with(&format!("{d}/")))
            && !p.starts_with(&format!("{app_dir}/ctl/"))
            && !p.starts_with(&format!("{app_dir}/saves/"))
        {
            out.push(leftover(p, "tmp", "", "clean"));
        }
    }

    // a pack (<TID>-work/android-pack) whose game is gone. Only the pack goes: the -work folder also holds the app's own build
    // work. Any game beside the -work folder keeps it: one tagged with the title, an untagged one (it may be that game), a folder
    // named after the title (the app's build folder: <build>/<TID>/<name>.nup) or a game the app lists there. Without the app's
    // list, no pack is judged at all.
    if games.is_empty() {
        return out;
    }
    let mut beside: HashSet<(String, String)> = games
        .iter()
        .filter(|g| !g.game.is_empty())
        .flat_map(|g| {
            [
                (parent(&g.game), g.title_id.clone()),
                (g.game.clone(), g.title_id.clone()),
            ]
        })
        .collect();
    let mut untagged: HashSet<String> = HashSet::new();
    let ends = |p: &str, ends: &[&str]| ends.iter().any(|e| p.to_lowercase().ends_with(e));
    for p in found {
        if ends(p, &[".nup", ".nsp", ".xci", ".nsz", ".xcz"]) {
            let folder = parent(p);
            let tags: Vec<String> = RE_TID_TAG
                .captures_iter(name(p))
                .map(|c| c[1].to_uppercase())
                .collect();
            if tags.is_empty() {
                untagged.insert(folder.clone());
            }
            beside.extend(tags.into_iter().map(|t| (folder.clone(), t)));
        }
    }
    for p in tsv.keys() {
        let work = parent(p);
        let work_name = name(&work);
        let tid = work_name
            .strip_suffix("-work")
            .filter(|t| RE_TID.is_match(t))
            .map(str::to_uppercase)
            .unwrap_or_default();
        let folder = parent(&work);
        if name(p) == "android-pack"
            && !tid.is_empty()
            && !beside.contains(&(folder.clone(), tid.clone()))
            && !untagged.contains(&folder)
            && name(&folder).to_uppercase() != tid
        {
            out.push(leftover(p, "orphan", &tid, "clean"));
        }
    }
    let orphaned: HashSet<String> = out
        .iter()
        .filter(|x| x.kind == "orphan")
        .map(|x| x.path.clone())
        .collect();

    // a second pack of a game whose pack the app names
    let used: HashMap<&str, &str> = games
        .iter()
        .filter(|g| !g.pack.is_empty())
        .map(|g| (g.title_id.as_str(), g.pack.as_str()))
        .collect();
    for (p, info) in tsv {
        let tid = info
            .title_id
            .clone()
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| tid_of_pack(p))
            .to_uppercase();
        if used.get(tid.as_str()).is_some_and(|u| *u != p) && !orphaned.contains(p) {
            out.push(leftover(p, "second", &tid, "clean"));
        }
    }

    // game files next to a ready game: moved to the PC, not deleted
    let mut ready: HashMap<String, BTreeSet<String>> = HashMap::new();
    let mut folders: HashMap<String, BTreeSet<String>> = HashMap::new(); // an untagged file belongs to the folder's only game
    for g in games.iter().filter(|g| !g.game.is_empty()) {
        if g.app_state == "ready" {
            ready
                .entry(parent(&g.game))
                .or_default()
                .insert(g.title_id.clone());
        }
        folders
            .entry(parent(&g.game))
            .or_default()
            .insert(g.title_id.clone());
    }
    for p in found {
        let folder = parent(p);
        let mut tags: BTreeSet<String> = RE_TID_TAG
            .captures_iter(name(p))
            .map(|c| c[1].to_uppercase())
            .collect();
        if tags.is_empty() {
            tags = folders
                .get(&folder)
                .filter(|f| f.len() == 1)
                .cloned()
                .unwrap_or_default();
        }
        let owner = ready
            .get(&folder)
            .and_then(|r| tags.intersection(r).next().cloned());
        if let Some(owner) = owner.filter(|_| ends(p, &GAME_FILES)) {
            out.push(leftover(p, "game", &owner, "move"));
        }
    }
    out
}

// ---- The state of each game ----

/// (what the row says, what the user can do) of a state.
pub fn state_words(key: &str) -> (&'static str, &'static str) {
    match key {
        "copying" => ("Copying", "Stop"),
        "update_app" => (
            "Update the app first",
            "Update Peanuts Native on the device",
        ),
        "update_builder" => ("Update the builder first", "Update the builder on this PC"),
        "build" => ("Needs a build", "Build and copy"),
        "building" => ("Building on the device", ""),
        "update_pc" => ("Update on the PC", "Build and copy the update"),
        "newer" => ("A newer build is possible", "Build and copy"),
        "device_only" => ("Only the device can build it", "Copy the game"),
        _ => ("Ready", ""),
    }
}

/// DMSH_VK_CHAIN of the bundled Peanuts Native: the shader library folder (shaders/v-<chain>) a pack built now gets.
pub fn chain(repo_dir: &Path) -> String {
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"#define DMSH_VK_CHAIN "([0-9a-f]+)""#).unwrap());
    std::fs::read_to_string(base::upstream_file(
        repo_dir,
        "engine/gfx/nvn/dmsh_chain_vk.h",
        "dm/gfx/nvn/dmsh_chain_vk.h",
    ))
    .ok()
    .and_then(|t| RE.captures(&t).map(|c| c[1].to_string()))
    .unwrap_or_default()
}

/// The game versions a profile supports: {update number: the version players see}; empty without a profile.
pub fn profile_builds(repo_dir: &Path, app: &str) -> BTreeMap<u64, String> {
    let Ok(text) = std::fs::read(base::upstream_games(repo_dir).join(app).join("game.tsv")) else {
        return BTreeMap::new();
    };
    String::from_utf8_lossy(&text)
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split('\t').collect();
            let n = f.get(1)?.strip_prefix('v')?;
            if f.len() < 3
                || f[0] != "build"
                || n.is_empty()
                || !n.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            Some((
                n.parse().ok()?,
                if f[2] != "?" { f[2] } else { f[1] }.to_string(),
            ))
        })
        .collect()
}

/// {title ID: the newest update number the PC has a pack of}, from the library's records.
pub fn pc_versions(records: &[Map<String, Value>], repo_dir: &Path) -> HashMap<String, u64> {
    let mut newest: HashMap<String, u64> = HashMap::new();
    for r in records {
        let (app, label) = (s(r, "app").to_uppercase(), s(r, "version"));
        let numbers: HashMap<String, u64> = profile_builds(repo_dir, &app)
            .into_iter()
            .map(|(n, v)| (v, n))
            .collect();
        let n = numbers.get(label).copied().or_else(|| {
            label
                .strip_prefix('v')
                .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|d| d.parse().ok())
        });
        if let Some(n) = n
            && !app.is_empty()
            && Path::new(s(r, "pack")).is_dir()
            && !s(r, "pack").is_empty()
        {
            let e = newest.entry(app).or_insert(0);
            *e = (*e).max(n);
        }
    }
    newest
}

/// The state of a game: the first of the spec's table that fits.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GameState {
    pub state: String,
    pub label: String,
    pub action: String,
    pub why: String,
}

/// What the PC knows to judge a device's games with.
#[derive(Clone, Default)]
pub struct Judge {
    /// The Peanuts Native version the PC builds for.
    pub peanuts: String,
    /// The packer's commit.
    pub packer: String,
    /// The shader library's chain.
    pub chain: String,
    /// {title ID: the newest update number the PC has}.
    pub pc: HashMap<String, u64>,
    /// {title ID: why only the device can build it} ("" or missing: the PC can).
    pub phone_only: HashMap<String, String>,
}

/// The first state of the spec's table that fits. The app's build always wins over what the PC thinks.
pub fn state(game: &Game, inv: &Inventory, judge: &Judge, copying: bool) -> GameState {
    let app = &inv.app;
    let phone_only = judge
        .phone_only
        .get(&game.title_id)
        .map_or("", String::as_str);
    let say = |key: &str, why: &str| {
        let (label, action) = state_words(key);
        GameState {
            state: key.into(),
            label: label.into(),
            action: action.into(),
            why: why.into(),
        }
    };
    let version = s(app, "version");
    if copying {
        return say("copying", "");
    }
    if !judge.peanuts.is_empty() && !version.is_empty() && version != judge.peanuts {
        // the hotfix number only where the versions differ in nothing else
        let (have, want) = match (base::shown(version), base::shown(&judge.peanuts)) {
            (a, b) if a == b => (version, judge.peanuts.as_str()),
            short => short,
        };
        let newer = base::version_key(version) > base::version_key(&judge.peanuts);
        return say(
            if newer {
                "update_builder"
            } else {
                "update_app"
            },
            &format!("The device has Peanuts Native {have}, the PC builds for {want}"),
        );
    }
    if !phone_only.is_empty() && game.app_state != "ready" {
        let need = if truthy(app, "keys") && truthy(app, "firmware") {
            ""
        } else {
            " Add prod.keys and the firmware in the app first."
        };
        return say("device_only", &format!("{phone_only}{need}"));
    }
    if game.app_state == "building" {
        return say("building", "");
    }
    if game.app_state != "ready" {
        return say(
            "build",
            if game.pack.is_empty() {
                "No pack yet"
            } else {
                "The pack does not start this game"
            },
        );
    }
    if phone_only.is_empty()
        && let Some(v) = game.version
        && judge.pc.get(&game.title_id).is_some_and(|pc| *pc > v)
    {
        return say("update_pc", "");
    }
    static LIB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"v-([0-9a-f]+)").unwrap());
    if phone_only.is_empty()
        && let Some(info) = &game.pack_info
    {
        let theirs = info.packer.as_deref().unwrap_or("");
        let lib = info
            .shaders
            .as_deref()
            .and_then(|t| LIB.captures(t))
            .map(|c| c[1].to_string());
        let packer = &judge.packer;
        if (!packer.is_empty()
            && !theirs.is_empty()
            && !packer.starts_with(theirs)
            && !theirs.starts_with(packer.as_str()))
            || (!judge.chain.is_empty() && lib.is_some_and(|l| l != judge.chain))
        {
            return say("newer", "The game runs as it is");
        }
    }
    say("ready", "")
}

pub fn made_on_pc(game: &Game) -> bool {
    game.pack_info
        .as_ref()
        .and_then(|i| i.made_by.as_deref())
        .is_some_and(|m| m.starts_with("Peanuts Native Builder"))
}

// ---- What the window shows ----

fn kind_words(kind: &str) -> &'static str {
    match kind {
        "tmp" => "Left by a copy that stopped",
        "orphan" => "A pack whose game is gone",
        "second" => "A second pack the app does not use",
        _ => "Game files the device no longer needs",
    }
}

pub fn size_words(n: Option<u64>) -> String {
    match n {
        None => String::new(),
        Some(n) if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        Some(n) => format!(
            "{} MB",
            ((n as f64 / (1u64 << 20) as f64).round_ties_even() as u64).max(1)
        ),
    }
}

/// One game's row on the card.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GameRow {
    pub title_id: String,
    pub name: String,
    pub version: Option<u64>,
    pub state: String,
    pub label: String,
    pub action: String,
    pub why: String,
    pub made: String,
    pub size: String,
    pub line: String,
}

/// One leftover's row on the card and in the Clean up question.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LeftoverRow {
    pub path: String,
    pub name: String,
    pub kind: String,
    pub words: String,
    pub size: u64,
    pub size_words: String,
    pub clean: bool,
    /// {size, mtime} as the inventory read it, {} when unknown.
    pub stat: Value,
    pub when: String,
    pub action: String,
}

/// The hub's findings for a device.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    /// The panel's and card's lines, [] when there is nothing to do.
    pub lines: Vec<String>,
    pub games: Vec<GameRow>,
    pub leftovers: Vec<LeftoverRow>,
    pub clean_size: String,
    pub stale: String,
    pub note: String,
}

impl Findings {
    /// As the hub keeps it.
    pub fn to_map(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m,
            _ => Map::new(),
        }
    }

    /// What a read that failed altogether gives.
    pub fn stale() -> Self {
        Self {
            lines: vec![STALE.into()],
            games: vec![],
            leftovers: vec![],
            clean_size: String::new(),
            stale: STALE.into(),
            note: String::new(),
        }
    }
}

fn count(n: usize, one: &str, many: &str) -> String {
    match n {
        0 => String::new(),
        1 => one.into(),
        n => many.replace("{}", &n.to_string()),
    }
}

/// The hub's findings for a device. Clean up offers only leftovers in the folders the PC looks after.
pub fn describe(inv: &Inventory, judge: &Judge) -> Findings {
    let game_dir = inv.game_dir();
    let app_dir = control::app_dir(&inv.package);
    let managed: Vec<&str> = [game_dir.as_str(), app_dir.as_str()]
        .into_iter()
        .filter(|d| !d.is_empty())
        .collect();
    let games: Vec<GameRow> = inv
        .games
        .iter()
        .map(|g| {
            let st = state(g, inv, judge, false);
            let made_by = g
                .pack_info
                .as_ref()
                .and_then(|i| i.made_by.as_deref())
                .unwrap_or("");
            let made = if made_on_pc(g) {
                "Built on the PC"
            } else if made_by.starts_with("app ") {
                "Built on the device"
            } else {
                ""
            };
            let size = g.sizes.0.unwrap_or(0) + g.sizes.1.unwrap_or(0);
            let line = [
                st.label.as_str(),
                if st.why.is_empty() {
                    made
                } else {
                    st.why.as_str()
                },
            ]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
            GameRow {
                title_id: g.title_id.clone(),
                name: g.name.clone(),
                version: g.version,
                state: st.state,
                label: st.label,
                action: st.action,
                why: st.why,
                made: made.into(),
                size: if size > 0 {
                    size_words(Some(size))
                } else {
                    String::new()
                },
                line,
            }
        })
        .collect();
    let leftovers: Vec<LeftoverRow> = inv
        .leftovers
        .iter()
        .map(|x| {
            // without its stat, Clean up could not tell whether it changed after the question
            let clean = x.action == "clean"
                && x.stat.is_some()
                && managed.iter().any(|d| x.path.starts_with(&format!("{d}/")));
            let mut parts: Vec<&str> = vec!["/"];
            parts.extend(x.path.split('/').filter(|p| !p.is_empty()));
            let name = if x.kind == "orphan" || x.kind == "second" {
                parts[parts.len().saturating_sub(2)..].join("/") // a pack folder says little without its parent
            } else {
                parts.last().unwrap_or(&"").to_string()
            };
            let size = x.size.unwrap_or(0);
            LeftoverRow {
                path: x.path.clone(),
                name,
                kind: x.kind.clone(),
                words: kind_words(&x.kind).into(),
                size,
                size_words: size_words(Some(size)),
                clean,
                stat: x.stat.map_or_else(
                    || json!({}),
                    |st| json!({"size": st.size, "mtime": st.mtime}),
                ),
                when: x.stat.map_or_else(String::new, |st| {
                    crate::local(st.mtime as f64, "%d %b %Y, %H:%M")
                        .trim_start_matches('0')
                        .to_string()
                }),
                action: if clean {
                    "clean".into()
                } else if x.action == "move" {
                    "move".into()
                } else {
                    String::new()
                },
            }
        })
        .collect();
    let n = |key: &str| games.iter().filter(|g| g.state == key).count();
    let clean_size: u64 = leftovers.iter().filter(|x| x.clean).map(|x| x.size).sum();
    let move_size: u64 = leftovers
        .iter()
        .filter(|x| x.action == "move")
        .map(|x| x.size)
        .sum();
    let lines = [
        if inv.stale.is_empty() {
            String::new()
        } else {
            STALE.into()
        },
        if n("update_app") > 0 {
            "Update Peanuts Native on the device first".into()
        } else if n("update_builder") > 0 {
            "The device has a newer Peanuts Native. Update the builder first".into()
        } else {
            String::new()
        },
        count(
            n("update_pc"),
            "1 game needs an update",
            "{} games need an update",
        ),
        count(n("build"), "1 game needs a build", "{} games need a build"),
        count(
            n("newer"),
            "1 game can get a newer build",
            "{} games can get a newer build",
        ),
        if clean_size > 0 {
            format!("{} of leftovers", size_words(Some(clean_size)))
        } else {
            String::new()
        },
        if move_size > 0 {
            format!(
                "{} of game files can move to the PC",
                size_words(Some(move_size))
            )
        } else {
            String::new()
        },
    ]
    .into_iter()
    .filter(|l| !l.is_empty())
    .collect();
    Findings {
        lines,
        games,
        leftovers,
        clean_size: if clean_size > 0 {
            size_words(Some(clean_size))
        } else {
            String::new()
        },
        stale: inv.stale.clone(),
        note: inv.note.clone(),
    }
}

/// Drops the copy records (transfers) of games the app no longer lists. Only after a read in which the app's status was read: a
/// failed read or a missing status.json says nothing about what is gone. `serial`: the device's own (ro.serialno).
pub fn forget_gone(data: &Path, serial: &str, inv: &Inventory) -> Vec<String> {
    if !inv.stale.is_empty() || !truthy(&inv.app, "version") {
        return Vec::new();
    }
    let listed: HashSet<&str> = inv.games.iter().map(|g| g.title_id.as_str()).collect();
    let gone: Vec<String> = transfers::read_records(data, serial)
        .games
        .keys()
        .filter(|tid| !listed.contains(tid.to_uppercase().as_str()))
        .cloned()
        .collect();
    for tid in &gone {
        transfers::forget(data, serial, tid);
    }
    gone
}

// ---- The window's side ----

/// Why only the device can build a game ("" when the PC can): the packer's own rule, asked by the build crate.
pub type PhoneOnly = Arc<dyn Fn(&str) -> String + Send + Sync>;
/// Batch variant of [`PhoneOnly`]: resolves several title IDs in one subprocess.
pub type PhoneOnlyBatch = Arc<dyn Fn(&[&str]) -> HashMap<String, String> + Send + Sync>;
/// Shared `(packer_sha, {title_id: reason})` cache reused across device reads.
pub type PhoneOnlyCache = Arc<Mutex<(String, HashMap<String, String>)>>;

/// What the PC knows now, taken on the window's thread for a read on another.
#[derive(Clone)]
pub struct Context {
    pub peanuts: String,
    pub packer: String,
    pub chain: String,
    pub repo: PathBuf,
    /// The library's records.
    pub records: Vec<Map<String, Value>>,
    /// {title ID: the newest update in the watched folders}.
    pub downloaded: HashMap<String, u64>,
    pub phone_only: PhoneOnly,
    pub phone_only_batch: Option<PhoneOnlyBatch>,
}

/// A read to run on a thread with [`Watch::read`].
#[derive(Clone, Debug)]
pub struct Look {
    pub serial: String,
    pub transport: String,
    pub package: String,
    pub last: Option<Inventory>,
    /// Only status.json, nothing sent (the read every 2 minutes).
    pub status_only: bool,
}

/// Clean up after its question, to run on a thread with [`transfers::remove`].
#[derive(Clone, Debug, PartialEq)]
pub struct CleanUp {
    pub serial: String,
    pub transport: String,
    pub package: String,
    pub items: Vec<transfers::Confirmed>,
}

/// Reads a device when the hub says it is ready, after Look again, and every 2 minutes its status.json alone (no command), and
/// hands the hub what it found.
#[derive(Default)]
pub struct Watch {
    /// serial → the last inventory, kept while the window is open.
    pub last: HashMap<String, Inventory>,
    pub reading: HashSet<String>,
    phone_only: PhoneOnlyCache,
}

impl Watch {
    pub fn new(hub: &mut Hub) -> Self {
        hub.reads_inventory = true;
        Self::default()
    }

    pub fn cache(&self) -> PhoneOnlyCache {
        self.phone_only.clone()
    }

    pub fn with_cache(phone_only: PhoneOnlyCache) -> Self {
        Self {
            phone_only,
            ..Self::default()
        }
    }

    /// A read of the device, for [`HubEvent::DeviceReady`](crate::devices::HubEvent::DeviceReady); None while one runs.
    pub fn look(&mut self, serial: &str, transport: &str, package: &str) -> Option<Look> {
        if !self.reading.insert(serial.into()) {
            return None;
        }
        Some(Look {
            serial: serial.into(),
            transport: transport.into(),
            package: package.into(),
            last: self.last.get(serial).cloned(),
            status_only: false,
        })
    }

    /// Look again: a read of a connected device's app.
    pub fn look_again(&mut self, hub: &Hub, serial: &str) -> Option<Look> {
        let transport = hub.transport(serial);
        let package = hub
            .record(serial)
            .map(|r| s(r, "app").to_string())
            .unwrap_or_default();
        if transport.is_empty() || package.is_empty() {
            return None;
        }
        self.look(serial, &transport, &package)
    }

    /// Every 2 minutes: the connected devices read before, for their status.json alone.
    pub fn status_due(&self, hub: &Hub) -> Vec<Look> {
        self.last
            .iter()
            .filter(|(serial, inv)| {
                !self.reading.contains(*serial) && (!inv.games.is_empty() || inv.running)
            })
            .filter_map(|(serial, inv)| {
                let transport = hub.transport(serial);
                (!transport.is_empty()).then(|| Look {
                    serial: serial.clone(),
                    transport,
                    package: inv.package.clone(),
                    last: Some(inv.clone()),
                    status_only: true,
                })
            })
            .collect()
    }

    /// On a thread: the read, and the findings with what the PC knows now.
    pub fn read(
        &self,
        adb: &Adb,
        data: &Path,
        look: &Look,
        ctx: &Context,
    ) -> Result<(Inventory, Findings)> {
        let inv = if look.status_only {
            let mut fresh = look.last.clone().unwrap_or_default();
            let status = control::read_status(adb, &look.transport, &look.package)?;
            if let Some(st) = &status {
                let states: HashMap<String, String> = list(st, "library")
                    .iter()
                    .filter_map(Value::as_object)
                    .map(|r| (s(r, "title_id").to_uppercase(), s(r, "state").to_string()))
                    .collect();
                for g in &mut fresh.games {
                    if let Some(state) = states.get(&g.title_id) {
                        g.app_state = state.clone();
                    }
                }
                let running = truthy(obj(st, "game"), "running");
                fresh.running = running
                    && (control::game_running(adb, &look.transport, &look.package).unwrap_or(true)
                        || control::game_in_front(adb, &look.transport).unwrap_or(false));
            } // no file: as it was
            fresh
        } else {
            let inv = read(
                adb,
                &look.transport,
                &look.package,
                look.last.as_ref(),
                Duration::from_secs(30),
            );
            forget_gone(data, &look.serial, &inv);
            inv
        };
        let findings = self.findings(&inv, ctx);
        Ok((inv, findings))
    }

    fn findings(&self, inv: &Inventory, ctx: &Context) -> Findings {
        let missing: Vec<String> = {
            let mut guard = self.phone_only.lock().expect("phone_only");
            if guard.0 != ctx.packer {
                guard.0 = ctx.packer.clone();
                guard.1.clear();
            }
            let mut seen = HashSet::new();
            inv.games
                .iter()
                .map(|g| &g.title_id)
                .filter(|tid| !guard.1.contains_key(*tid) && seen.insert((*tid).clone()))
                .cloned()
                .collect()
        };
        let resolved: HashMap<String, String> = if missing.is_empty() {
            HashMap::new()
        } else if let Some(batch) = &ctx.phone_only_batch {
            let refs: Vec<&str> = missing.iter().map(String::as_str).collect();
            let got = batch(&refs);
            missing
                .into_iter()
                .map(|tid| {
                    let why = got.get(&tid).cloned().unwrap_or_default();
                    (tid, why)
                })
                .collect()
        } else {
            missing
                .into_iter()
                .map(|tid| {
                    let why = (ctx.phone_only)(&tid);
                    (tid, why)
                })
                .collect()
        };
        let phone_only = {
            let mut guard = self.phone_only.lock().expect("phone_only");
            if guard.0 == ctx.packer {
                guard.1.extend(resolved);
                guard.1.clone()
            } else {
                resolved
            }
        };
        let mut pc = pc_versions(&ctx.records, &ctx.repo);
        for (tid, n) in &ctx.downloaded {
            // the newest update in the watched folders counts too (watch-folders.md)
            let e = pc.entry(tid.clone()).or_insert(0);
            *e = (*e).max(*n);
        }
        let judge = Judge {
            peanuts: ctx.peanuts.clone(),
            packer: ctx.packer.clone(),
            chain: ctx.chain.clone(),
            pc,
            phone_only,
        };
        describe(inv, &judge)
    }

    /// A read's answer, on the window's thread.
    pub fn read_done(&mut self, hub: &mut Hub, look: &Look, got: Result<(Inventory, Findings)>) {
        if look.status_only {
            let Ok((inv, findings)) = got else { return };
            if self.reading.contains(&look.serial) {
                return;
            }
            let was_running = look.last.as_ref().is_some_and(|l| l.running);
            let running = inv.running;
            let (space, game_dir) = (inv.space.clone(), inv.game_dir());
            let stale = !inv.stale.is_empty();
            self.last.insert(look.serial.clone(), inv);
            if !stale {
                hub.set_storages(&look.serial, &space, &game_dir);
            }
            hub.set_findings(&look.serial, findings.to_map());
            hub.set_game(&look.serial, running);
            if was_running && !running {
                hub.settled(&look.serial, &look.transport, &look.package); // the game was closed
            }
            return;
        }
        self.reading.remove(&look.serial);
        let (inv, findings) = got.unwrap_or_else(|_| {
            let mut inv = look.last.clone().unwrap_or_default();
            inv.stale = STALE.into();
            (inv, Findings::stale())
        });
        let settled = !inv.running && inv.stale.is_empty();
        if inv.stale.is_empty() {
            hub.set_game(&look.serial, inv.running);
        }
        let (space, game_dir) = (inv.space.clone(), inv.game_dir());
        let stale = !inv.stale.is_empty();
        self.last.insert(look.serial.clone(), inv);
        if !stale {
            hub.set_storages(&look.serial, &space, &game_dir);
        }
        hub.set_findings(&look.serial, findings.to_map());
        if settled {
            hub.settled(&look.serial, &look.transport, &look.package);
        }
    }

    /// Clean up, after its question: the leftovers the question showed, with the size and time they had when the inventory read
    /// them. [`transfers::remove`] takes each only while it is still exactly so: nothing is stat'ed again here.
    pub fn clean_up(&mut self, hub: &mut Hub, serial: &str, shown: &[Value]) -> Option<CleanUp> {
        let transport = hub.transport(serial);
        let package = hub.record(serial).map(|r| s(r, "app").to_string())?;
        let items: Vec<transfers::Confirmed> = shown
            .iter()
            .filter_map(Value::as_object)
            .filter(|x| truthy(x, "clean"))
            .filter_map(|x| {
                let st = obj(x, "stat");
                Some(transfers::Confirmed {
                    path: s(x, "path").into(),
                    size: st.get("size")?.as_u64()?,
                    mtime: st.get("mtime")?.as_u64()?,
                })
            })
            .collect();
        if transport.is_empty() || items.is_empty() || !hub.busy().is_empty() {
            return None;
        }
        hub.set_busy("clean");
        Some(CleanUp {
            serial: serial.into(),
            transport,
            package,
            items,
        })
    }

    /// Clean up's answer; returns the read that follows (Look again).
    pub fn cleaned(
        &mut self,
        hub: &mut Hub,
        job: &CleanUp,
        got: Result<Vec<String>>,
    ) -> Option<Look> {
        hub.set_busy("");
        let toast = match got {
            Err(e) if e.game_running() => {
                "A game is running on the device. Close it first".to_string()
            }
            Err(e) => format!("Nothing was removed. {e}"),
            Ok(gone) if gone.len() == job.items.len() => "Cleaned up".into(),
            Ok(gone) => format!(
                "{} of {} removed. The rest changed since it was read",
                gone.len(),
                job.items.len()
            ),
        };
        hub.toast(&toast);
        self.look_again(hub, &job.serial)
    }
}
