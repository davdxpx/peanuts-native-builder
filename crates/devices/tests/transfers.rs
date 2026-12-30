// Developed by @davdxpx
//! Copies, removals and moves against a stand-in device (tests/test_transfers.py of the Python builder).

mod common;

use adb::fake::{self, FakeAdb, FakeApp, Reply, THOR};
use adb::{Adb, control};
use common::*;
use devices::Error;
use devices::transfers::{self, Confirmed, CopyOptions, MoveOptions, Progress};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const TID: &str = "0100F2C0115B6000";
const ROOT: &str = "/sdcard/Peanut Roms";

fn beside() -> String {
    format!("{ROOT}/{TID}-work/android-pack")
}

struct Case {
    tmp: PathBuf,
    data: PathBuf,
    pc: PathBuf,
    pack: PathBuf,
    nup: PathBuf,
    app: Arc<FakeApp>,
    fake: FakeAdb,
}

impl Case {
    fn new(name: &str) -> Self {
        let tmp = scratch(name);
        let pc = tmp.join("pc");
        let pack = pc.join(format!("{TID}-work")).join("android-pack");
        write(
            &pack.join("pack.tsv"),
            format!("format\t1\ntitle_id\t{TID}\n"),
        );
        for i in 0..4u64 {
            write(
                &pack.join("shaders").join(format!("{i}.bin")),
                noise(100_000 + i as usize, i + 1),
            );
        }
        let nup = pc.join(format!("Game [{TID}].nup"));
        write(&nup, noise(300_000, 99));
        write(&nup.with_extension("png"), b"\x89PNG icon");
        let device = tmp.join("device");
        let app = FakeApp::new(&device, TEST);
        let fake = FakeAdb::start(&device, THOR, None);
        fake.set_shell(fake::files(&fake.state, Some(app.shell())));
        std::fs::create_dir_all(fake.path(ROOT)).unwrap();
        let me = Self {
            data: tmp.join("data"),
            tmp,
            pc,
            pack,
            nup,
            app,
            fake,
        };
        me.status(json!({}));
        me
    }

    /// What the app knows: it writes it into status.json at every command; the file is there already too.
    fn status(&self, extra: Value) {
        let mut knows =
            json!({"app": {"package": TEST, "folders": {"game": {"path": ROOT, "free": 1}}}});
        for (k, v) in extra.as_object().unwrap() {
            knows[k] = v.clone();
        }
        let knows = knows.as_object().unwrap().clone();
        let mut doc = serde_json::Map::new();
        doc.insert("schema".into(), json!(1));
        doc.extend(knows.clone());
        self.app.set(|a| a.knows = knows);
        write(&self.app.status, serde_json::to_string(&doc).unwrap());
    }

    fn adb(&self) -> Adb {
        self.fake.adb()
    }

    fn sent(&self) -> Vec<String> {
        self.fake
            .requests()
            .into_iter()
            .filter(|r| r.starts_with("sync:SND2 ") || r.starts_with("sync:SEND "))
            .map(|r| r.split_once(' ').unwrap().1.to_string())
            .collect()
    }

    fn same(&self, local: &Path, device: &str) {
        assert_eq!(
            std::fs::read(self.fake.path(device)).unwrap(),
            std::fs::read(local).unwrap(),
            "{device}"
        );
    }

    fn copy(&self, opts: CopyOptions<'_>) -> devices::Result<transfers::Copied> {
        transfers::copy_game(
            &self.adb(),
            &self.data,
            SERIAL,
            TEST,
            &self.pack,
            Some(&self.nup),
            opts,
        )
    }
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p));
        }
        out.push(p);
    }
    out
}

