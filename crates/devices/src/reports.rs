// Developed by @davdxpx
//! The problem report (docs/plan/problem-report.md): the game logs the PC fetches from a device, how each run ended, the report the
//! user reads and posts themself, and the live log for testers. It reaches devices only through adb.
//!
//! `devices/<serial>/logs/` holds the newest [`KEEP`] runs: `<TITLE ID>-<date>-<time>.log` and the app's `.digest.txt` beside it, as
//! the app names them, plus, for a run that did not end normally, its pack's `.pack.tsv` and (for a pack the device built) its
//! `.build-log.zip`. runs.json there keeps what status.json said of each run the PC saw end. Reports go to
//! `devices/<serial>/reports/<game>-<time>/`.
//!
//! Logs are fetched after the hub's Settled (the device was read and no game runs), and each file only while no game runs. The live
//! log is the one thing read during a game: it follows logcat, which is Android's own and asks nothing of the app.

use crate::inventory::{INTERNAL, RE_VERSION_TAG, norm, parse_pack_tsv};
use crate::{Adb, Error, Result, device_dir, list, num, obj, s, truthy};
use adb::{control, words};
use regex::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

/// Runs kept for each device.
pub const KEEP: usize = 30;
const FETCHED: [&str; 2] = [".log", ".digest.txt"];
/// ended_as on an AYN Thor (2026-12-04): the game panel's Stop and `ctl game -e do stop -e confirm true` write "stopped"; a game
/// whose process was killed leaves "running". The app's other states: java (the app's error), native (a crash), host_exit (the
/// game's own end).
pub const NORMAL: [&str; 1] = ["stopped"];
pub const TAIL: usize = 40;
/// The app's tags; nxlaunch writes the game's own lines as nxnative.
pub const TAGS: [&str; 4] = ["peanuts", "peanuts-ctl", "peanuts.build", "nxnative"];
pub const LIVE_LINES: usize = 5000;
pub const YOURS: &str = "<your folder>";

/// A run: `<TITLE ID>-<date>-<time>`.
static RUN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9A-Fa-f]{16}-\d{8}-\d{6}$").unwrap());
static STORAGE_ROOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"/storage/emulated/0|/storage/self/primary|/sdcard|/storage/[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}",
    )
    .unwrap()
});
static PC_HOME: LazyLock<Regex> = LazyLock::new(|| {
    // a home folder on Windows (C:\Users\<name>) or on Linux (/home/<name>, /var/home/<name>); /home/ only where a path starts, so a Windows
    // path with a folder called home (D:/Games/home/...) keeps its names
    Regex::new(
        r#"(?im)(?:[A-Za-z]:[\\/](?:Users|Documents and Settings)[\\/]|(?P<pre>^|[\s"'=(\[])(?:/var)?/home/)[^\\/\s"'<>|]+"#,
    )
    .unwrap()
});

fn ends(state: &str) -> String {
    match state {
        "stopped" => "Stopped by the player".into(),
        "running" => "The game's process ended without the app seeing it (Android closed it, or it was killed)".into(),
        "java" => "The app ran into an error and closed the game".into(),
        "native" => "The game crashed".into(),
        "host_exit" => "The game ended by itself".into(),
        other => other.into(),
    }
}

pub fn logs_dir(data: &Path, serial: &str) -> PathBuf {
    device_dir(data, serial).join("logs")
}

pub fn reports_dir(data: &Path, serial: &str) -> PathBuf {
    device_dir(data, serial).join("reports")
}

/// The run a fetched file belongs to ("" for none): 0100F43008C44000-20261204-234004.digest.txt → 0100F43008C44000-20261204-234004.
pub fn run_of(name: &str) -> &str {
    let stem = name.split('.').next().unwrap_or("");
    if RUN.is_match(stem) { stem } else { "" }
}

/// A run's date and time, for ordering: what follows the title ID.
fn time_of(run: &str) -> &str {
    run.get(17..).unwrap_or("")
}

