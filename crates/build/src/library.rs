// Developed by @davdxpx
//! The library (docs/specs/library.md): every pack the builder made, whether it is still up to date, and removing it.
//! Copying a pack to a device and moving games to the PC are devices' work.

use serde_json::{Map, Number, Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::game::{Kit, Packer, Tables, clean_game_folder_name, is_picture, tag_number};
use crate::path_name;

pub use base::Pack;

/// A text field of a record ("" when it is not there or not text).
pub fn text<'a>(record: &'a Pack, key: &str) -> &'a str {
    match key {
        "id" => &record.id,
        "pack" => &record.pack,
        _ => record
            .extra
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default(),
    }
}

/// The files a record was built from.
pub fn inputs(record: &Pack) -> Vec<String> {
    record
        .extra
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

fn files_under(folder: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, out);
        } else if p.is_file() {
            out.push(p);
        }
    }
}

/// One hash of every file of the game's profile (`games/<app>/`, or `dm/games/<app>/` before the B layout); "" without a profile.
pub fn profile_hash(repo: &Path, app: &str) -> String {
    let folder = base::upstream_games(repo).join(app);
    if app.is_empty() || !folder.is_dir() {
        return String::new();
    }
    let mut files = Vec::new();
    files_under(&folder, &mut files);
    let mut rel: Vec<(String, PathBuf)> = files
        .into_iter()
        .filter_map(|f| {
            let r = f
                .strip_prefix(&folder)
                .ok()?
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            Some((r, f))
        })
        .collect();
    rel.sort_by(|a, b| a.1.cmp(&b.1));
    let mut h = Sha256::new();
    for (r, f) in rel {
        h.update(r.as_bytes());
        h.update(b"\0");
        h.update(std::fs::read(&f).unwrap_or_default());
        h.update(b"\0");
    }
    format!("{:x}", h.finalize())
}

fn absolute(p: &str) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.into())
}

/// Two names of one folder (case and separators do not matter on Windows).
pub fn same_folder(a: &str, b: &str) -> bool {
    !a.is_empty()
        && !b.is_empty()
        && crate::game::same_file(&absolute(a).to_string_lossy())
            == crate::game::same_file(&absolute(b).to_string_lossy())
}

/// What a finished build says about the pack it made (`packBuilt` in 1.2, docs/specs/README.md).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    pub app: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub dlc: u64,
    pub inputs: Vec<String>,
    pub pack: String,
    pub game: String,
    pub options: Value,
    pub took: u64,
    pub finished: String,
    pub builder: String,
    pub peanuts: String,
    pub kit: Option<Kit>,
}

/// Writes the kit a pack was built with into the pack, as the app does for its own builds (`pnk.tsv`, PnkStore.recordBuilt). The row
/// `made` says a PC built it, so the app does not ask for another build on a device that has no kit for the game.
pub fn record_kit(pack: &Path, identity: &str) -> std::io::Result<()> {
    let file = pack.join("pnk.tsv");
    if !identity.is_empty() {
        return std::fs::write(file, format!("kit\t{identity}\nmade\tpc\n"));
    }
    match std::fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn new_record_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let a = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(a);
    format!("{a:016x}{:016x}", h.finish())
}

/// A record from a finished build, with what the library needs to judge it later.
pub fn record_from(b: &Built, repo: &Path) -> Pack {
    let extra = json!({
        "app": b.app, "name": b.name, "version": b.version, "kind": b.kind, "inputs": b.inputs, "game": b.game,
        "options": b.options, "took": b.took, "finished": b.finished, "builder": b.builder, "peanuts": b.peanuts, "dlc": b.dlc, "kit": b.kit,
        "profile": profile_hash(repo, &b.app), "size": null, "stamp": null, "game_size": null, "game_stamp": null,
    });
    Pack {
        id: new_record_id(),
        pack: b.pack.clone(),
        extra: extra.as_object().cloned().unwrap_or_default(),
    }
}

/// The same game (app, version and DLC) into the same pack folder replaces its record; a different folder is a second one.
/// Newest first.
pub fn add(packs: Vec<Pack>, record: Pack) -> Vec<Pack> {
    let key = |p: &Pack| {
        (
            text(p, "app").to_string(),
            p.extra.get("version").cloned(),
            p.extra.get("dlc").and_then(Value::as_u64).unwrap_or(0),
        )
    };
    let mine = key(&record);
    let mut out = vec![record.clone()];
    out.extend(
        packs
            .into_iter()
            .filter(|p| !(key(p) == mine && same_folder(&p.pack, &record.pack))),
    );
    out
}

