// Developed by @davdxpx
//! pc.json and the app's requests (tests/test_pclink.py of the Python builder): its parts and its write, then the link's looks with
//! a stand-in device and app, the Tasks list kept as plain rows. The gaps the pc-link app branch found on an AYN Thor have a test each
//! (pc-link gap N).

mod common;

use ::devices::devices::{Hub, Live};
use ::devices::pclink::{self, Bar, ListNow, PcLink, Take};
use ::devices::tasks::{self, PlanDevice};
use adb::fake::{self, FakeAdb, FakeApp, Reply, THOR};
use adb::{Adb, control};
use base::Task;
use common::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const ZELDA: &str = "0100F2C0115B6000";
const KART: &str = "0100152000022000";
const BIG: &str = "0100000000990000";
const FIELDS: [&str; 6] = ["schema", "written", "pc", "bar", "offers", "handled"];

fn ctl(root: &Path) -> PathBuf {
    root.join(control::app_dir(TEST).trim_start_matches('/'))
        .join("ctl")
}

fn task(v: Value) -> Task {
    serde_json::from_value(v).unwrap()
}

fn map(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

fn rows_now<'a>(rows: &'a [Task], run: &'a [String]) -> ListNow<'a> {
    ListNow {
        rows,
        run,
        running: true,
        ..ListNow::default()
    }
}

#[test]
fn the_bar_follows_the_running_device_task() {
    let mut rows = vec![
        task(
            json!({"id": "c1", "serial": SERIAL, "kind": "copy", "name": "Zelda", "state": "copied"}),
        ),
        task(
            json!({"id": "c2", "serial": SERIAL, "kind": "copy", "name": "Kart", "state": "running", "progress": {"fraction": 0.4321}}),
        ),
        task(
            json!({"id": "c3", "serial": SERIAL, "kind": "copy", "name": "Odyssey", "state": "waiting"}),
        ),
        task(
            json!({"id": "c9", "serial": "other", "kind": "copy", "name": "Else", "state": "running"}),
        ),
    ];
    let run = ["c1".to_string(), "c2".to_string()];
    assert_eq!(
        pclink::bar(&rows_now(&rows, &run), SERIAL),
        Some(Bar {
            text: "Copying Kart (2 of 3)".into(),
            progress: Some(0.43),
            hold: true
        })
    );
    rows[1].kind = "scan".into();
    rows[1].extra.insert("name".into(), json!("Peanuts Native"));
    rows[1].extra.remove("progress");
    // pc-link gap 10: no progress line while Tell the app runs, and nothing to hold
    assert_eq!(
        pclink::bar(&rows_now(&rows, &run), SERIAL),
        Some(Bar {
            text: "Telling the app about the new games".into(),
            progress: None,
            hold: false
        })
    );
    assert_eq!(
        serde_json::to_value(pclink::bar(&rows_now(&rows, &run), SERIAL)).unwrap(),
        json!({"text": "Telling the app about the new games", "hold": false}),
        "progress is left out, not 0"
    );
    let build = vec![
        task(json!({"id": "b1", "kind": "build", "name": "Kart", "state": "building"})),
        task(
            json!({"id": "c4", "serial": SERIAL, "kind": "copy", "name": "Kart", "state": "waiting", "after": ["b1"]}),
        ),
    ];
    let building = ListNow {
        building: "b1",
        overall: 0.5,
        ..rows_now(&build, &[])
    };
    assert_eq!(
        pclink::bar(&building, SERIAL),
        Some(Bar {
            text: "Building Kart".into(),
            progress: Some(0.5),
            hold: false
        })
    );
    assert_eq!(
        pclink::bar(&rows_now(&build, &[]), SERIAL),
        None,
        "nothing runs for it: no bar"
    );
    assert_eq!(pclink::bar(&rows_now(&[], &[]), SERIAL), None);
}

#[test]
fn offers_are_games_that_fit_and_updates_the_pc_has() {
    let repo = scratch("offers-repo");
    let records = [
        json!({"app": ZELDA, "name": "Zelda", "version": "1.2.0", "number": 2, "state": "ready", "inputsOk": true, "copySize": 2 * GB}),
        json!({"app": KART, "name": "Kart", "version": "3.0.0", "number": 3, "state": "ready", "inputsOk": true, "copySize": GB}),
        json!({"app": BIG, "name": "Big", "version": "1.0.0", "number": 1, "state": "ready", "inputsOk": true, "copySize": 9 * GB}),
        json!({"app": "0100000000880000", "name": "Gone", "version": "1.0.0", "state": "missing", "inputsOk": false, "copySize": 0}),
    ]
    .map(map);
    let mut games = vec![
        json!({"title_id": KART, "state": "update_pc", "version": 2}),
        json!({"title_id": "0100000000770000", "state": "ready"}),
    ];
    let got = serde_json::to_value(pclink::offers(&records, &games, 5 * GB, &repo)).unwrap();
    // Big does not fit, Gone has no pack
    assert_eq!(
        got,
        json!([{"title_id": ZELDA, "name": "Zelda", "version": "1.2.0", "bytes": 2 * GB, "kind": "new"},
               {"title_id": KART, "name": "Kart", "version": "3.0.0", "bytes": GB, "kind": "update"}])
    );
    games[0]["state"] = json!("ready");
    let ids: Vec<String> = pclink::offers(&records, &games, 5 * GB, &repo)
        .into_iter()
        .map(|o| o.title_id)
        .collect();
    assert_eq!(ids, [ZELDA]);
    // an update of the same version as the device's is no update (pc-link gap 10)
    games[0] = json!({"title_id": KART, "state": "update_pc", "version": 3});
    let ids: Vec<String> = pclink::offers(&records, &games, 5 * GB, &repo)
        .into_iter()
        .map(|o| o.title_id)
        .collect();
    assert_eq!(ids, [ZELDA]);
}

#[test]
fn offers_say_the_version_players_know() {
    // pc-link gap 6: the library's v<N> becomes the game tables' words, or null
    let repo = scratch("players-version");
    write(
        &repo.join("dm").join("games").join(ZELDA).join("game.tsv"),
        "build\tv65536\t1.0.1\nbuild\tv131072\t?\n",
    );
    let record = |version: &str, number: Value| {
        map(
            json!({"app": ZELDA, "name": "Zelda", "version": version, "number": number, "state": "ready", "inputsOk": true,
                   "copySize": GB}),
        )
    };
    let version = |r: Map<String, Value>| {
        pclink::offers(&[r], &[], 30 * GB, &repo)
            .into_iter()
            .next()
            .unwrap()
            .version
    };
    assert_eq!(
        version(record("v65536", json!(65536))),
        Some("1.0.1".into())
    );
    assert_eq!(
        version(record("v65536", Value::Null)),
        Some("1.0.1".into()),
        "read from the label"
    );
    assert_eq!(
        version(record("1.2.0", json!(65536))),
        Some("1.2.0".into()),
        "a label in words stays"
    );
    assert_eq!(
        version(record("v131072", json!(131072))),
        None,
        "the tables have no words for it"
    );
    assert_eq!(version(record("v4026531840", json!(4026531840u64))), None);
    let written = serde_json::to_value(pclink::offers(
        &[record("v131072", json!(131072))],
        &[],
        30 * GB,
        &repo,
    ))
    .unwrap();
    assert_eq!(
        written[0]["version"],
        Value::Null,
        "the app then says An update"
    );
}

#[test]
fn the_offer_being_brought_carries_its_progress() {
    // pc-link gap 5
    let base = pclink::offers(
        &[map(
            json!({"app": ZELDA, "name": "Zelda", "version": "1.2.0", "state": "ready", "inputsOk": true, "copySize": GB}),
        )],
        &[],
        30 * GB,
        &scratch("progress-repo"),
    );
    assert_eq!(base[0].progress, None);
    let rows = vec![
        task(json!({"id": "b1", "kind": "build", "name": "Zelda", "state": "building"})),
        task(
            json!({"id": "c1", "serial": SERIAL, "kind": "copy", "title_id": ZELDA, "name": "Zelda", "state": "waiting", "after": ["b1"]}),
        ),
    ];
    let building = ListNow {
        building: "b1",
        overall: 0.256,
        ..rows_now(&rows, &[])
    };
    assert_eq!(
        pclink::offers_now(&base, &building, SERIAL)[0].progress,
        Some(0.26)
    );
    let mut rows = rows;
    rows[1].extra.insert("state".into(), json!("running"));
    rows[1]
        .extra
        .insert("progress".into(), json!({"fraction": 0.5}));
    let now = pclink::offers_now(&base, &rows_now(&rows, &[]), SERIAL);
    assert_eq!(now[0].progress, Some(0.5));
    assert_eq!(
        serde_json::to_value(&now[0]).unwrap()["progress"],
        json!(0.5)
    );
    assert_eq!(
        pclink::offers_now(&base, &rows_now(&rows, &[]), "other")[0].progress,
        None,
        "another device's copy"
    );
    // copied in this run: offered no more, until the inventory says otherwise (pc-link gap 4)
    rows[1].extra.insert("state".into(), json!("copied"));
    assert!(pclink::offers_now(&base, &rows_now(&rows, &["c1".into()]), SERIAL).is_empty());
    assert_eq!(
        pclink::offers_now(&base, &rows_now(&rows, &[]), SERIAL).len(),
        1,
        "a copy of an earlier run"
    );
}

#[test]
fn only_well_formed_requests_count() {
    let status = map(json!({"pc_requests": [
        {"id": "r-1", "title_id": ZELDA.to_lowercase(), "want": "copy", "time": 1}, {"id": "r-2", "title_id": ZELDA, "want": "delete"},
        {"id": 3, "title_id": ZELDA, "want": "copy"}, {"id": "r-4", "title_id": "../x", "want": "update"}, "r-5"]}));
    let got = pclink::requests(Some(&status));
    assert_eq!(
        got,
        [pclink::Request {
            id: "r-1".into(),
            title_id: ZELDA.into(),
            want: "copy".into()
        }]
    );
    assert!(pclink::requests(Some(&map(json!({"pc_requests": "r-1"})))).is_empty());
    assert!(pclink::requests(None).is_empty());
}

fn doc() -> pclink::Document {
    pclink::document(
        "DESKTOP-4F2K",
        Some(Bar {
            text: "Copying Zelda".into(),
            progress: Some(0.4),
            hold: true,
        }),
        vec![],
        &["r-17".into()],
        Some(1764870000.0),
    )
}

#[test]
fn written_whole_then_renamed_in_place() {
    let root = scratch("pcjson");
    std::fs::create_dir_all(ctl(&root)).unwrap();
    let fake = FakeAdb::start(&root, THOR, None);
    fake.set_shell(fake::files(&fake.state, None));
    let wrote = pclink::write(
        &fake.adb(),
        SERIAL,
        TEST,
        &doc(),
        &root.join("pc").join("pc.json"),
    )
    .unwrap();
    assert!(wrote);
    let text = std::fs::read_to_string(ctl(&root).join("pc.json")).unwrap();
    let written: Map<String, Value> = serde_json::from_str(&text).unwrap();
    assert_eq!(
        written.keys().map(String::as_str).collect::<Vec<_>>(),
        FIELDS
    );
    assert_eq!(
        Value::Object(written),
        json!({"schema": 1, "written": 1764870000000u64, "pc": "DESKTOP-4F2K", "bar": {"text": "Copying Zelda", "progress": 0.4, "hold": true},
               "offers": [], "handled": ["r-17"]})
    );
    assert!(!ctl(&root).join("pc.json.tmp").exists());
    let fin = format!("{}/ctl/pc.json", control::app_dir(TEST));
    let steps: Vec<String> = fake
        .requests()
        .into_iter()
        .filter(|r| {
            r.starts_with("sync:SND2") || r.starts_with("sync:SEND") || r.starts_with("shell:")
        })
        .collect();
    assert!(
        steps[0].starts_with(&format!("sync:SND2 {}", pclink::STAGE))
            || steps[0].starts_with(&format!("sync:SEND {}", pclink::STAGE)),
        "{steps:?}"
    );
    assert_eq!(
        steps[1..],
        [format!(
            "shell:cp {0} {fin}.tmp && chmod 644 {fin}.tmp && mv -f {fin}.tmp {fin} && rm -f {0}",
            pclink::STAGE
        )]
    );
    assert_eq!(
        fake.modes().get(&format!("{fin}.tmp")),
        Some(&0o644),
        "the app reads it even where the device's FUSE left it 0660"
    );
}

#[test]
fn a_ctl_folder_adb_made_gets_the_file_too() {
    // pc-link gap 1: a push into a ctl folder adb's shell made fails its fchown; the shell's cp does not
    let root = scratch("adbmade");
    std::fs::create_dir_all(ctl(&root)).unwrap();
    let fake = FakeAdb::start(&root, THOR, None);
    fake.set_shell(fake::files(&fake.state, None));
    let dir = pclink::ctl_dir(TEST);
    fake.adb_made(&dir);
    let local = root.join("pc").join("pc.json");
    write(&local, "{}");
    let direct = fake
        .adb()
        .push(SERIAL, &local, &format!("{dir}/pc.json.tmp"), 0o644, None);
    assert!(
        direct.is_err_and(|e| e.to_string().contains("fchown")),
        "the fake fails as the Thor did"
    );
    assert!(pclink::write(&fake.adb(), SERIAL, TEST, &doc(), &local).unwrap());
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(ctl(&root).join("pc.json")).unwrap())
            .unwrap();
    assert_eq!(written["handled"], json!(["r-17"]));
    assert_eq!(
        fake.modes().get(&format!("{dir}/pc.json.tmp")),
        Some(&0o644)
    );
}