/// runs.json: {run: what status.json said of it}.
pub fn read_runs(data: &Path, serial: &str) -> Map<String, Value> {
    match base::read_json::<Value>(&logs_dir(data, serial).join("runs.json")) {
        Some(Ok(Value::Object(m))) => m,
        _ => Map::new(),
    }
}

/// Written as 1.2 writes it: indented by 2, non-ASCII as it is.
pub fn write_runs(data: &Path, serial: &str, runs: &Map<String, Value>) -> Result<()> {
    let text = serde_json::to_string_pretty(runs).map_err(|e| Error::Transfer(e.to_string()))?;
    crate::write_text(&logs_dir(data, serial).join("runs.json"), &text)
        .map_err(|e| Error::Transfer(format!("runs.json could not be written ({e})")))
}

fn game_runs(adb: &Adb, transport: &str, package: &str) -> Result<bool> {
    Ok(control::game_running(adb, transport, package)? || control::game_in_front(adb, transport)?)
}

// ---- Fetching, on a thread ----

/// What a fetch did.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct Fetched {
    pub fetched: Vec<String>,
    /// Files adb may not read: tried again the next time.
    pub skipped: Vec<String>,
    /// A game started: the fetch stopped.
    pub game: bool,
}

/// After the hub's Settled: the logs of the newest [`KEEP`] runs the PC does not have yet, and what status.json says of the last run.
/// For a run that did not end normally, also its pack.tsv and, for a pack the device built, the app's build log. A file adb may
/// not read stays on the device and is tried again the next time. Stops when a game starts.
pub fn fetch(
    adb: &Adb,
    data: &Path,
    serial: &str,
    transport: &str,
    package: &str,
) -> Result<Fetched> {
    let here = logs_dir(data, serial);
    std::fs::create_dir_all(&here)
        .map_err(|e| Error::Transfer(format!("{} cannot be made ({e})", here.display())))?;
    let folder = format!("{}/logs", control::app_dir(package));
    let listed = adb.listdir(transport, &folder).unwrap_or_default(); // the app has not written a log yet
    let mut on_device: BTreeMap<String, BTreeMap<String, (u64, u64)>> = BTreeMap::new();
    for e in listed {
        let run = run_of(&e.name);
        if !run.is_empty() && FETCHED.iter().any(|f| e.name.ends_with(f)) {
            on_device
                .entry(run.to_string())
                .or_default()
                .insert(e.name.clone(), (e.stat.size, e.stat.mtime));
        }
    }
    let mut out = Fetched::default();
    let mut newest: Vec<&String> = on_device.keys().collect();
    newest.sort_by(|a, b| time_of(b).cmp(time_of(a)));
    for run in newest.into_iter().take(KEEP) {
        for (name, (size, mtime)) in &on_device[run] {
            let local = here.join(name);
            if local.is_file() && std::fs::metadata(&local).map_or(0, |m| m.len()) == *size {
                continue;
            }
            if game_runs(adb, transport, package)? {
                out.game = true;
                return Ok(out);
            }
            match adb.pull(transport, &format!("{folder}/{name}"), &local, None) {
                Ok(()) => {
                    crate::set_mtime(&local, *mtime as f64);
                    out.fetched.push(name.clone());
                }
                // on an AYN Thor, logs the app wrote without the folder's group could not be read
                Err(_) => out.skipped.push(name.clone()),
            }
        }
    }

    let mut runs = read_runs(data, serial);
    let status = control::read_status(adb, transport, package)?.unwrap_or_default();
    let game = obj(&status, "game");
    let run = s(game, "log")
        .strip_suffix(".log")
        .unwrap_or(s(game, "log"))
        .to_string();
    if RUN.is_match(&run)
        && !truthy(game, "running")
        && truthy(game, "ended_as")
        && !runs.contains_key(&run)
    {
        let app = obj(&status, "app");
        let tid = run[..16].to_uppercase();
        let row = list(&status, "library")
            .iter()
            .filter_map(Value::as_object)
            .find(|r| s(r, "title_id").to_uppercase() == tid)
            .cloned()
            .unwrap_or_default();
        let tag = RE_VERSION_TAG
            .captures(s(&row, "game"))
            .and_then(|c| c[1].parse::<u64>().ok());
        let ended = on_device
            .get(&run)
            .and_then(|f| f.get(&format!("{run}.log")))
            .map_or_else(|| (num(game, "since") / 1000.0).floor() as u64, |f| f.1);
        let name = [s(game, "name"), s(&row, "name")]
            .into_iter()
            .find(|n| !n.is_empty())
            .unwrap_or(&tid)
            .to_string();
        let mut rec = Map::new();
        for (k, v) in [
            ("title_id", json!(tid)),
            ("name", json!(name)),
            ("ended_as", game["ended_as"].clone()),
            ("ended", json!(ended)),
            (
                "app",
                json!({"version": s(app, "version"), "commit": s(app, "commit")}),
            ),
            ("version", json!(tag)),
            ("pack", json!(s(&row, "pack"))),
            ("folders", json!(user_folders(&status))),
        ] {
            rec.insert(k.into(), v);
        }
        runs.insert(run, Value::Object(rec));
    }
    prune(data, serial, &mut runs);
    let keys: Vec<String> = runs.keys().cloned().collect();
    for run in keys {
        let Some(Value::Object(rec)) = runs.get_mut(&run) else {
            continue;
        };
        if !NORMAL.contains(&s(rec, "ended_as")) && !truthy(rec, "gathered") {
            let done = gather(adb, transport, package, &run, rec, &here);
            rec.insert("gathered".into(), json!(done));
        }
    }
    write_runs(data, serial, &runs)?;
    Ok(out)
}