/// The build kit a pack was built with; None for one built before 1.4.8 or without kits.
pub fn kit(record: &Pack) -> Option<Kit> {
    serde_json::from_value(record.extra.get("kit")?.clone()).ok()?
}

/// (state, why): ready, kit (a newer build kit is there), old (out of date) or missing.
pub fn judge(record: &Pack, packer: &Packer, peanuts: &str) -> (String, String) {
    if !Path::new(&record.pack).is_dir() {
        return (
            "missing".into(),
            "The pack folder is gone. It was moved or deleted outside the builder.".into(),
        );
    }
    let app = text(record, "app");
    // with kits the packer's own games folder holds the kit of the last build, or none after a new packer: only the kit tells
    if packer.tables == Tables::Packer
        && let Some(Value::String(profile)) = record.extra.get("profile")
        && !app.is_empty()
        && profile_hash(&packer.repo, app) != *profile
    {
        return ("old".into(), "New profile since you built it".into());
    }
    let built_for = text(record, "peanuts");
    if !built_for.is_empty() && !peanuts.is_empty() && built_for != peanuts {
        return (
            "old".into(),
            format!("Built for Peanuts Native {}", base::shown(built_for)),
        );
    }
    if let (Some(had), Some(now)) = (kit(record), packer.next_kit(app))
        && !had.sha256.eq_ignore_ascii_case(&now.sha256)
    {
        return (
            "kit".into(),
            format!(
                "Kit {} is there, this pack has {}",
                now.version, had.version
            ),
        );
    }
    ("ready".into(), String::new())
}

/// Every file's size under a folder.
pub fn folder_size(folder: &Path) -> u64 {
    let mut files = Vec::new();
    files_under(folder, &mut files);
    files
        .iter()
        .filter_map(|f| std::fs::metadata(f).ok())
        .map(|m| m.len())
        .sum()
}

fn mtime(path: &Path) -> Option<f64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64())
}

/// The game file's size on disk (plus its icon `.png` beside it when it is a file), or the game folder's size.
/// Returns `(size, stamp)`; `(None, None)` when the path is empty or missing.
fn game_size(
    game: &Path,
    prev_size: Option<u64>,
    prev_stamp: Option<f64>,
) -> (Option<u64>, Option<f64>) {
    if game.as_os_str().is_empty() || !game.exists() {
        return (None, None);
    }
    if game.is_file() {
        let Ok(meta) = std::fs::metadata(game) else {
            return (None, None);
        };
        let mut total = meta.len();
        let mut stamp = mtime(game);
        let icon = game.with_extension("png");
        if icon != game && icon.is_file() {
            if let Ok(imeta) = std::fs::metadata(&icon) {
                total += imeta.len();
            }
            if let Some(it) = mtime(&icon) {
                stamp = Some(stamp.unwrap_or(0.0) + it);
            }
        }
        if stamp.is_some() && stamp == prev_stamp && prev_size.is_some() {
            return (prev_size, prev_stamp);
        }
        return (Some(total), stamp);
    }
    if game.is_dir() {
        let stamp = mtime(game);
        if stamp.is_some() && stamp == prev_stamp && prev_size.is_some() {
            return (prev_size, prev_stamp);
        }
        return (Some(folder_size(game)), stamp);
    }
    (None, None)
}

