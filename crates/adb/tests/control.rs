// Developed by @davdxpx
//! The app's control interface against the stand-in app (tests/test_control.py of the Python builder).

use adb::control;
use adb::fake::{self, FakeAdb, FakeApp, Reply, THOR};
use adb::{Error, words};
use serde_json::json;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const SERIAL: &str = "7f4b4626";
const TEST: &str = "dev.nxnative.android.test.peanuts";
const T: Duration = Duration::from_secs(30);

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("adb-control-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn started(name: &str) -> (PathBuf, std::sync::Arc<FakeApp>, FakeAdb) {
    let tmp = scratch(name);
    let app = FakeApp::new(&tmp, TEST);
    let fake = FakeAdb::start(&tmp, THOR, Some(app.shell()));
    (tmp, app, fake)
}

fn sent(fake: &FakeAdb, start: &str) -> Vec<String> {
    fake.requests()
        .into_iter()
        .filter(|r| r.starts_with(start))
        .collect()
}

#[test]
fn packages_release_first() {
    let (_tmp, _app, fake) = started("packages");
    assert_eq!(
        control::packages(&fake.adb(), SERIAL).unwrap(),
        [
            "dev.nxnative.android.peanuts",
            "dev.nxnative.android.test.peanuts"
        ]
    );
}

#[test]
fn a_package_manager_that_does_not_answer_is_no_empty_list() {
    let tmp = scratch("packages-busy");
    let busy = fake::shell(|_, command| {
        if command.starts_with("pm list packages") {
            Reply::new("", "Failure calling service package: Broken pipe (32)", 255)
        } else {
            Reply::out("")
        }
    });
    let fake = FakeAdb::start(&tmp, THOR, Some(busy));
    let got = control::packages(&fake.adb(), SERIAL);
    assert!(
        matches!(&got, Err(Error::Adb(t)) if t.contains("Broken pipe")),
        "{got:?}"
    );
}

#[test]
fn no_status_before_the_first_command() {
    let (_tmp, _app, fake) = started("first");
    assert_eq!(
        control::read_status(&fake.adb(), SERIAL, TEST).unwrap(),
        None
    );
}

#[test]
fn a_command_and_its_answer() {
    let (_tmp, _app, fake) = started("command");
    let adb = fake.adb();
    let last = control::send(
        &adb,
        SERIAL,
        TEST,
        "nav",
        &[
            ("to", "settings"),
            ("section", "Library"),
            ("force", "false"),
        ],
        T,
    )
    .unwrap();
    assert_eq!(last["ok"], json!(true));
    assert_eq!(
        last["data"],
        json!({"to": "settings", "section": "Library", "force": "false"})
    );
    let status = control::read_status(&adb, SERIAL, TEST).unwrap().unwrap();
    assert_eq!(status["app"]["package"], json!(TEST));
    let am = sent(&fake, "shell:am start");
    assert_eq!(am.len(), 1);
    assert!(am[0].contains(&format!("{TEST}/dev.peanuts.ctl.Command")));
}

#[test]
fn nothing_is_sent_while_a_game_runs() {
    let (_tmp, app, fake) = started("game");
    app.set(|a| a.game = true);
    let adb = fake.adb();
    assert!(control::game_running(&adb, SERIAL, TEST).unwrap());
    assert!(matches!(
        control::send(&adb, SERIAL, TEST, "status", &[], T),
        Err(Error::GameRunning(_))
    ));
    assert!(sent(&fake, "shell:am").is_empty());
}

#[test]
fn nothing_is_sent_while_another_apps_game_is_in_front() {
    let (_tmp, app, fake) = started("front");
    app.set(|a| a.front = "dev.nxnative.android.peanuts/dev.nxnative.android.GameActivity".into());
    let adb = fake.adb();
    assert!(!control::game_running(&adb, SERIAL, TEST).unwrap());
    assert!(control::game_in_front(&adb, SERIAL).unwrap());
    assert!(matches!(
        control::send(&adb, SERIAL, TEST, "scan", &[], T),
        Err(Error::GameRunning(_))
    ));
    assert!(sent(&fake, "shell:am").is_empty());
}

#[test]
fn an_app_without_the_interface() {
    let (_tmp, app, fake) = started("nocontrol");
    app.set(|a| a.has_control = false);
    assert!(matches!(
        control::send(&fake.adb(), SERIAL, TEST, "status", &[], T),
        Err(Error::NoControl(_))
    ));
}

#[test]
fn no_answer_in_time() {
    let (_tmp, app, fake) = started("noanswer");
    fake.set_shell(fake::shell(move |s, c| {
        if c.starts_with("am start") {
            Reply::out("Starting\n")
        } else {
            app.call(s, c)
        }
    }));
    let e = control::send(
        &fake.adb(),
        SERIAL,
        TEST,
        "status",
        &[],
        Duration::from_secs(1),
    )
    .unwrap_err();
    assert!(e.text().contains("no answer"), "{e}");
}

#[test]
fn an_answer_adb_may_not_read() {
    let (_tmp, app, fake) = started("closed");
    fake.set_shell(fake::shell(move |s, c| {
        if c.starts_with("cat ") {
            let path = words::split(c).unwrap()[1].clone();
            Reply::new("", format!("cat: {path}: Permission denied\n"), 1)
        } else {
            app.call(s, c)
        }
    }));
    let started = Instant::now();
    let e = control::send(
        &fake.adb(),
        SERIAL,
        TEST,
        "status",
        &[],
        Duration::from_secs(10),
    )
    .unwrap_err();
    assert!(e.text().contains("Permission denied"), "{e}");
    assert!(
        e.text()
            .contains("chmod 2770 '/storage/emulated/0/Android/data/dev.nxnative.android.test.peanuts/files/ctl'"),
        "{e}"
    );
    assert!(started.elapsed() < Duration::from_secs(5)); // said at once, not after the wait
}