/// A run that did not end normally: its pack's pack.tsv, and for a pack the device built, the build log the app's share_build_log
/// writes (ctl/build-logs/<file>.zip). True when nothing is left to fetch; false: tried again when the device next settles.
fn gather(
    adb: &Adb,
    transport: &str,
    package: &str,
    run: &str,
    rec: &mut Map<String, Value>,
    here: &Path,
) -> bool {
    let mut attempt = || -> Result<bool> {
        let pack = s(rec, "pack").to_string();
        if pack.is_empty() {
            return Ok(true);
        }
        let tsv = here.join(format!("{run}.pack.tsv"));
        if game_runs(adb, transport, package)? {
            return Ok(false);
        }
        adb.pull(
            transport,
            &format!("{}/pack.tsv", pack.trim_end_matches('/')),
            &tsv,
            None,
        )?;
        let info = parse_pack_tsv(&String::from_utf8_lossy(
            &std::fs::read(&tsv).unwrap_or_default(),
        ));
        if let Some(v) = info.version.as_deref().and_then(|v| v.parse::<u64>().ok()) {
            rec.insert("version".into(), json!(v));
        }
        if !info.made_by.as_deref().unwrap_or("").starts_with("app ") {
            return Ok(true);
        }
        let tid = s(rec, "title_id").to_string();
        let last = control::send(
            adb,
            transport,
            package,
            "share_build_log",
            &[("title_id", &tid)],
            Duration::from_secs(60),
        )?;
        let made = if truthy(&last, "ok") {
            s(obj(&last, "data"), "file").to_string()
        } else {
            String::new()
        };
        if !made.is_empty() {
            adb.pull(
                transport,
                &format!("{}/ctl/{made}", control::app_dir(package)),
                &here.join(format!("{run}.build-log.zip")),
                None,
            )?;
        }
        Ok(true)
    };
    attempt().unwrap_or(false)
}