#[test]
fn a_first_copy() {
    let c = Case::new("first");
    let mut steps: Vec<Progress> = Vec::new();
    let mut note = |p: &Progress| steps.push(p.clone());
    let got = c
        .copy(CopyOptions {
            progress: Some(&mut note),
            name: "the Thor".into(),
            ..CopyOptions::default()
        })
        .unwrap();
    for f in files_under(&c.pack).into_iter().filter(|p| p.is_file()) {
        let rel = f
            .strip_prefix(&c.pack)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        c.same(&f, &format!("{}/{rel}", beside()));
    }
    c.same(&c.nup, &format!("{ROOT}/Game [{TID}].nup"));
    c.same(
        &c.nup.with_extension("png"),
        &format!("{ROOT}/Game [{TID}].png"),
    );
    assert!(
        !files_under(&c.tmp.join("device"))
            .iter()
            .any(|p| p.to_string_lossy().ends_with(".tmp"))
    );
    assert_eq!(got.files, 7);
    assert!(got.scanned);
    let last = steps.last().unwrap();
    assert_eq!(last.done, last.total);
    assert!(
        c.sent()
            .iter()
            .all(|s| s.ends_with(".tmp") || s.contains(".tmp/")),
        "never straight into what the app reads"
    );
    let record =
        read_json(&transfers::records_file(&c.data, SERIAL))["games"][TID]["files"].clone();
    assert_eq!(record.as_object().unwrap().len(), 7);
    assert_eq!(
        record[format!("{}/pack.tsv", beside())]["sha256"],
        json!(devices::sha256_file(&c.pack.join("pack.tsv"), None).unwrap())
    );
}

#[test]
fn only_a_big_enough_copy_sets_the_speed() {
    let c = Case::new("speed");
    c.copy(CopyOptions::default()).unwrap();
    assert_eq!(
        transfers::read_records(&c.data, SERIAL).speed(),
        None,
        "a few KB say nothing about the cable"
    );
    std::fs::write(c.pack.join("pack.tsv"), "changed").unwrap();
    c.copy(CopyOptions {
        speed_from: 1,
        ..CopyOptions::default()
    })
    .unwrap();
    assert!(transfers::read_records(&c.data, SERIAL).speed().unwrap() > 0);
}

#[test]
fn scan_is_sent_after_the_copies() {
    let c = Case::new("scan");
    c.copy(CopyOptions::default()).unwrap();
    let order: Vec<String> = c
        .fake
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("sync:SND2 ") || r.starts_with("shell:am start"))
        .collect();
    assert!(
        order[0].contains("-e cmd status"),
        "where the app keeps things, asked before anything is sent"
    );
    assert!(
        order[1].contains("-e cmd nav"),
        "the app is opened before files go out: {order:?}"
    );
    assert!(order.last().unwrap().contains("-e cmd scan"));
    assert_eq!(
        order
            .iter()
            .filter(|r| r.starts_with("shell:am start"))
            .count(),
        3
    );
}

#[test]
fn a_second_copy_sends_only_what_changed() {
    let c = Case::new("second");
    c.copy(CopyOptions::default()).unwrap();
    later(&c.pack.join("shaders/1.bin"), noise(100_001, 42)); // same size, new bytes
    std::fs::remove_file(c.pack.join("shaders/2.bin")).unwrap();
    std::fs::write(c.pack.join("shaders/new.bin"), b"new").unwrap();
    c.fake.clear_requests();
    let got = c.copy(CopyOptions::default()).unwrap();
    let mut sent = c.sent();
    sent.sort();
    assert_eq!(
        sent,
        [
            format!("{}.tmp/shaders/1.bin", beside()),
            format!("{}.tmp/shaders/new.bin", beside())
        ]
    );
    assert_eq!(got.files, 2);
    let b = beside();
    assert!(
        c.fake
            .requests()
            .contains(&format!("shell:rm -rf '{b}.tmp' && cp -a '{b}' '{b}.tmp'"))
    );
    c.same(&c.pack.join("shaders/1.bin"), &format!("{b}/shaders/1.bin"));
    assert!(!c.fake.path(&format!("{b}/shaders/2.bin")).exists());
    c.fake.clear_requests();
    assert_eq!(
        c.copy(CopyOptions::default()).unwrap().files,
        0,
        "nothing changed: nothing sent"
    );
    assert!(
        !c.fake
            .requests()
            .iter()
            .any(|r| r.starts_with("shell:sha256sum")),
        "judged by the record alone"
    );
}

#[test]
fn files_already_there_are_checked_by_their_hash() {
    let c = Case::new("hash");
    c.copy(CopyOptions::default()).unwrap();
    std::fs::remove_file(transfers::records_file(&c.data, SERIAL)).unwrap();
    c.fake.clear_requests();
    assert_eq!(c.copy(CopyOptions::default()).unwrap().files, 0);
    assert!(
        c.fake
            .requests()
            .iter()
            .any(|r| r.starts_with("shell:sha256sum"))
    );
}

