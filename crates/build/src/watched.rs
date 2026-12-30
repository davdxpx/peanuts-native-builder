// Developed by @davdxpx
//! Watched folders (docs/plan/watch-folders.md): game files that land in folders the user picked, such as Downloads, read with the
//! importer's probe once they stopped growing and offered once: an update or DLC for a game in the library to the devices that
//! have the game, a new game to build. watched.json in the data folder keeps the folders and every game file seen.

use regex::Regex;
use serde_json::{Map, Number, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use crate::game::{Builds, Packer, Title, collect_import_files, is_game_file, same_file};
use crate::library::{Pack, inputs, text};
use crate::path_name;
use crate::storage::is_link;
use base::WatchedFile;

/// Seconds a file must keep its size before it counts: a download that still runs is left alone.
pub const STILL: f64 = 30.0;
/// Subfolders change reports follow for one folder; a folder with more is read every 10 minutes.
pub const MOST: usize = 2000;
pub const EVERY: Duration = Duration::from_secs(600);
/// After the last change report, before the folders are read.
pub const CALM: Duration = Duration::from_secs(2);
static RE_WORK: LazyLock<Regex> = re!(r"^[0-9A-Fa-f]{16}-work$");

/// A path as Windows compares it.
pub fn key(path: &str) -> String {
    same_file(path)
}

/// The path is one of the folders or inside one.
pub fn inside(path: &str, folders: &[String]) -> bool {
    let k = key(path);
    let sep = std::path::MAIN_SEPARATOR;
    folders
        .iter()
        .filter(|f| !f.is_empty())
        .map(|f| key(f))
        .any(|f| k == f || k.starts_with(&format!("{}{sep}", f.trim_end_matches(['\\', '/']))))
}

fn mtime_of(meta: &std::fs::Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Every game file under folder with its size and time, and every folder under it (itself first). The builder's own folders,
/// <title ID>-work folders, hidden folders, links and junctions are left out.
pub fn walk(folder: &str, skip: &[String]) -> (BTreeMap<String, (u64, f64)>, Vec<String>) {
    let (mut files, mut dirs, mut todo) = (BTreeMap::new(), Vec::new(), vec![folder.to_string()]);
    while let Some(d) = todo.pop() {
        if inside(&d, skip) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue; // gone, or a drive that is not there now
        };
        dirs.push(d.clone());
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let path = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if !RE_WORK.is_match(&name) && !is_link(&path) {
                    todo.push(path.to_string_lossy().into_owned());
                }
            } else if is_game_file(&path) && !ft.is_symlink() {
                // the file itself: a folder listing's size lags behind a file that is being written
                if let Ok(meta) = std::fs::metadata(&path) {
                    files.insert(
                        path.to_string_lossy().into_owned(),
                        (meta.len(), mtime_of(&meta)),
                    );
                }
            }
        }
    }
    (files, dirs)
}

/// What one file is: its game (app), its main title, kind (base, update, dlc), version and name; app "" when it cannot be read.
/// A file with a base game is the game; one with updates is the newest of them.
pub fn describe(titles: &[Title]) -> (String, String, String, u64, String) {
    let base = titles.iter().find(|t| t.kind == "base");
    let updates: Vec<&Title> = titles.iter().filter(|t| t.kind == "update").collect();
    let newest = updates.iter().copied().fold(None::<&Title>, |best, t| {
        if best.is_none_or(|b| t.version > b.version) {
            Some(t)
        } else {
            best
        }
    });
    let Some(main) = base.or(newest).or(titles.first()) else {
        return Default::default();
    };
    let kind = if base.is_some() {
        "base"
    } else if !updates.is_empty() {
        "update"
    } else {
        "dlc"
    };
    let version = if kind != "dlc" {
        updates.iter().map(|t| t.version).max().unwrap_or(0)
    } else {
        main.version
    };
    let name = base
        .into_iter()
        .chain(updates.iter().copied())
        .chain([main])
        .find(|t| !t.name.is_empty())
        .map(|t| t.name.clone())
        .unwrap_or_default();
    (
        main.app.clone(),
        main.title.clone(),
        kind.into(),
        version,
        name,
    )
}