#[test]
fn no_ctl_folder_yet_is_no_error() {
    // the app makes ctl/ when its library first shows; the PC never makes it
    let root = scratch("noctl");
    let fake = FakeAdb::start(&root, THOR, None);
    fake.set_shell(fake::files(&fake.state, None));
    let wrote = pclink::write(
        &fake.adb(),
        SERIAL,
        TEST,
        &doc(),
        &root.join("pc").join("pc.json"),
    )
    .unwrap();
    assert!(!wrote);
    assert!(!ctl(&root).exists());
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:mkdir")));
}

/// The link with a stand-in device and app; the Tasks list as plain rows.
struct Link {
    root: PathBuf,
    data: PathBuf,
    app: Arc<FakeApp>,
    fake: FakeAdb,
    hub: Hub,
    link: PcLink,
    records: Vec<Map<String, Value>>,
    rows: Vec<Task>,
    run: Vec<String>,
    /// The list goes on by itself (no kit-download question waits).
    running: bool,
    asking: bool,
    /// The device's games, as the inventory found them.
    games: Vec<Value>,
    log: Vec<String>,
}

impl Link {
    fn new(name: &str) -> Self {
        let root = scratch(name);
        let data = root.join("data");
        let pack = root
            .join("pc")
            .join(format!("{ZELDA}-work"))
            .join("android-pack");
        write(&pack.join("pack.tsv"), vec![b'x'; 1000]);
        let records = vec![map(
            json!({"id": "z1", "app": ZELDA, "name": "Zelda", "version": "1.2.0", "number": 131072, "state": "ready", "inputsOk": true,
                   "copySize": 1000, "pack": pack.to_string_lossy()}),
        )];
        let mut hub = Hub::new(&data, "");
        hub.records.insert(
            SERIAL.into(),
            json!({"serial": SERIAL, "name": "Thor", "app": TEST, "free": 30 * GB, "apps": [{"package": TEST, "version": "0.1.11"}]}),
        );
        let app = FakeApp::new(&root, TEST);
        let fake = FakeAdb::start(&root, THOR, None);
        fake.set_shell(fake::files(&fake.state, Some(app.shell())));
        let me = Self {
            root,
            data,
            app,
            fake,
            hub,
            link: PcLink::default(),
            records,
            rows: vec![],
            run: vec![],
            running: true,
            asking: false,
            games: vec![],
            log: vec![],
        };
        me.status(json!({}));
        me
    }