#[test]
fn a_stopped_copy_carries_on() {
    let c = Case::new("stopped");
    c.copy(CopyOptions::default()).unwrap();
    for i in 0..4u64 {
        later(
            &c.pack.join("shaders").join(format!("{i}.bin")),
            noise(100_000 + i as usize, i + 50),
        );
    }
    let b = beside();
    let old = std::fs::read(c.fake.path(&format!("{b}/shaders/0.bin"))).unwrap();
    let before = c.sent().len();
    let stop = || c.sent().len() - before >= 2; // a cable pulled after the second file
    assert_eq!(
        c.copy(CopyOptions {
            stop: Some(&stop),
            ..CopyOptions::default()
        })
        .unwrap_err(),
        Error::Stopped
    );
    assert_eq!(
        std::fs::read(c.fake.path(&format!("{b}/shaders/0.bin"))).unwrap(),
        old,
        "the app still sees the whole old pack"
    );
    assert!(c.fake.path(&format!("{b}.tmp")).is_dir());
    c.fake.clear_requests();
    let got = c.copy(CopyOptions::default()).unwrap();
    assert!(
        got.files < 4,
        "what was sent before the stop is not sent again"
    );
    for i in 0..4 {
        c.same(
            &c.pack.join("shaders").join(format!("{i}.bin")),
            &format!("{b}/shaders/{i}.bin"),
        );
    }
    assert!(!c.fake.path(&format!("{b}.tmp")).exists());
}

#[test]
fn the_apps_own_pack_is_replaced() {
    let c = Case::new("own");
    let own = format!("{}/packs/{TID}", control::app_dir(TEST));
    c.status(json!({"library": [{"title_id": TID, "game": format!("{ROOT}/Old name [{TID}].nup"), "pack": own}]}));
    c.copy(CopyOptions::default()).unwrap();
    c.same(&c.pack.join("pack.tsv"), &format!("{own}/pack.tsv"));
    c.same(&c.nup, &format!("{ROOT}/Old name [{TID}].nup")); // the game stays where the app has it
    assert!(!c.fake.path(&beside()).exists());
}

#[test]
fn the_app_is_asked_where_its_pack_is() {
    let c = Case::new("asked");
    std::fs::remove_file(&c.app.status).unwrap(); // an app that only played has written no status.json
    let build = format!("/sdcard/Games/builds/{TID}/pack");
    let knows = json!({"app": {"package": TEST, "folders": {"game": {"path": ROOT}}}, "library": [{"title_id": TID, "pack": build}]});
    c.app.set(|a| a.knows = knows.as_object().unwrap().clone());
    write(&c.fake.path(&build).join("old.bin"), b"old");
    let got = c.copy(CopyOptions::default()).unwrap();
    c.same(&c.pack.join("pack.tsv"), &format!("{build}/pack.tsv"));
    assert!(!c.fake.path(&format!("{build}/old.bin")).exists());
    assert!(!c.fake.path(&beside()).exists());
    assert_eq!((got.asked, got.note.as_str()), (true, ""));
}

#[test]
fn without_an_answer_the_pack_goes_beside_the_game_and_says_so() {
    let c = Case::new("beside");
    std::fs::remove_file(&c.app.status).unwrap();
    c.app.set(|a| a.has_control = false);
    let got = c.copy(CopyOptions::default()).unwrap();
    c.same(&c.pack.join("pack.tsv"), &format!("{}/pack.tsv", beside()));
    assert!(!got.asked);
    assert!(got.note.contains("beside the game"));
}

#[test]
fn with_another_apps_game_in_front_the_file_as_it_is() {
    let c = Case::new("front");
    let own = format!("{}/packs/{TID}", control::app_dir(TEST));
    c.status(json!({"library": [{"title_id": TID, "pack": own}]}));
    c.app
        .set(|a| a.front = "dev.nxnative.android.peanuts/dev.nxnative.android.GameActivity".into());
    let got = c.copy(CopyOptions::default()).unwrap();
    c.same(&c.pack.join("pack.tsv"), &format!("{own}/pack.tsv"));
    assert_eq!((got.asked, got.scanned), (false, false));
    assert!(
        !c.fake
            .requests()
            .iter()
            .any(|r| r.starts_with("shell:am start")),
        "no command to any app"
    );
}