/// What the library knows of one game: the newest record whose files are all still there.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FactGame {
    pub name: String,
    pub inputs: Vec<String>,
    pub options: Value,
    pub took: Value,
    pub pack: String,
    pub game: String,
    pub version: String,
    pub dlc: u64,
}

/// What the library knows: every input file it built from, their sizes by game, each game's newest buildable record, the
/// profiles' versions, and the watched files the library built from already (known).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub paths: HashSet<String>,
    pub sizes: HashMap<String, HashSet<u64>>,
    pub games: HashMap<String, FactGame>,
    pub labels: HashMap<String, Builds>,
    pub known: Vec<String>,
}

pub fn library_facts(records: &[Pack], packer: &Packer) -> Facts {
    let mut f = Facts::default();
    for r in records {
        // newest first
        let app = text(r, "app").to_uppercase();
        if app.is_empty() {
            continue;
        }
        let ins = inputs(r);
        for file in collect_import_files(&ins) {
            f.paths.insert(key(&file));
            if let Ok(m) = std::fs::metadata(&file) {
                f.sizes.entry(app.clone()).or_default().insert(m.len());
            }
        }
        let ok = text(r, "kind") == "files"
            && !ins.is_empty()
            && ins.iter().all(|p| Path::new(p).exists())
            && !r.pack.is_empty();
        if !f.games.contains_key(&app) || (ok && f.games[&app].inputs.is_empty()) {
            let name = if text(r, "name").is_empty() {
                app.clone()
            } else {
                text(r, "name").into()
            };
            f.games.insert(
                app.clone(),
                FactGame {
                    name,
                    inputs: if ok { ins } else { vec![] },
                    options: r
                        .extra
                        .get("options")
                        .filter(|o| o.is_object())
                        .cloned()
                        .unwrap_or_else(|| json!({})),
                    took: r.extra.get("took").cloned().unwrap_or(Value::Null),
                    pack: r.pack.clone(),
                    game: text(r, "game").into(),
                    version: text(r, "version").into(),
                    dlc: r.extra.get("dlc").and_then(Value::as_u64).unwrap_or(0),
                },
            );
        }
    }
    f.labels = f
        .games
        .keys()
        .map(|app| (app.clone(), packer.builds(app)))
        .collect();
    f
}

/// Reads the titles of these files.
pub type ReadTitles<'a> = dyn Fn(&[String]) -> BTreeMap<String, Vec<Title>> + 'a;

/// The probe for watched files: {path: its titles}. Tests put a stand-in here.
pub type ProbeFn = dyn Fn(&[String], &str) -> BTreeMap<String, Vec<Title>> + Send + Sync;

/// What one read found.
pub struct Looked {
    pub files: BTreeMap<String, WatchedFile>,
    /// Files not counted yet: {path: (size, since)}.
    pub seen: HashMap<String, (u64, f64)>,
    /// Each folder's folders.
    pub dirs: BTreeMap<String, Vec<String>>,
    /// How many files wait.
    pub waiting: usize,
    pub facts: Facts,
}

fn file_entry(size: u64, mtime: f64, titles: &[Title]) -> WatchedFile {
    let (app, title, kind, version, name) = describe(titles);
    let mut extra = Map::new();
    extra.insert("title".into(), title.into());
    extra.insert("dismissed".into(), false.into());
    WatchedFile {
        size,
        mtime: Number::from_f64(mtime).unwrap_or_else(|| 0.into()),
        app,
        kind,
        version,
        name,
        extra,
    }
}