/// Only the newest [`KEEP`] runs stay: their files and their records.
pub fn prune(data: &Path, serial: &str, runs: &mut Map<String, Value>) {
    let here = logs_dir(data, serial);
    let files: Vec<PathBuf> = std::fs::read_dir(&here)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let name = |f: &PathBuf| {
        f.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut all: BTreeSet<String> = files
        .iter()
        .map(|f| run_of(&name(f)).to_string())
        .filter(|r| !r.is_empty())
        .collect();
    all.extend(runs.keys().cloned());
    let mut newest: Vec<String> = all.into_iter().collect();
    newest.sort_by(|a, b| time_of(b).cmp(time_of(a)));
    let keep: HashSet<String> = newest.into_iter().take(KEEP).collect();
    for f in &files {
        let run = run_of(&name(f)).to_string();
        if !run.is_empty() && !keep.contains(&run) {
            let _ = std::fs::remove_file(f);
        }
    }
    runs.retain(|run, _| keep.contains(run));
}

/// The device folders the user picked or keeps games in (the app's folders, each game's and pack's), in every spelling.
pub fn user_folders(status: &Map<String, Value>) -> Vec<String> {
    let mut found: BTreeSet<String> = obj(obj(status, "app"), "folders")
        .values()
        .filter_map(Value::as_object)
        .map(|f| s(f, "path").to_string())
        .collect();
    for row in list(status, "library").iter().filter_map(Value::as_object) {
        for k in ["game", "pack"] {
            let v = s(row, k);
            if !v.is_empty() {
                let v = v.trim_end_matches('/');
                found.insert(v.rsplit_once('/').map_or(v, |(head, _)| head).to_string());
            }
        }
    }
    static ROOT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:/storage/emulated/0/|/storage/[^/]+/)").unwrap());
    let mut out = BTreeSet::new();
    for f in found.iter().filter(|f| !f.is_empty()).map(|f| norm(f)) {
        if let Some(root) = ROOT.find(&f)
            && f.len() > root.end()
            && !f.contains("/Android/data/")
        {
            // inside a storage, and not an app's own folder
            if let Some(rest) = f.strip_prefix(&format!("{INTERNAL}/")) {
                for link in ["/sdcard", "/storage/self/primary"] {
                    out.insert(format!("{link}/{rest}"));
                }
            }
            out.insert(f);
        }
    }
    out.into_iter().collect()
}

// ---- The report ----

/// The game row's "Stopped on…".
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Stop {
    pub run: String,
    pub words: String,
    #[serde(rename = "endedAs")]
    pub ended_as: String,
}

/// {title ID: its stop} for each game whose newest run the PC saw did not end normally.
pub fn stops(data: &Path, serial: &str) -> BTreeMap<String, Stop> {
    let runs = read_runs(data, serial);
    let mut newest: BTreeMap<String, (&String, &Map<String, Value>)> = BTreeMap::new();
    for (run, rec) in &runs {
        let Some(rec) = rec.as_object() else { continue };
        let tid = s(rec, "title_id").to_string();
        if newest
            .get(&tid)
            .is_none_or(|(had, _)| time_of(run) > time_of(had))
        {
            newest.insert(tid, (run, rec));
        }
    }
    newest
        .into_iter()
        .filter(|(_, (_, rec))| !NORMAL.contains(&s(rec, "ended_as")))
        .map(|(tid, (run, rec))| {
            (
                tid,
                Stop {
                    run: run.clone(),
                    words: format!("Stopped on {}", day(num(rec, "ended"))),
                    ended_as: s(rec, "ended_as").into(),
                },
            )
        })
        .collect()
}

/// "3 Dec at 21:14".
pub fn day(t: f64) -> String {
    crate::local(t, "%d %b at %H:%M")
        .trim_start_matches('0')
        .to_string()
}

/// The end of a storage path that starts at `at` (the root's end): `(?:/[^/\r\n\t"'<>|:]*)*`.
fn storage_end(text: &str, mut at: usize) -> usize {
    let bytes = text.as_bytes();
    while at < bytes.len() && bytes[at] == b'/' {
        at += 1;
        while let Some(c) = text[at..].chars().next() {
            if matches!(
                c,
                '/' | '\r' | '\n' | '\t' | '"' | '\'' | '<' | '>' | '|' | ':'
            ) {
                break;
            }
            at += c.len_utf8();
        }
    }
    at
}

