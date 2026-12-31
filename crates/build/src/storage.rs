// Developed by @davdxpx
//! Tools › Storage (docs/specs/storage.md): what the builder's own files take on disk, and deleting them.
//!
//! Only paths the builder made are listed, by their known names under known places:
//!   imports    `<name> [<title ID>][v<n>].nup` and its .png icon, in the save folder or beside the game files of a library record
//!   work       in `<title ID>-work`: android-shaders/pkg, work, ue_shaders, and android-nro, android-nro.key, nro_collect.log
//!   packs      `<title ID>-work/android-pack`: shown, never deleted here (the library removes packs)
//!   caches     `<title ID>-work/android-shaders/lib` and the packer's .build/pc-translator (peanuts/.build/ before the restructure day)
//!   leftovers  a stopped import's `<nup>.tmp` and `.<nup>.tmp.unpack`, an icon's `<png>.tmp`, peanuts_cover_* and peanuts_upd_* in
//!              the temporary folder, peanuts_keep_* beside the packer's packer/ or dm/gfx/tools
//!   logs       logs/ in the data folder; saves: saves/ in the data folder, shown, never deleted here
//! Links and junctions are never followed, game files and keys are never touched, and a delete checks every path again against
//! a fresh count.

use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use crate::game::{RE_TITLE_ID, clean_game_folder_name, same_file};
use crate::path_name;

static RE_WORK: LazyLock<Regex> = re!(r"^[0-9A-Fa-f]{16}-work$");
/// The user's game files and keys: never listed, never deleted.
const NEVER: [&str; 5] = [".nsp", ".xci", ".nsz", ".xcz", ".keys"];
const WORK_FILES: [&str; 5] = [
    "android-nro",
    "android-nro.key",
    "android-nro.key.tmp",
    "android-nro.partial",
    "nro_collect.log",
];
const SHADER_WORK: [&str; 3] = ["pkg", "work", "ue_shaders"];
const TEMP_PREFIXES: [&str; 2] = ["peanuts_cover_", "peanuts_upd_"];

/// A kind's words in the window.
pub fn words(kind: &str) -> &'static str {
    match kind {
        "imports" => "Imported game file",
        "work" => "Work files",
        "packs" => "Pack",
        "caches" => "Shader library",
        "translator" => "Shader translator",
        "leftovers" => "Leftover",
        "logs" => "Build logs",
        _ => "Save backups",
    }
}

/// A link or a junction (or something that cannot be looked at): never followed.
pub fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
}

fn is_dir(p: &Path) -> bool {
    !is_link(p) && p.is_dir()
}

fn is_file(p: &Path) -> bool {
    !is_link(p) && p.is_file()
}

fn never(name: &str) -> bool {
    let n = name.to_lowercase();
    NEVER.iter().any(|x| n.ends_with(x))
}

/// Every file under p and then every folder under it, deepest first, without following a link or a junction; p itself last.
fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if is_file(p) {
        out.push(p.into());
        return;
    }
    if !is_dir(p) {
        return;
    }
    for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
        let child = e.path();
        if !is_link(&child) {
            walk(&child, out);
        }
    }
    out.push(p.into());
}

fn size_of(p: &Path) -> u64 {
    let mut all = Vec::new();
    walk(p, &mut all);
    all.iter()
        .filter(|f| is_file(f))
        .filter_map(|f| std::fs::symlink_metadata(f).ok())
        .map(|m| m.len())
        .sum()
}

/// The library's records, read only: a list of records, or an object holding lists of them.
fn read_library(data: &Path) -> Vec<serde_json::Map<String, Value>> {
    let Some(Ok(raw)) = base::read_json::<Value>(&data.join("library.json")) else {
        return Vec::new();
    };
    let lists: Vec<&Value> = match &raw {
        Value::Array(_) => vec![&raw],
        Value::Object(m) => m.values().filter(|v| v.is_array()).collect(),
        _ => vec![],
    };
    lists
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|r| r.as_object().cloned())
        .collect()
}

/// A <title ID>-work folder a build made: never one holding a dump (exefs, base).
fn is_work_folder(p: &Path) -> bool {
    if !RE_WORK.is_match(&path_name(p))
        || !is_dir(p)
        || p.join("exefs").exists()
        || p.join("base").exists()
    {
        return false;
    }
    ["android-pack", "android-shaders"]
        .iter()
        .chain(WORK_FILES.iter())
        .any(|n| p.join(n).exists())
}

fn builder_nup(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nup"))
        && RE_TITLE_ID.is_match(&path_name(p))
        && is_file(p)
}

fn app_of(name: &str) -> String {
    RE_TITLE_ID
        .captures(name)
        .map(|m| m[1].to_uppercase())
        .unwrap_or_default()
}