    /// status.json as the app keeps it; its commands write the requests back as the app does.
    fn status(&self, extra: Value) {
        let mut knows = map(json!({"game": {"running": false}}));
        knows.extend(map(extra));
        let mut doc =
            map(json!({"schema": 1, "app": {"package": TEST}, "game": {"running": false}}));
        doc.extend(knows.clone());
        self.app.set(|a| a.knows = knows);
        write(
            &ctl(&self.root).join("status.json"),
            Value::Object(doc).to_string(),
        );
    }

    fn plug(&mut self, on: bool) {
        self.hub.live.retain(|(t, _)| t != SERIAL);
        if on {
            self.hub.live.push((
                SERIAL.into(),
                Live {
                    state: "device".into(),
                    serial: Some(SERIAL.into()),
                    probing: false,
                },
            ));
        }
    }

    fn adb(&self) -> Adb {
        self.fake.adb()
    }

    fn device(&self) -> PlanDevice {
        PlanDevice {
            serial: SERIAL.into(),
            name: "Thor".into(),
            package: TEST.into(),
            free: 30 * GB,
            games: self.games.clone(),
            ..PlanDevice::default()
        }
    }

    /// The offers as the window makes them: on a new connection and after each read of the inventory.
    fn offer(&mut self) {
        let offers = pclink::offers(&self.records, &self.games, 30 * GB, &self.root);
        self.link.set_offers(SERIAL, offers);
    }