/// The user's own folders become `<your folder>` (a file keeps its name), and the device's serial goes.
pub fn private(text: &str, folders: &[String], serial: &str) -> String {
    let mut known: Vec<&str> = folders
        .iter()
        .map(|f| f.trim_end_matches(['/', '\\']))
        .filter(|f| f.chars().count() > 3)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    known.sort_by_key(|f| std::cmp::Reverse(f.len()));
    let mut text = text.to_string();
    for f in known {
        text = text.replace(f, YOURS);
    }
    // a path on shared storage outside the apps' own folders, to the end of the line or a quote: a folder's name may hold spaces,
    // so this hides too much rather than too little
    let mut out = String::new();
    let mut from = 0;
    let mut search = 0;
    while let Some(m) = STORAGE_ROOT.find_at(&text, search) {
        let rest = &text[m.end()..];
        if rest.starts_with("/Android/data/") || rest.starts_with("/Android/obb/") {
            search = m.start() + 1;
            continue;
        }
        let end = storage_end(&text, m.end());
        let whole = &text[m.start()..end];
        let last = whole.rsplit_once('/').map_or("", |(_, l)| l);
        out.push_str(&text[from..m.start()]);
        out.push_str(YOURS);
        if last.contains('.') {
            out.push('/');
            out.push_str(last); // a file keeps its name
        }
        from = end;
        search = end.max(m.start() + 1);
    }
    out.push_str(&text[from..]);
    let text = PC_HOME
        .replace_all(&out, format!("${{pre}}{YOURS}").as_str())
        .into_owned();
    if serial.is_empty() {
        return text;
    }
    Regex::new(&format!("(?i){}", regex::escape(serial)))
        .map(|re| re.replace_all(&text, "<serial>").into_owned())
        .unwrap_or(text)
}

pub fn size_words(n: u64) -> String {
    if n < 1024 {
        format!("{n} bytes")
    } else if n < 1 << 20 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / (1u64 << 20) as f64)
    }
}

/// A game's name as a Windows folder name.
pub fn safe_name(name: &str) -> String {
    static BAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[<>:"/\\|?*\x00-\x1f]"#).unwrap());
    static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    let clean = SPACES
        .replace_all(&BAD.replace_all(name, " "), " ")
        .into_owned();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        "Game".into()
    } else {
        clean.into()
    }
}

pub fn made_words(made_by: &str) -> String {
    if made_by.starts_with("Peanuts Native Builder") {
        format!("this builder ({made_by})")
    } else if let Some(v) = made_by.strip_prefix("app ") {
        format!("the device (Peanuts Native {v})")
    } else if made_by.is_empty() {
        "not recorded in the pack".into()
    } else {
        made_by.into()
    }
}

/// What the report says of the device.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceInfo {
    pub maker: String,
    pub model: String,
    pub android: String,
    pub gpu: String,
}

impl DeviceInfo {
    pub fn of(record: &Map<String, Value>) -> Self {
        Self {
            maker: s(record, "maker").into(),
            model: s(record, "model").into(),
            android: s(record, "android").into(),
            gpu: s(record, "gpu").into(),
        }
    }
}

fn or_unknown(v: &str) -> &str {
    if v.is_empty() { "unknown" } else { v }
}

