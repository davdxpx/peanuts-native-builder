// Developed by @davdxpx
//! What the Build page, the Tasks list and the Library tab read, in the maps 1.2's Python gave the QML (builder_app.Backend,
//! build_queue.BuildQueue, library.Library). Plain JSON here; `window` turns it into QVariants.

use build::builder::Builder;
use build::library::Row;
use build::queue::Entry;
use serde_json::{Map, Value, json};
use std::path::Path;
use std::time::Instant;

/// A map, or `{}` when it has nothing: the QML tells "nothing" by a missing key (`problem.title !== undefined`).
fn map(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// `backend.game`: the chosen game, `{}` while there is none. `cover` is the picture's URL, its number new for each game read.
pub fn game(b: &Builder, cover_number: u64) -> Map<String, Value> {
    if b.state == "empty" {
        return Map::new();
    }
    let mut got = map(serde_json::to_value(&b.game).unwrap_or_default());
    let picture = b.game.picture_file.as_deref().unwrap_or_default();
    got.insert(
        "cover".into(),
        json!(if picture.is_empty() {
            String::new()
        } else {
            format!("image://cover/{cover_number}")
        }),
    );
    if !b.game.base_file.is_empty()
        && let Some(folder) = Path::new(&b.game.base_file).parent()
    {
        // where Add update or DLC opens
        got.insert("baseFolder".into(), json!(file_url(folder)));
    }
    got
}

/// A folder as the file URL a QML dialog takes.
pub fn file_url(path: &Path) -> String {
    let p = path.to_string_lossy().replace('\\', "/");
    if p.starts_with('/') {
        format!("file://{p}")
    } else {
        format!("file:///{p}")
    }
}

/// `backend.progress`: the build's or the check's, with the clock of the tool that runs.
pub fn progress(b: &Builder, now: Instant) -> Map<String, Value> {
    let p = &b.progress;
    let seconds = b
        .started
        .map(|s| now.duration_since(s).as_secs())
        .unwrap_or(0);
    let rows: Vec<Value> = p
        .rows
        .iter()
        .map(|r| json!({ "label": r.label, "state": r.state, "took": r.took }))
        .collect();
    map(json!({
        "step": p.step,
        "label": p.label,
        "rows": rows,
        "fraction": p.fraction,
        "counted": p.counted,
        "count": p.count,
        "overall": p.overall,
        "percent": p.percent,
        "stopping": p.stopping,
        "elapsed": format!("{}:{:02}", seconds / 60, seconds % 60),
    }))
}

/// `backend.problem`: `{}` while there is none.
pub fn problem(b: &Builder) -> Map<String, Value> {
    let p = &b.problem;
    if p.title.is_empty() {
        return Map::new();
    }
    let mut m = map(json!({ "title": p.title, "advice": p.advice }));
    if p.keys {
        m.insert("keys".into(), json!(true));
    }
    if p.stopped {
        m.insert("stopped".into(), json!(true));
    }
    m
}

/// `backend.result`: what the last build made.
pub fn result(b: &Builder) -> Map<String, Value> {
    let r = &b.result;
    if r.pack.is_empty() && !r.dry_run {
        return Map::new();
    }
    map(json!({
        "pack": r.pack, "game": r.game, "took": r.took, "dryRun": r.dry_run, "pushed": r.pushed, "ready": r.ready, "exported": r.exported,
    }))
}

/// `backend.more`: Add update or DLC (docs/specs/build-page.md).
pub fn more(b: &Builder) -> Map<String, Value> {
    let m = &b.more;
    let mut out = map(json!({ "checking": m.checking, "refused": m.refused }));
    if let Some(found) = &m.found {
        out.insert(
            "found".into(),
            serde_json::to_value(found).unwrap_or_default(),
        );
    }
    out
}

/// `backend.options`, as 1.2's OPTIONS.
pub fn options(b: &Builder) -> Map<String, Value> {
    map(serde_json::to_value(&b.options).unwrap_or_default())
}

/// A row of the Tasks list (build_queue.Entries' `entry`): the entry as queue.json keeps it, with its picture's URL and what the row
/// shows of its result.
pub fn entry(e: &Entry) -> Value {
    let mut m = map(serde_json::to_value(e).unwrap_or_default());
    m.insert(
        "cover".into(),
        json!(if e.picture.is_empty() {
            String::new()
        } else {
            format!("image://cover/q{}", e.id)
        }),
    );
    m.insert(
        "result".into(),
        json!({ "dryRun": e.result.dry_run, "ready": e.result.ready, "pushed": e.result.pushed }),
    );
    Value::Object(m)
}

/// `upNext.summaryCard`: how the last run went, `{}` while there is none.
pub fn summary(b: &Builder) -> Map<String, Value> {
    let Some(s) = &b.queue.summary else {
        return Map::new();
    };
    let games: Vec<Value> = s
        .games
        .iter()
        .map(|(id, name, state)| json!({ "id": id, "name": name, "state": state }))
        .collect();
    map(json!({ "words": s.words, "bad": s.bad, "games": games }))
}

/// A pack of `library.packs`; `cover` from the library's kept covers.
pub fn pack(r: &Row, cover_number: u64) -> Value {
    json!({
        "id": r.id, "app": r.app, "name": r.name, "version": r.version, "dlc": r.dlc, "finished": r.finished, "when": r.when,
        "took": r.took, "state": r.state, "why": r.why, "kit": r.kit, "pack": r.pack, "game": r.game, "builder": r.builder, "peanuts": base::shown(&r.peanuts),
        "before": r.before, "size": r.size, "gameSize": r.game_size,
        "cover": if r.cover.is_empty() { String::new() } else { format!("image://shelf/{}/{cover_number}", r.app) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_file_urls_the_dialogs_take() {
        assert_eq!(
            file_url(Path::new(r"D:\Games\Mario")),
            "file:///D:/Games/Mario"
        );
        assert_eq!(
            file_url(Path::new("/home/me/games")),
            "file:///home/me/games"
        );
    }

    #[test]
    fn nothing_is_an_empty_map_as_in_1_2() {
        let b = build::builder::Builder::new(build::builder::Setup {
            packer: Default::default(),
            importer: None,
            tools: None,
            data: std::env::temp_dir().join("pnb-app-pages-test"),
            covers: std::env::temp_dir().join("pnb-app-pages-test-covers"),
            keys: String::new(),
            output: String::new(),
            jobs: String::new(),
            builder_version: String::new(),
            peanuts: String::new(),
        });
        assert!(game(&b, 1).is_empty(), "no game: {{}}");
        assert!(problem(&b).is_empty() && result(&b).is_empty() && summary(&b).is_empty());
        assert_eq!(options(&b).get("anyVersion"), Some(&json!(false)));
        assert_eq!(more(&b).get("found"), None);
        assert_eq!(
            progress(&b, Instant::now()).get("elapsed"),
            Some(&json!("0:00"))
        );
    }
}
