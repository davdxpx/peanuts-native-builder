// Developed by @davdxpx
//! Save backups, the keep rule, restores and Continue on another device, against a stand-in device (tests/test_saves.py of the
//! Python builder; its window's drawing waits for the window crate).

mod common;

use ::devices::Error;
use ::devices::devices::{self, Hub};
use ::devices::saves::{self, BackupRow, CarryOn, SavesModel};
use adb::control;
use adb::fake::{self, FakeAdb, FakeApp, THOR};
use chrono::TimeZone;
use common::*;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const TID: &str = "01006F8002326000";
const OTHER: &str = "0100000000B10000";
const PIXEL: &str = "R5CT30";
const GAME_IN_FRONT: &str = "dev.nxnative.android.peanuts/dev.nxnative.android.GameActivity";

fn saves_dir() -> String {
    format!("{}/saves", control::app_dir(TEST))
}

/// Local time (year, month, day, hour, minute) as seconds.
fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> f64 {
    chrono::Local
        .with_ymd_and_hms(y, mo, d, h, mi, 0)
        .earliest()
        .unwrap()
        .timestamp() as f64
}

/// A device whose storage is a temporary folder, with the app's side of the control interface; the save of one game in the app's
/// saves/ folder: two files of the first user, the device save beside it, and the app's lock file.
struct Device {
    data: PathBuf,
    app: Arc<FakeApp>,
    fake: FakeAdb,
    save: PathBuf,
}

impl Device {
    fn new(name: &str) -> Self {
        let tmp = scratch(name);
        let app = FakeApp::new(&tmp.join("device"), TEST);
        let fake = FakeAdb::start(&tmp.join("device"), THOR, None);
        fake.set_shell(fake::files(&fake.state, Some(app.shell())));
        let save = fake.path(&saves_dir());
        let me = Self {
            data: tmp.join("data"),
            app,
            fake,
            save,
        };
        me.status(json!({}));
        me.write(&format!("{TID}/save.bin"), b"first");
        me.write(&format!("{TID}/0001/slot.dat"), b"slot one");
        me.write(&format!("{TID}_device/device.bin"), b"device");
        me.write(&format!("{TID}.lock"), b"");
        me
    }

    /// What the app writes into status.json at every command; the file is there already too.
    fn status(&self, extra: Value) {
        let mut knows = serde_json::Map::new();
        knows.insert("app".into(), json!({"package": TEST, "version": "0.1.11"}));
        knows.extend(extra.as_object().unwrap().clone());
        let mut doc = serde_json::Map::new();
        doc.insert("schema".into(), json!(1));
        doc.extend(knows.clone());
        self.app.set(|a| a.knows = knows);
        write(&self.app.status, serde_json::to_string(&doc).unwrap());
    }

    fn write(&self, rel: &str, data: &[u8]) {
        write(&self.save.join(rel), data);
    }

    fn asked(&self, prefixes: &[&str]) -> Vec<String> {
        self.fake
            .requests()
            .into_iter()
            .filter(|r| prefixes.iter().any(|p| r.starts_with(p)))
            .collect()
    }

    fn pulled(&self) -> Vec<String> {
        self.asked(&["sync:RCV2 ", "sync:RECV "])
            .into_iter()
            .map(|r| r.split_once(' ').unwrap().1.to_string())
            .collect()
    }

    /// What was written on the device, but the PC link's pc.json, which it keeps fresh beside any save work.
    fn sent(&self) -> Vec<String> {
        self.asked(&["sync:SND2 ", "sync:SEND "])
            .into_iter()
            .filter(|r| !r.contains("/ctl/pc.json"))
            .map(|r| r.split_once(' ').unwrap().1.to_string())
            .collect()
    }

    fn backup(&self) -> ::devices::Result<saves::BackedUp> {
        saves::backup(&self.fake.adb(), &self.data, SERIAL, TEST, None, "")
    }

    fn put(&self, ident: &str) -> ::devices::Result<saves::Put> {
        saves::put(&self.fake.adb(), &self.data, SERIAL, TEST, TID, ident)
    }

    fn seen_id(&self, serial: &str) -> String {
        saves::seen(&self.data, serial)[TID].id.clone().unwrap()
    }

