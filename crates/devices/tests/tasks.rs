// Developed by @davdxpx
//! The plan of Bring it up to date, the run rules and the device tasks' own work (tests/test_tasks.py of the Python builder; its
//! Tasks list with a stand-in build waits for the build crate).

mod common;

use adb::fake::{self, FakeAdb, FakeApp, THOR};
use base::Task;
use common::*;
use devices::Error;
use devices::tasks::{self, Ending, PlanDevice};
use devices::transfers;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

const ONE: &str = "0100000000010000";
const TWO: &str = "0100000000020000";
const THREE: &str = "0100000000030000";

fn device(
    serial: &str,
    name: &str,
    free: u64,
    games: Value,
    leftovers: Value,
    speed: Option<f64>,
) -> PlanDevice {
    PlanDevice {
        serial: serial.into(),
        name: name.into(),
        picture: "handheld".into(),
        package: TEST.into(),
        free,
        speed,
        connected: true,
        games: games.as_array().unwrap().clone(),
        leftovers: leftovers.as_array().unwrap().clone(),
        keep: 0,
    }
}

fn record(
    ident: &str,
    app: &str,
    state: &str,
    size: u64,
    took: Option<f64>,
    number: u64,
    inputs: bool,
) -> Map<String, Value> {
    json!({"id": ident, "app": app, "name": app, "version": "1.0.0", "number": number, "state": state, "inputsOk": inputs,
           "copySize": size, "took": took, "pack": "", "game": "", "inputs": ["x.nup"], "kind": "nup", "options": {}})
    .as_object()
    .unwrap()
    .clone()
}

fn records() -> Vec<Map<String, Value>> {
    vec![
        record("r1", ONE, "old", 2 * GB, Some(900.0), 0, true),
        record("r2", TWO, "ready", 3 * GB, Some(600.0), 0, true),
        record("r3", THREE, "ready", GB, None, 0, true),
    ]
}

fn devices() -> Vec<PlanDevice> {
    vec![
        device(
            "thor",
            "Thor",
            20 * GB,
            json!([{"title_id": ONE, "name": "One", "state": "build", "version": 0},
                   {"title_id": TWO, "name": "Two", "state": "update_pc", "version": 0},
                   {"title_id": THREE, "name": "Three", "state": "newer", "version": 0}]),
            json!([{"path": "/storage/emulated/0/Peanut Roms/x.tmp", "clean": true, "size": 5u64 << 20, "sizeWords": "5 MB",
                    "stat": {"size": 5u64 << 20, "mtime": 100}, "action": "clean"}]),
            Some(50.0 * 1_048_576.0),
        ),
        device(
            "pixel",
            "Pixel",
            4 * GB,
            json!([{"title_id": ONE, "name": "One", "state": "build", "version": 0},
                   {"title_id": TWO, "name": "Two", "state": "build", "version": 0},
                   {"title_id": ONE.replace('1', "9"), "name": "Ready", "state": "ready", "version": 0}]),
            json!([]),
            None,
        ),
    ]
}

fn ids() -> impl FnMut() -> String {
    let mut n = 0;
    move || {
        n += 1;
        format!("e{}", n - 1)
    }
}

fn s<'a>(t: &'a Task, key: &str) -> &'a str {
    t.extra.get(key).and_then(Value::as_str).unwrap_or("")
}

