// Developed by @davdxpx
//! Log fetches, the report and the live log against a device's storage in a temporary folder (tests/test_reports.py of the Python
//! builder; its window's drawing waits for the window crate).

mod common;

use adb::fake::{self, FakeAdb, FolderShell, Reply, Shell, THOR};
use adb::words;
use chrono::TimeZone;
use common::*;
use devices::reports::{self, DeviceInfo, Live};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const PKG: &str = TEST;
const TID: &str = "0100AAAA00010000";
/// A folder name the user chose.
const ROMS: &str = "/storage/emulated/0/Games/Living Room Switch/builds";

fn app() -> String {
    format!("/storage/emulated/0/Android/data/{PKG}/files")
}

fn pack() -> String {
    format!("{ROMS}/{TID}/pack")
}

fn game() -> String {
    format!("{ROMS}/{TID}/Star Harbor Deluxe [{TID}][v65536].nup")
}

fn thor() -> DeviceInfo {
    DeviceInfo {
        maker: "AYN".into(),
        model: "AYN Thor".into(),
        android: "13".into(),
        gpu: "SM8550 · adreno".into(),
    }
}

/// A device's storage in a temporary folder: run logs, the app's status.json, a pack; its shell answers share_build_log as the
/// app does.
struct Storage {
    tmp: PathBuf,
    root: PathBuf,
    status: Arc<Mutex<Value>>,
    shell: Arc<FolderShell>,
}

impl Storage {
    fn new(name: &str) -> Self {
        let tmp = scratch(name);
        let root = tmp.join("device");
        let status = json!({"schema": 1, "app": {"package": PKG, "version": "0.1-bringup", "commit": "719d4f7b6ffd",
                                              "folders": {"game": {"path": "/storage/emulated/0/Games/Living Room Switch"}}},
                            "library": [{"title_id": TID, "name": "Star Harbor: Deluxe", "state": "ready", "game": game(), "pack": pack()}],
                            "game": null});
        let shell = FolderShell::new(&root, Some(status.clone()), PKG, false);
        let me = Self {
            tmp,
            root,
            status: Arc::new(Mutex::new(status)),
            shell,
        };
        me.file(&format!("{}/pack.tsv", pack()), &format!("format\t3\ntitle_id\t{TID}\nversion\t65536\nbuild\tmain=abc\nmade_by\tapp 0.1-bringup\n"), None);
        me.file(
            &format!("{}/logs/selftest-20261117-171929.log", app()),
            "a self test\n",
            None,
        );
        me
    }

    fn data(&self) -> PathBuf {
        self.tmp.join("data")
    }

    fn file(&self, device: &str, text: &str, mtime: Option<u64>) -> PathBuf {
        let p = self.root.join(device.trim_start_matches('/'));
        write(&p, text);
        if let Some(t) = mtime {
            fake::set_mtime(&p, t);
        }
        p
    }

    fn run(&self, when: &str, lines: Option<Vec<String>>, digest: bool) -> String {
        let name = format!("{TID}-{when}");
        let naive = chrono::NaiveDateTime::parse_from_str(when, "%Y%m%d-%H%M%S").unwrap();
        let stamp = chrono::Local
            .from_local_datetime(&naive)
            .earliest()
            .unwrap()
            .timestamp() as u64;
        let lines = lines.unwrap_or_else(|| vec![format!("run {when}")]);
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        self.file(
            &format!("{}/logs/{name}.log", app()),
            &text,
            Some(stamp + 120),
        );
        if digest {
            self.file(
                &format!("{}/logs/{name}.digest.txt", app()),
                &format!("digest of {when}\n"),
                Some(stamp + 125),
            );
        }
        name
    }

    fn ended(&self, run: &str, ended_as: &str) {
        let mut st = self.status.lock().unwrap();
        st["game"] = json!({"running": false, "title_id": &run[..16], "name": "Star Harbor: Deluxe", "pid": 24478,
                            "since": 1796424004638u64, "log": format!("{run}.log"), "ended_as": ended_as});
        self.file(&format!("{}/ctl/status.json", app()), &st.to_string(), None);
    }