    /// One tick of the link: every connected device looked at, its requests taken, pc.json written when due.
    fn look(&mut self) {
        for _ in self.link.connected(&self.hub.connected()) {
            self.offer();
        }
        let serials: Vec<String> = self.link.links.keys().cloned().collect();
        for serial in serials {
            self.cycle(&serial, true);
        }
    }

    fn cycle(&mut self, serial: &str, look: bool) {
        let list = ListNow {
            rows: &self.rows,
            run: &self.run,
            building: "",
            overall: 0.0,
            running: self.running,
            asking: self.asking,
        };
        let Some(job) = self.link.cycle(serial, TEST, &list, look) else {
            return;
        };
        let got = pclink::cycle(&self.adb(), &self.data, "PC", &job);
        let c = self.link.cycled(&job, got);
        self.log.extend(c.trouble);
        for request in c.take {
            let version = self
                .games
                .iter()
                .find(|g| g["title_id"] == json!(request.title_id))
                .and_then(|g| g["version"].as_u64());
            let p = pclink::request_plan(&self.device(), &request, &self.records, version);
            match pclink::take_plan(&self.rows, serial, "Thor", &request, &p) {
                Take::Run => {
                    let mut n = self.rows.len();
                    let mut made = tasks::entries(&p, &mut || {
                        n += 1;
                        format!("t{n}")
                    });
                    // the list takes new rows as waiting
                    for t in &mut made {
                        t.extra.entry("state").or_insert(json!("waiting"));
                    }
                    let ids = made.iter().map(|t| t.id.clone()).collect();
                    self.rows.extend(made);
                    self.link.started(serial, &request, ids);
                }
                Take::Listed(ids) => self.link.started(serial, &request, ids),
                Take::Cannot { log, bar } => {
                    self.log.push(log);
                    self.link.refused(serial, &request, &bar);
                }
            }
            self.cycle(serial, false);
        }
        if c.again {
            self.cycle(serial, true);
        }
    }

