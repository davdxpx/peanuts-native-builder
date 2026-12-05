// Developed by @davdxpx
//! pc.json and the app's requests (tests/test_pclink.py of the Python builder): its parts and its write, then the link's looks with
//! a stand-in device and app, the Tasks list kept as plain rows.

mod common;

use common::*;
use pnb_adb::fake::{self, FakeAdb, FakeApp, Reply, THOR};
use pnb_adb::{Adb, control};
use pnb_core::Task;
use pnb_devices::devices::{Hub, Live};
use pnb_devices::pclink::{self, Bar, PcLink};
use pnb_devices::tasks::{self, PlanDevice};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
        pclink::bar(&rows, SERIAL, &run, "", 0.0),
        Some(Bar {
            text: "Copying Kart (2 of 3)".into(),
            progress: 0.43,
            hold: true
        })
    );
    rows[1].kind = "scan".into();
    rows[1].extra.insert("name".into(), json!("Peanuts Native"));
    assert!(!pclink::bar(&rows, SERIAL, &run, "", 0.0).unwrap().hold);
    let build = vec![
        task(json!({"id": "b1", "kind": "build", "name": "Kart", "state": "building"})),
        task(
            json!({"id": "c4", "serial": SERIAL, "kind": "copy", "name": "Kart", "state": "waiting", "after": ["b1"]}),
        ),
    ];
    assert_eq!(
        pclink::bar(&build, SERIAL, &[], "b1", 0.5),
        Some(Bar {
            text: "Building Kart".into(),
            progress: 0.5,
            hold: false
        })
    );
    assert_eq!(
        pclink::bar(&build, SERIAL, &[], "", 0.0),
        None,
        "nothing runs for it: no bar"
    );
    assert_eq!(pclink::bar(&[], SERIAL, &[], "", 0.0), None);
}