/// report.md: the template's two headings left empty, then what the PC knows.
pub fn report_text(
    rec: &Map<String, Value>,
    device: &DeviceInfo,
    tsv: &str,
    tail: &[String],
    label: &str,
) -> String {
    let model = if device
        .model
        .to_lowercase()
        .starts_with(&device.maker.to_lowercase())
    {
        device.model.clone()
    } else {
        format!("{} {}", device.maker, device.model)
            .trim()
            .to_string()
    };
    let app = obj(rec, "app");
    let version = rec.get("version").and_then(Value::as_u64);
    let words = match version {
        Some(v) if !label.is_empty() => format!("{label} (update {v})"),
        Some(v) => format!("update {v}"),
        None => "unknown".into(),
    };
    let made = if tsv.is_empty() {
        "unknown: the pack's pack.tsv was not fetched".to_string()
    } else {
        made_words(parse_pack_tsv(tsv).made_by.as_deref().unwrap_or(""))
    };
    let commit = s(app, "commit");
    let ended_as = s(rec, "ended_as");
    let tail: Vec<String> = if tail.is_empty() {
        vec!["(the log was not fetched from the device)".into()]
    } else {
        tail.to_vec()
    };
    let tsv_text = tsv.trim_end();
    let mut lines: Vec<String> = vec![
        format!("# {} stopped", s(rec, "name")),
        String::new(),
        "## What happened".into(),
        String::new(),
        String::new(),
        String::new(),
        "## What you expected".into(),
        String::new(),
        String::new(),
        String::new(),
        "## Device".into(),
        String::new(),
        format!("- Model: {}", or_unknown(&model)),
        format!("- Android: {}", or_unknown(&device.android)),
        format!("- GPU: {}", or_unknown(&device.gpu)),
        String::new(),
        "## Peanuts Native".into(),
        String::new(),
        format!(
            "- Version: {}{}",
            or_unknown(s(app, "version")),
            if commit.is_empty() {
                String::new()
            } else {
                format!(" (commit {commit})")
            }
        ),
        String::new(),
        "## Game".into(),
        String::new(),
        format!("- Name: {}", s(rec, "name")),
        format!("- Title ID: {}", s(rec, "title_id")),
        format!("- Version: {words}"),
        format!(
            "- How it ended: {} (`ended_as` {ended_as}), {}",
            ends(ended_as),
            day(num(rec, "ended"))
        ),
        String::new(),
        "## Pack".into(),
        String::new(),
        format!("Built by {made}."),
        String::new(),
        "```text".into(),
        if tsv_text.is_empty() {
            "(no pack.tsv)".into()
        } else {
            tsv_text.into()
        },
        "```".into(),
        String::new(),
        format!("## The last {TAIL} lines of the log"),
        String::new(),
        "```text".into(),
    ];
    lines.extend(tail);
    lines.extend(["```".into(), String::new()]);
    lines.join("\n")
}

/// `reports/<game>-<time>/` for one run: its log and digest, the build log when there is one, and report.md. Made whole beside it,
/// then put in place. A report made before is left as it is: the user may have written in it.
pub fn make(
    data: &Path,
    serial: &str,
    run: &str,
    device: &DeviceInfo,
    pc_folders: &[String],
    label: &str,
) -> Result<PathBuf> {
    let runs = read_runs(data, serial);
    let rec = runs
        .get(run)
        .and_then(Value::as_object)
        .ok_or_else(|| Error::Transfer(format!("The PC has no record of the run {run}")))?;
    let here = logs_dir(data, serial);
    let folder =
        reports_dir(data, serial).join(format!("{}-{}", safe_name(s(rec, "name")), time_of(run)));
    if folder.exists() {
        return Ok(folder);
    }
    let mut folders: Vec<String> = list(rec, "folders")
        .iter()
        .filter_map(|f| f.as_str().map(str::to_string))
        .collect();
    folders.extend(pc_folders.iter().cloned());
    let hide = |text: &str| private(text, &folders, serial);
    let fail = |e: std::io::Error| Error::Transfer(format!("The report could not be made ({e})"));
    let mut tmp = folder.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let _ = std::fs::remove_dir_all(&tmp);
    if tmp.exists() {
        return Err(Error::Transfer(format!(
            "The report could not be made (temporary folder {} could not be cleared)",
            tmp.display()
        )));
    }
    std::fs::create_dir_all(&tmp).map_err(fail)?;
    let mut tail = Vec::new();
    for suffix in FETCHED {
        let from = here.join(format!("{run}{suffix}"));
        if from.is_file() {
            let text = hide(&String::from_utf8_lossy(
                &std::fs::read(&from).map_err(fail)?,
            ));
            std::fs::write(tmp.join(format!("{run}{suffix}")), &text).map_err(fail)?;
            if suffix == ".log" {
                let all: Vec<&str> = text.lines().collect();
                tail = all[all.len().saturating_sub(TAIL)..]
                    .iter()
                    .map(|l| l.to_string())
                    .collect();
            }
        }
    }
    let zip = here.join(format!("{run}.build-log.zip"));
    if zip.is_file() {
        std::fs::copy(&zip, tmp.join(format!("{run}.build-log.zip"))).map_err(fail)?; // as the app made it for sharing
        crate::set_mtime(
            &tmp.join(format!("{run}.build-log.zip")),
            crate::mtime(&zip),
        );
    }
    let tsv_file = here.join(format!("{run}.pack.tsv"));
    let tsv = if tsv_file.is_file() {
        String::from_utf8_lossy(&std::fs::read(&tsv_file).map_err(fail)?).into_owned()
    } else {
        String::new()
    };
    std::fs::write(
        tmp.join("report.md"),
        hide(&report_text(rec, device, &tsv, &tail, label)),
    )
    .map_err(fail)?;
    std::fs::rename(&tmp, &folder).map_err(fail)?;
    Ok(folder)
}