/// One read of the watched folders. cache: watched.json's files; seen: files not counted yet; read_titles(paths) probes.
#[allow(clippy::too_many_arguments)]
pub fn look(
    folders: &[String],
    skip: &[String],
    cache: &BTreeMap<String, WatchedFile>,
    seen: &HashMap<String, (u64, f64)>,
    now: f64,
    read_titles: &ReadTitles<'_>,
    records: &[Pack],
    packer: &Packer,
) -> Looked {
    let (mut found, mut dirs) = (BTreeMap::new(), BTreeMap::new());
    for folder in folders {
        let (files, d) = walk(folder, skip);
        dirs.insert(folder.clone(), d);
        found.extend(files);
    }
    let (mut out, mut fresh) = (BTreeMap::new(), BTreeMap::new());
    for (path, &(size, mtime)) in &found {
        if let Some(old) = cache.get(path)
            && old.size == size
            && old.mtime.as_f64() == Some(mtime)
        {
            out.insert(path.clone(), old.clone());
            continue;
        }
        let (before, since) = seen
            .get(path)
            .map(|&(s, t)| (Some(s), t))
            .unwrap_or((None, now));
        fresh.insert(
            path.clone(),
            (size, if before == Some(size) { since } else { now }),
        );
    }
    let settled: Vec<String> = fresh
        .iter()
        .filter(|(_, (_, since))| now - since >= STILL)
        .map(|(p, _)| p.clone())
        .collect();
    let titles = if settled.is_empty() {
        BTreeMap::new()
    } else {
        read_titles(&settled)
    };
    for p in &settled {
        if let Some(t) = titles.get(p) {
            // shortcut: a file the probe could not read is not probed again until it changes, also after other prod.keys are chosen
            out.insert(p.clone(), file_entry(fresh[p].0, found[p].1, t));
        }
    }
    let mut facts = library_facts(records, packer);
    facts.known = out
        .iter()
        .filter(|(p, f)| {
            facts.paths.contains(&key(p))
                || facts.sizes.get(&f.app).is_some_and(|s| s.contains(&f.size))
        })
        .map(|(p, _)| p.clone())
        .collect();
    for f in out.values() {
        if !f.app.is_empty() && !facts.labels.contains_key(&f.app) {
            facts.labels.insert(f.app.clone(), packer.builds(&f.app));
        }
    }
    let waiting = fresh.keys().filter(|p| !out.contains_key(*p)).count();
    Looked {
        seen: fresh
            .into_iter()
            .filter(|(p, _)| !out.contains_key(p))
            .collect::<HashMap<_, _>>(),
        files: out,
        dirs,
        waiting,
        facts,
    }
}

// ---- What is offered ----

/// The update number of a version as the library writes it ("1.2.0" from the profile, or "v131072").
fn number(label: &str, labels: &Builds) -> Option<u64> {
    labels
        .iter()
        .find(|(_, v)| *v == label)
        .map(|(n, _)| *n)
        .or_else(|| {
            label
                .strip_prefix('v')
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|n| n.parse().ok())
        })
}

fn names(items: &[String]) -> String {
    match items {
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
        [] => String::new(),
    }
}

/// A device the PC knows, with the version of each of its games (None: the version is not known).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceGames {
    pub serial: String,
    pub name: String,
    pub games: HashMap<String, Option<u64>>,
}

/// The new files of one game, with what building it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub app: String,
    pub name: String,
    /// Not in the library.
    pub new: bool,
    pub paths: Vec<String>,
    pub inputs: Vec<String>,
    /// The newest update among them.
    pub number: Option<u64>,
    pub label: String,
    pub dlc: u64,
    /// Serials that need it.
    pub devices: Vec<String>,
    /// The build Bring it up to date makes, for a game in the library.
    pub record: Option<Pack>,
}

