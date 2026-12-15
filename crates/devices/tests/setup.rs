// Developed by @davdxpx
//! Set up: the official app, its first start, the games and the saves, and the sheet that carries on after the cable was pulled
//! (tests/test_setup.py of the Python builder).

mod common;

use ::devices::devices::{Hub, Live};
use ::devices::setup::{self, ApkEntry, Sheet, SheetJob, TaskRow};
use ::devices::tasks::{self, Line, PlanDevice};
use ::devices::{Error, saves};
use adb::fake::{self, FakeAdb, FakeApp, Reply, Shell};
use adb::{Adb, words};
use base::Task;
use base::signature::Key;
use common::*;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::pkcs8::{EncodePublicKey, LineEnding};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PIXEL: &str = "pixel1";
const PIXEL_LINE: &str = "pixel1\tdevice product:shiba model:Pixel_8 device:shiba transport_id:2\n";
const ROMS: &str = "/storage/emulated/0/Peanut Roms";
const APK: &[u8] = b"PK\x03\x04 the official release";
const ONE: &str = "0100000000010000";
const TWO: &str = "0100000000020000";
const THREE: &str = "0100000000030000";
const FOUR: &str = "0100000000040000";

fn sha(data: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn entry() -> ApkEntry {
    setup::apk_entry(&json!({"peanuts_apk": {"name": "PeanutsNative-0.1.11.apk", "tag": "v0.1.11-1", "sha256": sha(APK)}})).unwrap()
}

/// A new phone's shell: its Peanuts Native (none, or a version), getprop, the screen in front, and the app's side of the control
/// interface (the fake's FakeApp, for the release app).
struct Phone {
    have: Mutex<String>,
    front: Mutex<String>,
    app: Arc<FakeApp>,
}

impl Phone {
    fn new(root: &Path, have: &str, game: bool) -> Arc<Self> {
        let app = FakeApp::new(root, RELEASE);
        app.set(|a| a.game = game);
        Arc::new(Self {
            have: Mutex::new(have.into()),
            front: Mutex::new(format!("{RELEASE}/dev.nxnative.android.MainActivity")),
            app,
        })
    }

    fn shell(self: &Arc<Self>) -> Shell {
        let me = self.clone();
        fake::shell(move |serial, command| {
            let w = words::split(command.split(" | ").next().unwrap()).unwrap_or_default();
            let have = me.have.lock().unwrap().clone();
            if w.len() >= 3 && w[..3] == ["pm", "list", "packages"] {
                return Reply::out(if have.is_empty() {
                    String::new()
                } else {
                    format!("package:{RELEASE}\n")
                });
            }
            if w.len() >= 3 && w[..2] == ["dumpsys", "package"] {
                return Reply::out(format!(
                    "Packages:\n  Package [{}]\n    versionName={have}\n",
                    w[2]
                ));
            }
            if w.len() >= 2 && w[..2] == ["dumpsys", "activity"] {
                return Reply::out(format!(
                    "    topResumedActivity=ActivityRecord{{428d399 u0 {} t16343}}\n",
                    me.front.lock().unwrap()
                ));
            }
            if w == ["getprop", "ro.serialno"] {
                return Reply::out(format!("{PIXEL}\n"));
            }
            if w == ["getprop"] {
                return Reply::out(format!(
                    "[ro.serialno]: [{PIXEL}]\n[ro.product.model]: [Pixel_8]\n[ro.product.manufacturer]: [Google]\n"
                ));
            }
            if w.first().map(String::as_str) == Some("monkey") {
                return Reply::out("Events injected: 1\n");
            }
            me.app.call(serial, command)
        })
    }

    fn install(self: &Arc<Self>, version: &str, answer: &str) -> adb::fake::Install {
        let (me, version, answer) = (self.clone(), version.to_string(), answer.to_string());
        Arc::new(move |_, _| {
            if answer.starts_with("Success") {
                *me.have.lock().unwrap() = version.clone();
            }
            answer.clone()
        })
    }

    /// What the user does on the device: the app's first start sets the game folder.
    fn picks_folder(&self) {
        let have = self.have.lock().unwrap().clone();
        let knows = json!({"app": {"package": RELEASE, "version": have, "folders": {"game": {"path": ROMS}}}});
        self.app
            .set(|a| a.knows = knows.as_object().unwrap().clone());
    }
}

struct Case {
    tmp: PathBuf,
    data: PathBuf,
    cached: PathBuf,
}

impl Case {
    fn new(name: &str) -> Self {
        let tmp = scratch(name);
        let data = tmp.join("data");
        let cached = data.join("setup").join(&entry().name);
        Self { tmp, data, cached }
    }

    fn fake(&self, phone: &Arc<Phone>) -> FakeAdb {
        let fake = FakeAdb::start(&self.tmp.join("device"), PIXEL_LINE, None);
        fake.set_shell(fake::files(&fake.state, Some(phone.shell())));
        fake
    }

    fn cache_apk(&self) {
        write(&self.cached, APK);
    }

    /// Step 2 with the APK from the cache, or from a "download" that gives `fetched`.
    fn app_step(&self, adb: &Adb, fetched: &[u8]) -> ::devices::Result<setup::AppStep> {
        let fetched = fetched.to_vec();
        let download = move |_url: &str, dest: &Path, sha256: &str| -> Result<PathBuf, String> {
            write(dest, &fetched);
            if sha(&fetched) != sha256 {
                let _ = std::fs::remove_file(dest);
                return Err(setup::MISMATCH.into());
            }
            Ok(dest.to_path_buf())
        };
        let folder = self.data.join("setup");
        let apk = |e: &ApkEntry| setup::get_apk(e, &folder, &download);
        setup::app_step(adb, PIXEL, &entry(), &apk, &mut |_| {})
    }
}

#[test]
fn no_app_gets_the_official_release() {
    let c = Case::new("install");
    c.cache_apk();
    let phone = Phone::new(&c.tmp.join("device"), "", false);
    let fake = c.fake(&phone);
    fake.set_install(phone.install("0.1.11", "Success\n"));
    let got = c.app_step(&fake.adb(), b"").unwrap();
    assert_eq!(
        (got.done.as_str(), got.version.as_str()),
        ("installed", "0.1.11")
    );
    let installs = fake.installs();
    assert_eq!(installs.len(), 1);
    assert_eq!(
        (installs[0].0.as_str(), installs[0].2.as_slice()),
        (PIXEL, APK)
    );
    assert_eq!(installs[0].1[..4], ["cmd", "package", "install", "-r"]);
}

#[test]
fn an_older_app_is_updated_in_place() {
    let c = Case::new("update");
    c.cache_apk();
    let phone = Phone::new(&c.tmp.join("device"), "0.1.10", false);
    let fake = c.fake(&phone);
    fake.set_install(phone.install("0.1.11", "Success\n"));
    assert_eq!(c.app_step(&fake.adb(), b"").unwrap().done, "updated");
    assert_eq!(*phone.have.lock().unwrap(), "0.1.11");
    assert!(
        fake.installs()[0].1.contains(&"-r".to_string()),
        "in place: the app's data stays"
    );
    assert!(
        !fake
            .requests()
            .iter()
            .any(|r| r.contains("uninstall") || r.contains("pm clear"))
    );
}

#[test]
fn an_app_up_to_date_gets_nothing() {
    let c = Case::new("uptodate");
    let phone = Phone::new(&c.tmp.join("device"), "0.1.11", false);
    let fake = c.fake(&phone);
    assert_eq!(c.app_step(&fake.adb(), b"").unwrap().done, "already");
    assert!(fake.installs().is_empty());
}

#[test]
fn an_app_signed_with_another_key_is_refused_and_never_uninstalled() {
    let c = Case::new("otherkey");
    c.cache_apk();
    let phone = Phone::new(&c.tmp.join("device"), "0.1.10", false);
    let fake = c.fake(&phone);
    fake.set_install(phone.install(
        "0.1.11",
        "Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Package dev.nxnative.android.peanuts signatures do not match previously installed version; ignoring!]\n",
    ));
    let e = c.app_step(&fake.adb(), b"").unwrap_err();
    assert_eq!(e, Error::Setup(setup::OTHER_KEY.into()));
    assert!(e.text().contains("never uninstalls"));
    assert_eq!(*phone.have.lock().unwrap(), "0.1.10");
    assert_eq!(fake.installs().len(), 1);
    assert!(
        !fake.requests().iter().any(|r| r.contains("uninstall")
            || r.contains("pm clear")
            || r.starts_with("shell:rm"))
    );
}

#[test]
fn a_device_without_arm_says_so() {
    let c = Case::new("abi");
    c.cache_apk();
    let phone = Phone::new(&c.tmp.join("device"), "", false);
    let fake = c.fake(&phone);
    fake.set_install(phone.install(
        "0.1.11",
        "Failure [INSTALL_FAILED_NO_MATCHING_ABIS: Failed to extract native libraries, res=-113]\n",
    ));
    assert!(
        c.app_step(&fake.adb(), b"")
            .unwrap_err()
            .text()
            .contains("64-bit ARM")
    );
}

#[test]
fn no_update_while_a_game_runs_or_the_app_builds() {
    let c = Case::new("busy");
    c.cache_apk();
    let phone = Phone::new(&c.tmp.join("device"), "0.1.10", true);
    let fake = c.fake(&phone);
    assert!(c.app_step(&fake.adb(), b"").unwrap_err().game_running());
    phone.app.set(|a| a.game = false);
    write(
        &phone.app.status,
        json!({"build": {"running": true}}).to_string(),
    );
    assert!(matches!(
        c.app_step(&fake.adb(), b""),
        Err(Error::AppBuilding(_))
    ));
    write(
        &phone.app.status,
        json!({"job": {"state": "running"}}).to_string(),
    );
    assert!(matches!(
        c.app_step(&fake.adb(), b""),
        Err(Error::AppBuilding(_))
    ));
    assert!(fake.installs().is_empty());
}

#[test]
fn a_download_that_does_not_match_is_not_installed() {
    let c = Case::new("mismatch");
    let phone = Phone::new(&c.tmp.join("device"), "", false);
    let fake = c.fake(&phone);
    fake.set_install(phone.install("0.1.11", "Success\n"));
    let e = c.app_step(&fake.adb(), b"not the apk").unwrap_err();
    assert!(e.text().contains("did not match"), "{e}");
    write(&c.cached, b"changed on the PC"); // a file in the cache that no longer matches is fetched again, and refused again
    assert!(
        c.app_step(&fake.adb(), b"not the apk")
            .unwrap_err()
            .text()
            .contains("did not match")
    );
    // the app's own check right before the install, whatever gave the file
    let wrong = c.tmp.join("wrong.apk");
    write(&wrong, b"not the apk either");
    let e = setup::app_step(
        &fake.adb(),
        PIXEL,
        &entry(),
        &|_| Ok(wrong.clone()),
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(e, Error::Setup(setup::MISMATCH.into()));
    assert!(!wrong.exists());
    assert!(fake.installs().is_empty());
}

#[test]
fn the_release_entry() {
    let e = entry();
    assert_eq!(
        e.url,
        "https://github.com/igawa6/peanuts-native/releases/download/v0.1.11-1/PeanutsNative-0.1.11.apk"
    );
    assert_eq!(e.version, "0.1.11");
    let good =
        json!({"name": "PeanutsNative-0.1.11.apk", "tag": "v0.1.11-1", "sha256": "a".repeat(64)});
    assert!(setup::apk_entry(&json!({"peanuts_apk": good})).is_some());
    let hotfix =
        json!({"name": "PeanutsNative-0.2.2.1.apk", "tag": "v0.2.2.1-1", "sha256": "a".repeat(64)});
    assert_eq!(
        setup::apk_entry(&json!({"peanuts_apk": hotfix}))
            .unwrap()
            .version,
        "0.2.2.1"
    );
    use ::devices::devices::version_of;
    assert!(
        version_of("0.2.2") < version_of("0.2.2.1") && version_of("0.2.2.1") < version_of("0.2.3")
    );
    assert_eq!(version_of("0.2.2"), version_of("0.2.2.0"));
    assert_eq!(version_of("0.1-bringup"), [0, 1, 0, 0]);
    assert!(version_of("none").is_empty());
    for (k, v) in [
        ("name", "Other.apk".to_string()),
        ("tag", "../x".into()),
        ("sha256", "A".repeat(64)),
        ("sha256", "a".repeat(63)),
    ] {
        let mut bad = good.clone();
        bad[k] = json!(v);
        assert!(
            setup::apk_entry(&json!({"peanuts_apk": bad})).is_none(),
            "{k}={v}"
        );
    }
    assert!(setup::apk_entry(&json!({"builder": "1.2.0"})).is_none());
}

/// Test keys: the builder's update keys (current, next) and one it does not carry.
fn signer(n: u8) -> SigningKey {
    SigningKey::from_slice(&[n; 32]).unwrap()
}

fn keys() -> Vec<Key> {
    [1, 2]
        .map(|n| {
            let pem = signer(n)
                .verifying_key()
                .to_public_key_pem(LineEnding::LF)
                .unwrap();
            base::signature::key(&pem).unwrap()
        })
        .to_vec()
}

fn sign(n: u8, text: &[u8]) -> Vec<u8> {
    let s: Signature = signer(n).sign(text);
    s.to_der().as_bytes().to_vec()
}

/// A builder release's release.json, as CI writes it, with or without the app.
fn release_of(builder: &str, apk: bool) -> Vec<u8> {
    let mut files = Map::new();
    for name in [
        format!("PeanutsBuilder-Setup-{builder}.exe"),
        format!("PeanutsBuilder-Windows-Portable-{builder}.zip"),
    ] {
        files.insert(name, json!("a".repeat(64)));
    }
    let mut r =
        json!({"builder": builder, "peanuts": "0.1.11", "upstream": "abd711af", "files": files});
    if apk {
        r["peanuts_apk"] =
            json!({"name": "PeanutsNative-0.1.11.apk", "tag": "v0.1.11-1", "sha256": sha(APK)});
    }
    r.to_string().into_bytes()
}

fn release_body() -> Vec<u8> {
    release_of("1.3.0", true)
}

/// GitHub's stand-in: `text` at release.json, `sig` at release.json.sig (404 for None).
fn release_with(text: Vec<u8>, sig: Option<Vec<u8>>) -> impl Fn(&str) -> setup::Got {
    move |url: &str| {
        if url.ends_with(".sig") {
            sig.clone().map_or(setup::Got::NotFound, setup::Got::Body)
        } else {
            setup::Got::Body(text.clone())
        }
    }
}

#[test]
fn the_entry_comes_from_this_builders_release() {
    let body = release_body();
    let sig = sign(1, &body);
    let asked = Mutex::new(Vec::new());
    let get = |url: &str| {
        asked.lock().unwrap().push(url.to_string());
        if url.contains("/v1.3.0/") {
            setup::Got::NotFound
        } else if url.ends_with(".sig") {
            setup::Got::Body(sig.clone())
        } else {
            setup::Got::Body(body.clone())
        }
    };
    assert_eq!(setup::fetch_entry("1.3.0", &get, &keys()).unwrap(), entry());
    assert_eq!(
        *asked.lock().unwrap(),
        [
            "https://github.com/davdxpx/peanuts-native-builder/releases/download/v1.3.0/release.json",
            setup::LATEST,
            format!("{}.sig", setup::LATEST).as_str(),
        ],
        "no release of this version yet: the latest, with its signature"
    );
    assert_eq!(
        setup::fetch_entry("", &|_| setup::Got::Offline, &keys()).unwrap_err(),
        Error::Setup(setup::OFFLINE.into())
    );
    let no_apk = release_of("1.3.0", false);
    assert_eq!(
        setup::fetch_entry(
            "1.3.0",
            &release_with(no_apk.clone(), Some(sign(1, &no_apk))),
            &keys()
        )
        .unwrap_err(),
        Error::Setup(setup::NO_APK.into())
    );
}

#[test]
fn an_older_signed_release_put_at_this_version_is_refused() {
    // a validly signed release.json of 1.2.9, served where 1.3.0's is: it would name 1.2.9's app
    let old = release_of("1.2.9", true);
    let replayed = release_with(old.clone(), Some(sign(1, &old)));
    assert_eq!(
        setup::fetch_entry("1.3.0", &replayed, &keys()).unwrap_err(),
        Error::Setup(setup::OTHER_RELEASE.into())
    );
    // signed, but not a release.json at all
    let junk = release_with(b"{}".to_vec(), Some(sign(1, b"{}")));
    assert_eq!(
        setup::fetch_entry("1.3.0", &junk, &keys()).unwrap_err(),
        Error::Setup(setup::OTHER_RELEASE.into())
    );
    // a copy run from source has no release of its own: the latest, whichever version it is
    assert_eq!(setup::fetch_entry("", &replayed, &keys()).unwrap(), entry());
}

#[test]
fn the_entry_is_taken_only_signed_with_an_update_key() {
    let body = release_body();
    let refused = |get: &dyn Fn(&str) -> setup::Got, why: &str| {
        assert_eq!(
            setup::fetch_entry("1.3.0", get, &keys()).unwrap_err(),
            Error::Setup(why.into())
        );
    };
    refused(&release_with(body.clone(), None), setup::UNSIGNED);
    refused(
        &release_with(body.clone(), Some(sign(3, &body))),
        setup::NOT_OURS,
    );
    refused(
        &release_with(body.clone(), Some(b"not DER".to_vec())),
        setup::NOT_OURS,
    );
    let mut changed = body.clone();
    changed.extend_from_slice(b" ");
    refused(
        &release_with(changed, Some(sign(1, &body))),
        setup::NOT_OURS,
    );
    let offline_sig = |url: &str| {
        if url.ends_with(".sig") {
            setup::Got::Offline
        } else {
            setup::Got::Body(release_body())
        }
    };
    refused(&offline_sig, setup::OFFLINE);
    // the next key, after a key rotation
    for n in [1, 2] {
        let got = setup::fetch_entry(
            "1.3.0",
            &release_with(body.clone(), Some(sign(n, &body))),
            &keys(),
        );
        assert_eq!(got.unwrap(), entry(), "key {n}");
    }
}

#[test]
fn waits_for_the_game_folder_and_sends_nothing_over_androids_screen() {
    let c = Case::new("firststart");
    let phone = Phone::new(&c.tmp.join("device"), "0.1.11", false);
    *phone.front.lock().unwrap() =
        "com.android.settings/.Settings$AppManageExternalStorageActivity".into(); // the permission's screen
    let fake = c.fake(&phone);
    let adb = fake.adb();
    let run = std::thread::spawn(move || {
        setup::first_start(&adb, PIXEL, RELEASE, &|| false, Duration::from_millis(50))
    });
    std::thread::sleep(Duration::from_millis(400));
    assert!(
        !fake
            .requests()
            .iter()
            .any(|r| r.starts_with("shell:am start"))
    );
    *phone.front.lock().unwrap() = format!("{RELEASE}/dev.nxnative.android.MainActivity");
    std::thread::sleep(Duration::from_millis(300));
    assert!(!run.is_finished(), "the app answers, but no folder yet");
    phone.picks_folder();
    assert_eq!(run.join().unwrap().unwrap(), ROMS);
    let sent: Vec<String> = fake
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("shell:am start"))
        .collect();
    assert!(
        sent.last()
            .unwrap()
            .contains("-e to settings -e section Library")
    );
    assert!(
        fake.requests()
            .iter()
            .any(|r| r.starts_with("shell:monkey -p dev.nxnative.android.peanuts"))
    );
}

fn record(ident: &str, app: &str, size: u64) -> Map<String, Value> {
    json!({"id": ident, "app": app, "name": format!("Game {}", &app[app.len() - 5..app.len() - 4]), "version": "1.0.0", "number": 0,
           "state": "ready", "inputsOk": true, "copySize": size, "took": null, "pack": "", "game": "", "inputs": ["x.nup"], "kind": "nup",
           "options": {}})
    .as_object()
    .unwrap()
    .clone()
}

fn pixel_device() -> PlanDevice {
    PlanDevice {
        serial: PIXEL.into(),
        name: "Pixel".into(),
        picture: "phone".into(),
        package: RELEASE.into(),
        free: 20 * GB,
        ..PlanDevice::default()
    }
}

#[test]
fn a_template_with_limited_space() {
    let thor = json!({"serial": "thor", "name": "Thor", "inventory": {"games": [
        {"title_id": FOUR, "name": "Four"}, {"title_id": ONE, "name": "One"}, {"title_id": TWO, "name": "Two"}, {"title_id": THREE, "name": "Three"}]}});
    let played = HashMap::from([
        (ONE.to_string(), 300.0),
        (TWO.to_string(), 200.0),
        (THREE.to_string(), 100.0),
    ]); // Four has no backup: it comes last
    let games = setup::template_games(thor.as_object().unwrap(), &played);
    assert_eq!(
        games
            .iter()
            .map(|g| g["title_id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [ONE, TWO, THREE, FOUR]
    );
    let records = vec![
        record("r1", ONE, 5 * GB),
        record("r2", TWO, 6 * GB),
        record("r3", THREE, 4 * GB),
    ]; // no files of Four
    let p = setup::games_plan(&pixel_device(), 64 * GB, games, &records, true);
    let lines: HashMap<&str, &Line> = p.lines.iter().map(|l| (l.title_id.as_str(), l)).collect();
    // 6.4 GB (10 % of 64 GB) stay free: One and Two fit, Three would leave less
    assert!(lines[ONE].ticked && lines[TWO].ticked);
    assert!(!lines[THREE].ticked);
    assert!(lines[THREE].can);
    assert_eq!(lines[THREE].why, "Would leave less than 10 % free");
    assert!(!(lines[FOUR].ticked || lines[FOUR].can));
    let used: u64 = p.lines.iter().filter(|l| l.ticked).map(|l| l.size).sum();
    assert!((20 * GB - used) as f64 >= 6.4 * GB as f64);
    assert!(
        tasks::summary(&p).contains("Copy 2 games (11.0 GB)"),
        "{}",
        tasks::summary(&p)
    );
    let by_hand = setup::games_plan(
        &pixel_device(),
        64 * GB,
        setup::library_games(&records),
        &records,
        false,
    );
    assert_eq!(
        by_hand
            .lines
            .iter()
            .map(|l| l.name.as_str())
            .collect::<Vec<_>>(),
        ["Game 1", "Game 2", "Game 3"]
    );
    assert!(!by_hand.lines.iter().any(|l| l.ticked));
}

#[test]
fn templates_are_the_other_known_devices() {
    let records = json!({
        "thor": {"serial": "thor", "name": "Thor", "lastSeen": 2, "inventory": {"games": [{"title_id": ONE}]}},
        "odin": {"serial": "odin", "name": "Odin", "lastSeen": 3, "inventory": {"games": [{"title_id": ONE}]}},
        "empty": {"serial": "empty", "name": "Empty", "inventory": {"games": []}},
        PIXEL: {"serial": PIXEL, "name": "Pixel"}});
    let got: Vec<(String, String)> = setup::templates(records.as_object().unwrap(), PIXEL)
        .into_iter()
        .map(|t| (t.key, t.label))
        .collect();
    assert_eq!(
        got,
        [
            ("odin".to_string(), "Like my Odin".to_string()),
            ("thor".into(), "Like my Thor".into())
        ]
    );
}

#[test]
fn a_game_that_needs_the_firmwares_fonts_says_so() {
    let line = Line {
        kind: "game".into(),
        ticked: true,
        title_id: "01008CF01BAAC000".into(),
        name: "Echoes".into(),
        ..Line::default()
    };
    let other = Line {
        title_id: ONE.into(),
        ..line.clone()
    };
    assert_eq!(
        setup::fonts_notes(&[line, other]),
        ["Echoes needs the console's own fonts. The app asks for the firmware when you start it."]
    );
}

/// Backups from the Thor of One and Two, and the Pixel's own save of One.
fn bring_my_saves(c: &Case) -> PathBuf {
    for (tid, data) in [
        (ONE, b"thor save one".as_slice()),
        (TWO, b"thor save two".as_slice()),
    ] {
        let digest = sha(data);
        write(&saves::objects(&c.data).join(&digest), data);
        base::write_json(
            &saves::store(&c.data).join(tid).join("thor").join("20261201-120000.json"),
            &json!({"title_id": tid, "serial": "thor", "package": RELEASE, "made": 1764590000.0, "changed": 1764580000.0, "why": "",
                    "files": {format!("{tid}/save.dat"): {"sha256": digest, "size": data.len(), "time": 1764580000}}}),
            1,
        )
        .unwrap();
    }
    let own = c
        .tmp
        .join("device")
        .join(saves::saves_dir(RELEASE).trim_start_matches('/'))
        .join(ONE)
        .join("save.dat");
    write(&own, b"the pixel's own save");
    own
}

fn game_lines() -> Vec<Line> {
    [ONE, TWO, THREE]
        .iter()
        .map(|t| Line {
            kind: "game".into(),
            ticked: true,
            can: true,
            title_id: t.to_string(),
            name: t.to_string(),
            serial: PIXEL.into(),
            device: "Pixel".into(),
            picture: "phone".into(),
            ..Line::default()
        })
        .collect()
}

#[test]
fn ticked_only_where_the_device_has_no_save() {
    let c = Case::new("savesticked");
    bring_my_saves(&c);
    let phone = Phone::new(&c.tmp.join("device"), "0.1.11", false);
    let fake = c.fake(&phone);
    let got: HashMap<String, Line> =
        setup::saves_lines(&fake.adb(), &c.data, PIXEL, RELEASE, &game_lines())
            .unwrap()
            .into_iter()
            .map(|l| (l.title_id.clone(), l))
            .collect();
    assert_eq!(got.len(), 2, "Three has no backup on the PC");
    assert!(!(got[ONE].ticked || got[ONE].can));
    assert!(got[TWO].ticked);
    assert_eq!(got[TWO].backup, "thor/20261201-120000");
}

#[test]
fn never_replaces_a_save() {
    let c = Case::new("savesnever");
    let own = bring_my_saves(&c);
    let lines: Vec<Line> = game_lines()[..2]
        .iter()
        .map(|l| Line {
            package: RELEASE.into(),
            kind: "saves".into(),
            backup: "thor/20261201-120000".into(),
            ..l.clone()
        })
        .collect();
    let mut n = 0;
    let made = tasks::entries(
        &tasks::Plan {
            lines,
            ..tasks::Plan::default()
        },
        &mut || {
            n += 1;
            format!("e{n}")
        },
    );
    assert_eq!(
        made.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>(),
        ["saves", "saves"]
    );
    let phone = Phone::new(&c.tmp.join("device"), "0.1.11", false);
    let fake = c.fake(&phone);
    let run = |e: &Task| {
        tasks::run(
            &fake.adb(),
            &c.data,
            e,
            PIXEL,
            None,
            None,
            &c.tmp.join("moved"),
        )
        .unwrap()
    };
    let first = run(&made[0]); // One: the device has its own save
    std::fs::create_dir_all(own.parent().unwrap().with_file_name(TWO)).unwrap();
    let second = run(&made[1]); // Two: none yet
    assert_eq!(first.state, "skipped");
    assert_eq!(std::fs::read(&own).unwrap(), b"the pixel's own save");
    assert_eq!(second.state, "done");
    assert_eq!(
        std::fs::read(own.parent().unwrap().with_file_name(TWO).join("save.dat")).unwrap(),
        b"thor save two"
    );
    assert!(
        saves::records(&c.data, ONE, PIXEL).is_empty(),
        "nothing was replaced, so nothing was kept \"before\""
    );
    assert_eq!(tasks::doing(&made[0]), "Bring my saves to the Pixel");
}

fn plug(hub: &mut Hub, fake: &FakeAdb, on: bool) {
    fake.set_devices_quietly(if on { PIXEL_LINE } else { "" });
    hub.live.retain(|(t, _)| t != PIXEL);
    if on {
        hub.live.push((
            PIXEL.into(),
            Live {
                state: "device".into(),
                serial: Some(PIXEL.into()),
                probing: false,
            },
        ));
    }
}

fn run_job(c: &Case, hub: &mut Hub, sheet: &mut Sheet, adb: &Adb, job: SheetJob) {
    match job {
        SheetJob::App { transport } => {
            let folder = c.data.join("setup");
            let never =
                |_: &str, _: &Path, _: &str| -> Result<PathBuf, String> { Err("offline".into()) };
            let apk = |e: &ApkEntry| setup::get_apk(e, &folder, &never);
            let got = setup::app_step(adb, &transport, &entry(), &apk, &mut |_| {});
            if sheet.app_done(hub, got) {
                let probe = setup::refresh(adb, &transport);
                setup::refreshed(hub, &sheet.serial.clone(), &transport, probe);
            }
        }
        SheetJob::FirstStart { transport } => {
            let got = setup::first_start(
                adb,
                &transport,
                RELEASE,
                &|| false,
                Duration::from_millis(20),
            );
            sheet.first_start_done(hub, got);
        }
        SheetJob::Saves { transport, lines } => {
            let got = setup::saves_lines(adb, &c.data, &transport, RELEASE, &lines);
            sheet.saves_done(got);
        }
    }
}

#[test]
fn a_setup_carries_on_after_the_device_comes_back() {
    let c = Case::new("sheet");
    c.cache_apk();
    let phone = Phone::new(&c.tmp.join("device"), "", false);
    let fake = c.fake(&phone);
    fake.set_install(phone.install("0.1.11", "Success\n"));
    let adb = fake.adb();
    let mut hub = Hub::new(&c.data, "");
    hub.records.insert(
        PIXEL.into(),
        json!({"serial": PIXEL, "name": "Pixel", "model": "Pixel 8", "maker": "Google", "apps": [], "app": "", "free": 20 * GB, "whole": 64 * GB}),
    );
    plug(&mut hub, &fake, true);
    assert!(hub.card(hub.record(PIXEL).unwrap()).setup);
    let mut sheet = Sheet::open(&hub, PIXEL).unwrap();
    let job = sheet.go(&hub).unwrap();
    run_job(&c, &mut hub, &mut sheet, &adb, job);
    assert_eq!(sheet.step, 3);
    assert_eq!(sheet.steps()[1].words, "Peanuts Native 0.1.11 is installed");
    assert_eq!(fake.installs().len(), 1);
    assert_eq!(
        hub.record(PIXEL).unwrap()["app"],
        json!(RELEASE),
        "its card now has the app"
    );

    let job = sheet.go(&hub).unwrap(); // the app's first start
    plug(&mut hub, &fake, false); // the cable is pulled during it
    run_job(&c, &mut hub, &mut sheet, &adb, job);
    assert!(sheet.go(&hub).is_none());
    assert_eq!((sheet.step, sheet.busy), (1, false));
    assert!(sheet.steps()[0].words.contains("carries on"));
    plug(&mut hub, &fake, true);
    let job = sheet.go(&hub).unwrap();
    run_job(&c, &mut hub, &mut sheet, &adb, job);
    assert_eq!(
        sheet.steps()[1].words,
        "Peanuts Native 0.1.11 is on it already"
    );
    let job = sheet.go(&hub).unwrap();
    assert!(matches!(job, SheetJob::FirstStart { .. }) && sheet.busy);
    phone.picks_folder();
    run_job(&c, &mut hub, &mut sheet, &adb, job);
    assert_eq!((sheet.step, sheet.busy), (4, false));
    assert_eq!(sheet.steps()[2].words, "Game folder: Peanut Roms");
    assert_eq!(fake.installs().len(), 1, "installed once");

    sheet.make_plan(&hub, &c.data, &[]);
    let job = sheet.next_to_saves(&hub).unwrap(); // no games: no saves
    run_job(&c, &mut hub, &mut sheet, &adb, job);
    assert_eq!((sheet.step, sheet.busy), (5, false));
    sheet.saves = vec![Line {
        key: format!("{PIXEL}/saves/{ONE}"),
        kind: "saves".into(),
        serial: PIXEL.into(),
        device: "Pixel".into(),
        picture: "phone".into(),
        package: RELEASE.into(),
        title_id: ONE.into(),
        name: "One".into(),
        backup: "thor/1".into(),
        ticked: true,
        can: true,
        ..Line::default()
    }];
    plug(&mut hub, &fake, false); // gone again before Start: the task waits for it
    let plan = sheet.start().unwrap();
    assert_eq!(sheet.step, 6);
    let mut n = 0;
    let made = tasks::entries(&plan, &mut || {
        n += 1;
        format!("t{n}")
    });
    sheet.started(made.iter().map(|e| e.id.clone()).collect());
    let mut rows: BTreeMap<String, TaskRow> = made
        .iter()
        .map(|e| {
            (
                e.id.clone(),
                TaskRow {
                    kind: e.kind.clone(),
                    state: "waiting".into(),
                    size: 0,
                },
            )
        })
        .collect();
    let rule = |hub: &Hub| {
        let waiting: Vec<Task> = made
            .iter()
            .map(|e| {
                let mut e = e.clone();
                e.extra.insert("state".into(), json!("waiting"));
                e
            })
            .collect();
        let connected = hub.connected().into_iter().map(|(s, _)| s).collect();
        tasks::next_steps(&waiting, &connected, 0.0)
    };
    let (start, waits, _) = rule(&hub);
    assert!(start.is_empty());
    assert_eq!(waits[&made[0].id], "Waits for the Pixel");
    sheet.tasks_changed(&rows);
    assert!(sheet.done.is_empty());
    plug(&mut hub, &fake, true);
    assert_eq!(rule(&hub).0, [made[0].id.clone()]);
    rows.get_mut(&made[0].id).unwrap().state = "done".into();
    sheet.tasks_changed(&rows);
    assert_eq!(sheet.done, "The Pixel is ready");
    assert!(sheet.steps().iter().all(|s| s.state == "done"));
}