    /// The Thor's save was backed up and given to the Pixel, which played on; the Thor holds that save again. One storage stands for
    /// both devices: the device's serial the PC reads is swapped. Returns (the Thor's backup, the Pixel's newer one).
    fn played_on_the_pixel(&self) -> (String, String) {
        let adb = self.fake.adb();
        self.backup().unwrap();
        let thor = self.seen_id(SERIAL);
        saves::put_as(&adb, &self.data, SERIAL, TEST, PIXEL, TID, &thor).unwrap();
        later(
            &self.save.join(TID).join("save.bin"),
            b"played on the Pixel",
        );
        let pixel = saves::backup_as(&adb, &self.data, SERIAL, TEST, PIXEL, None, "")
            .unwrap()
            .made[0]
            .id
            .clone();
        self.put(&thor).unwrap(); // the Thor's own save, as it was when the PC last saw it
        assert_eq!(self.seen_id(SERIAL), thor);
        assert_eq!(self.seen_id(PIXEL), pixel);
        (thor, pixel)
    }

    /// The Thor connects: its backup, then the question due for the game.
    fn look(&self) -> Option<saves::Offer> {
        let was = saves::seen(&self.data, SERIAL);
        let looked = self.backup().unwrap().looked;
        saves::offer(&self.data, SERIAL, TID, was.get(TID), &looked[TID])
    }

    fn names(&self, devices: &[(&str, &str)]) {
        let records: Vec<_> = devices
            .iter()
            .map(|(s, n)| json!({"serial": s, "name": n}).as_object().unwrap().clone())
            .collect();
        devices::save(&devices::devices_file(&self.data), &records).unwrap();
    }
}

fn objects(data: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(saves::objects(data))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect()
}

fn files_of(b: &saves::Backup) -> BTreeSet<String> {
    b.files().keys().cloned().collect()
}

#[test]
fn a_first_backup_and_a_second_that_stores_only_what_changed() {
    let d = Device::new("first");
    d.write(&format!("{TID}.old/save.bin"), b"the app's own journal"); // beside the save, never part of it
    let made = d.backup().unwrap().made;
    assert_eq!(made.len(), 1);
    assert_eq!(
        files_of(&made[0]),
        BTreeSet::from([
            format!("{TID}/0001/slot.dat"),
            format!("{TID}/save.bin"),
            format!("{TID}_device/device.bin")
        ])
    );
    assert_eq!(d.pulled().len(), 3);
    for (rel, f) in made[0].files() {
        let sha = f["sha256"].as_str().unwrap();
        assert_eq!(
            std::fs::read(saves::objects(&d.data).join(sha)).unwrap(),
            std::fs::read(d.save.join(rel)).unwrap()
        );
    }
    // shortcut: a second either way, as Windows CI once read the two stamps a second apart; find the cause if it grows
    let (changed, file) = (
        made[0].changed() as u64,
        mtime(&d.save.join(TID).join("save.bin")),
    );
    assert!(
        changed.abs_diff(file) <= 1,
        "changed {changed}, file {file}"
    );

    d.fake.clear_requests();
    assert!(
        d.backup().unwrap().made.is_empty(),
        "nothing changed: nothing hashed, nothing fetched"
    );
    assert!(d.asked(&["shell:sha256sum"]).is_empty() && d.pulled().is_empty());

    later(&d.save.join(TID).join("save.bin"), b"second");
    later(&d.save.join(TID).join("0001").join("slot.dat"), b"slot one"); // written again with the same bytes: hashed, not fetched
    d.write(&format!("{TID}/0002/slot.dat"), b"slot two");
    d.fake.clear_requests();
    let made = d.backup().unwrap().made;
    assert_eq!(made[0].files().len(), 4);
    let mut pulled = d.pulled();
    pulled.sort();
    assert_eq!(
        pulled,
        [
            format!("{}/{TID}/0002/slot.dat", saves_dir()),
            format!("{}/{TID}/save.bin", saves_dir())
        ]
    );
    assert_eq!(objects(&d.data).len(), 5, "each file once");
    assert_eq!(saves::records(&d.data, TID, SERIAL).len(), 2);

    fake::set_mtime(&d.save.join(TID).join("save.bin"), fake::now() + 600); // only its time changed: no new backup
    assert!(d.backup().unwrap().made.is_empty());
    assert_eq!(saves::records(&d.data, TID, SERIAL).len(), 2);
    d.fake.clear_requests();
    d.backup().unwrap();
    assert!(
        d.asked(&["shell:sha256sum"]).is_empty(),
        "its new time was noted"
    );
    assert!(
        !d.fake
            .requests()
            .iter()
            .any(|r| r.contains(&format!("{TID}.old")) && !r.contains("LIST"))
    );
}