    fn handler(&self) -> Shell {
        *self.shell.status.lock().unwrap() = Some(self.status.lock().unwrap().clone());
        let (shell, status, root) = (self.shell.clone(), self.status.clone(), self.root.clone());
        fake::shell(move |serial, command| {
            let w = words::split(command).unwrap_or_default();
            if w.len() > 6 && w[..2] == ["am", "start"] && w[6] == "share_build_log" {
                let extras: Map<String, Value> = w[5..]
                    .chunks(3)
                    .filter(|c| c.len() >= 2)
                    .map(|c| (c[0].clone(), json!(c[1])))
                    .collect();
                let tid = extras["title_id"].as_str().unwrap();
                let zip = root
                    .join(app().trim_start_matches('/'))
                    .join(format!("ctl/build-logs/build-log-{tid}.zip"));
                let mut bytes = b"PK\x05\x06".to_vec();
                bytes.extend([0u8; 18]);
                write(&zip, &bytes);
                let data = json!({"file": format!("build-logs/build-log-{tid}.zip"), "bytes": bytes.len()});
                let last = json!({"id": extras["id"], "cmd": "share_build_log", "ok": true, "pending": false, "data": data});
                let mut doc = status.lock().unwrap().clone();
                doc["last_result"] = last;
                write(
                    &root
                        .join(app().trim_start_matches('/'))
                        .join("ctl/status.json"),
                    doc.to_string(),
                );
                return Reply::out("Starting: Intent { cmp=... }\n");
            }
            shell.call(serial, command)
        })
    }

    /// Fetches as after the hub's Settled; the files the PC asked adb for.
    fn fetch(&self) -> Vec<String> {
        let fake = FakeAdb::start(&self.root, THOR, Some(self.handler()));
        reports::fetch(&fake.adb(), &self.data(), SERIAL, SERIAL, PKG).unwrap();
        fake.requests()
            .into_iter()
            .filter(|r| {
                (r.starts_with("sync:RCV2") || r.starts_with("sync:RECV")) && r.contains("/logs/")
            })
            .map(|r| r.rsplit("/logs/").next().unwrap().to_string())
            .collect()
    }

    fn here(&self) -> Vec<String> {
        let mut found: Vec<String> = std::fs::read_dir(reports::logs_dir(&self.data(), SERIAL))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !reports::run_of(n).is_empty())
            .collect();
        found.sort();
        found
    }
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn new_logs_are_fetched_and_old_ones_not_again() {
    let st = Storage::new("fetch");
    let old: Vec<String> = ["20261203-234553", "20261204-113352"]
        .iter()
        .map(|w| st.run(w, None, true))
        .collect();
    st.run("20261204-143056", None, false);
    st.ended(&old[1], "stopped");
    let got = st.fetch();
    assert_eq!(sorted(got.clone()), st.here());
    assert_eq!(
        got.len(),
        5,
        "two runs with a digest, one without; the self test is not a game's run"
    );
    assert!(
        reports::stops(&st.data(), SERIAL).is_empty(),
        "a normal end: no row"
    );
    assert!(st.fetch().is_empty(), "nothing new");
    let new = st.run("20261204-232658", None, true);
    assert_eq!(
        sorted(st.fetch()),
        [format!("{new}.digest.txt"), format!("{new}.log")]
    );
    assert_eq!(
        std::fs::read_to_string(reports::logs_dir(&st.data(), SERIAL).join(format!("{new}.log")))
            .unwrap(),
        "run 20261204-232658\n"
    );
}

#[test]
fn a_log_adb_may_not_read_is_tried_again() {
    let st = Storage::new("denied");
    let run = st.run("20261204-232658", None, false);
    std::fs::create_dir_all(
        st.root
            .join(app().trim_start_matches('/'))
            .join("logs")
            .join(format!("{TID}-20261204-234004.log")),
    )
    .unwrap(); // the fake cannot send it
    assert_eq!(st.fetch().len(), 2);
    assert_eq!(st.here(), [format!("{run}.log")]);
    assert_eq!(st.fetch(), [format!("{TID}-20261204-234004.log")]);
}

#[test]
fn nothing_is_fetched_while_a_game_runs() {
    let st = Storage::new("game");
    st.run("20261204-232658", None, true);
    st.shell.game.store(true, Ordering::SeqCst);
    assert!(st.fetch().is_empty());
}