    fn written(&self) -> Option<Map<String, Value>> {
        let f = ctl(&self.root).join("pc.json");
        f.is_file()
            .then(|| serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap())
    }

    fn copies(&self) -> Vec<&Task> {
        self.rows.iter().filter(|e| e.kind == "copy").collect()
    }

    /// A task of the list ends as the list would end it, in this run.
    fn end(&mut self, kind: &str, state: &str, reason: &str) {
        let r = self.rows.iter_mut().find(|r| r.kind == kind).unwrap();
        r.extra.insert("state".into(), json!(state));
        r.extra.insert("reason".into(), json!(reason));
        self.run.push(r.id.clone());
    }

    fn ask(&self, id: &str, want: &str) {
        self.status(
            json!({"pc_requests": [{"id": id, "title_id": ZELDA, "want": want, "time": 1}]}),
        );
    }
}

#[test]
fn a_request_becomes_a_task_and_is_handled() {
    let mut l = Link::new("request");
    l.plug(true);
    l.look();
    let doc = l.written().unwrap();
    assert_eq!(doc.keys().map(String::as_str).collect::<Vec<_>>(), FIELDS);
    assert_eq!(
        (&doc["schema"], &doc["pc"], &doc["bar"], &doc["handled"]),
        (&json!(1), &json!("PC"), &Value::Null, &json!([]))
    );
    assert!((doc["written"].as_f64().unwrap() / 1000.0 - ::devices::now()).abs() < 60.0);
    assert_eq!(
        doc["offers"],
        json!([{"title_id": ZELDA, "name": "Zelda", "version": "1.2.0", "bytes": 1000, "kind": "new"}]),
        "the library's game the Thor has not got"
    );

    l.ask("r-17", "copy"); // Get it on the device
    l.look();
    assert_eq!(l.written().unwrap()["handled"], json!(["r-17"]));
    let copies = l.copies();
    assert_eq!(copies.len(), 1);
    assert_eq!(
        (
            copies[0].extra["serial"].as_str(),
            copies[0].extra["title_id"].as_str(),
            copies[0].extra["record"].as_str()
        ),
        (Some(SERIAL), Some(ZELDA), Some("z1"))
    );
    assert_eq!(l.written().unwrap()["offers"][0]["title_id"], json!(ZELDA));
    assert!(
        !l.fake.requests().iter().any(|r| r.starts_with("shell:rm")),
        "nothing is deleted for a request"
    );

    l.look(); // the same request again: not taken twice
    assert_eq!(l.copies().len(), 1);
    l.status(json!({})); // the app dropped it: so does handled
    l.link.write_soon(SERIAL);
    l.look();
    assert_eq!(l.written().unwrap()["handled"], json!([]));
}

#[test]
fn a_request_is_handled_once_its_tasks_run() {
    // pc-link gap 3: while the list waits for the kit-download question, the request stays and the bar says why
    let mut l = Link::new("waits");
    l.running = false;
    l.asking = true;
    l.plug(true);
    l.look();
    l.ask("r-5", "copy");
    l.look();
    assert_eq!(l.copies().len(), 1);
    let doc = l.written().unwrap();
    assert_eq!(doc["handled"], json!([]), "the app keeps its request");
    assert_eq!(
        doc["bar"],
        json!({"text": "Waiting for an answer on the PC", "hold": false})
    );
    l.look();
    assert_eq!(l.copies().len(), 1, "not taken twice while it waits");
    l.asking = false;
    l.cycle(SERIAL, false);
    assert_eq!(
        l.written().unwrap()["bar"]["text"],
        json!("Waiting for Start on the PC")
    );
    l.running = true; // the answer came: the list runs
    l.cycle(SERIAL, false);
    let doc = l.written().unwrap();
    assert_eq!(doc["handled"], json!(["r-5"]));
    assert_eq!(doc["bar"], Value::Null);
}