/// One builder-made path with its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: String,
    pub path: String,
    pub size: u64,
    pub app: String,
    pub deletable: bool,
    /// The game's name, for a path of a game.
    pub name: String,
}

/// Every builder-made path, and per game a picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub lines: Vec<Line>,
    pub pictures: BTreeMap<String, String>,
}

/// Where the builder's files are.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// The save folder ("" = beside the game files).
    pub output: String,
    pub data: PathBuf,
    /// The packer's folder.
    pub builder: PathBuf,
    pub temp: PathBuf,
    /// Folders in the temporary folder the running builder uses (its own covers).
    pub keep: Vec<String>,
    /// Game names by title ID (the profiles').
    pub names: HashMap<String, String>,
}

/// On a thread: every builder-made path with its size.
pub fn scan(places: &Places) -> Scan {
    let mut names = places.names.clone();
    let records = read_library(&places.data);
    let mut lines: Vec<Line> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |kind: &str, p: &Path, app: &str, deletable: bool| {
        let key = same_file(&p.to_string_lossy());
        // a line is at most three folders under its known place: none of them may be a link or a junction
        let linked = std::iter::once(p)
            .chain(p.ancestors().skip(1).take(3))
            .any(is_link);
        if seen.contains(&key) || linked || !p.exists() {
            return;
        }
        seen.insert(key);
        lines.push(Line {
            kind: kind.into(),
            path: p.to_string_lossy().into_owned(),
            size: size_of(p),
            app: app.into(),
            deletable,
            name: String::new(),
        });
    };
    let mut imports: Vec<PathBuf> = Vec::new(); // folders a .nup is imported into
    if !places.output.is_empty() && is_dir(Path::new(&places.output)) {
        let out = Path::new(&places.output);
        imports.push(out.to_path_buf());
        if !is_link(out)
            && let Ok(rd) = std::fs::read_dir(out)
        {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let child = e.path();
                if !never(&name)
                    && !name.starts_with('.')
                    && !is_link(&child)
                    && !is_work_folder(&child)
                    && is_dir(&child)
                {
                    imports.push(child);
                }
            }
        }
    }
    let (mut nups, mut works): (Vec<PathBuf>, Vec<PathBuf>) = (vec![], vec![]);
    let field = |r: &serde_json::Map<String, Value>, k: &str| match r.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    };
    for r in &records {
        let app = field(r, "app").to_uppercase();
        let name = field(r, "name");
        if !name.is_empty() && !app.is_empty() {
            names.entry(app).or_insert(name);
        }
        let game = PathBuf::from(field(r, "game"));
        let parent = game.parent().map(Path::to_path_buf).unwrap_or_default();
        // a .nup the user dropped is theirs, only an import is the builder's
        if field(r, "kind") == "files" && builder_nup(&game) && !is_link(&parent) {
            imports.push(parent);
            nups.push(game);
        }
        let pack = PathBuf::from(field(r, "pack"));
        if let Some(work) = pack.parent().filter(|_| path_name(&pack) == "android-pack")
            && is_work_folder(work)
            && !work.parent().is_some_and(is_link)
        {
            works.push(work.into());
        }
    }
    imports.sort();
    imports.dedup();
    for folder in &imports {
        if is_link(folder) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(folder) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            let name = path_name(&child);
            if never(&name) || is_link(&child) {
                continue;
            }
            let lower = name.to_lowercase();
            if builder_nup(&child) {
                nups.push(child);
            } else if is_work_folder(&child) {
                works.push(child);
            } else if (RE_TITLE_ID.is_match(&name)
                && is_file(&child)
                && (lower.ends_with(".nup.tmp") || lower.ends_with(".png.tmp")))
                || (name.starts_with('.') && lower.ends_with(".nup.tmp.unpack") && is_dir(&child))
            {
                add("leftovers", &child, &app_of(&name), true);
            }
        }
    }
    let mut pictures: BTreeMap<String, String> = BTreeMap::new();
    for nup in &nups {
        let app = app_of(&path_name(nup));
        names
            .entry(app.clone())
            .or_insert_with(|| clean_game_folder_name(nup));
        add("imports", nup, &app, true);
        let icon = nup.with_extension("png");
        if is_file(&icon) {
            add("imports", &icon, &app, true);
            pictures
                .entry(app)
                .or_insert_with(|| icon.to_string_lossy().into_owned());
        }
    }
    for work in &works {
        let app = path_name(work)[..16].to_uppercase();
        add("packs", &work.join("android-pack"), &app, false);
        add(
            "caches",
            &work.join("android-shaders").join("lib"),
            &app,
            true,
        );
        for n in SHADER_WORK {
            add("work", &work.join("android-shaders").join(n), &app, true);
        }
        for n in WORK_FILES {
            add("work", &work.join(n), &app, true);
        }
    }
    for build in [
        places.builder.join(".build"),
        places.builder.join("peanuts").join(".build"),
    ] {
        add("translator", &build.join("pc-translator"), "", true); // the layout after the restructure day, and before it
    }
    let keep: HashSet<String> = places.keep.iter().map(|k| same_file(k)).collect();
    for (folder, prefixes) in [
        (places.temp.clone(), &TEMP_PREFIXES[..]),
        (places.builder.clone(), &["peanuts_keep_"][..]),
        (
            places.builder.join("dm").join("gfx"),
            &["peanuts_keep_"][..],
        ),
    ] {
        let mut found: Vec<PathBuf> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| prefixes.iter().any(|x| path_name(p).starts_with(x)))
            .collect();
        found.sort();
        for p in found {
            if is_dir(&p) && !keep.contains(&same_file(&p.to_string_lossy())) {
                add("leftovers", &p, "", true);
            }
        }
    }
    if is_dir(&places.data.join("logs")) {
        add("logs", &places.data.join("logs"), "", true);
    }
    if is_dir(&places.data.join("saves")) {
        add("saves", &places.data.join("saves"), "", false);
    }
    let apps: HashSet<String> = lines
        .iter()
        .filter(|l| !l.app.is_empty())
        .map(|l| l.app.clone())
        .collect();
    for app in apps {
        let cover = places.data.join("covers").join(format!("{app}.png"));
        if is_file(&cover) {
            pictures.insert(app, cover.to_string_lossy().into_owned());
        }
    }
    for line in &mut lines {
        if !line.app.is_empty() {
            line.name = names
                .get(&line.app)
                .cloned()
                .unwrap_or_else(|| line.app.clone());
        }
    }
    Scan { lines, pictures }
}

