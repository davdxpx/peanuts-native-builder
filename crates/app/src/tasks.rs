// Developed by @davdxpx
//! The device rows of the Tasks list and Bring it up to date, as 1.2's build_queue.py runs them: `step` starts the device tasks that
//! may start now (build's `DeviceTasks`), each runs on a thread, and the window takes in their ends (`take_ends`). The plan sheet's
//! plan is made from the hub's findings and the library's records, judged as a plan needs them.

use build::queue::{DeviceTasks, Entry};
use devices::Adb;
use devices::tasks::{self, Ending, PlanDevice, Ran};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Seconds on a clock that only goes forward, for the rows' `retry` (1.2's time.monotonic()).
pub fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// What the task threads and the window share.
#[derive(Default)]
pub struct Shared {
    /// {serial: the connection to use} of every device that can take tasks now.
    pub links: Mutex<HashMap<String, String>>,
    /// Tasks that ended, for the window to take in.
    pub ends: Mutex<Vec<(String, devices::Result<Ran>)>>,
    /// {id: (fraction, words)} of the tasks that run.
    pub progress: Mutex<HashMap<String, (f64, String)>>,
    pub stops: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

/// build's `DeviceTasks`: copy, clean, move, scan and saves rows, run by devices.
pub struct DeviceWork {
    pub adb: Adb,
    pub data: PathBuf,
    /// Where Move to the PC puts the files.
    pub folder: Arc<Mutex<PathBuf>>,
    pub shared: Arc<Shared>,
}

pub fn to_task(e: &Entry) -> Option<base::Task> {
    let mut extra = e.extra.clone();
    if !e.reason.is_empty() {
        extra.insert("reason".into(), Value::String(e.reason.clone()));
    } else {
        extra.entry("reason").or_insert_with(|| json!(""));
    }
    if !e.note.is_empty() {
        extra.insert("note".into(), Value::String(e.note.clone()));
    } else {
        extra.entry("note").or_insert_with(|| json!(""));
    }
    if !e.picture.is_empty() {
        extra.insert("picture".into(), Value::String(e.picture.clone()));
    } else {
        extra.entry("picture").or_insert_with(|| json!(""));
    }
    extra.insert("name".into(), Value::String(e.name.clone()));
    extra.insert("version".into(), Value::String(e.version.clone()));
    extra.insert("state".into(), Value::String(e.state.clone()));
    if let Some(inputs) = &e.inputs {
        extra.insert(
            "inputs".into(),
            Value::Array(inputs.iter().cloned().map(Value::String).collect()),
        );
    }
    if let Some(options) = &e.options
        && let Ok(v) = serde_json::to_value(options)
    {
        extra.insert("options".into(), v);
    }
    if let Some(game) = &e.game
        && let Ok(v) = serde_json::to_value(game)
    {
        extra.insert("game".into(), v);
    }
    // queue.json keeps no result; a copy that waits for this build asks it for the pack
    if !e.result.pack.is_empty() {
        let mut packs = Map::new();
        for (of, p) in &e.result.packs {
            if !of.is_empty() {
                packs.insert(of.clone(), Value::String(p.clone()));
            }
        }
        let mut res = Map::new();
        res.insert("pack".into(), Value::String(e.result.pack.clone()));
        res.insert("packs".into(), Value::Object(packs));
        res.insert("game".into(), Value::String(e.result.game.clone()));
        extra.insert("result".into(), Value::Object(res));
    }
    Some(base::Task {
        id: e.id.clone(),
        kind: e.kind.clone(),
        extra,
    })
}

fn set(e: &mut Entry, key: &str, value: Value) {
    e.extra.insert(key.into(), value);
}

impl DeviceTasks for DeviceWork {
    fn step(&mut self, entries: &mut [Entry], run: &mut Vec<String>) -> bool {
        let links = self
            .shared
            .links
            .lock()
            .map(|l| l.clone())
            .unwrap_or_default();
        let rows: Vec<base::Task> = entries.iter().filter_map(to_task).collect();
        let connected: HashSet<String> = links.keys().cloned().collect();
        let (start, waits, ends) = tasks::next_steps(&rows, &connected, now());
        for (id, ending) in &ends {
            let Some(e) = entries.iter_mut().find(|e| &e.id == id) else {
                continue;
            };
            match ending {
                // a copy takes its finished build's pack before it starts
                Ending::Takes { pack, nup } => {
                    set(e, "pack", json!(pack));
                    set(e, "nup", json!(nup));
                    set(e, "after", json!([]));
                }
                Ending::End(state, reason) => {
                    run.push(id.clone());
                    e.state = state.clone();
                    e.reason = reason.clone();
                }
            }
        }
        for (id, reason) in &waits {
            if let Some(e) = entries.iter_mut().find(|e| &e.id == id)
                && &e.reason != reason
            {
                e.reason = reason.clone();
            }
        }
        for id in &start {
            let Some(e) = entries.iter_mut().find(|e| &e.id == id) else {
                continue;
            };
            let serial = e
                .extra
                .get("serial")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let Some(transport) = links.get(&serial).cloned() else {
                continue;
            };
            run.push(id.clone());
            e.state = "running".into();
            e.reason.clear();
            set(e, "progress", json!({}));
            let Some(task) = to_task(e) else { continue };
            let stop = Arc::new(AtomicBool::new(false));
            if let Ok(mut stops) = self.shared.stops.lock() {
                stops.insert(id.clone(), stop.clone());
            }
            let (adb, data, folder, shared, id) = (
                self.adb.clone(),
                self.data.clone(),
                self.folder
                    .lock()
                    .map(|f| f.clone())
                    .unwrap_or_else(|e| e.into_inner().clone()),
                self.shared.clone(),
                id.clone(),
            );
            std::thread::spawn(move || {
                let progress_id = id.clone();
                let shown = shared.clone();
                let mut on = move |p: &devices::transfers::Progress| {
                    let fraction = if p.total > 0 {
                        p.done as f64 / p.total as f64
                    } else {
                        0.0
                    };
                    if let Ok(mut all) = shown.progress.lock() {
                        all.insert(
                            progress_id.clone(),
                            (fraction, devices::transfers::speed_words(p)),
                        );
                    }
                };
                let stopped = || stop.load(Ordering::SeqCst);
                let got = tasks::run(
                    &adb,
                    &data,
                    &task,
                    &transport,
                    Some(&mut on),
                    Some(&stopped),
                    &folder,
                );
                if let Ok(mut ends) = shared.ends.lock() {
                    ends.push((id, got));
                }
            });
        }
        !ends.is_empty() || !start.is_empty()
    }