#[test]
fn a_request_for_a_copy_on_the_list_waits_for_it() {
    let mut l = Link::new("listed");
    l.rows.push(task(json!({"id": "c7", "serial": SERIAL, "kind": "copy", "title_id": ZELDA, "name": "Zelda", "state": "waiting"})));
    l.running = false;
    l.plug(true);
    l.ask("r-8", "copy");
    l.look();
    assert_eq!(l.copies().len(), 1, "the copy listed already");
    assert_eq!(l.written().unwrap()["handled"], json!([]));
    l.end("copy", "copied", ""); // it ran: the request is handled
    l.cycle(SERIAL, false);
    assert_eq!(l.written().unwrap()["handled"], json!(["r-8"]));
}

#[test]
fn an_update_request_brings_a_newer_version() {
    // pc-link gap 11: want=update taken; gap 10: the same version is no update
    let mut l = Link::new("update");
    l.games = vec![json!({"title_id": ZELDA, "state": "update_pc", "version": 65536})];
    l.plug(true);
    l.look();
    assert_eq!(l.written().unwrap()["offers"][0]["kind"], json!("update"));
    l.ask("r-u", "update");
    l.look();
    assert_eq!(l.copies().len(), 1);
    assert_eq!(l.written().unwrap()["handled"], json!(["r-u"]));

    let mut l = Link::new("same-version");
    l.games = vec![json!({"title_id": ZELDA, "state": "update_pc", "version": 131072})];
    l.plug(true);
    l.ask("r-s", "update");
    l.look();
    assert!(l.copies().is_empty());
    let doc = l.written().unwrap();
    assert_eq!(doc["handled"], json!(["r-s"]));
    assert_eq!(
        doc["bar"],
        json!({"text": "Could not bring the update of Zelda: the PC has no newer version than the device's", "hold": false})
    );
    assert!(l.log[0].contains("which the PC cannot bring"));
}

#[test]
fn a_request_the_pc_cannot_bring_says_so_for_a_while() {
    // pc-link gap 8 (and 11: the cannot-bring path)
    let mut l = Link::new("cannot");
    l.link.failed_for = 0.3;
    l.records.clear();
    l.plug(true);
    l.ask("r-9", "copy");
    l.look();
    let doc = l.written().unwrap();
    assert_eq!(doc["handled"], json!(["r-9"]));
    assert_eq!(
        doc["bar"]["text"],
        json!(
            "Could not bring the game: the PC has no files of this game. Build it once on the Build page"
        )
    );
    std::thread::sleep(Duration::from_millis(400));
    l.look();
    assert_eq!(l.written().unwrap()["bar"], Value::Null, "for a while only");
}

#[test]
fn a_failed_copy_says_so_for_a_while() {
    // pc-link gap 8
    let mut l = Link::new("failed");
    l.link.failed_for = 0.3;
    l.plug(true);
    l.ask("r-1", "copy");
    l.look();
    l.end("copy", "failed", "Needs 2 GB more on the Thor");
    l.end("scan", "done", "");
    l.cycle(SERIAL, false);
    assert_eq!(
        l.written().unwrap()["bar"],
        json!({"text": "Could not copy Zelda: needs 2 GB more on the Thor", "hold": false})
    );
    std::thread::sleep(Duration::from_millis(400));
    l.look();
    assert_eq!(l.written().unwrap()["bar"], Value::Null);
    // a copy whose build failed
    let mut l = Link::new("build-failed");
    l.plug(true);
    l.ask("r-2", "copy");
    l.look();
    l.end("copy", "skipped", "Not copied: the build failed");
    l.end("scan", "skipped", "");
    l.cycle(SERIAL, false);
    assert_eq!(
        l.written().unwrap()["bar"]["text"],
        json!("Could not copy Zelda: the build failed")
    );
}

#[test]
fn the_bar_says_when_the_games_are_copied() {
    // pc-link gap 7: "1 game updated" for a while, then no bar
    let mut l = Link::new("done");
    l.link.done_for = 0.3;
    l.plug(true);
    l.ask("r-1", "copy");
    l.look();
    l.rows.iter_mut().for_each(|r| {
        r.extra.insert("state".into(), json!("running"));
    });
    l.cycle(SERIAL, false);
    assert_eq!(l.written().unwrap()["bar"]["text"], json!("Copying Zelda"));
    l.end("copy", "copied", "");
    l.cycle(SERIAL, false);
    assert_eq!(
        l.written().unwrap()["bar"]["text"],
        json!("Telling the app about the new games"),
        "its Tell the app still runs"
    );
    l.end("scan", "done", "");
    l.cycle(SERIAL, false);
    let doc = l.written().unwrap();
    assert_eq!(doc["bar"], json!({"text": "1 game updated", "hold": false}));
    assert_eq!(doc["offers"], json!([]), "copied: offered no more");
    std::thread::sleep(Duration::from_millis(400));
    l.look();
    assert_eq!(l.written().unwrap()["bar"], Value::Null);
    // a new connection does not show it again
    l.plug(false);
    l.look();
    l.plug(true);
    l.look();
    assert_eq!(l.written().unwrap()["bar"], Value::Null);
    // three copies: 3 games updated
    let rows: Vec<Task> = (1..=3)
        .map(|i| task(json!({"id": format!("c{i}"), "serial": SERIAL, "kind": "copy", "name": "G", "state": "copied"})))
        .collect();
    let run: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
    assert_eq!(
        pclink::after_bar(&rows_now(&rows, &run), SERIAL).map(|(b, failed)| (b.text, failed)),
        Some(("3 games updated".into(), false))
    );
}