#[test]
fn a_run_that_did_not_end_normally_gives_the_row_and_the_report() {
    let st = Storage::new("stopped");
    let run = st.run(
        "20261204-234004",
        Some((0..100).map(|n| format!("line {n}")).collect()),
        true,
    );
    st.ended(&run, "running"); // its process was killed
    st.fetch();
    let stop = reports::stops(&st.data(), SERIAL)[TID].clone();
    assert_eq!(stop.run, run);
    assert_eq!(stop.ended_as, "running");
    assert!(
        regex::Regex::new(r"^Stopped on 4 Dec at \d\d:\d\d$")
            .unwrap()
            .is_match(&stop.words),
        "{}",
        stop.words
    );
    let mine: Vec<String> = sorted(
        std::fs::read_dir(reports::logs_dir(&st.data(), SERIAL))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(&run))
            .collect(),
    );
    // the device built the pack: its build log too
    assert_eq!(
        mine,
        [
            format!("{run}.build-log.zip"),
            format!("{run}.digest.txt"),
            format!("{run}.log"),
            format!("{run}.pack.tsv")
        ]
    );

    let folder = reports::make(&st.data(), SERIAL, &run, &thor(), &[], "1.0.1").unwrap();
    assert_eq!(
        folder,
        reports::reports_dir(&st.data(), SERIAL).join("Star Harbor Deluxe-20261204-234004")
    );
    let names: Vec<String> = sorted(
        std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect(),
    );
    assert_eq!(
        names,
        [
            format!("{run}.build-log.zip"),
            format!("{run}.digest.txt"),
            format!("{run}.log"),
            "report.md".into()
        ]
    );
    let text = std::fs::read_to_string(folder.join("report.md")).unwrap();
    for words in [
        "## What happened\n\n\n\n## What you expected\n\n\n\n## Device",
        "- Model: AYN Thor",
        "- Android: 13",
        "- GPU: SM8550 · adreno",
        "- Version: 0.1-bringup (commit 719d4f7b6ffd)",
        "- Name: Star Harbor: Deluxe",
        &format!("- Title ID: {TID}"),
        "- Version: 1.0.1 (update 65536)",
        "(`ended_as` running)",
        "Built by the device (Peanuts Native 0.1-bringup).",
        "made_by\tapp 0.1-bringup",
        "line 60\n",
        "line 99\n```",
    ] {
        assert!(text.contains(words), "{words:?} in\n{text}");
    }
    assert!(!text.contains("line 59\n"), "the last 40 lines only");
    assert!(
        !text.contains("The red one"),
        "the name the user gave the device stays here"
    );

    std::fs::write(
        folder.join("report.md"),
        text.replace(
            "## What happened\n\n",
            "## What happened\n\nIt froze on the title screen.\n",
        ),
    )
    .unwrap();
    assert_eq!(
        reports::make(&st.data(), SERIAL, &run, &thor(), &[], "").unwrap(),
        folder,
        "made before: what the user wrote stays"
    );
    assert!(
        std::fs::read_to_string(folder.join("report.md"))
            .unwrap()
            .contains("It froze")
    );

    let later_run = st.run("20261205-101500", None, true);
    st.ended(&later_run, "stopped");
    st.fetch();
    assert!(
        reports::stops(&st.data(), SERIAL).is_empty(),
        "the game's newest run ended normally: the row goes"
    );
}

#[test]
fn the_report_hides_the_users_folders_and_the_serial() {
    let st = Storage::new("private");
    let run = st.run(
        "20261204-234004",
        Some(vec![
            format!("[nxlaunch] game: {}", game()),
            format!("[nxlaunch] pack: {}", pack()),
            "[nxlaunch] dump: /sdcard/My Games/Some Game/exefs".into(),
            format!("[nxlaunch] save: {}/saves/{TID}", app()),
            format!("ro.serialno={} adb {SERIAL}", SERIAL.to_uppercase()),
            "keys from C:\\Users\\Someone\\Downloads\\prod.keys".into(),
            "linux keys from /home/pealinux/.switch/prod.keys".into(),
            "a card at /storage/1A2B-3C4D/Switch/Game.nsp".into(),
        ]),
        true,
    );
    st.ended(&run, "native");
    st.fetch();
    let folder = reports::make(
        &st.data(),
        SERIAL,
        &run,
        &thor(),
        &["D:\\Peanut Builds".into()],
        "",
    )
    .unwrap();
    for name in ["report.md".to_string(), format!("{run}.log")] {
        let text = std::fs::read_to_string(folder.join(&name)).unwrap();
        for private in [
            "Living Room Switch",
            "My Games",
            "Some Game",
            "Someone",
            "pealinux",
            "1A2B-3C4D",
            SERIAL,
            &SERIAL.to_uppercase(),
        ] {
            assert!(!text.contains(private), "{name}: {private} in\n{text}");
        }
        assert!(
            text.contains(&format!(
                "<your folder>/Star Harbor Deluxe [{TID}][v65536].nup"
            )),
            "{name}"
        );
        assert!(
            text.contains(&format!("{}/saves/{TID}", app())),
            "the app's own folder says where the app looked"
        );
        assert!(text.contains("<serial>"));
        assert!(text.contains("<your folder>/Game.nsp"));
        assert!(
            text.contains("dump: <your folder>\n"),
            "a folder with spaces in its name goes whole"
        );
    }
}