#[test]
fn not_enough_space() {
    let c = Case::new("space");
    c.fake.set_free(500_000);
    let e = c
        .copy(CopyOptions {
            name: "the Thor".into(),
            ..CopyOptions::default()
        })
        .unwrap_err();
    let re = regex::Regex::new(r"^Needs \d+ MB more on the Thor$").unwrap();
    assert!(
        matches!(e, Error::NoRoom { .. }) && re.is_match(e.text()),
        "{e}"
    );
    assert!(c.sent().is_empty());
}

#[test]
fn a_refused_device_path() {
    let c = Case::new("refused");
    c.status(json!({"library": [{"title_id": TID, "pack": "/sdcard/../data/x"}]}));
    let e = c.copy(CopyOptions::default()).unwrap_err();
    assert!(
        matches!(&e, Error::Transfer(t) if t.contains("refused")),
        "{e}"
    );
    assert!(c.sent().is_empty());
    for bad in [
        "sdcard/a/b",
        "/sdcard/a",
        "/sdcard//b/c",
        "/sdcard/a/./c",
        "/sdcard/a/b\n",
    ] {
        assert!(
            matches!(transfers::device_path(bad, 3), Err(Error::Transfer(_))),
            "{bad:?}"
        );
    }
    assert_eq!(
        transfers::device_path("/sdcard/Peanut Roms/x", 3).unwrap(),
        "/sdcard/Peanut Roms/x"
    );
}

#[test]
fn nothing_while_a_game_runs() {
    let c = Case::new("game");
    c.app.set(|a| a.game = true);
    assert!(c.copy(CopyOptions::default()).unwrap_err().game_running());
    assert!(c.sent().is_empty());
}

#[test]
fn a_low_battery_asks_first() {
    let c = Case::new("battery");
    c.fake.set_battery(12, 3);
    let e = c
        .copy(CopyOptions {
            big: 1000,
            ..CopyOptions::default()
        })
        .unwrap_err();
    assert!(
        matches!(&e, Error::LowBattery(t) if t.contains("12 %")),
        "{e}"
    );
    assert!(c.sent().is_empty());
    c.copy(CopyOptions {
        big: 1000,
        battery_ok: true,
        ..CopyOptions::default()
    })
    .unwrap();
    c.same(&c.nup, &format!("{ROOT}/Game [{TID}].nup"));
}

#[test]
fn removing_only_what_was_confirmed() {
    let c = Case::new("remove");
    c.copy(CopyOptions::default()).unwrap();
    let adb = c.adb();
    let (nup, png) = (
        format!("{ROOT}/Game [{TID}].nup"),
        format!("{ROOT}/Game [{TID}].png"),
    );
    let confirmed: Vec<Confirmed> = [&nup, &png]
        .iter()
        .map(|p| {
            let st = adb.stat(SERIAL, p).unwrap().unwrap();
            Confirmed {
                path: p.to_string(),
                size: st.size,
                mtime: st.mtime,
            }
        })
        .collect();
    std::fs::write(c.fake.path(&png), b"changed since").unwrap();
    assert_eq!(
        transfers::remove(&adb, SERIAL, TEST, &confirmed, None).unwrap(),
        std::slice::from_ref(&nup)
    );
    assert!(!c.fake.path(&nup).exists());
    assert!(
        c.fake.path(&png).exists(),
        "changed after it was confirmed: left alone"
    );
    let saves = format!("{}/saves/{TID}", control::app_dir(TEST));
    std::fs::create_dir_all(c.fake.path(&saves)).unwrap();
    for path in [
        saves.clone(),
        format!("{}/saves", control::app_dir(TEST)),
        "/sdcard/DCIM/Camera".into(),
    ] {
        let e = transfers::remove(
            &adb,
            SERIAL,
            TEST,
            &[Confirmed {
                path,
                size: 0,
                mtime: 0,
            }],
            None,
        )
        .unwrap_err();
        assert!(matches!(e, Error::Transfer(_)), "{e}");
    }
    assert!(c.fake.path(&saves).is_dir());
}