#[test]
fn offers_are_made_again_when_the_inventory_changes() {
    // pc-link gap 4 (and 11: offers after the inventory)
    let mut l = Link::new("inventory");
    l.plug(true);
    l.look();
    assert_eq!(l.written().unwrap()["offers"][0]["kind"], json!("new"));
    // the inventory read again finds the game on the device, older than the PC's
    l.games = vec![json!({"title_id": ZELDA, "state": "update_pc", "version": 65536})];
    l.offer();
    l.cycle(SERIAL, false); // new offers are written at once
    assert_eq!(l.written().unwrap()["offers"][0]["kind"], json!("update"));
    l.games = vec![json!({"title_id": ZELDA, "state": "ready", "version": 131072})];
    l.offer();
    l.cycle(SERIAL, false);
    assert_eq!(l.written().unwrap()["offers"], json!([]));
}

#[test]
fn written_while_status_json_is_missing() {
    // pc-link gap 2: a new app process starts status.json on the first pc.json that counts
    let mut l = Link::new("missing");
    std::fs::remove_file(ctl(&l.root).join("status.json")).unwrap();
    l.plug(true);
    l.look();
    let doc = l.written().unwrap();
    assert_eq!(doc["offers"][0]["title_id"], json!(ZELDA));
    assert!(l.log.is_empty());
    // a game in front still stops it
    std::fs::remove_file(ctl(&l.root).join("pc.json")).unwrap();
    l.app
        .set(|a| a.front = format!("{TEST}/dev.nxnative.android.GameActivity"));
    l.link.write_soon(SERIAL);
    l.look();
    assert!(l.written().is_none());
}

#[test]
fn no_ctl_folder_waits_for_the_app() {
    let mut l = Link::new("nofolder");
    std::fs::remove_dir_all(ctl(&l.root)).unwrap();
    l.plug(true);
    l.look();
    assert!(l.written().is_none());
    assert!(
        l.log.is_empty(),
        "nothing to report: the app makes it when it opens"
    );
    std::fs::create_dir_all(ctl(&l.root)).unwrap(); // the app opened
    l.look();
    assert!(l.written().is_some(), "written at the next look");
}

#[test]
fn a_write_that_fails_is_told_once() {
    let mut l = Link::new("trouble");
    let inner = l.fake.shell();
    l.fake.set_shell(fake::shell(move |serial, line| {
        if line.starts_with("cp ") {
            Reply::new("", "cp: Read-only file system\n", 1)
        } else {
            inner(serial, line)
        }
    }));
    l.plug(true);
    l.look();
    l.look();
    assert_eq!(l.log.len(), 1, "{:?}", l.log);
    assert!(l.log[0].contains("Read-only file system"));
}

#[test]
fn written_by_the_devices_clock() {
    // pc-link gap 10: the app takes up to 60 s of skew; a device an hour ahead gets the time it counts by
    let mut l = Link::new("clock");
    l.fake.set_clock(3600);
    l.plug(true);
    l.look();
    let written = l.written().unwrap()["written"].as_f64().unwrap() / 1000.0;
    assert!(
        (written - (::devices::now() + 3600.0)).abs() < 5.0,
        "{written}"
    );
    assert!((l.link.links[SERIAL].skew - 3600.0).abs() < 5.0);
}

#[test]
fn written_again_every_so_often() {
    // pc-link gap 11: the 30 s timer
    let mut l = Link::new("timer");
    l.link.write_every = 0.3;
    l.plug(true);
    l.look();
    let first = l.written().unwrap()["written"].as_u64().unwrap();
    l.look();
    assert_eq!(
        l.written().unwrap()["written"].as_u64().unwrap(),
        first,
        "not due yet"
    );
    std::thread::sleep(Duration::from_millis(1100));
    l.look();
    assert!(l.written().unwrap()["written"].as_u64().unwrap() > first);
}

#[test]
fn a_restarted_builder_does_not_take_a_handled_request_again() {
    let mut l = Link::new("restart");
    l.ask("r-3", "copy");
    write(
        &ctl(&l.root).join("pc.json"),
        json!({"schema": 1, "written": 0, "handled": ["r-3"]}).to_string(),
    );
    l.plug(true);
    l.look();
    assert_eq!(l.written().unwrap()["handled"], json!(["r-3"]));
    assert!(l.copies().is_empty());
}