#[test]
fn only_the_newest_30_logs_are_kept() {
    let st = Storage::new("keep30");
    let mut runs: Vec<String> = (1..=30)
        .map(|day| st.run(&format!("202611{day:02}-120000"), None, true))
        .collect();
    runs.extend((1..=5).map(|day| st.run(&format!("202612{day:02}-120000"), None, true)));
    assert_eq!(st.fetch().len(), 60);
    let want: Vec<String> = sorted(
        runs[5..]
            .iter()
            .flat_map(|r| [format!("{r}.digest.txt"), format!("{r}.log")])
            .collect(),
    );
    assert_eq!(st.here(), want, "the 5 oldest were never fetched");
    let newest = st.run("20261206-120000", None, true);
    assert_eq!(
        sorted(st.fetch()),
        [format!("{newest}.digest.txt"), format!("{newest}.log")]
    );
    assert_eq!(st.here().len(), 60);
    assert!(
        !st.here().contains(&format!("{}.log", runs[5])),
        "the oldest one kept before goes"
    );
}

#[test]
fn the_live_log_follows_logcat() {
    let tmp = scratch("live");
    let commands = Arc::new(Mutex::new(Vec::new()));
    let (more, rx) = mpsc::channel::<String>();
    let rx = Arc::new(Mutex::new(rx));
    let done = Arc::new(AtomicBool::new(false));
    let (c2, d2) = (commands.clone(), done.clone());
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(fake::shell(move |_, command| {
            c2.lock().unwrap().push(command.to_string());
            let first = vec![
                "12-04 23:41:00.100 I/peanuts( 1234): Home\n12-04 23:41:00.200 W/nxnative(24478): [RED] a shader was late\n12-04 23:41".to_string(),
                ":00.300 E/nxnative(24478): CRASH sig=11\n".to_string(),
            ];
            let (rx, done) = (rx.clone(), d2.clone());
            let rest = std::iter::from_fn(move || {
                if done.load(Ordering::SeqCst) {
                    return None; // a command that goes on until the client goes
                }
                Some(
                    rx.lock()
                        .unwrap()
                        .recv_timeout(Duration::from_millis(100))
                        .unwrap_or_default(),
                )
            });
            Reply::stream(first.into_iter().chain(rest))
        })),
    );
    let live = Arc::new(Mutex::new(Live::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let (adb, l2, s2) = (fake.adb(), live.clone(), stop.clone());
    let follower = std::thread::spawn(move || {
        reports::follow_live(
            &adb,
            SERIAL,
            || s2.load(Ordering::SeqCst),
            |line| l2.lock().unwrap().add([line]),
        );
    });
    let wait = |n: usize| {
        for _ in 0..200 {
            let count = {
                let now = live.lock().unwrap();
                now.lines.len() + now.held.len()
            };
            if count >= n {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{:?}", live.lock().unwrap());
    };
    wait(3);
    assert!(
        commands.lock().unwrap()[0]
            .contains("-s peanuts:V peanuts-ctl:V peanuts.build:V nxnative:V")
    );
    let tones: Vec<&str> = live
        .lock()
        .unwrap()
        .lines
        .iter()
        .map(|l| reports::tone(l))
        .collect();
    assert_eq!(tones, ["", "warn", "bad"]);
    live.lock().unwrap().pause(true);
    more.send("12-04 23:42:00.000 I/peanuts( 1234): while paused\n".into())
        .unwrap();
    wait(4);
    let seen = live.lock().unwrap().clone();
    assert_eq!((seen.lines.len(), seen.held.len()), (3, 1));
    live.lock().unwrap().pause(false);
    assert_eq!(
        live.lock().unwrap().lines.last().unwrap(),
        "12-04 23:42:00.000 I/peanuts( 1234): while paused"
    );
    let saved = tmp.join("live.txt");
    std::fs::write(&saved, live.lock().unwrap().text()).unwrap();
    assert_eq!(std::fs::read_to_string(&saved).unwrap().lines().count(), 4);
    live.lock().unwrap().clear();
    assert!(live.lock().unwrap().lines.is_empty());
    stop.store(true, Ordering::SeqCst);
    done.store(true, Ordering::SeqCst);
    follower.join().unwrap();
}

#[test]
fn a_windows_folder_called_home_keeps_its_names() {
    let text = reports::private(
        "game D:/Games/home/Zelda/game.nsp, also D:\\Games\\home\\Mario\\game.nsp\n\
         keys /home/peauser/.switch/prod.keys\n\
         /home/qname/at/the/start and \"/home/rname/quoted\"",
        &[],
        "",
    );
    assert!(text.contains("D:/Games/home/Zelda/game.nsp"), "{text}");
    assert!(text.contains(r"D:\Games\home\Mario\game.nsp"), "{text}");
    for name in ["peauser", "qname", "rname"] {
        assert!(!text.contains(name), "{name} in {text}");
    }
    assert!(
        text.contains("keys <your folder>/.switch/prod.keys"),
        "{text}"
    );
}