fn dismissed(f: &WatchedFile) -> bool {
    f.extra
        .get("dismissed")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The new files by game. Files the library knows, files that cannot be read and the hidden ones are left out; so is an update
/// or DLC of a game with nothing to build it with.
pub fn groups(
    files: &BTreeMap<String, WatchedFile>,
    facts: &Facts,
    devices: &[DeviceGames],
    hidden: &HashSet<String>,
) -> Vec<Group> {
    let mut by: indexmap::IndexMap<String, Vec<String>> = indexmap::IndexMap::new();
    for (p, f) in files {
        if !f.app.is_empty() && !facts.known.contains(p) && !hidden.contains(p) {
            by.entry(f.app.clone()).or_default().push(p.clone());
        }
    }
    let mut out = Vec::new();
    for (app, paths) in by {
        let mine: Vec<&WatchedFile> = paths.iter().map(|p| &files[p]).collect();
        let game = facts.games.get(&app);
        let base = mine.iter().any(|f| f.kind == "base");
        let have_inputs = game.map(|g| g.inputs.clone()).unwrap_or_default();
        let mut ins = have_inputs.clone();
        ins.extend(paths.iter().filter(|p| !have_inputs.contains(p)).cloned());
        if !base && have_inputs.is_empty() {
            continue;
        }
        let empty = Builds::new();
        let labels = facts.labels.get(&app).unwrap_or(&empty);
        let have = game.and_then(|g| number(&g.version, labels));
        // an older one is no news
        let number = mine
            .iter()
            .filter(|f| f.kind == "update" && have.is_none_or(|h| f.version > h))
            .map(|f| f.version)
            .max();
        let dlc = mine.iter().filter(|f| f.kind == "dlc").count() as u64;
        if number.is_none() && dlc == 0 && !base {
            continue;
        }
        let label = number
            .map(|n| labels.get(&n).cloned().unwrap_or_else(|| format!("v{n}")))
            .unwrap_or_default();
        let name = match game {
            Some(g) => g.name.clone(),
            None => mine
                .iter()
                .map(|f| f.name.clone())
                .find(|n| !n.is_empty())
                .unwrap_or_else(|| app.clone()),
        };
        let mut g = Group {
            app: app.clone(),
            name: name.clone(),
            new: game.is_none(),
            paths,
            inputs: ins.clone(),
            number,
            label: label.clone(),
            dlc,
            devices: vec![],
            record: None,
        };
        if let Some(fg) = game.filter(|fg| !fg.inputs.is_empty()) {
            let mut options = fg.options.as_object().cloned().unwrap_or_default();
            options.insert("update".into(), "".into());
            let extra = json!({
                "watched": true, "app": app, "name": name, "kind": "files", "inputs": ins,
                "version": if label.is_empty() { fg.version.clone() } else { label.clone() }, "dlc": fg.dlc + dlc,
                "game": fg.game, "options": options, "took": fg.took,
            });
            g.record = Some(Pack {
                id: format!("watched-{app}"),
                pack: fg.pack.clone(),
                extra: extra.as_object().cloned().unwrap_or_default(),
            });
            for d in devices {
                let Some(v) = d.games.get(&app) else { continue };
                if number.is_some_and(|n| v.is_none_or(|v| v < n)) || (number.is_none() && dlc > 0)
                {
                    g.devices.push(d.serial.clone());
                }
            }
        }
        out.push(g);
    }
    out
}

/// The one notice for the groups found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    pub title: String,
    pub detail: String,
    /// Some devices need the files: Build and copy.
    pub copy: bool,
    pub count: usize,
}

pub fn offer(found: &[Group], devices: &[DeviceGames]) -> Option<Notice> {
    if found.is_empty() {
        return None;
    }
    let device_names: HashMap<&str, &str> = devices
        .iter()
        .map(|d| (d.serial.as_str(), d.name.as_str()))
        .collect();
    let mut copy: Vec<String> = Vec::new();
    for s in found.iter().flat_map(|g| &g.devices) {
        if !copy.contains(s) {
            copy.push(s.clone());
        }
    }
    let count: usize = found.iter().map(|g| g.paths.len()).sum();
    let mut title = if found.len() > 1 {
        format!(
            "New files for {} games: {}",
            found.len(),
            names(&found.iter().map(|g| g.name.clone()).collect::<Vec<_>>())
        )
    } else if found[0].new {
        format!("New game found: {}", found[0].name)
    } else {
        let g = &found[0];
        let mut parts: Vec<String> = if g.label.is_empty() {
            vec![]
        } else {
            vec![format!("Update {}", g.label)]
        };
        if g.dlc > 0 {
            parts.push(if g.dlc == 1 {
                "DLC".into()
            } else {
                format!("{} DLC", g.dlc)
            });
        }
        let what = if parts.is_empty() {
            "New files".into()
        } else {
            parts.join(" and ")
        };
        format!("{what} for {}", g.name)
    };
    if !copy.is_empty() {
        let on: Vec<String> = copy
            .iter()
            .map(|s| format!("the {}", device_names.get(s.as_str()).copied().unwrap_or(s)))
            .collect();
        title += &format!(" · on {}", names(&on));
    }
    let paths: Vec<&String> = found.iter().flat_map(|g| &g.paths).collect();
    let detail = if count == 1 {
        path_name(Path::new(paths[0]))
    } else {
        let mut parents: Vec<String> = Vec::new();
        for p in &paths {
            let parent = Path::new(p)
                .parent()
                .map(path_name)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| p.to_string());
            if !parents.contains(&parent) {
                parents.push(parent);
            }
        }
        format!("{count} files, in {}", names(&parents))
    };
    Some(Notice {
        title,
        detail,
        copy: !copy.is_empty(),
        count,
    })
}