    fn stop_all(&mut self) {
        if let Ok(stops) = self.shared.stops.lock() {
            for stop in stops.values() {
                stop.store(true, Ordering::SeqCst);
            }
        }
    }

    /// The window closes: the device tasks that run wait again for the next start.
    fn closing(&mut self, entries: &mut [Entry]) {
        self.stop_all();
        for e in entries
            .iter_mut()
            .filter(|e| !e.is_build() && e.state == "running")
        {
            e.state = "waiting".into();
            e.reason.clear();
        }
    }
}

/// Takes in the device tasks that ended (build_queue's `then`). Returns the scans that ended, whose devices are read again.
pub fn take_ends(
    shared: &Shared,
    entries: &mut [Entry],
    run: &mut Vec<String>,
) -> (bool, Vec<String>) {
    let ends = shared
        .ends
        .lock()
        .map(|mut e| std::mem::take(&mut *e))
        .unwrap_or_default();
    let links = shared.links.lock().map(|l| l.clone()).unwrap_or_default();
    let mut rescans = Vec::new();
    for (id, got) in &ends {
        if let Ok(mut stops) = shared.stops.lock() {
            stops.remove(id);
        }
        let Some(i) = entries.iter().position(|e| &e.id == id) else {
            continue;
        };
        let (kind, serial, device) = {
            let e = &entries[i];
            let s = |k: &str| {
                e.extra
                    .get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            (e.kind.clone(), s("serial"), s("device"))
        };
        let e = &mut entries[i];
        set(e, "progress", json!({}));
        match got {
            Err(err) if err.game_running() => {
                e.state = "waiting".into();
                e.reason = "Waits until the game is closed".into();
                set(e, "retry", json!(now() + tasks::RECHECK));
                run.retain(|r| r != id);
            }
            Err(err)
                if !matches!(
                    err,
                    devices::Error::Transfer(_)
                        | devices::Error::NoRoom { .. }
                        | devices::Error::LowBattery(_)
                ) && !links.contains_key(&serial) =>
            {
                // unplugged halfway
                e.state = "waiting".into();
                e.reason = format!(
                    "Waits for the {}",
                    if device.is_empty() { "device" } else { &device }
                );
                run.retain(|r| r != id);
            }
            Err(err) => {
                let (state, reason) = tasks::ended(err, &kind);
                e.state = state;
                e.reason = reason;
            }
            Ok(ran) => {
                e.state = ran.state.clone();
                e.note = ran.note.clone();
                e.reason = if ran.state == "failed" {
                    ran.note.clone()
                } else {
                    String::new()
                };
                if ran.state == "copied" {
                    // its Tell the app has something to say, even once this row is cleared
                    for scan in entries
                        .iter_mut()
                        .filter(|x| x.kind == "scan" && list(&x.extra, "after").contains(id))
                    {
                        set(scan, "new", json!(true));
                    }
                }
                if kind == "scan" {
                    rescans.push(serial.clone());
                }
            }
        }
    }
    (!ends.is_empty(), rescans)
}

/// The progress of the tasks that run, on their rows.
pub fn show_progress(shared: &Shared, entries: &mut [Entry]) -> bool {
    let all = shared
        .progress
        .lock()
        .map(|mut p| std::mem::take(&mut *p))
        .unwrap_or_default();
    for (id, (fraction, words)) in &all {
        if let Some(e) = entries
            .iter_mut()
            .find(|e| &e.id == id && e.state == "running")
        {
            set(
                e,
                "progress",
                json!({ "fraction": fraction, "words": words }),
            );
        }
    }
    !all.is_empty()
}

fn list(m: &Map<String, Value>, key: &str) -> Vec<String> {
    m.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// A device of a plan, from the hub's record and findings (build_queue._make_plan). None while the PC knows nothing of it.
pub fn plan_device(
    data: &Path,
    serial: &str,
    record: &Map<String, Value>,
    findings: Option<&Map<String, Value>>,
    connected: bool,
) -> Option<PlanDevice> {
    let findings = findings?;
    let s = |k: &str| {
        record
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let speed = devices::transfers::read_records(data, serial)
        .speed()
        .map(|s| s as f64);
    let arr = |k: &str| {
        findings
            .get(k)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    Some(PlanDevice {
        serial: serial.into(),
        name: Some(s("name"))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| serial.into()),
        picture: devices::devices::picture(&format!("{} {}", s("maker"), s("model"))).into(),
        package: s("app"),
        free: devices::devices::game_storage_free(record),
        speed,
        connected,
        games: arr("games"),
        leftovers: arr("leftovers"),
        keep: 0,
    })
}

/// The library's records judged as a plan needs them (build_queue.judged): the number of their version, their state, whether their
/// files are still there and the size a copy sends. A game's newest update in a watched folder is built in place of its pack.
pub fn judged(
    library: &[base::Pack],
    watched: &[base::Pack],
    packer: &build::game::Packer,
    peanuts: &str,
) -> Vec<Map<String, Value>> {
    let watched_apps: HashSet<String> = watched
        .iter()
        .map(|w| build::library::text(w, "app").to_uppercase())
        .collect();
    let mut numbers: HashMap<String, HashMap<String, u64>> = HashMap::new();
    library
        .iter()
        .filter(|r| !watched_apps.contains(&build::library::text(r, "app").to_uppercase()))
        .chain(watched.iter())
        .map(|r| {
            let app = build::library::text(r, "app").to_uppercase();
            let by_label = numbers.entry(app.clone()).or_insert_with(|| {
                packer
                    .builds(&app)
                    .into_iter()
                    .map(|(n, v)| (v, n))
                    .collect()
            });
            let label = build::library::text(r, "version").to_string();
            let number = by_label
                .get(&label)
                .copied()
                .or_else(|| label.strip_prefix('v').and_then(|n| n.parse().ok()));
            let is_watched = r
                .extra
                .get("watched")
                .is_some_and(|v| v.as_bool() == Some(true) || v.is_object() || v.is_string());
            let state = if is_watched {
                "old".to_string()
            } else {
                match build::library::judge(r, packer, peanuts).0.as_str() {
                    "kit" => "old".into(), // a plan builds it again, as for a new app
                    state => state.to_string(),
                }
            };
            let inputs_ok =
                !build::library::inputs(r).is_empty() && build::library::gone_inputs(r).is_empty();
            let mut m = serde_json::to_value(r)
                .ok()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            m.insert("number".into(), number.map_or(Value::Null, Value::from));
            m.insert("inputsOk".into(), json!(inputs_ok));
            let size = if state != "missing" {
                tasks::size_of(&m)
            } else {
                0
            };
            m.insert("state".into(), json!(state));
            m.insert("copySize".into(), json!(size));
            m
        })
        .collect()
}

/// What a build's row needs of the library's record it builds again: its files, game and options, without a copy after it.
fn build_fields(
    m: &mut Map<String, Value>,
    r: &Map<String, Value>,
    options: &build::queue::Options,
) -> Option<()> {
    let rs = |k: &str| {
        r.get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    m.insert(
        "inputs".into(),
        r.get("inputs").cloned().unwrap_or(json!([])),
    );
    m.insert("picture".into(), json!(""));
    let name = Some(rs("name"))
        .filter(|n| !n.is_empty())
        .or_else(|| m.get("name").and_then(Value::as_str).map(String::from))
        .unwrap_or_default();
    m.insert(
        "game".into(),
        json!({ "name": name, "app": rs("app"), "version": rs("version"), "kind": rs("kind") }),
    );
    let mut o = serde_json::to_value(options).ok()?.as_object()?.clone();
    if let Some(Value::Object(own)) = r.get("options") {
        o.extend(own.clone());
    }
    o.insert("push".into(), json!(false));
    o.insert("dryRun".into(), json!(false));
    o.insert("serial".into(), json!(""));
    m.insert("options".into(), Value::Object(o));
    Some(())
}

/// Packs of the library as builds of the list.
pub fn rebuild_entries(records: &[base::Pack], options: &build::queue::Options) -> Vec<Entry> {
    records
        .iter()
        .filter_map(|r| {
            let r = serde_json::to_value(r).ok()?.as_object()?.clone();
            let mut m = Map::new();
            for (k, v) in [
                ("id", json!(build::new_id())),
                ("kind", json!("build")),
                ("state", json!("waiting")),
                ("record", r.get("id").cloned().unwrap_or_default()),
                ("name", r.get("name").cloned().unwrap_or_default()),
                ("version", r.get("version").cloned().unwrap_or_default()),
            ] {
                m.insert(k.into(), v);
            }
            build_fields(&mut m, &r, options)?;
            serde_json::from_value(Value::Object(m)).ok()
        })
        .collect()
}

/// A plan's ticked lines as rows of the list (build_queue.run_plan): builds with their files and options, device tasks as they are.
pub fn plan_entries(
    plan: &tasks::Plan,
    records: &HashMap<String, Map<String, Value>>,
    options: &build::queue::Options,
) -> Vec<Entry> {
    let made = tasks::entries(plan, &mut || build::new_id());
    made.into_iter()
        .filter_map(|t| {
            let mut v = serde_json::to_value(&t).ok()?;
            let m = v.as_object_mut()?;
            let r = records
                .get(m.get("record").and_then(Value::as_str).unwrap_or_default())
                .cloned()
                .unwrap_or_default();
            let rs = |k: &str| {
                r.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            m.insert("state".into(), json!("waiting"));
            if t.kind == "build" {
                build_fields(m, &r, options)?;
            } else if t.kind == "copy" && list(m, "after").is_empty() {
                m.insert("pack".into(), json!(rs("pack")));
                m.insert("nup".into(), json!(rs("game")));
            }
            serde_json::from_value(v).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0100AA0000010000";

    fn entry(id: &str, kind: &str, state: &str, extra: Value) -> Entry {
        let mut v = json!({ "id": id, "kind": kind, "state": state, "name": "Game" });
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn a_copy_takes_the_pack_of_the_build_it_waited_for() {
        let mut build = entry("b", "build", "ready", json!({}));
        build.result.pack = "D:/out/pack".into();
        build.result.game = "D:/out/Game.nup".into();
        let copy = |tid: &str| {
            to_task(&entry("c", "copy", "waiting", json!({ "title_id": tid }))).unwrap()
        };
        let takes = |pack: &str| Ending::Takes {
            pack: pack.into(),
            nup: "D:/out/Game.nup".into(),
        };
        let done = to_task(&build).unwrap();
        assert_eq!(tasks::built(&done, &copy(ID)), takes("D:/out/pack"));

        // of a collection, its own game's pack
        build.result.packs = vec![
            ("010090C022978001".into(), "D:/out/pack".into()),
            ("010090C022978003".into(), "D:/out/third".into()),
        ];
        let done = to_task(&build).unwrap();
        assert_eq!(
            tasks::built(&done, &copy("010090c022978003")),
            takes("D:/out/third")
        );
    }

    #[test]
    fn a_pack_is_built_again_as_it_was_built_without_its_copy() {
        let pack: base::Pack = serde_json::from_value(json!({
            "id": "p1", "pack": "D:/out/pack", "app": "0100AA0000010000", "name": "Moss Knight", "version": "1.4.1", "kind": "files",
            "inputs": ["D:/a.nsp"], "options": { "noShaders": true, "push": true, "serial": "R5C" },
        }))
        .unwrap();
        let e = rebuild_entries(&[pack], &Default::default()).remove(0);
        assert!(e.is_build() && e.state == "waiting" && e.name == "Moss Knight");
        assert_eq!(e.inputs, Some(vec!["D:/a.nsp".to_string()]));
        assert_eq!(e.game.unwrap().app, "0100AA0000010000");
        let o = e.options.unwrap();
        assert!(o.no_shaders && !o.push && o.serial.is_empty());
    }

    #[test]
    fn a_game_that_runs_makes_the_task_wait_and_try_again() {
        let shared = Shared::default();
        shared
            .links
            .lock()
            .unwrap()
            .insert("R5C".into(), "R5C".into());
        let mut rows = vec![entry(
            "a",
            "copy",
            "running",
            json!({ "serial": "R5C", "device": "Thor" }),
        )];
        let mut run = vec!["a".to_string()];
        let err = devices::Error::Adb(devices::adb::Error::GameRunning("A game is running".into()));
        shared.ends.lock().unwrap().push(("a".into(), Err(err)));
        let (changed, _) = take_ends(&shared, &mut rows, &mut run);
        assert!(changed);
        assert_eq!(
            (rows[0].state.as_str(), rows[0].reason.as_str()),
            ("waiting", "Waits until the game is closed")
        );
        assert!(rows[0].extra.get("retry").and_then(Value::as_f64).is_some());
        assert!(run.is_empty(), "it is no longer part of this run");
    }

    #[test]
    fn a_device_unplugged_halfway_is_waited_for() {
        let shared = Shared::default();
        let mut rows = vec![entry(
            "a",
            "clean",
            "running",
            json!({ "serial": "R5C", "device": "Thor" }),
        )];
        let mut run = vec!["a".to_string()];
        shared.ends.lock().unwrap().push((
            "a".into(),
            Err(devices::Error::Adb(devices::adb::Error::Adb(
                "closed".into(),
            ))),
        ));
        take_ends(&shared, &mut rows, &mut run);
        assert_eq!(
            (rows[0].state.as_str(), rows[0].reason.as_str()),
            ("waiting", "Waits for the Thor")
        );
    }

    #[test]
    fn a_copy_that_ended_tells_its_scan_and_a_scan_reads_the_device_again() {
        let shared = Shared::default();
        let mut rows = vec![
            entry("c", "copy", "running", json!({ "serial": "R5C" })),
            entry(
                "s",
                "scan",
                "running",
                json!({ "serial": "R5C", "after": ["c"] }),
            ),
        ];
        let mut run = vec![];
        shared.ends.lock().unwrap().push((
            "c".into(),
            Ok(Ran {
                state: "copied".into(),
                note: String::new(),
            }),
        ));
        shared.ends.lock().unwrap().push((
            "s".into(),
            Ok(Ran {
                state: "done".into(),
                note: String::new(),
            }),
        ));
        let (_, rescans) = take_ends(&shared, &mut rows, &mut run);
        assert_eq!(rows[1].extra.get("new"), Some(&json!(true)));
        assert_eq!(rescans, vec!["R5C".to_string()]);
    }

    #[test]
    fn the_progress_shows_on_the_running_row_only() {
        let shared = Shared::default();
        shared
            .progress
            .lock()
            .unwrap()
            .insert("a".into(), (0.5, "31 MB/s · 30 s left".into()));
        let mut rows = vec![entry("a", "copy", "running", json!({}))];
        assert!(show_progress(&shared, &mut rows));
        assert_eq!(
            rows[0].extra.get("progress"),
            Some(&json!({ "fraction": 0.5, "words": "31 MB/s · 30 s left" }))
        );
    }

    #[test]
    fn to_task_matches_json_round_trip() {
        let mut build_entry = Entry::build(
            "Sample",
            vec!["game.nsp".into()],
            build::queue::Options::default(),
            Some(build::game::Game {
                app: "0100000000010000".into(),
                name: "Sample".into(),
                ..Default::default()
            }),
            "ready",
            "",
        );
        build_entry.note = "ok".into();
        build_entry.result.pack = "/out/pack".into();
        build_entry.result.game = "/out/game.nup".into();
        build_entry.result.packs = vec![("0100000000010000".into(), "/out/pack".into())];
        let device_entry = entry("dev-1", "copy", "waiting", json!({ "serial": "THOR" }));
        for e in [&build_entry, &device_entry] {
            let mut v = serde_json::to_value(e).unwrap();
            if !e.result.pack.is_empty() {
                let packs: HashMap<&str, &str> = e
                    .result
                    .packs
                    .iter()
                    .filter(|(of, _)| !of.is_empty())
                    .map(|(of, p)| (of.as_str(), p.as_str()))
                    .collect();
                v["result"] =
                    json!({ "pack": e.result.pack, "packs": packs, "game": e.result.game });
            }
            let expected: base::Task = serde_json::from_value(v).unwrap();
            assert_eq!(to_task(e).unwrap(), expected);
        }
    }
}