#[test]
fn offers_are_games_that_fit_and_updates_the_pc_has() {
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
    let got = serde_json::to_value(pclink::offers(&records, &games, 5 * GB)).unwrap();
    // Big does not fit, Gone has no pack
    assert_eq!(
        got,
        json!([{"title_id": ZELDA, "name": "Zelda", "version": "1.2.0", "bytes": 2 * GB, "kind": "new"},
               {"title_id": KART, "name": "Kart", "version": "3.0.0", "bytes": GB, "kind": "update"}])
    );
    games[0]["state"] = json!("ready");
    let ids: Vec<String> = pclink::offers(&records, &games, 5 * GB)
        .into_iter()
        .map(|o| o.title_id)
        .collect();
    assert_eq!(ids, [ZELDA]);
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

#[test]
fn written_whole_then_renamed_in_place() {
    let root = scratch("pcjson");
    std::fs::create_dir_all(ctl(&root)).unwrap();
    let fake = FakeAdb::start(&root, THOR, None);
    fake.set_shell(fake::files(&fake.state, None));
    let doc = pclink::document(
        "DESKTOP-4F2K",
        Some(Bar {
            text: "Copying Zelda".into(),
            progress: 0.4,
            hold: true,
        }),
        vec![],
        &["r-17".into()],
        Some(1764870000.0),
    );
    pclink::write(
        &fake.adb(),
        SERIAL,
        TEST,
        &doc,
        &root.join("pc").join("pc.json"),
    )
    .unwrap();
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
        steps[0].starts_with(&format!("sync:SND2 {fin}.tmp"))
            || steps[0].starts_with(&format!("sync:SEND {fin}.tmp"))
    );
    assert_eq!(
        steps[steps.len() - 2..],
        [
            format!("shell:chmod 644 {fin}.tmp"),
            format!("shell:mv -f {fin}.tmp {fin}")
        ]
    );
    assert_eq!(
        fake.modes().get(&format!("{fin}.tmp")),
        Some(&0o644),
        "the app reads it even where the device's FUSE left it 0660"
    );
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
            json!({"id": "z1", "app": ZELDA, "name": "Zelda", "version": "1.2.0", "state": "ready", "inputsOk": true,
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

    fn bar(&self) -> Option<Bar> {
        pclink::bar(&self.rows, SERIAL, &[], "", 0.0)
    }

    fn device(&self) -> PlanDevice {
        PlanDevice {
            serial: SERIAL.into(),
            name: "Thor".into(),
            package: TEST.into(),
            free: 30 * GB,
            ..PlanDevice::default()
        }
    }

    /// One tick of the link: every connected device looked at, its requests taken, pc.json written when due.
    fn look(&mut self) {
        for serial in self.link.connected(&self.hub.connected()) {
            let offers = pclink::offers(&self.records, &[], 30 * GB);
            self.link.set_offers(&serial, offers);
        }
        let serials: Vec<String> = self.link.links.keys().cloned().collect();
        for serial in serials {
            self.cycle(&serial, true);
        }
    }

    fn cycle(&mut self, serial: &str, look: bool) {
        let Some(job) = self.link.cycle(serial, TEST, self.bar(), look) else {
            return;
        };
        let got = pclink::cycle(&self.adb(), &self.data, "PC", &job);
        let (take, again) = self.link.cycled(&job, got);
        for request in take {
            let p = pclink::request_plan(&self.device(), &request, &self.records, None);
            match pclink::take_plan(&self.rows, serial, "Thor", &request, &p) {
                Some(Ok(())) => {
                    let mut n = self.rows.len();
                    self.rows.extend(tasks::entries(&p, &mut || {
                        n += 1;
                        format!("t{n}")
                    }));
                }
                Some(Err(line)) => self.log.push(line),
                None => {}
            }
            self.link.taken(serial, &request);
            self.cycle(serial, false);
        }
        if again {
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
    assert!((doc["written"].as_f64().unwrap() / 1000.0 - pnb_devices::now()).abs() < 60.0);
    assert_eq!(
        serde_json::to_value(&l.link.links[SERIAL].offers).unwrap(),
        json!([{"title_id": ZELDA, "name": "Zelda", "version": "1.2.0", "bytes": 1000, "kind": "new"}]),
        "the library's game the Thor has not got"
    );

    l.status(
        json!({"pc_requests": [{"id": "r-17", "title_id": ZELDA, "want": "copy", "time": 1}]}),
    ); // Get it on the device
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
fn a_restarted_builder_does_not_take_a_handled_request_again() {
    let mut l = Link::new("restart");
    l.status(json!({"pc_requests": [{"id": "r-3", "title_id": ZELDA, "want": "copy", "time": 1}]}));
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
    // a ctl folder made by adb shell (no setgid): the app's status.json is 0660 in its own group, and an older app leaves it so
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
            "shell:chmod",
            "shell:mv",
            "shell:mkdir",
        ]
        .iter()
        .any(|p| r.starts_with(p))
    }));
}

#[test]
fn nothing_is_written_while_a_game_runs() {
    let mut l = Link::new("game");
    l.app.set(|a| a.game = true);
    l.status(json!({"pc_requests": [{"id": "r-1", "title_id": ZELDA, "want": "copy", "time": 1}]}));
    l.plug(true);
    l.look();
    assert!(l.written().is_none());
    assert!(l.copies().is_empty(), "requests wait too");
    assert!(!l.fake.requests().iter().any(|r| r.starts_with("sync:SND2")
        || r.starts_with("sync:SEND")
        || r.starts_with("shell:mv")));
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
    l.rows.push(task(json!({"id": "c1", "serial": SERIAL, "kind": "copy", "name": "Zelda", "state": "running", "progress": {"fraction": 0.25}})));
    l.cycle(SERIAL, false); // the list changed: only a write that is due
    assert_eq!(
        l.written().unwrap()["bar"],
        json!({"text": "Copying Zelda", "progress": 0.25, "hold": true})
    );
    assert!(l.log.is_empty());
}