#[test]
fn an_absent_device_and_one_that_left_get_no_writes() {
    let mut l = Link::new("absent");
    l.look(); // known, not connected
    assert!(l.written().is_none());
    assert!(l.fake.requests().is_empty());
    l.plug(true);
    l.look();
    assert!(l.written().is_some());
    l.plug(false); // it left
    let before = l.fake.requests().len();
    l.look();
    assert!(l.link.links.is_empty());
    assert_eq!(l.fake.requests().len(), before);
}

#[test]
fn an_unreadable_status_gets_no_writes() {
    let mut l = Link::new("unreadable");
    let inner = l.fake.shell();
    // a ctl folder made by adb shell (no setgid): the app's status.json is 0660 in its own group, and an older app leaves it so;
    // requests could never reach the PC, so nothing is offered
    l.fake.set_shell(fake::shell(move |serial, line| {
        if line.starts_with("cat ") && line.ends_with("/ctl/status.json") {
            Reply::new(
                "",
                format!(
                    "cat: {}: Permission denied\n",
                    line.rsplit(' ').next().unwrap()
                ),
                1,
            )
        } else {
            inner(serial, line)
        }
    }));
    l.plug(true);
    l.look();
    assert!(l.written().is_none());
    assert!(!l.fake.requests().iter().any(|r| {
        [
            "sync:SND2",
            "sync:SEND",
            "shell:cp",
            "shell:chmod",
            "shell:mv",
            "shell:mkdir",
        ]
        .iter()
        .any(|p| r.starts_with(p))
    }));
}

#[test]
fn nothing_is_written_while_the_app_ignores_pcs() {
    // status.json › pc_ignored (CONTROL.md): no pc.json and no request taken while it is true, as before once it is false
    let mut l = Link::new("ignored");
    l.status(json!({"pc_ignored": true, "pc_requests": [{"id": "r-1", "title_id": ZELDA, "want": "copy", "time": 1}]}));
    l.plug(true);
    l.look();
    l.look();
    assert!(l.written().is_none());
    assert!(l.copies().is_empty(), "no request taken");
    assert!(!l.fake.requests().iter().any(|r| r.starts_with("sync:SND2")
        || r.starts_with("sync:SEND")
        || r.starts_with("shell:cp")));
    l.status(json!({"pc_ignored": false, "pc_requests": [{"id": "r-1", "title_id": ZELDA, "want": "copy", "time": 1}]}));
    l.look();
    assert_eq!(l.written().unwrap()["handled"], json!(["r-1"]));
    assert_eq!(l.copies().len(), 1);
    // an app without the field, or one that says something else, is written to as before
    let mut l = Link::new("not-ignored");
    l.status(json!({"pc_ignored": "yes"}));
    l.plug(true);
    l.look();
    assert!(l.written().is_some());
}

#[test]
fn nothing_is_written_while_a_game_runs() {
    let mut l = Link::new("game");
    l.app.set(|a| a.game = true);
    l.ask("r-1", "copy");
    l.plug(true);
    l.look();
    assert!(l.written().is_none());
    assert!(l.copies().is_empty(), "requests wait too");
    assert!(!l.fake.requests().iter().any(|r| r.starts_with("sync:SND2")
        || r.starts_with("sync:SEND")
        || r.starts_with("shell:cp")));
    l.app.set(|a| {
        a.game = false;
        a.front = format!("{TEST}/dev.nxnative.android.GameActivity"); // a game in front counts too
    });
    l.look();
    assert!(l.written().is_none());
    l.app
        .set(|a| a.front = format!("{TEST}/dev.nxnative.android.MainActivity")); // closed: written again, and the request taken
    l.look();
    assert_eq!(l.written().unwrap()["handled"], json!(["r-1"]));
    assert_eq!(l.copies().len(), 1);
}

#[test]
fn the_bar_is_written_at_once_when_a_task_starts() {
    let mut l = Link::new("bar");
    l.plug(true);
    l.look();
    assert_eq!(l.written().unwrap()["bar"], Value::Null);
    l.rows.push(task(json!({"id": "c1", "serial": SERIAL, "kind": "copy", "title_id": ZELDA, "name": "Zelda", "state": "running", "progress": {"fraction": 0.25}})));
    l.cycle(SERIAL, false); // the list changed: only a write that is due
    let doc = l.written().unwrap();
    assert_eq!(
        doc["bar"],
        json!({"text": "Copying Zelda", "progress": 0.25, "hold": true})
    );
    assert_eq!(doc["offers"][0]["progress"], json!(0.25));
    assert!(l.log.is_empty());
}