// ---- Following the folders ----

/// A watched folder in Settings: its path and how many game files it has, in words.
#[derive(Clone, Debug, PartialEq)]
pub struct FolderRow {
    pub path: String,
    pub words: String,
}

/// The watched folders, the files seen in them and the notice. Reads run on a thread; `drain` takes their result in.
pub struct Watched {
    pub folders: Vec<String>,
    pub files: BTreeMap<String, WatchedFile>,
    /// Files not counted yet: still growing, or not probed yet.
    pub seen: HashMap<String, (u64, f64)>,
    pub facts: Facts,
    pub dirs: BTreeMap<String, Vec<String>>,
    /// The folders change reports follow.
    pub following: HashSet<String>,
    /// Folders read every 10 minutes.
    pub many: HashSet<String>,
    /// Files Build or Build and copy took this time.
    pub taken: HashSet<String>,
    pub groups: Vec<Group>,
    pub notice: Option<Notice>,
    pub reading: bool,
    again: bool,
    pub probe: Arc<ProbeFn>,
    /// Seconds, for the 30 s rule; tests move it.
    pub clock: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// Subfolders a folder may have and still be followed.
    pub most: usize,
    path: PathBuf,
    watcher: Option<notify::RecommendedWatcher>,
    changes: Receiver<()>,
    change_tx: Sender<()>,
    reads: (Sender<Looked>, Receiver<Looked>),
    calm_at: Option<Instant>,
    later_at: Option<Instant>,
    poll_at: Option<Instant>,
}

impl Watched {
    /// watched.json in `data`, with the probe new files are read with.
    pub fn open(data: &Path, probe: Arc<ProbeFn>) -> Self {
        let path = data.join("watched.json");
        let saved = base::Watched::load(&path);
        let files = saved
            .files
            .keys()
            .filter_map(|p| Some((p.clone(), saved.file(p)?)))
            .collect();
        let start = Instant::now();
        let (change_tx, changes) = channel();
        Self {
            folders: saved.folders,
            files,
            seen: HashMap::new(),
            facts: Facts::default(),
            dirs: BTreeMap::new(),
            following: HashSet::new(),
            many: HashSet::new(),
            taken: HashSet::new(),
            groups: Vec::new(),
            notice: None,
            reading: false,
            again: false,
            probe,
            clock: Arc::new(move || start.elapsed().as_secs_f64()),
            most: MOST,
            path,
            watcher: None,
            changes,
            change_tx,
            reads: channel(),
            calm_at: None,
            later_at: None,
            poll_at: None,
        }
    }

    pub fn save(&self) -> Result<(), String> {
        let mut w = base::Watched {
            folders: self.folders.clone(),
            ..Default::default()
        };
        for (p, f) in &self.files {
            w.set_file(p, f);
        }
        w.save(&self.path)
            .map_err(|e| format!("The watched folders could not be saved: {e}"))
    }