fn number_value(stamp: Option<f64>) -> Value {
    stamp
        .and_then(Number::from_f64)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// The record with its size on disk (pack folder and game file kept apart); kept until each changes.
/// shortcut: a folder's own time only moves when a file right in it changes, a deeper change keeps the old size until the next build
pub fn measure(record: &Pack) -> Pack {
    let mut r = record.clone();
    if let Some(stamp) = mtime(Path::new(&record.pack)) {
        let same = record.extra.get("stamp").and_then(Value::as_f64) == Some(stamp);
        if !same || record.extra.get("size").is_none_or(Value::is_null) {
            r.extra
                .insert("size".into(), folder_size(Path::new(&record.pack)).into());
            r.extra.insert("stamp".into(), number_value(Some(stamp)));
        }
    }
    let prev_gsize = record.extra.get("game_size").and_then(Value::as_u64);
    let prev_gstamp = record.extra.get("game_stamp").and_then(Value::as_f64);
    let (gsize, gstamp) = game_size(Path::new(text(record, "game")), prev_gsize, prev_gstamp);
    r.extra.insert(
        "game_size".into(),
        gsize.map(Value::from).unwrap_or(Value::Null),
    );
    r.extra.insert("game_stamp".into(), number_value(gstamp));
    r
}

/// The files a record was built from that are gone.
pub fn gone_inputs(record: &Pack) -> Vec<String> {
    inputs(record)
        .into_iter()
        .filter(|p| !Path::new(p).exists())
        .collect()
}

/// Deletes the pack folder only; never a game file or a folder the pack was built from.
pub fn delete_pack(record: &Pack) -> Result<(), String> {
    let pack = Path::new(&record.pack);
    let abs_pack = crate::game::same_file(&absolute(&record.pack).to_string_lossy());
    let pack_prefix = format!(
        "{}{}",
        abs_pack.trim_end_matches(['/', '\\']),
        std::path::MAIN_SEPARATOR
    );
    let mut own = vec![text(record, "game").to_string()];
    own.extend(inputs(record));
    for p in own.iter().filter(|p| !p.is_empty()) {
        let abs_p = crate::game::same_file(&absolute(p).to_string_lossy());
        if same_folder(p, &record.pack) || abs_p.starts_with(&pack_prefix) {
            return Err(
                "The pack folder holds the game files it was built from, it is not deleted".into(),
            );
        }
    }
    if !pack.join("pack.tsv").is_file() && path_name(pack) != "android-pack" {
        return Err(format!(
            "{} does not look like a pack, it is not deleted",
            pack.display()
        ));
    }
    std::fs::remove_dir_all(pack).map_err(|e| e.to_string())
}

/// Packs built before the library: <title ID>-work/android-pack folders in the save folder that can be named.
pub fn find_old_packs(output: &str, packer: &Packer) -> Vec<Pack> {
    let out = Path::new(output);
    if output.is_empty() || !out.is_dir() {
        return Vec::new();
    }
    let names: HashMap<String, String> = packer
        .list_games()
        .into_iter()
        .map(|g| (g.app, g.name))
        .collect();
    let mut works: Vec<PathBuf> = std::fs::read_dir(out)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| path_name(p).ends_with("-work") && p.join("android-pack").is_dir())
        .collect();
    works.sort();
    let mut found = Vec::new();
    for work in works {
        let pack = work.join("android-pack");
        let dir = path_name(&work);
        let app = dir[..dir.len() - "-work".len()].to_uppercase();
        let tag = format!("[{app}]");
        let mut nups: Vec<PathBuf> = std::fs::read_dir(out)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let n = path_name(p);
                n.to_lowercase().ends_with(".nup") && n.contains(&tag)
            })
            .collect();
        nups.sort();
        let name = names
            .get(&app)
            .cloned()
            .or_else(|| nups.first().map(|n| clean_game_folder_name(n)))
            .unwrap_or_default();
        let hex = app.len() == 16 && app.bytes().all(|b| b.is_ascii_hexdigit());
        if !hex || name.is_empty() {
            continue;
        }
        let nup = nups.first().map(|n| n.to_string_lossy().into_owned());
        let number = nups.first().and_then(|n| tag_number(&crate::path_stem(n)));
        let version = number
            .map(|n| {
                packer
                    .builds(&app)
                    .get(&n)
                    .cloned()
                    .unwrap_or_else(|| format!("v{n}"))
            })
            .unwrap_or_default();
        let finished = std::fs::metadata(&pack)
            .and_then(|m| m.modified())
            .map(|t| {
                chrono::DateTime::<chrono::Local>::from(t)
                    .format("%Y-%m-%dT%H:%M:%S")
                    .to_string()
            })
            .unwrap_or_default();
        let extra = json!({
            "app": app, "name": name, "kind": if nup.is_some() { "nup" } else { "" }, "version": version, "dlc": 0,
            "inputs": nup.iter().collect::<Vec<_>>(), "game": nup.clone().unwrap_or_default(), "options": {}, "took": null,
            "finished": finished, "builder": "", "peanuts": "", "profile": null, "size": null, "stamp": null, "game_size": null, "game_stamp": null, "before": true,
        });
        found.push(Pack {
            id: new_record_id(),
            pack: pack.to_string_lossy().into_owned(),
            extra: extra.as_object().cloned().unwrap_or_default(),
        });
    }
    found
}