// ---- The live log ----

/// The logcat command the live log follows: the app's tags only.
pub fn live_command() -> String {
    let tags: Vec<String> = TAGS
        .iter()
        .map(|t| words::quote(&format!("{t}:V")))
        .collect();
    format!("logcat -v time -T 200 -s {}", tags.join(" "))
}

/// On a thread, until `stop()` or the device goes: the device's logcat for the app's tags, a line at a time. Ends with a line that
/// says why when the connection broke.
pub fn follow_live(
    adb: &Adb,
    transport: &str,
    stop: impl Fn() -> bool,
    mut on_line: impl FnMut(String),
) {
    let mut part = String::new();
    let got = adb.stream(
        transport,
        &live_command(),
        |text| {
            part.push_str(text);
            while let Some(at) = part.find('\n') {
                let line: String = part.drain(..=at).collect();
                on_line(
                    line.trim_end_matches('\n')
                        .trim_end_matches('\r')
                        .to_string(),
                );
            }
        },
        stop,
        Duration::from_secs(10),
    );
    if let Err(e) = got {
        on_line(format!("[The live log stopped: {e}]"));
    }
}

/// The live log's colour for a line: "bad" for errors, "warn" for warnings.
pub fn tone(line: &str) -> &'static str {
    static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\S+ \S+ ([VDIWEF])/").unwrap());
    match RE.captures(line).map(|c| c[1].to_string()).as_deref() {
        Some("E" | "F") => "bad",
        Some("W") => "warn",
        _ => "",
    }
}

/// The live log's lines: the newest [`LIVE_LINES`], and the lines held while it is paused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub lines: Vec<String>,
    pub held: Vec<String>,
    pub paused: bool,
}

impl Live {
    /// Lines that came: shown, or held while paused.
    pub fn add(&mut self, lines: impl IntoIterator<Item = String>) {
        if self.paused {
            self.held.extend(lines);
            let over = self.held.len().saturating_sub(LIVE_LINES);
            self.held.drain(..over);
        } else {
            self.show(lines);
        }
    }

    fn show(&mut self, lines: impl IntoIterator<Item = String>) {
        self.lines.extend(lines);
        let over = self.lines.len().saturating_sub(LIVE_LINES);
        self.lines.drain(..over);
    }

    /// Pause holds the lines that come; going on shows them.
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
        if !paused {
            let held = std::mem::take(&mut self.held);
            self.show(held);
        }
    }

    pub fn clear(&mut self) {
        self.held.clear();
        self.lines.clear();
    }

    /// The lines as a file's text.
    pub fn text(&self) -> String {
        let mut t = self.lines.join("\n");
        t.push('\n');
        t
    }
}