#[test]
fn the_keep_rule() {
    let now = at(2026, 6, 30, 12, 0);
    let kept = [
        (at(2026, 6, 30, 9, 0), true),
        (at(2026, 6, 29, 8, 0), true),
        (at(2026, 6, 29, 20, 0), true), // the last 7 days: every one
        (at(2026, 6, 20, 9, 0), false),
        (at(2026, 6, 20, 21, 0), true),
        (at(2026, 6, 19, 10, 0), true), // up to 30 days: the last of each day
        (at(2026, 5, 10, 9, 0), false),
        (at(2026, 5, 20, 9, 0), true),
        (at(2026, 4, 2, 9, 0), true), // older: the last of each month
    ];
    let times: Vec<f64> = kept.iter().map(|k| k.0).collect();
    let mut got = saves::keep(&times, now);
    got.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut want: Vec<f64> = kept.iter().filter(|k| k.1).map(|k| k.0).collect();
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(got, want);

    let d = Device::new("keep");
    let made = d.backup().unwrap().made.remove(0);
    let folder = saves::store(&d.data).join(TID).join(SERIAL);
    let only = saves::objects(&d.data).join("0".repeat(64));
    std::fs::write(&only, b"in the dropped backup alone").unwrap();
    for (name, t, extra) in [
        (
            "20260510-090000",
            at(2026, 5, 10, 9, 0),
            json!({"x.bin": {"sha256": "0".repeat(64), "size": 27, "time": 1}}),
        ),
        ("20260520-090000", at(2026, 5, 20, 9, 0), json!({})),
    ] {
        let mut rec = made.rec.clone();
        rec.insert("made".into(), json!(t));
        let mut files = made.files().clone();
        files.extend(extra.as_object().unwrap().clone());
        rec.insert("files".into(), Value::Object(files));
        write(
            &folder.join(format!("{name}.json")),
            serde_json::to_string(&rec).unwrap(),
        );
    }
    saves::prune(&d.data, TID, SERIAL, now);
    let mut left: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .map(|e| e.path().file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    left.sort();
    let mut want = vec![
        "20260520-090000".to_string(),
        made.id.split('/').nth(1).unwrap().to_string(),
    ];
    want.sort();
    assert_eq!(left, want);
    assert!(!only.exists(), "no backup names it any more");
    assert_eq!(objects(&d.data).len(), 3);
}

#[test]
fn a_restore_backs_up_first_and_swaps() {
    let d = Device::new("restore");
    let first = d.backup().unwrap().made.remove(0);
    later(&d.save.join(TID).join("save.bin"), b"played on");
    d.write(&format!("{TID}/0003/new.dat"), b"a slot made since");
    d.fake.clear_requests();
    let chosen = saves::backups(&d.data, TID)[0].clone();
    let got = d.put(&chosen.id).unwrap();

    let before = saves::records(&d.data, TID, SERIAL).remove(0);
    assert_eq!(
        (got.from.as_str(), got.before.as_str()),
        (first.id.as_str(), before.id.as_str())
    );
    assert_eq!(before.rec["why"], json!("before"));
    let sha = before.files()[&format!("{TID}/save.bin")]["sha256"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        std::fs::read(saves::objects(&d.data).join(sha)).unwrap(),
        b"played on"
    );
    assert!(before.files().contains_key(&format!("{TID}/0003/new.dat")));
    for (rel, f) in first.files() {
        let object = saves::objects(&d.data).join(f["sha256"].as_str().unwrap());
        assert_eq!(
            std::fs::read(d.save.join(rel)).unwrap(),
            std::fs::read(object).unwrap()
        );
        assert_eq!(
            mtime(&d.save.join(rel)),
            f["time"].as_u64().unwrap(),
            "the time the save had"
        );
    }
    assert!(!d.save.join(TID).join("0003").exists());
    assert!(d.save.join(format!("{TID}.lock")).exists());
    assert!(
        !std::fs::read_dir(&d.save)
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
    );

    let sent = d.sent();
    assert_eq!(sent.len(), 3);
    let modes = d.fake.modes();
    assert!(
        sent.iter()
            .all(|p| p.contains(".tmp/") && modes[p] == 0o660),
        "never straight into the save; the app's file mode"
    );
    let mut chmod: Vec<String> = d.asked(&["shell:chmod 660 "])[0]
        .split(' ')
        .skip(2)
        .map(str::to_string)
        .collect();
    chmod.sort();
    let mut sorted = sent.clone();
    sorted.sort();
    assert_eq!(chmod, sorted, "also where adbd would leave 644");
    let root = saves_dir();
    for folder in [
        format!("{root}/{TID}.tmp"),
        format!("{root}/{TID}.tmp/0001"),
        format!("{root}/{TID}_device.tmp"),
    ] {
        assert_eq!(modes[&folder], 0o2770, "{folder}");
    }
    let order = d.asked(&[
        "shell:am start",
        "sync:RCV2 ",
        "sync:SND2 ",
        "shell:rm -rf",
        "shell:mv ",
    ]);
    assert!(
        order[0].contains("-e cmd status"),
        "the app's status written anew first"
    );
    assert!(
        order[1].starts_with(&format!("sync:RCV2 {root}/{TID}/")),
        "the device's save is backed up before anything is sent"
    );
    let swap = format!("shell:rm -rf {root}/{TID} && mv {root}/{TID}.tmp {root}/{TID}");
    let last_send = order
        .iter()
        .rposition(|r| r.starts_with("sync:SND2 "))
        .unwrap();
    assert!(order.iter().position(|r| *r == swap).unwrap() > last_send);

    d.fake.clear_requests();
    let again = d.put(&first.id).unwrap(); // the same save once more: the device's save was backed up already
    assert_eq!(again.before, "");
}

#[test]
fn a_save_from_another_device() {
    let d = Device::new("other");
    d.backup().unwrap();
    let pixel = saves::store(&d.data).join(TID).join(PIXEL);
    std::fs::rename(saves::store(&d.data).join(TID).join(SERIAL), &pixel).unwrap(); // as the Pixel made it
    for e in std::fs::read_dir(&pixel).unwrap().flatten() {
        let mut rec = read_json(&e.path());
        rec["serial"] = json!(PIXEL);
        std::fs::write(e.path(), rec.to_string()).unwrap();
    }
    d.names(&[(PIXEL, "Pixel 8"), (SERIAL, "Thor")]);
    std::fs::remove_dir_all(&d.save).unwrap(); // the Thor has no save of it, nor a saves folder
    let adb = d.fake.adb();
    assert!(!saves::has_save(&adb, SERIAL, TEST, TID).unwrap());

    let listed = saves::backups(&d.data, TID);
    let rows: Vec<(&str, usize, &str)> = listed
        .iter()
        .map(|b| (b.device.as_str(), b.count, b.why.as_str()))
        .collect();
    assert_eq!(rows, [("Pixel 8", 3, "")]);
    assert_eq!(d.put(&listed[0].id).unwrap().before, "");
    assert!(saves::has_save(&adb, SERIAL, TEST, TID).unwrap());
    assert_eq!(
        d.fake.modes()[&saves_dir()],
        0o2770,
        "the folder the PC made has the app's mode"
    );
    assert!(saves::last_played(&d.data, SERIAL).is_empty());
    d.backup().unwrap();
    assert_eq!(
        saves::last_played(&d.data, SERIAL),
        HashMap::from([(TID.to_string(), listed[0].changed)])
    );
    assert_eq!(
        saves::last_played(&d.data, PIXEL),
        HashMap::from([(TID.to_string(), listed[0].changed)])
    );
}

fn low(t: f64) -> String {
    let w = saves::when(t, None);
    let mut c = w.chars();
    c.next().unwrap().to_lowercase().collect::<String>() + c.as_str()
}

#[test]
fn continue_where_another_device_left_off() {
    let d = Device::new("continue");
    d.names(&[(PIXEL, "Pixel 8"), (SERIAL, "Thor")]);
    let (_thor, pixel) = d.played_on_the_pixel();
    let o = d.look().unwrap();
    assert_eq!(
        (
            o.kind.as_str(),
            o.theirs.id.as_str(),
            o.theirs.device.as_str(),
            o.mine.is_none()
        ),
        ("one", pixel.as_str(), "Pixel 8", true)
    );
    let words = saves::continue_words("Thor", "Zelda", &o, None);
    assert_eq!(
        words.title,
        format!(
            "Continue Zelda where you left it on the Pixel 8 ({})?",
            low(o.theirs.changed)
        )
    );
    assert_eq!(
        words.detail,
        "The Thor's save is backed up first and stays in the backups."
    );
    assert!(words.rows.is_empty());
    assert_eq!(
        d.look().unwrap().theirs.id,
        pixel,
        "asked again until it is answered"
    );

    d.fake.clear_requests();
    d.put(&pixel).unwrap(); // the yes
    assert_eq!(
        std::fs::read(d.save.join(TID).join("save.bin")).unwrap(),
        b"played on the Pixel"
    );
    assert_eq!(d.seen_id(SERIAL), pixel);
    assert!(d.look().is_none(), "the Thor holds the newest save now");
}

#[test]
fn both_devices_moved_on() {
    let d = Device::new("both");
    let (thor, pixel) = d.played_on_the_pixel();
    later(
        &d.save.join(TID).join("save.bin"),
        b"played on the Thor as well",
    );
    let o = d.look().unwrap();
    let mine = d.seen_id(SERIAL);
    assert_ne!(mine, thor);
    assert_eq!(
        (
            o.kind.as_str(),
            o.theirs.id.as_str(),
            o.mine.as_ref().unwrap().id.as_str()
        ),
        ("both", pixel.as_str(), mine.as_str())
    );
    let words = saves::continue_words("Thor", "Zelda", &o, None);
    assert_eq!(words.title, "Which save of Zelda goes on the Thor?");
    assert_eq!(
        words.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>(),
        [pixel, mine]
    );
    assert_eq!(
        words
            .rows
            .iter()
            .map(|r| r.title.clone())
            .collect::<Vec<_>>(),
        [format!("The {PIXEL}'s"), "The Thor's own".into()],
        "no name on this PC: its serial"
    );
    assert!(words.rows[1].value.ends_with("· Stays as it is"));
}

#[test]
fn nothing_is_offered_when_nothing_moved_on() {
    let d = Device::new("nothing");
    assert!(
        d.look().is_none(),
        "the first look: the PC knew no save on the Thor"
    );
    assert!(d.look().is_none(), "no other device has the game");
    let (thor, pixel) = d.played_on_the_pixel();
    saves::see(&d.data, SERIAL, TID, None, Some(&pixel));
    assert!(
        d.look().is_none(),
        "turned down: not asked again until the Pixel's save changes"
    );
    saves::put_as(&d.fake.adb(), &d.data, SERIAL, TEST, PIXEL, TID, &thor).unwrap(); // the Pixel went back to the Thor's save
    d.put(&thor).unwrap();
    assert!(d.look().is_none(), "both hold the same save");
    later(&d.save.join(TID).join("save.bin"), b"played on the Thor");
    assert!(d.look().is_none(), "only the Thor moved on");
}

#[test]
fn the_save_a_device_holds_outlives_the_keep_rule() {
    let d = Device::new("outlives");
    let made = d.backup().unwrap().made.remove(0);
    later(&d.save.join(TID).join("save.bin"), b"later");
    let newer = d.backup().unwrap().made.remove(0);
    let old = saves::store(&d.data)
        .join(TID)
        .join(format!("{}.json", made.id));
    let mut rec = read_json(&old);
    rec["made"] = json!(newer.made() - 1.0);
    std::fs::write(&old, rec.to_string()).unwrap();
    saves::see(&d.data, SERIAL, TID, Some(&made.id), None); // the Thor holds the older save of the two
    let year = newer.made() + 400.0 * 86400.0; // a year on, the rule keeps one backup of that month
    saves::prune(&d.data, TID, SERIAL, year);
    let ids = |data: &Path| {
        saves::records(data, TID, SERIAL)
            .into_iter()
            .map(|r| r.id)
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        ids(&d.data),
        BTreeSet::from([made.id.clone(), newer.id.clone()])
    );
    saves::see(&d.data, SERIAL, TID, Some(&newer.id), None);
    saves::prune(&d.data, TID, SERIAL, year);
    assert_eq!(ids(&d.data), BTreeSet::from([newer.id.clone()]));
}

#[test]
fn no_backup_and_no_restore_while_a_game_runs_or_the_app_builds() {
    let d = Device::new("busy");
    d.backup().unwrap();
    let chosen = saves::backups(&d.data, TID)[0].id.clone();
    type Make = Box<dyn Fn(&Device)>;
    let cases: [(&str, Make, bool); 4] = [
        (
            "its game runs",
            Box::new(|d: &Device| d.app.set(|a| a.game = true)),
            true,
        ),
        (
            "a game is in front",
            Box::new(|d: &Device| d.app.set(|a| a.front = GAME_IN_FRONT.into())),
            true,
        ),
        (
            "the app builds",
            Box::new(|d: &Device| d.status(json!({"build": {"running": true, "title_id": OTHER}}))),
            false,
        ),
        (
            "the app prepares",
            Box::new(|d: &Device| {
                d.status(json!({"job": {"state": "running", "title_id": OTHER}}))
            }),
            false,
        ),
    ];
    for (why, make, game) in cases {
        d.app.set(|a| {
            a.game = false;
            a.front = format!("{TEST}/dev.nxnative.android.MainActivity");
        });
        d.status(json!({}));
        later(&d.save.join(TID).join("save.bin"), why.as_bytes());
        make(&d);
        d.fake.clear_requests();
        let check = |e: Error| {
            if game {
                assert!(e.game_running(), "{why}: {e}");
            } else {
                assert!(matches!(e, Error::AppBuilding(_)), "{why}: {e}");
            }
        };
        check(d.backup().unwrap_err());
        check(d.put(&chosen).unwrap_err());
        let mut touched = d.pulled();
        touched.extend(d.sent());
        touched.extend(d.asked(&["shell:sha256sum", "shell:rm", "shell:mv", "shell:mkdir"]));
        assert!(touched.is_empty(), "{why}: {touched:?}");
        if game {
            assert!(
                d.asked(&["shell:am"]).is_empty(),
                "nothing is sent to the app while a game runs"
            );
        }
    }
    assert_eq!(saves::records(&d.data, TID, "").len(), 1);
}

#[test]
fn a_picked_save_folder_is_reported_not_guessed() {
    let d = Device::new("picked");
    d.backup().unwrap();
    later(
        &d.save.join(TID).join("save.bin"),
        b"no longer the save the game uses",
    );
    d.write(&format!("{OTHER}/save.bin"), b"other game");
    d.status(json!({"library": [
        {"title_id": TID, "name": "Picked", "picked": true, "save": "/storage/emulated/0/My saves/Picked"},
        {"title_id": OTHER, "name": "Other", "picked": false, "save": format!("{}/{OTHER}", saves_dir())}]}));
    d.fake.clear_requests();
    let made = d.backup().unwrap().made;
    assert_eq!(
        made.iter()
            .map(|r| r.rec["title_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [OTHER],
        "only saves in the app's own folder"
    );
    assert_eq!(saves::records(&d.data, TID, "").len(), 1);
    assert!(
        !d.fake.requests().iter().any(|r| r.contains("My saves")),
        "the picked folder is never read, nor searched for"
    );
    let status = read_json(&d.app.status);
    assert_eq!(
        saves::picked(status.as_object().unwrap()),
        std::collections::HashSet::from([TID.to_string()])
    );
    let e = d.put(&saves::backups(&d.data, TID)[0].id).unwrap_err();
    assert!(
        matches!(&e, Error::Save(t) if t.contains("picked in the app")),
        "{e}"
    );
    assert!(d.sent().is_empty());
}

#[test]
fn a_save_adb_may_not_read_is_reported_and_the_others_backed_up() {
    let d = Device::new("denied");
    d.backup().unwrap();
    later(
        &d.save.join(TID).join("save.bin"),
        b"written by the app with its own group",
    );
    d.fake.deny(&format!("{}/{TID}/save.bin", saves_dir())); // as on the AYN Thor: files 640 of the app's group
    d.write(&format!("{OTHER}/save.bin"), b"other game");
    let got = d.backup().unwrap();
    assert_eq!(
        got.made
            .iter()
            .map(|r| r.rec["title_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [OTHER]
    );
    assert_eq!(
        got.left.into_iter().collect::<Vec<_>>(),
        [(
            TID.to_string(),
            format!("adb may not read {TID}/save.bin on the device (Permission denied)")
        )]
    );
    assert_eq!(saves::records(&d.data, TID, "").len(), 1);
    d.fake.clear_requests();
    let e = d.put(&saves::backups(&d.data, TID)[0].id).unwrap_err(); // its save cannot be kept: nothing replaces it
    assert!(
        matches!(&e, Error::Save(t) if t.contains("could not be backed up first")),
        "{e}"
    );
    assert!(d.sent().is_empty() && d.asked(&["shell:rm", "shell:mv"]).is_empty());
}

#[test]
fn an_unfinished_change_of_the_app_or_a_damaged_backup_is_refused() {
    let d = Device::new("refused");
    let rec = d.backup().unwrap().made.remove(0);
    d.write(&format!("{TID}_device.pend1"), b"the app's journal");
    let e = d.put(&rec.id).unwrap_err();
    assert!(
        matches!(&e, Error::Save(t) if t.contains("Start the game once")),
        "{e}"
    );
    std::fs::remove_file(d.save.join(format!("{TID}_device.pend1"))).unwrap();
    let sha = rec.files()[&format!("{TID}/save.bin")]["sha256"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::write(saves::objects(&d.data).join(sha), b"broken").unwrap();
    let e = d.put(&rec.id).unwrap_err();
    assert!(matches!(&e, Error::Save(t) if t.contains("damaged")), "{e}");
    for bad in ["../x/y", &format!("{SERIAL}/nothing"), ""] {
        assert!(matches!(d.put(bad), Err(Error::Save(_))), "{bad}");
    }
    assert!(d.sent().is_empty());
    assert_eq!(
        std::fs::read(d.save.join(TID).join("save.bin")).unwrap(),
        b"first"
    );
}

#[test]
fn the_question_and_the_times() {
    let now = Some(at(2026, 12, 4, 15, 0));
    let chosen = BackupRow {
        id: String::new(),
        title_id: TID.into(),
        serial: PIXEL.into(),
        device: "Pixel".into(),
        made: 0.0,
        changed: at(2026, 12, 3, 21, 10),
        size: 0,
        count: 0,
        why: String::new(),
    };
    assert_eq!(
        saves::question("Thor", "Zelda", Some(at(2026, 12, 4, 14, 2)), &chosen, now),
        "Replace the Thor's save of Zelda (changed today 14:02) with the Pixel's from yesterday 21:10? The Thor's save stays in the backups."
    );
    assert_eq!(
        saves::question("Thor", "Zelda", None, &chosen, now),
        "Put the Pixel's save of Zelda from yesterday 21:10 on the Thor?"
    );
    assert_eq!(saves::when(at(2026, 11, 28, 9, 5), now), "28 Nov 09:05");
    assert_eq!(
        saves::when(at(2025, 11, 28, 9, 5), now),
        "28 Nov 2025 09:05"
    );
}

#[test]
fn a_device_that_settles_is_backed_up_and_its_save_put_back() {
    let d = Device::new("settles");
    let data = d.data.clone();
    d.names(&[(SERIAL, "Thor")]);
    let mut hub = Hub::new(&data, "");
    hub.live.push((
        SERIAL.into(),
        devices::Live {
            state: "device".into(),
            serial: Some(SERIAL.into()),
            probing: false,
        },
    ));
    let mut model = SavesModel::default();
    let adb = d.fake.adb();
    assert!(
        model.settled(SERIAL, SERIAL, TEST, false, true).is_none(),
        "switched off: nothing is read"
    );

    d.status(json!({"build": {"running": true}}));
    let job = model.settled(SERIAL, SERIAL, TEST, true, true).unwrap();
    let got = saves::backup_settled(&adb, &data, &job);
    assert_eq!(model.backed_up(&hub, &job, got), None);
    assert!(
        model.waiting.contains(SERIAL),
        "the app builds: it waits for the next read of the device"
    );
    d.status(json!({}));
    hub.records.insert(
        SERIAL.into(),
        json!({"serial": SERIAL, "name": "Thor", "app": TEST}),
    );
    let job = model.found(&hub, SERIAL, true).unwrap();
    let got = saves::backup_settled(&adb, &data, &job);
    model.backed_up(&hub, &job, got);
    assert_eq!(saves::records(&data, TID, "").len(), 1);
    assert!(!model.waiting.contains(SERIAL) && model.working.is_empty());
    let words = saves::summary_words(&saves::space(&data));
    assert!(
        regex::Regex::new(r"^\d+ KB · 1 backup of 1 game$")
            .unwrap()
            .is_match(&words),
        "{words}"
    );

    let rows = model.for_game(&data, SERIAL, TID).rows;
    assert_eq!(rows.len(), 1);
    assert!(
        regex::Regex::new(r"^Today \d\d:\d\d, Thor$")
            .unwrap()
            .is_match(&rows[0].title),
        "{}",
        rows[0].title
    );
    let save_time = at(2026, 12, 4, 14, 2);
    assert_eq!(
        model.ask_restore(&data, "Thor", TID, "Zelda", &rows[0].id, Some(save_time)),
        format!(
            "Replace the Thor's save of Zelda (changed {}) with the Thor's from {}? The Thor's save stays in the backups.",
            low(save_time),
            low(saves::backups(&data, TID)[0].changed)
        )
    );
    later(&d.save.join(TID).join("save.bin"), b"played on");
    let (transport, package) = model.put(&hub, SERIAL).unwrap();
    assert_eq!(model.busy, "put");
    let got = saves::put(&adb, &data, &transport, &package, TID, &rows[0].id);
    assert_eq!(
        model.put_done(&hub, SERIAL, &got),
        ("The save is on the Thor".to_string(), true)
    );
    assert_eq!(model.busy, "");
    assert_eq!(
        std::fs::read(d.save.join(TID).join("save.bin")).unwrap(),
        b"first"
    );
    let kept: Vec<bool> = model
        .for_game(&data, SERIAL, TID)
        .rows
        .iter()
        .map(|r| r.value.ends_with("Kept before a save was put on it"))
        .collect();
    assert_eq!(kept, [true, false]);

    d.status(json!({"library": [{"title_id": TID, "picked": true}]}));
    let job = model.settled(SERIAL, SERIAL, TEST, true, true).unwrap();
    let got = saves::backup_settled(&adb, &data, &job);
    model.backed_up(&hub, &job, got);
    assert!(model.for_game(&data, SERIAL, TID).picked);
}

#[test]
fn continue_is_asked_and_nothing_put_without_a_yes() {
    let d = Device::new("asked");
    let data = d.data.clone();
    d.names(&[(SERIAL, "Thor"), (PIXEL, "Pixel 8")]);
    let (_thor, pixel) = d.played_on_the_pixel();
    let mut hub = Hub::new(&data, "");
    hub.records.insert(
        SERIAL.into(),
        json!({"serial": SERIAL, "name": "Thor", "app": TEST, "inventory": {"games": [{"title_id": TID, "name": "Zelda"}]}}),
    );
    let mut model = SavesModel::default();
    let adb = d.fake.adb();
    let settle = |model: &mut SavesModel, carry_on: bool| {
        let job = model.settled(SERIAL, SERIAL, TEST, true, carry_on).unwrap();
        let got = saves::backup_settled(&adb, &data, &job);
        model.backed_up(&hub, &job, got);
    };
    d.fake.clear_requests();
    settle(&mut model, true);
    let title = &model.offers[0].words.title;
    assert!(
        regex::Regex::new(
            r"^Continue Zelda where you left it on the Pixel 8 \(today \d\d:\d\d\)\?$"
        )
        .unwrap()
        .is_match(title),
        "{title}"
    );
    assert!(d.sent().is_empty(), "asked, nothing put");

    let CarryOn::No {
        device,
        title_id,
        theirs,
    } = model.carry_on("").unwrap()
    else {
        panic!("Not now puts nothing")
    };
    saves::see(&data, &device, &title_id, None, Some(&theirs));
    assert_eq!(
        saves::seen(&data, SERIAL)[TID].no.as_deref(),
        Some(pixel.as_str())
    );
    settle(&mut model, true);
    assert!(
        model.offers.is_empty() && d.sent().is_empty(),
        "turned down: not asked again"
    );
    assert_eq!(
        std::fs::read(d.save.join(TID).join("save.bin")).unwrap(),
        b"first"
    );

    saves::see(&data, SERIAL, TID, None, Some(""));
    settle(&mut model, false);
    assert!(model.offers.is_empty(), "switched off");

    settle(&mut model, true);
    assert_eq!(model.offers[0].theirs, pixel);
    let CarryOn::Put {
        serial,
        title_id,
        ident,
    } = model.carry_on(&pixel).unwrap()
    else {
        panic!("the yes puts it")
    };
    saves::put(&adb, &data, &serial, TEST, &title_id, &ident).unwrap();
    assert_eq!(
        std::fs::read(d.save.join(TID).join("save.bin")).unwrap(),
        b"played on the Pixel"
    );
    assert_eq!(d.seen_id(SERIAL), pixel);
}