    pub fn folder_rows(&self) -> Vec<FolderRow> {
        self.folders
            .iter()
            .map(|f| {
                let n = self
                    .files
                    .keys()
                    .chain(self.seen.keys())
                    .filter(|p| inside(p, std::slice::from_ref(f)))
                    .count();
                let words = if self.many.contains(f) {
                    format!(
                        "More than {} folders, so it is read every 10 minutes",
                        crate::build::thousands(self.most as u64)
                    )
                } else if n == 0 {
                    "No game files in it".into()
                } else if n == 1 {
                    "1 game file".into()
                } else {
                    format!("{n} game files")
                };
                FolderRow {
                    path: f.clone(),
                    words,
                }
            })
            .collect()
    }

    /// A build of each library game with its newest update or new DLC in the watched folders, dismissed ones too: the PC has
    /// them. Bring it up to date plans with these.
    pub fn records(&self) -> Vec<Pack> {
        groups(&self.files, &self.facts, &[], &HashSet::new())
            .into_iter()
            .filter_map(|g| g.record)
            .collect()
    }

    /// {title ID: the newest update in the watched folders} of the games the library can build it for.
    pub fn versions(&self) -> BTreeMap<String, u64> {
        groups(&self.files, &self.facts, &[], &HashSet::new())
            .into_iter()
            .filter(|g| g.record.is_some())
            .filter_map(|g| Some((g.app, g.number?)))
            .collect()
    }

    /// A change: the folders are read once things are calm.
    pub fn soon(&mut self) {
        if !self.folders.is_empty() {
            self.calm_at = Some(Instant::now() + CALM);
        }
    }

    /// Whether a read is due now: changes calmed down, files that were still growing, or the 10-minute read.
    pub fn due(&mut self) -> bool {
        let now = Instant::now();
        if self.changes.try_iter().count() > 0 {
            self.soon();
        }
        let mut due = false;
        for at in [&mut self.calm_at, &mut self.later_at] {
            if at.is_some_and(|t| t <= now) {
                *at = None;
                due = true;
            }
        }
        if let Some(t) = self.poll_at.filter(|t| *t <= now) {
            self.poll_at = Some(t + EVERY);
            due = true;
        }
        due
    }

    /// Starts a read on a thread. `skip`: the builder's own folders (where it saves, its data folder).
    pub fn read(&mut self, skip: Vec<String>, records: Vec<Pack>, packer: Packer, keys: String) {
        if self.reading {
            self.again = true;
            return;
        }
        self.reading = true;
        self.again = false;
        let (folders, cache, seen, probe, now) = (
            self.folders.clone(),
            self.files.clone(),
            self.seen.clone(),
            self.probe.clone(),
            (self.clock)(),
        );
        let tx = self.reads.0.clone();
        std::thread::spawn(move || {
            let read = |paths: &[String]| probe(paths, &keys);
            let _ = tx.send(look(
                &folders, &skip, &cache, &seen, now, &read, &records, &packer,
            ));
        });
    }

    /// Takes in a read that ended. True when one did; `again()` then says whether another one was asked for meanwhile.
    pub fn drain(&mut self, devices: &[DeviceGames]) -> bool {
        self.drain_with(|| devices.to_vec())
    }

    /// Like [`Self::drain`], but only calls `devices` when a finished scan is ready to process.
    pub fn drain_with(&mut self, devices: impl FnOnce() -> Vec<DeviceGames>) -> bool {
        let Ok(got) = self.reads.1.try_recv() else {
            return false;
        };
        let devices = devices();
        self.reading = false;
        let mut files: BTreeMap<String, WatchedFile> = got
            .files
            .into_iter()
            .filter(|(p, _)| inside(p, &self.folders))
            .collect(); // a folder removed meanwhile
        for (p, f) in files.iter_mut() {
            if let Some(was) = self.files.get(p)
                && dismissed(was)
                && was.size == f.size
                && was.mtime == f.mtime
            {
                f.extra.insert("dismissed".into(), true.into()); // Not now, while it read
            }
        }
        self.files = files;
        self.facts = got.facts;
        self.seen = got
            .seen
            .into_iter()
            .filter(|(p, _)| inside(p, &self.folders))
            .collect();
        self.dirs = got
            .dirs
            .into_iter()
            .filter(|(f, _)| self.folders.contains(f))
            .collect();
        let _ = self.save();
        self.follow();
        if got.waiting > 0 {
            self.later_at = Some(Instant::now() + Duration::from_secs_f64(STILL + 1.0));
        }
        self.show(&devices);
        true
    }