#[test]
fn a_move_whose_check_fails_keeps_the_file() {
    let c = Case::new("move");
    for (i, name) in ["good.nsp", "bad.xci"].iter().enumerate() {
        std::fs::write(
            c.fake.path(&format!("{ROOT}/{name}")),
            noise(200_000, 7 + i as u64),
        )
        .unwrap();
    }
    let files_shell = c.fake.shell();
    c.fake.set_shell(fake::shell(move |serial, command| {
        let r = files_shell(serial, command);
        let out: String = r
            .out
            .lines()
            .map(|l| {
                if l.ends_with("bad.xci") {
                    format!("{}{}\n", "0".repeat(64), &l[64..])
                } else {
                    format!("{l}\n")
                }
            })
            .collect();
        Reply::new(out, r.err, r.code)
    }));
    let moved_to = c.pc.join("Moved from devices");
    let got = transfers::move_to_pc(
        &c.adb(),
        SERIAL,
        &[format!("{ROOT}/good.nsp"), format!("{ROOT}/bad.xci")],
        &moved_to,
        MoveOptions::default(),
    )
    .unwrap();
    let seen: Vec<(String, bool)> = got
        .iter()
        .map(|o| {
            (
                o.pc.file_name().unwrap().to_string_lossy().into_owned(),
                o.ok,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [("good.nsp".to_string(), true), ("bad.xci".into(), false)]
    );
    assert_eq!(
        std::fs::read(moved_to.join("good.nsp")).unwrap(),
        std::fs::read(c.fake.path(&format!("{ROOT}/good.nsp"))).unwrap()
    );
    assert!(!moved_to.join("bad.xci").exists());
    assert!(c.fake.path(&format!("{ROOT}/bad.xci")).exists());
    assert!(
        c.fake.path(&format!("{ROOT}/good.nsp")).exists(),
        "removing is the caller's question"
    );
    assert_eq!(
        transfers::removal_question(&got, "the Thor"),
        "Remove 1 MB of game files from the Thor? The PC has a checked copy."
    );
}

#[test]
fn a_move_without_room_on_the_pc_does_not_start() {
    let c = Case::new("moveroom");
    std::fs::write(c.fake.path(&format!("{ROOT}/big.nsp")), vec![b'x'; 1000]).unwrap();
    let e = transfers::move_to_pc(
        &c.adb(),
        SERIAL,
        &[format!("{ROOT}/big.nsp")],
        &c.pc.join("moved"),
        MoveOptions {
            free: Some(10),
            ..MoveOptions::default()
        },
    )
    .unwrap_err();
    assert!(e.text().contains("more on the PC"), "{e}");
    assert!(
        !c.fake
            .requests()
            .iter()
            .any(|r| r.starts_with("sync:RCV2") || r.starts_with("sync:RECV"))
    );
}

#[test]
fn a_broken_record_is_set_aside() {
    let c = Case::new("brokenrecord");
    let path = transfers::records_file(&c.data, SERIAL);
    write(&path, "{");
    assert!(transfers::read_records(&c.data, SERIAL).games.is_empty());
    assert!(path.with_file_name("copies.json.broken").is_file());
    c.copy(CopyOptions::default()).unwrap();
    transfers::forget(&c.data, SERIAL, TID);
    assert!(transfers::read_records(&c.data, SERIAL).games.is_empty());
}

#[test]
fn the_speed_words() {
    let p = |speed: f64, left: Option<f64>| Progress {
        step: "copy".into(),
        speed,
        left,
        ..Progress::default()
    };
    assert_eq!(
        transfers::speed_words(&p(31.0 * 1_048_576.0, Some(90.0))),
        "31 MB/s · 2 min left"
    );
    assert_eq!(
        transfers::speed_words(&p(31.0 * 1_048_576.0, Some(0.4))),
        "31 MB/s · 1 s left"
    );
    assert_eq!(transfers::speed_words(&p(0.0, None)), "");
}

#[test]
fn a_failed_check_removes_corrupt_tmp() {
    let c = Case::new("corrupt-tmp");
    let remote = format!("{ROOT}/Game [{TID}].nup");
    let tmp = format!("{remote}.tmp");
    // Corrupt the device's sha256sum answer for the single-file .nup.tmp so check() fails.
    let base_shell = fake::files(&c.fake.state, Some(c.app.shell()));
    let bad_tmp = tmp.clone();
    c.fake.set_shell(fake::shell(move |serial, command| {
        if command.starts_with("sha256sum ") && command.contains(&bad_tmp) {
            return Reply::out(format!("{}  {bad_tmp}\n", "0".repeat(64)));
        }
        base_shell(serial, command)
    }));
    let err = c.copy(CopyOptions::default()).unwrap_err();
    assert!(
        err.text().contains("The copy on the device is not right"),
        "{err}"
    );
    assert!(
        !c.fake.path(&tmp).exists(),
        "corrupt .tmp should be removed after verification failure"
    );
}

#[test]
fn a_second_copy_skips_rehash_when_device_ignores_mtime() {
    let c = Case::new("ignore-mtime");
    c.fake.set_ignore_mtime(true);
    fake::set_mtime(&c.nup, 1_700_000_000);
    c.copy(CopyOptions::default()).unwrap();
    c.fake.clear_requests();
    let got = c.copy(CopyOptions::default()).unwrap();
    assert_eq!(got.files, 0);
    assert!(
        !c.fake
            .requests()
            .iter()
            .any(|r| r.starts_with("shell:sha256sum")),
        "should reuse recorded device mtime instead of re-hashing: {:?}",
        c.fake.requests()
    );
}

#[test]
fn remove_matches_a_file_larger_than_4_gib() {
    let c = Case::new("remove-big");
    let big: u64 = 5_780_000_000;
    let remote = format!("{ROOT}/Game [{TID}].nup");
    let local = c.fake.path(&remote);
    write(&local, b"placeholder");
    fake::set_mtime(&local, 1_700_000_000);
    c.fake.set_size(&remote, big);
    let item = Confirmed {
        path: remote.clone(),
        size: big,
        mtime: 1_700_000_000,
    };
    let gone = transfers::remove(&c.adb(), SERIAL, TEST, &[item], None).unwrap();
    assert_eq!(gone, vec![remote]);
    assert!(!local.exists());
}

#[test]
fn a_copy_goes_to_the_app_the_pc_looks_after_and_never_to_another() {
    let apps = vec![RELEASE.to_string(), TEST.to_string()];
    assert_eq!(
        transfers::copy_app(&apps, Some(TEST)).as_deref(),
        Some(TEST)
    );
    assert_eq!(
        transfers::copy_app(&apps, None).as_deref(),
        Some(RELEASE),
        "a device the PC does not know yet: the release app first"
    );
    assert_eq!(
        transfers::copy_app(&apps, Some("")).as_deref(),
        Some(RELEASE)
    );
    assert_eq!(
        transfers::copy_app(&[RELEASE.to_string()], Some(TEST)),
        None,
        "its own app is not on it: nothing goes to the release app"
    );
    assert_eq!(transfers::copy_app(&[], None).as_deref(), Some(RELEASE));
}

#[test]
fn managed_normalizes_sdcard_and_self_primary_paths() {
    let st = json!({ "app": { "folders": { "game": { "path": "/sdcard/Peanut Roms/" } } } })
        .as_object()
        .cloned()
        .unwrap();
    let got = transfers::managed(TEST, Some(&st));
    assert_eq!(got[0], "/storage/emulated/0/Peanut Roms");
    assert_eq!(
        got[1],
        format!("/storage/emulated/0/Android/data/{TEST}/files")
    );

    let st2 =
        json!({ "app": { "folders": { "game": { "path": "/storage/self/primary/Games" } } } })
            .as_object()
            .cloned()
            .unwrap();
    assert_eq!(
        transfers::managed(TEST, Some(&st2))[0],
        "/storage/emulated/0/Games"
    );
}

#[test]
fn copy_game_stores_records_under_record_serial() {
    let c = Case::new("recordserial");
    let opts = CopyOptions {
        record_serial: "REAL-SERIAL-123".into(),
        ..CopyOptions::default()
    };
    c.copy(opts).unwrap();
    assert!(
        !transfers::read_records(&c.data, "REAL-SERIAL-123")
            .games
            .is_empty()
    );
    assert!(transfers::read_records(&c.data, SERIAL).games.is_empty());
}