/// The game's picture into covers/<app>.png (the Build page's covers live in a temporary folder that goes away).
pub fn save_cover(covers: &Path, app: &str, candidates: &[PathBuf]) {
    for c in candidates {
        if !app.is_empty() && c.is_file() && is_picture(c) {
            if std::fs::create_dir_all(covers).is_ok() {
                let _ = std::fs::copy(c, covers.join(format!("{app}.png")));
            }
            return;
        }
    }
}

/// "4 Dec 2026, 10:00" from a record's finished time.
pub fn when(finished: &str) -> String {
    chrono::NaiveDateTime::parse_from_str(finished, "%Y-%m-%dT%H:%M:%S")
        .map(|t| {
            t.format("%d %b %Y, %H:%M")
                .to_string()
                .trim_start_matches('0')
                .to_string()
        })
        .unwrap_or_default()
}

/// "2026-12-22" (or a longer time) as "22 Dec 2026"; anything else as it is.
pub fn day(date: &str) -> String {
    let part = date.get(..10).unwrap_or(date);
    chrono::NaiveDate::parse_from_str(part, "%Y-%m-%d")
        .map_or_else(|_| part.to_string(), |d| d.format("%-d %b %Y").to_string())
}

/// A time in ms since 1970 as "24 Dec 2026, 13:20" on this PC's clock.
pub fn clock(ms: u64) -> String {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms);
    chrono::DateTime::<chrono::Local>::from(t)
        .format("%-d %b %Y, %H:%M")
        .to_string()
}

/// 75 s as "1 min 15 s".
pub fn took_words(seconds: &Value) -> String {
    let Some(s) = seconds.as_f64() else {
        return String::new();
    };
    let s = s as u64;
    if s >= 60 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

pub fn size_words(n: u64) -> String {
    if n >= 107374182 {
        format!("{:.1} GB", n as f64 / 1073741824.0)
    } else {
        format!("{} MB", ((n as f64 / 1048576.0).round() as u64).max(1))
    }
}

/// One pack as the Library tab shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub id: String,
    pub app: String,
    pub name: String,
    pub version: String,
    pub dlc: u64,
    pub finished: String,
    pub when: String,
    pub took: String,
    /// ready, kit, old or missing.
    pub state: String,
    pub why: String,
    pub pack: String,
    pub game: String,
    pub builder: String,
    pub peanuts: String,
    pub before: bool,
    /// The version of its build kit, or "".
    pub kit: String,
    pub size: String,
    pub game_size: String,
    /// The kept cover (covers/<app>.png), or "".
    pub cover: String,
}

/// Sizes and states worked out on a thread, for [`Library::apply`].
pub struct Refresh {
    measured: Vec<Pack>,
    states: HashMap<String, (String, String)>,
}

/// The library's records and what is known of each.
pub struct Library {
    pub records: Vec<Pack>,
    states: HashMap<String, (String, String)>,
    path: PathBuf,
    covers: PathBuf,
}

impl Library {
    /// library.json in `data`; on the first start, the packs built before the library, once.
    pub fn open(data: &Path, output: &str, packer: &Packer) -> Self {
        let path = data.join("library.json");
        let (lib, existed) = base::Library::load(&path);
        let mut me = Self {
            records: lib.packs,
            states: HashMap::new(),
            path,
            covers: data.join("covers"),
        };
        if !existed {
            me.records = find_old_packs(output, packer);
            let _ = me.save();
        }
        me
    }

    pub fn covers(&self) -> &Path {
        &self.covers
    }

    pub fn save(&self) -> Result<(), String> {
        base::Library {
            packs: self.records.clone(),
            extra: Map::new(),
        }
        .save(&self.path)
        .map_err(|e| format!("The library could not be saved: {e}"))
    }

    pub fn record(&self, id: &str) -> Option<&Pack> {
        self.records.iter().find(|r| r.id == id)
    }