fn after(t: &Task) -> Vec<String> {
    t.extra["after"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn one_build_for_two_devices() {
    let p = tasks::plan(&devices(), &records());
    let made = tasks::entries(&p, &mut ids());
    let builds: Vec<&Task> = made.iter().filter(|e| e.kind == "build").collect();
    assert_eq!(
        builds.iter().map(|e| s(e, "record")).collect::<Vec<_>>(),
        ["r1"]
    );
    let copies: Vec<&Task> = made
        .iter()
        .filter(|e| e.kind == "copy" && s(e, "title_id") == ONE)
        .collect();
    assert_eq!(
        copies.iter().map(|c| s(c, "serial")).collect::<Vec<_>>(),
        ["thor", "pixel"]
    );
    assert!(copies.iter().all(|c| after(c) == [builds[0].id.clone()]));
    let two = made
        .iter()
        .find(|e| e.kind == "copy" && s(e, "title_id") == TWO)
        .unwrap();
    assert!(
        after(two).is_empty(),
        "the library's pack is current: no build"
    );
    let scans: Vec<&Task> = made.iter().filter(|e| e.kind == "scan").collect();
    assert_eq!(
        scans.iter().map(|e| s(e, "serial")).collect::<Vec<_>>(),
        ["thor", "pixel"]
    );
    let thor_copies: Vec<String> = made
        .iter()
        .filter(|e| e.kind == "copy" && s(e, "serial") == "thor")
        .map(|e| e.id.clone())
        .collect();
    assert_eq!(after(scans[0]), thor_copies);
    assert_eq!(s(two, "doing"), "Copy to the Thor");
    assert!(
        made.iter()
            .filter(|e| e.kind != "build")
            .all(Task::is_valid),
        "as queue.json keeps them"
    );
}

#[test]
fn a_game_that_does_not_fit_and_the_unticked_lines() {
    let p = tasks::plan(&devices(), &records());
    let line: HashMap<&str, &tasks::Line> = p.lines.iter().map(|l| (l.key.as_str(), l)).collect();
    assert!(line[format!("pixel/{ONE}").as_str()].ticked);
    let pixel_two = line[format!("pixel/{TWO}").as_str()];
    assert!(!pixel_two.ticked, "3 GB after 2 GB on 4 GB free");
    assert!(
        pixel_two.why.contains("Needs 1.3 GB more"),
        "{}",
        pixel_two.why
    );
    let thor_three = line[format!("thor/{THREE}").as_str()];
    assert!(
        !thor_three.ticked,
        "a newer build is possible: in the plan, unticked"
    );
    assert!(thor_three.words.contains("newer build"));
    assert!(!line["thor/clean"].ticked);
    assert_eq!(line["thor/clean"].size, 5 << 20);
    assert_eq!(line["thor/clean"].files[0].mtime, 100);
    assert!(
        !line.contains_key(format!("pixel/{}", ONE.replace('1', "9")).as_str()),
        "ready games are not in it"
    );
}

#[test]
fn the_top_line() {
    let p = tasks::plan(&devices()[..1], &records());
    assert_eq!(
        tasks::summary(&p),
        "Build 1 game (about 15 min) · Copy 2 games (5.0 GB, about 2 min) · 15.0 GB free afterwards"
    );
    let mut both = tasks::plan(&devices(), &records());
    // the Pixel has no copy speed yet: no time for the copies
    assert_eq!(
        tasks::summary(&both),
        "Build 1 game (about 15 min) · Copy 3 games (7.0 GB) · Free afterwards: 15.0 GB on the Thor, 2.0 GB on the Pixel"
    );
    for line in &mut both.lines {
        line.ticked = false;
    }
    assert_eq!(tasks::summary(&both), "Nothing ticked");
}

#[test]
fn no_files_on_the_pc_and_gone_inputs() {
    let recs = vec![record("r1", ONE, "old", GB, None, 0, false)];
    let p = tasks::plan(
        &[device(
            "thor",
            "Thor",
            20 * GB,
            json!([{"title_id": ONE, "name": "One", "state": "build", "version": 0}, {"title_id": TWO, "name": "Two", "state": "build", "version": 0}]),
            json!([]),
            None,
        )],
        &recs,
    );
    let (one, two) = (&p.lines[0], &p.lines[1]);
    assert!(!(one.can || one.ticked));
    assert_eq!(one.why, "The files it was built from are gone");
    assert!(!two.can);
    assert!(two.why.contains("no files of this game"));
}

#[test]
fn an_older_pack_never_replaces_a_newer_game() {
    let p = tasks::plan(
        &[device(
            "thor",
            "Thor",
            20 * GB,
            json!([{"title_id": ONE, "name": "One", "state": "build", "version": 393216}]),
            json!([]),
            None,
        )],
        &[record("r1", ONE, "ready", GB, None, 0, true)],
    );
    assert!(!p.lines[0].can);
}

fn title(serial: &str) -> String {
    let mut c = serial.chars();
    c.next().map_or_else(String::new, |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

fn rows(specs: &[(&str, &str, &str, &str, &[&str])]) -> Vec<Task> {
    specs
        .iter()
        .map(|(ident, kind, state, serial, after)| Task {
            id: ident.to_string(),
            kind: kind.to_string(),
            extra: json!({"state": state, "serial": serial, "device": title(serial), "after": after,
                          "result": if *state == "ready" { json!({"pack": "p"}) } else { json!({}) }})
            .as_object()
            .unwrap()
            .clone(),
        })
        .collect()
}

fn set(serials: &[&str]) -> HashSet<String> {
    serials.iter().map(|s| s.to_string()).collect()
}

fn end(state: &str, words: &str) -> Ending {
    Ending::End(state.into(), words.into())
}

#[test]
fn order_and_parallel() {
    let r = rows(&[
        ("b", "build", "building", "", &[]),
        ("c1", "copy", "waiting", "thor", &["b"]),
        ("c2", "copy", "waiting", "thor", &[]),
        ("c3", "copy", "waiting", "thor", &[]),
        ("c4", "copy", "waiting", "pixel", &[]),
        ("c5", "copy", "waiting", "odin", &[]),
    ]);
    let (start, waits, ends) = tasks::next_steps(&r, &set(&["thor", "pixel", "odin"]), 0.0);
    assert_eq!(
        start,
        ["c2", "c4"],
        "beside the build; not more than two devices"
    );
    let want: HashMap<String, String> = [
        ("c1", "Waits for its build"),
        ("c3", "Waiting"),
        ("c5", "Waiting"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    assert_eq!(waits, want);
    assert!(ends.is_empty());
}

#[test]
fn a_failed_build_skips_its_copies() {
    let mut r = rows(&[
        ("b", "build", "failed", "", &[]),
        ("c1", "copy", "waiting", "thor", &["b"]),
        ("s", "scan", "waiting", "thor", &["c1"]),
    ]);
    let (start, _, ends) = tasks::next_steps(&r, &set(&["thor"]), 0.0);
    assert_eq!(ends["c1"], end("skipped", "Not copied: the build failed"));
    assert_eq!(ends["s"], end("skipped", "Nothing new to tell the app"));
    assert!(start.is_empty());
    r[0].extra.insert("state".into(), json!("stopped"));
    assert_eq!(
        tasks::next_steps(&r, &set(&["thor"]), 0.0).2["c1"],
        end("skipped", "Not copied: the build was stopped")
    );
    assert_eq!(
        tasks::next_steps(&r[1..], &set(&["thor"]), 0.0).2["c1"],
        end("skipped", "Not copied: its build was taken off the list")
    );
    let built = Task {
        id: "b".into(),
        kind: "build".into(),
        extra: json!({"state": "ready", "result": {"pack": "p", "game": "g.nup"}})
            .as_object()
            .unwrap()
            .clone(),
    };
    assert_eq!(
        tasks::built(&built, &built),
        Ending::Takes {
            pack: "p".into(),
            nup: "g.nup".into()
        }
    );
}

#[test]
fn a_copy_takes_the_pack_of_a_ready_build_not_handed_over() {
    let mut r = rows(&[
        ("b", "build", "ready", "", &[]),
        ("c1", "copy", "waiting", "thor", &["b"]),
        ("s", "scan", "waiting", "thor", &["c1"]),
    ]);
    r[0].extra
        .insert("result".into(), json!({"pack": "P", "game": "g.nup"}));
    let (start, waits, ends) = tasks::next_steps(&r, &set(&["thor"]), 0.0);
    assert_eq!(start, ["c1"]);
    assert_eq!(
        ends,
        HashMap::from([(
            "c1".to_string(),
            Ending::Takes {
                pack: "P".into(),
                nup: "g.nup".into()
            }
        )])
    );
    assert_eq!(
        waits,
        HashMap::from([("s".to_string(), "After the copies".to_string())]),
        "the copy that takes its pack has not ended"
    );
}

#[test]
fn waiting_for_a_device_and_for_a_running_game() {
    let mut r = rows(&[
        ("c1", "copy", "waiting", "thor", &[]),
        ("c2", "copy", "waiting", "pixel", &[]),
    ]);
    r[1].extra.insert("retry".into(), json!(50));
    let (start, waits, _) = tasks::next_steps(&r, &set(&["pixel"]), 40.0);
    assert!(start.is_empty());
    assert_eq!(waits["c1"], "Waits for the Thor");
    assert_eq!(waits["c2"], "Waits until the game is closed");
    assert_eq!(
        tasks::next_steps(&r, &set(&["thor", "pixel"]), 51.0).0,
        ["c1", "c2"]
    );
}

#[test]
fn tell_the_app_after_its_copies() {
    let mut r = rows(&[
        ("c1", "copy", "running", "thor", &[]),
        ("s", "scan", "waiting", "thor", &["c1"]),
    ]);
    assert_eq!(
        tasks::next_steps(&r, &set(&["thor"]), 0.0).1,
        HashMap::from([("s".to_string(), "After the copies".to_string())])
    );
    r[0].extra.insert("state".into(), json!("copied"));
    r[1].extra.insert("new".into(), json!(true)); // the list marks it when the copy lands
    assert_eq!(tasks::next_steps(&r, &set(&["thor"]), 0.0).0, ["s"]);
    assert_eq!(
        tasks::next_steps(&r[1..], &set(&["thor"]), 0.0).0,
        ["s"],
        "the copy's row cleared, or a restart"
    );
}

#[test]
fn a_1_0_queue_json_reads_as_builds() {
    let tmp = scratch("queue");
    let path = tmp.join("queue.json");
    let old = json!([{"id": "a", "name": "First", "inputs": ["x.nup"], "game": {"app": ONE}, "options": {"push": false}, "state": "waiting"}]);
    write(&path, old.to_string());
    let got: Vec<(String, String)> = Task::load_all(&path)
        .into_iter()
        .map(|e| (e.id, e.kind))
        .collect();
    assert_eq!(got, [("a".to_string(), "build".to_string())]);
    let mut both = old.as_array().unwrap().clone();
    both.push(json!({"id": "c", "kind": "copy", "serial": SERIAL, "package": TEST, "pack": "p", "after": []}));
    write(&path, Value::Array(both).to_string());
    assert_eq!(
        Task::load_all(&path)
            .into_iter()
            .map(|e| e.kind)
            .collect::<Vec<_>>(),
        ["build", "copy"]
    );
    write(&path, json!([{"id": "c", "kind": "copy"}]).to_string()); // no device: not a task
    assert!(Task::load_all(&path).is_empty());
    assert!(tmp.join("queue.json.broken").is_file());
}

struct Work {
    tmp: std::path::PathBuf,
    app: std::sync::Arc<FakeApp>,
    fake: FakeAdb,
}

const ROOT: &str = "/sdcard/Peanut Roms";

impl Work {
    fn new(name: &str) -> Self {
        let tmp = scratch(name);
        let app = FakeApp::new(&tmp.join("device"), TEST);
        let fake = FakeAdb::start(&tmp.join("device"), THOR, None);
        fake.set_shell(fake::files(&fake.state, Some(app.shell())));
        std::fs::create_dir_all(fake.path(ROOT)).unwrap();
        let knows = json!({"app": {"package": TEST, "folders": {"game": {"path": ROOT}}}});
        app.set(|a| a.knows = knows.as_object().unwrap().clone());
        Self { tmp, app, fake }
    }

    fn task(&self, kind: &str, items: Value) -> Task {
        Task {
            id: "t".into(),
            kind: kind.into(),
            extra: json!({"package": TEST, "device": "Thor", "items": items})
                .as_object()
                .unwrap()
                .clone(),
        }
    }

    fn run(&self, e: &Task) -> devices::Result<tasks::Ran> {
        tasks::run(
            &self.fake.adb(),
            &self.tmp.join("data"),
            e,
            SERIAL,
            None,
            None,
            &self.tmp.join("moved"),
        )
    }
}

#[test]
fn a_confirmed_removal_that_finds_the_file_changed_leaves_it_alone() {
    let w = Work::new("clean");
    let (a, b) = (format!("{ROOT}/a.tmp"), format!("{ROOT}/b.tmp"));
    for p in [&a, &b] {
        std::fs::write(w.fake.path(p), b"left by a copy").unwrap();
    }
    let adb = w.fake.adb();
    let confirmed: Vec<Value> = [&a, &b]
        .iter()
        .map(|p| {
            let st = adb.stat(SERIAL, p).unwrap().unwrap();
            json!({"path": p, "size": st.size, "mtime": st.mtime})
        })
        .collect();
    std::fs::write(w.fake.path(&b), b"written again after the plan").unwrap();
    let got = w.run(&w.task("clean", Value::Array(confirmed))).unwrap();
    assert_eq!(got.state, "done");
    assert!(
        got.note.contains("1 changed since it was read"),
        "{}",
        got.note
    );
    assert!(!w.fake.path(&a).exists());
    assert!(w.fake.path(&b).exists());
}

#[test]
fn nothing_while_a_game_runs() {
    let w = Work::new("busy");
    w.app.set(|a| a.game = true);
    assert!(
        w.run(&w.task("clean", json!([])))
            .unwrap_err()
            .game_running()
    );
    w.app.set(|a| {
        a.game = false;
        a.front = format!("{TEST}/dev.nxnative.android.GameActivity");
    });
    assert!(tasks::game_busy(&w.fake.adb(), SERIAL, TEST).unwrap());
}

#[test]
fn an_old_status_json_saying_running_is_asked_again() {
    let w = Work::new("old");
    write(
        &w.app.status,
        json!({"schema": 1, "game": {"running": true}}).to_string(),
    );
    assert!(
        !tasks::game_busy(&w.fake.adb(), SERIAL, TEST).unwrap(),
        "the fresh status has no game running"
    );
}

#[test]
fn words_for_an_end() {
    let no_room = Error::NoRoom {
        needed: 2 * GB,
        text: format!("Needs {} more on the Thor", transfers::size_words(2 * GB)),
    };
    assert_eq!(
        tasks::ended(&no_room, "copy"),
        (
            "failed".to_string(),
            "Not copied: Needs 2.0 GB more on the Thor".to_string()
        )
    );
    assert_eq!(
        tasks::ended(&Error::LowBattery("x".into()), "copy").1,
        "Not copied: the battery is low and it is not charging"
    );
    assert_eq!(tasks::ended(&Error::Stopped, "move").0, "stopped");
}

#[test]
fn waiting_copy_with_pack_starts_even_if_build_dep_was_cleared() {
    let mut r = rows(&[("c1", "copy", "waiting", "thor", &["b1"])]);
    r[0].extra.insert("pack".into(), json!("/tmp/pack"));
    let (start, _, ends) = tasks::next_steps(&r, &set(&["thor"]), 0.0);
    assert_eq!(start, ["c1"]);
    assert!(ends.is_empty());
}