/// What Free deletes: everything that goes without losing a pack or an import (caches only when asked).
pub fn freeable(lines: &[Line], caches: bool) -> Vec<Line> {
    let kinds: &[&str] = if caches {
        &["work", "leftovers", "logs", "caches", "translator"]
    } else {
        &["work", "leftovers", "logs"]
    };
    lines
        .iter()
        .filter(|l| l.deletable && kinds.contains(&l.kind.as_str()))
        .cloned()
        .collect()
}

/// What a delete did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Freed {
    pub freed: u64,
    pub skipped: Vec<String>,
    pub stopped: bool,
}

/// On a thread: deletes for good the paths that are deletable lines of a fresh count (allowed), file by file. should_stop() is
/// asked between files; progress(done bytes, all bytes, name) says how far. A file that cannot go (in use) is skipped.
pub fn delete(
    paths: &[String],
    allowed: &[Line],
    should_stop: impl Fn() -> bool,
    progress: impl Fn(u64, u64, &str),
) -> Freed {
    let ok: HashMap<String, &Line> = allowed
        .iter()
        .filter(|l| l.deletable)
        .map(|l| (same_file(&l.path), l))
        .collect();
    let mut wanted: Vec<&Line> = Vec::new();
    for p in paths {
        if let Some(l) = ok.get(&same_file(p))
            && !wanted.iter().any(|w| w.path == l.path)
        {
            wanted.push(l);
        }
    }
    let total = wanted.iter().map(|l| l.size).sum::<u64>().max(1);
    let mut got = Freed::default();
    'lines: for line in wanted {
        let root = PathBuf::from(&line.path);
        let keep_root = line.kind == "logs"; // the list writes into it
        let mut all = Vec::new();
        walk(&root, &mut all);
        for p in all {
            if should_stop() {
                got.stopped = true;
                break 'lines;
            }
            if is_dir(&p) {
                if p != root || !keep_root {
                    let _ = std::fs::remove_dir(&p); // something in it was skipped
                }
                continue;
            }
            if never(&path_name(&p)) || !is_file(&p) {
                continue;
            }
            let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            let gone = std::fs::remove_file(&p).or_else(|e| {
                // a read-only file; one still open fails again
                let mut perm = std::fs::metadata(&p)?.permissions();
                if !perm.readonly() {
                    return Err(e);
                }
                #[allow(clippy::permissions_set_readonly_false)]
                perm.set_readonly(false);
                std::fs::set_permissions(&p, perm)?;
                std::fs::remove_file(&p)
            });
            match gone {
                Ok(()) => got.freed += size,
                Err(_) => got.skipped.push(p.to_string_lossy().into_owned()),
            }
            progress(got.freed, total, &path_name(&p));
        }
    }
    got
}

/// A size in the section's words.
pub fn gigabytes(n: u64) -> String {
    if n >= 1073741824 {
        format!("{:.1} GB", n as f64 / 1073741824.0)
    } else if n >= 1048576 {
        format!("{:.0} MB", n as f64 / 1048576.0)
    } else if n > 0 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        "0 KB".into()
    }
}