    pub fn rows(&self) -> Vec<Row> {
        self.records
            .iter()
            .map(|r| {
                let (state, why) = self.states.get(&r.id).cloned().unwrap_or_else(|| {
                    if Path::new(&r.pack).is_dir() {
                        ("ready".into(), String::new())
                    } else {
                        ("missing".into(), String::new())
                    }
                });
                let app = text(r, "app").to_string();
                let cover = self.covers.join(format!("{app}.png"));
                let name = if text(r, "name").is_empty() {
                    app.clone()
                } else {
                    text(r, "name").into()
                };
                Row {
                    id: r.id.clone(),
                    name,
                    version: text(r, "version").into(),
                    dlc: r.extra.get("dlc").and_then(Value::as_u64).unwrap_or(0),
                    finished: text(r, "finished").into(),
                    when: when(text(r, "finished")),
                    took: took_words(r.extra.get("took").unwrap_or(&Value::Null)),
                    state,
                    why,
                    pack: r.pack.clone(),
                    game: text(r, "game").into(),
                    builder: text(r, "builder").into(),
                    peanuts: text(r, "peanuts").into(),
                    kit: kit(r).map(|k| k.version).unwrap_or_default(),
                    before: r
                        .extra
                        .get("before")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    size: r
                        .extra
                        .get("size")
                        .and_then(Value::as_u64)
                        .map(size_words)
                        .unwrap_or_default(),
                    game_size: r
                        .extra
                        .get("game_size")
                        .and_then(Value::as_u64)
                        .map(size_words)
                        .unwrap_or_default(),
                    cover: if !app.is_empty() && cover.is_file() {
                        cover.to_string_lossy().into_owned()
                    } else {
                        String::new()
                    },
                    app,
                }
            })
            .collect()
    }

    /// A finished build becomes a record (and its cover is kept). `covers`: the Build page's own cover of the game.
    pub fn add(
        &mut self,
        built: &Built,
        repo: &Path,
        cover: Option<PathBuf>,
    ) -> Result<(), String> {
        let record = record_from(built, repo);
        let mut candidates: Vec<PathBuf> = cover.into_iter().collect();
        candidates.push(Path::new(&built.game).with_extension("png"));
        save_cover(&self.covers, &built.app, &candidates);
        self.states
            .insert(record.id.clone(), ("ready".into(), String::new()));
        self.records = add(std::mem::take(&mut self.records), record);
        self.save()
    }

    /// Out of date, missing, and sizes, for records as they are now (on a thread).
    pub fn measured(records: &[Pack], packer: &Packer, peanuts: &str) -> Refresh {
        let measured: Vec<Pack> = records.iter().map(measure).collect();
        let states = measured
            .iter()
            .map(|r| (r.id.clone(), judge(r, packer, peanuts)))
            .collect();
        Refresh { measured, states }
    }

    /// Takes in what [`Library::measured`] found; records added or removed meanwhile stay as they are.
    pub fn apply(&mut self, got: Refresh) {
        let mut changed = false;
        for m in got.measured {
            if let Some(r) = self.records.iter_mut().find(|r| r.id == m.id) {
                for k in ["size", "stamp", "game_size", "game_stamp"] {
                    if r.extra.get(k) != m.extra.get(k) {
                        r.extra
                            .insert(k.into(), m.extra.get(k).cloned().unwrap_or(Value::Null));
                        changed = true;
                    }
                }
            }
        }
        self.states.extend(got.states);
        if changed {
            let _ = self.save();
        }
    }

    /// When the tab opens and after the game tables change.
    pub fn refresh(&mut self, packer: &Packer, peanuts: &str) {
        let got = Self::measured(&self.records, packer, peanuts);
        self.apply(got);
    }

    /// Build again: the files it was built from, or the ones that are gone (Err).
    pub fn build_again(&self, id: &str) -> Result<Vec<String>, Vec<String>> {
        let record = self.record(id).ok_or_else(Vec::new)?;
        let ins = inputs(record);
        if ins.is_empty() {
            return Err(vec!["Original game files are not recorded".into()]);
        }
        let gone = gone_inputs(record);
        if gone.is_empty() { Ok(ins) } else { Err(gone) }
    }

    /// Removes a record; with `delete`, its pack folder too (only the pack).
    pub fn remove(&mut self, id: &str, delete: bool) -> Result<(), String> {
        let record = self.record(id).ok_or("No such pack")?.clone();
        if delete {
            delete_pack(&record).map_err(|e| format!("The pack was not deleted. {e}"))?;
        }
        self.records.retain(|r| r.id != id);
        self.save()
    }
}