    /// Another read was asked for while one ran.
    pub fn again(&mut self) -> bool {
        std::mem::take(&mut self.again)
    }

    /// Change reports for every folder of a watched folder with up to `most` folders; the others every 10 minutes.
    fn follow(&mut self) {
        self.many = self
            .dirs
            .iter()
            .filter(|(_, d)| d.len().saturating_sub(1) > self.most)
            .map(|(f, _)| f.clone())
            .collect();
        let want: HashSet<String> = self
            .dirs
            .iter()
            .filter(|(f, _)| !self.many.contains(*f))
            .flat_map(|(_, d)| d.iter().cloned())
            .collect();
        if self.watcher.is_none() && !want.is_empty() {
            let tx = self.change_tx.clone();
            self.watcher = notify::recommended_watcher(move |_: notify::Result<notify::Event>| {
                let _ = tx.send(());
            })
            .ok();
        }
        if let Some(w) = self.watcher.as_mut() {
            use notify::Watcher;
            for gone in self.following.difference(&want) {
                let _ = w.unwatch(Path::new(gone));
            }
            let mut added: Vec<&String> = want.difference(&self.following).collect();
            added.sort();
            for new in added {
                let _ = w.watch(Path::new(new), notify::RecursiveMode::NonRecursive);
            }
        }
        self.following = want;
        if self.many.is_empty() {
            self.poll_at = None;
        } else if self.poll_at.is_none() {
            self.poll_at = Some(Instant::now() + EVERY);
        }
    }

    /// The 10-minute read runs.
    pub fn polling(&self) -> bool {
        self.poll_at.is_some()
    }

    /// The notice for the files as they are now.
    pub fn show(&mut self, devices: &[DeviceGames]) {
        let mut hidden = self.taken.clone();
        hidden.extend(
            self.files
                .iter()
                .filter(|(_, f)| dismissed(f))
                .map(|(p, _)| p.clone()),
        );
        self.groups = groups(&self.files, &self.facts, devices, &hidden);
        self.notice = offer(&self.groups, devices);
    }

    /// A folder is watched from now on; false when it is not a folder or watched already. Read it next.
    pub fn add_folder(&mut self, path: &str) -> bool {
        if path.is_empty()
            || !Path::new(path).is_dir()
            || self.folders.iter().any(|f| key(f) == key(path))
        {
            return false;
        }
        self.folders.push(path.into());
        let _ = self.save();
        true
    }

    pub fn remove_folder(&mut self, path: &str, devices: &[DeviceGames]) {
        if !self.folders.iter().any(|f| f == path) {
            return;
        }
        self.folders.retain(|f| f != path);
        let (folders, removed) = (self.folders.clone(), vec![path.to_string()]);
        let gone = |p: &str| !inside(p, &folders) && inside(p, &removed); // a folder inside another stays watched
        self.files.retain(|p, _| !gone(p));
        self.seen.retain(|p, _| !gone(p));
        self.dirs.remove(path);
        let _ = self.save();
        self.follow();
        self.show(devices);
    }

    /// Not now: these files are not offered again.
    pub fn dismiss(&mut self, devices: &[DeviceGames]) {
        for p in self.groups.iter().flat_map(|g| g.paths.clone()) {
            if let Some(f) = self.files.get_mut(&p) {
                f.extra.insert("dismissed".into(), true.into());
            }
        }
        let _ = self.save();
        self.show(devices);
    }

    /// Build, or Build and copy: the groups are taken and no longer offered. Returns them.
    pub fn take(&mut self, devices: &[DeviceGames]) -> Vec<Group> {
        let found = self.groups.clone();
        self.taken
            .extend(found.iter().flat_map(|g| g.paths.clone()));
        self.show(devices);
        found
    }

    /// Lets go of the folders (Windows keeps a watched folder open).
    pub fn close(&mut self) {
        self.watcher = None;
        self.following.clear();
    }
}