/// One row of the section: a line, or a game's work files together, or a .nup with its icon.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: String,
    pub label: &'static str,
    /// The row's place (a game's work folder for its work files).
    pub path: String,
    pub paths: Vec<String>,
    pub size: u64,
    pub size_text: String,
    pub app: String,
    pub name: String,
    pub deletable: bool,
}

/// A game's rows.
#[derive(Clone, Debug, PartialEq)]
pub struct GameRows {
    pub app: String,
    pub name: String,
    pub rows: Vec<Row>,
    pub size: u64,
    pub size_text: String,
    pub picture: String,
}

/// What the section shows after a count.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub total: String,
    pub empty: bool,
    pub games: Vec<GameRows>,
    /// Caches, Leftovers, Logs, Saves.
    pub groups: Vec<(String, Vec<Row>)>,
    pub free: u64,
    pub free_text: String,
    pub free_caches_text: String,
    pub caches: u64,
}

pub fn summarise(got: &Scan) -> Summary {
    let mut rows: Vec<Row> = Vec::new();
    let mut keyed: HashMap<String, usize> = HashMap::new();
    for line in &got.lines {
        let key = match line.kind.as_str() {
            "work" => Some(format!("w{}", line.app)),
            "imports" => Some(format!(
                "i{}",
                Path::new(&line.path)
                    .with_extension("")
                    .to_string_lossy()
                    .to_lowercase()
            )),
            _ => None,
        };
        if let Some(&i) = key.as_ref().and_then(|k| keyed.get(k)) {
            rows[i].paths.push(line.path.clone());
            rows[i].size += line.size;
            continue;
        }
        let mut path = line.path.clone();
        if line.kind == "work" {
            let parent = Path::new(&line.path)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default();
            path = if path_name(&parent) == "android-shaders" {
                parent
                    .parent()
                    .unwrap_or(&parent)
                    .to_string_lossy()
                    .into_owned()
            } else {
                parent.to_string_lossy().into_owned()
            };
        }
        if let Some(k) = key {
            keyed.insert(k, rows.len());
        }
        rows.push(Row {
            kind: line.kind.clone(),
            label: words(&line.kind),
            path,
            paths: vec![line.path.clone()],
            size: line.size,
            size_text: String::new(),
            app: line.app.clone(),
            name: line.name.clone(),
            deletable: line.deletable,
        });
    }
    for r in &mut rows {
        r.size_text = gigabytes(r.size);
    }
    let mut games: Vec<GameRows> = Vec::new();
    for r in rows
        .iter()
        .filter(|r| !r.app.is_empty() && matches!(r.kind.as_str(), "imports" | "work" | "packs"))
    {
        let i = match games.iter().position(|g| g.app == r.app) {
            Some(i) => i,
            None => {
                games.push(GameRows {
                    app: r.app.clone(),
                    name: r.name.clone(),
                    rows: vec![],
                    size: 0,
                    size_text: String::new(),
                    picture: got.pictures.get(&r.app).cloned().unwrap_or_default(),
                });
                games.len() - 1
            }
        };
        games[i].rows.push(r.clone());
        games[i].size += r.size;
    }
    for g in &mut games {
        g.size_text = gigabytes(g.size);
    }
    games.sort_by_key(|g| std::cmp::Reverse(g.size));
    let groups = [
        ("caches", "Caches"),
        ("leftovers", "Leftovers"),
        ("logs", "Logs"),
        ("saves", "Saves"),
    ]
    .iter()
    .filter_map(|(kind, title)| {
        let found: Vec<Row> = rows
            .iter()
            .filter(|r| r.kind == *kind || (*kind == "caches" && r.kind == "translator"))
            .cloned()
            .collect();
        (!found.is_empty()).then(|| (title.to_string(), found))
    })
    .collect();
    let sum = |lines: &[Line]| lines.iter().map(|l| l.size).sum::<u64>();
    let free = sum(&freeable(&got.lines, false));
    Summary {
        total: gigabytes(rows.iter().map(|r| r.size).sum()),
        empty: rows.is_empty(),
        games,
        groups,
        free,
        free_text: gigabytes(free),
        free_caches_text: gigabytes(sum(&freeable(&got.lines, true))),
        caches: got
            .lines
            .iter()
            .filter(|l| l.kind == "caches" || l.kind == "translator")
            .map(|l| l.size)
            .sum(),
    }
}

/// What Free would delete: its paths and size.
pub fn plan(lines: &[Line], caches: bool) -> (Vec<String>, u64) {
    let lines = freeable(lines, caches);
    (
        lines.iter().map(|l| l.path.clone()).collect(),
        lines.iter().map(|l| l.size).sum(),
    )
}
