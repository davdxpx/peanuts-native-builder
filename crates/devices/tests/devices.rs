// Developed by @davdxpx
//! The hub through a stand-in adb server, in a temporary folder only (tests/test_devices.py of the Python builder; its window's
//! drawing waits for the window crate).

mod common;

use ::devices::devices::{self, Hub, HubEvent};
use ::devices::inventory::{Context, Watch};
use ::devices::{Adb, transfers};
use adb::fake::{self, FakeAdb, FakeApp, FolderShell, Reply, Shell, THOR};
use adb::words;
use common::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const WIFI: &str = "192.168.1.20:5555";
const THOR_WIFI: &str =
    "192.168.1.20:5555\tdevice product:kalama model:AYN_Thor device:kalama transport_id:2\n";
const ROMS: &str = "/storage/emulated/0/Games/Peanut Roms";

/// A device's shell: who it is (getprop), its apps and their versions, its storage; the app's own side is the fake's FakeApp.
fn device(root: &Path, apps: &[(&str, &str)], game: bool, front: &str) -> Shell {
    let apps: Vec<(String, String)> = apps
        .iter()
        .map(|(p, v)| (p.to_string(), v.to_string()))
        .collect();
    device_with(root, Arc::new(Mutex::new(apps)), game, front)
}

/// The same with apps that change while it is plugged in (an app being installed again).
fn device_with(
    root: &Path,
    apps: Arc<Mutex<Vec<(String, String)>>>,
    game: bool,
    front: &str,
) -> Shell {
    let first = apps
        .lock()
        .unwrap()
        .first()
        .map_or(RELEASE.to_string(), |a| a.0.clone());
    let app = FakeApp::new(root, &first);
    app.set(|a| {
        a.game = game;
        if !front.is_empty() {
            a.front = front.into();
        }
    });
    fake::shell(move |transport, command| {
        let w = words::split(command).unwrap_or_default();
        if command == "getprop" {
            return Reply::out(format!(
                "[ro.serialno]: [{SERIAL}]\n[ro.product.model]: [AYN_Thor]\n[ro.product.manufacturer]: [AYN]\n\
                 [ro.build.version.release]: [13]\n[ro.soc.model]: [SM8550]\n[ro.hardware.vulkan]: [adreno]\n"
            ));
        }
        let apps = apps.lock().unwrap().clone();
        if w.len() >= 3 && w[..3] == ["pm", "list", "packages"] {
            let listed: String = apps.iter().map(|(p, _)| format!("package:{p}\n")).collect();
            return Reply::out(listed + "package:com.other\n");
        }
        if w.len() >= 3 && w[..2] == ["dumpsys", "package"] {
            let v = apps
                .iter()
                .find(|(p, _)| *p == w[2])
                .map_or("", |(_, v)| v.as_str());
            return Reply::out(format!(
                "Packages:\n  Package [{}]\n    versionCode=110 minSdk=30\n    versionName={v}\n",
                w[2]
            ));
        }
        if w.first().map(String::as_str) == Some("df") {
            return Reply::out(
                "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/fuse 488378368 273678336 214700032 57% /storage/emulated\n",
            );
        }
        app.call(transport, command)
    })
}

fn thor_shell(root: &Path) -> Shell {
    device(root, &[(RELEASE, "0.1.11")], false, "")
}

/// Look again, as the Build page's button does: the list, and each new connection probed.
fn look(hub: &mut Hub, adb: &Adb) {
    let found = adb.devices().unwrap();
    for (transport, wanted) in hub.seen(&found, false) {
        let got = devices::probe(adb, &transport, &wanted);
        hub.probed(&transport, &wanted, got);
    }
}

fn ready_events(events: &[HubEvent]) -> Vec<(String, String, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            HubEvent::DeviceReady {
                serial,
                transport,
                package,
            } => Some((serial.clone(), transport.clone(), package.clone())),
            _ => None,
        })
        .collect()
}

fn saved(data: &Path) -> Vec<serde_json::Map<String, Value>> {
    devices::load(&devices::devices_file(data))
}

fn one_card(hub: &Hub) -> devices::Card {
    let cards = hub.cards();
    assert_eq!(cards.len(), 1, "{cards:?}");
    cards.into_iter().next().unwrap()
}

#[test]
fn one_card_for_the_same_device_over_cable_and_wifi() {
    let tmp = scratch("cable-wifi");
    let data = tmp.join("data");
    let fake = FakeAdb::start(&tmp, &format!("{THOR}{THOR_WIFI}"), Some(thor_shell(&tmp)));
    let adb = fake.adb();
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &adb);
    let card = one_card(&hub);
    assert_eq!(
        (
            card.serial.as_str(),
            card.name.as_str(),
            card.seen.as_str(),
            card.state.as_str(),
            card.line.as_str()
        ),
        (SERIAL, "AYN Thor", "By cable", "ready", "Connected")
    );
    assert_eq!(
        (
            card.android.as_str(),
            card.gpu.as_str(),
            card.picture.as_str(),
            card.space.as_str()
        ),
        (
            "13",
            "SM8550 · adreno",
            "handheld",
            "204.8 GB free of 465.8 GB"
        )
    );
    let phones: Vec<_> = hub
        .phones()
        .into_iter()
        .map(|p| (p.serial, p.name))
        .collect();
    assert_eq!(
        phones,
        [
            (SERIAL.to_string(), "AYN Thor".to_string()),
            (WIFI.into(), "AYN Thor".into())
        ]
    );
    let ready = ready_events(&hub.take_events());
    assert_eq!(
        ready.len(),
        1,
        "once for the device, not for each connection"
    );
    assert!(
        ready[0] == (SERIAL.into(), SERIAL.into(), RELEASE.into())
            || ready[0] == (SERIAL.into(), WIFI.into(), RELEASE.into())
    );
    fake.set_devices_quietly(THOR_WIFI);
    look(&mut hub, &adb);
    assert_eq!(one_card(&hub).seen, "Over Wi-Fi");
    fake.set_devices_quietly("");
    look(&mut hub, &adb);
    drop(fake);
    let card = one_card(&hub);
    assert_eq!(
        (card.connected, card.state.as_str(), card.seen.as_str()),
        (false, "away", "Last seen just now")
    );
    assert_eq!(card.line, "Turn on Wireless debugging on the device");
    let records: Vec<_> = saved(&data)
        .iter()
        .map(|r| {
            ["serial", "name", "link", "app", "appVersion"]
                .map(|k| r.get(k).and_then(Value::as_str).unwrap_or("").to_string())
        })
        .collect();
    assert_eq!(
        records,
        [[SERIAL, "AYN Thor", "wifi", RELEASE, "0.1.11"].map(String::from)]
    );
    assert!(::devices::device_dir(&data, SERIAL).is_dir());
}

#[test]
fn a_device_linux_does_not_let_adb_open() {
    // Linux without the udev rules: adb lists it as "no permissions" (docs/plan/linux.md)
    let tmp = scratch("noperm");
    let data = tmp.join("data");
    let fake = FakeAdb::start(
        &tmp,
        "0123456789ABCDEF	no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:1-1 transport_id:3
",
        Some(thor_shell(&tmp)),
    );
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    let card = one_card(&hub);
    assert_eq!(
        (card.state.as_str(), card.line.as_str()),
        (
            "noperm",
            "Add the udev rules for Android, then plug it in again"
        )
    );
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:")));
    assert!(!devices::devices_file(&data).exists());
}

#[test]
fn a_device_that_has_not_allowed_this_pc() {
    let tmp = scratch("unauthorized");
    let data = tmp.join("data");
    let fake = FakeAdb::start(
        &tmp,
        "R5CT30\tunauthorized transport_id:3\n",
        Some(thor_shell(&tmp)),
    );
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    let card = one_card(&hub);
    assert_eq!(
        (
            card.name.as_str(),
            card.state.as_str(),
            card.line.as_str(),
            card.new
        ),
        (
            "A new device",
            "unauthorized",
            "Allow USB debugging on the device",
            true
        )
    );
    let phones: Vec<_> = hub
        .phones()
        .into_iter()
        .map(|p| (p.serial, p.name, p.ready))
        .collect();
    assert_eq!(
        phones,
        [("R5CT30".to_string(), "R5CT30".to_string(), false)]
    );
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:")));
    assert!(
        !devices::devices_file(&data).exists(),
        "a device that never allowed this PC gets no record"
    );
    assert!(!hub.panel().open);
}

#[test]
fn a_running_server_is_used_and_the_bundled_one_starts_only_when_none_answers() {
    let tmp = scratch("follow");
    let fake = FakeAdb::start(&tmp, THOR, Some(thor_shell(&tmp)));
    let (started, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let mut seen = Vec::new();
    devices::follow(
        &fake.adb(),
        || {
            started.fetch_add(1, Ordering::SeqCst);
            false
        },
        || stop.load(Ordering::SeqCst),
        |found, gone| {
            seen.push((
                found.into_iter().map(|d| d.serial).collect::<Vec<_>>(),
                gone,
            ));
            stop.store(true, Ordering::SeqCst);
        },
    );
    assert_eq!(started.load(Ordering::SeqCst), 0);
    assert_eq!(seen, [(vec![SERIAL.to_string()], false)]);
    drop(fake);

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (started, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let mut gone = false;
    devices::follow(
        &Adb::at(port),
        || {
            started.fetch_add(1, Ordering::SeqCst);
            false
        },
        || stop.load(Ordering::SeqCst),
        |_, g| {
            gone = g;
            stop.store(true, Ordering::SeqCst);
        },
    );
    assert_eq!(started.load(Ordering::SeqCst), 1);
    assert!(gone);
}

#[test]
fn an_app_older_than_the_control_interface_and_no_app() {
    let tmp = scratch("oldapp");
    let data = tmp.join("data");
    let mut hub = Hub::new(&data, "");
    {
        let fake = FakeAdb::start(
            &tmp,
            THOR,
            Some(device(&tmp, &[(RELEASE, "0.1.9")], false, "")),
        );
        look(&mut hub, &fake.adb());
    }
    let card = one_card(&hub);
    assert_eq!(
        (card.state.as_str(), card.line.as_str()),
        ("oldapp", "Update Peanuts Native on the device")
    );
    assert!(ready_events(&hub.take_events()).is_empty());
    hub.live.clear();
    let fake = FakeAdb::start(&tmp, THOR, Some(device(&tmp, &[], false, "")));
    look(&mut hub, &fake.adb());
    let card = one_card(&hub);
    assert_eq!(
        (
            card.state.as_str(),
            card.line.as_str(),
            card.app_words.as_str()
        ),
        (
            "noapp",
            "Peanuts Native is not on this device",
            "No Peanuts Native"
        )
    );
}

#[test]
fn two_apps_on_one_device() {
    let tmp = scratch("twoapps");
    let data = tmp.join("data");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(device(
            &tmp,
            &[(TEST, "0.1.11-test"), (RELEASE, "0.1.11")],
            false,
            "",
        )),
    );
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    assert_eq!(
        one_card(&hub).app,
        RELEASE,
        "the release app unless another was picked"
    );
    let labels: Vec<_> = one_card(&hub).apps.into_iter().map(|a| a.label).collect();
    assert_eq!(
        labels,
        ["Peanuts Native 0.1.11", "Peanuts Native (test) 0.1.11-test"]
    );
    hub.take_events();
    hub.choose_app(SERIAL, TEST);
    assert_eq!(one_card(&hub).app, TEST);
    assert_eq!(
        ready_events(&hub.take_events()).last().unwrap(),
        &(SERIAL.into(), SERIAL.into(), TEST.into())
    );
    hub.live.clear();
    look(&mut hub, &fake.adb()); // plugged in again: the app picked stays
    assert_eq!(one_card(&hub).app, TEST);
    assert_eq!(saved(&data)[0]["app"], json!(TEST));
}

#[test]
fn a_known_device_never_switches_apps_by_itself() {
    let tmp = scratch("lost-app");
    let data = tmp.join("data");
    let apps = Arc::new(Mutex::new(vec![
        (TEST.to_string(), "0.1.11-test".to_string()),
        (RELEASE.to_string(), "0.1.11".to_string()),
    ]));
    let fake = FakeAdb::start(&tmp, THOR, Some(device_with(&tmp, apps.clone(), false, "")));
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    hub.choose_app(SERIAL, TEST);
    hub.take_events();
    // the test app is being installed again in place: for a moment the package manager does not list it
    apps.lock().unwrap().retain(|(p, _)| p != TEST);
    hub.live.clear();
    look(&mut hub, &fake.adb());
    let card = one_card(&hub);
    assert_eq!(
        (
            card.app.as_str(),
            card.state.as_str(),
            card.line.as_str(),
            card.app_words.as_str()
        ),
        (
            TEST,
            "lostapp",
            "The app the PC looks after is not on this device",
            "Peanuts Native (test) is not on the device"
        )
    );
    assert!(
        ready_events(&hub.take_events()).is_empty(),
        "nothing goes to the release app before the user picks it"
    );
    assert_eq!(saved(&data)[0]["app"], json!(TEST));
    // listed again: its own app, without a question
    apps.lock()
        .unwrap()
        .push((TEST.to_string(), "0.1.11-test".to_string()));
    hub.live.clear();
    look(&mut hub, &fake.adb());
    assert_eq!(
        (one_card(&hub).app.as_str(), one_card(&hub).state.as_str()),
        (TEST, "ready")
    );
    assert_eq!(
        ready_events(&hub.take_events()).last().unwrap(),
        &(SERIAL.into(), SERIAL.into(), TEST.into())
    );
    // the user picks the release app: only now
    apps.lock().unwrap().retain(|(p, _)| p != TEST);
    hub.live.clear();
    look(&mut hub, &fake.adb());
    hub.take_events();
    hub.choose_app(SERIAL, RELEASE);
    assert_eq!(
        (one_card(&hub).app.as_str(), one_card(&hub).state.as_str()),
        (RELEASE, "ready")
    );
}

#[test]
fn an_install_keeps_the_app_the_device_uses() {
    let tmp = scratch("install-keeps");
    let data = tmp.join("data");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(device(
            &tmp,
            &[(TEST, "0.1.11-test"), (RELEASE, "0.1.11")],
            false,
            "",
        )),
    );
    let adb = fake.adb();
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &adb);
    hub.choose_app(SERIAL, TEST);
    // Update Peanuts Native updated the release app: the device still uses the test app
    let got = ::devices::setup::refresh(&adb, SERIAL);
    ::devices::setup::refreshed(&mut hub, SERIAL, SERIAL, got);
    assert_eq!(one_card(&hub).app, TEST);
    assert_eq!(saved(&data)[0]["app"], json!(TEST));
    // a device that had no app takes the one just installed
    let tmp = scratch("install-first");
    let data = tmp.join("data");
    let mut hub = Hub::new(&data, "");
    {
        let fake = FakeAdb::start(&tmp, THOR, Some(device(&tmp, &[], false, "")));
        look(&mut hub, &fake.adb());
    }
    assert_eq!(one_card(&hub).state, "noapp");
    let got = ::devices::setup::refresh(&adb, SERIAL);
    ::devices::setup::refreshed(&mut hub, SERIAL, SERIAL, got);
    assert_eq!(one_card(&hub).app, RELEASE);
}

fn open_app(hub: &mut Hub, adb: &Adb) {
    if let Some((transport, package)) = hub.open_app(SERIAL) {
        hub.opened(SERIAL, devices::open_app(adb, &transport, &package));
    }
}

#[test]
fn nothing_is_sent_while_a_game_runs() {
    let tmp = scratch("game");
    let data = tmp.join("data");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(device(&tmp, &[(RELEASE, "0.1.11")], true, "")),
    );
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    assert_eq!(one_card(&hub).state, "game");
    assert_eq!(
        hub.panel().rows[0].words,
        "A game is running on the AYN Thor. The PC waits until you close it."
    );
    hub.take_events();
    open_app(&mut hub, &fake.adb());
    assert_eq!(hub.busy(), "");
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:am")));
    let toasts: Vec<_> = hub
        .take_events()
        .into_iter()
        .filter_map(|e| {
            if let HubEvent::Toast(t) = e {
                Some(t)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        toasts.last().unwrap(),
        "A game is running on the device. Close it first"
    );
}

#[test]
fn nothing_is_sent_while_another_apps_game_is_in_front() {
    let tmp = scratch("front");
    let data = tmp.join("data");
    let front = format!("{TEST}/dev.nxnative.android.GameActivity");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(device(&tmp, &[(RELEASE, "0.1.11")], false, &front)),
    );
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    assert_eq!(one_card(&hub).state, "game");
    open_app(&mut hub, &fake.adb());
    assert_eq!(hub.busy(), "");
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:am")));
}

#[test]
fn open_peanuts_native_on_the_device() {
    let tmp = scratch("open");
    let data = tmp.join("data");
    let fake = FakeAdb::start(&tmp, THOR, Some(thor_shell(&tmp)));
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    open_app(&mut hub, &fake.adb());
    let sent: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("shell:am start"))
        .collect();
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].contains(&format!(
            "{RELEASE}/dev.peanuts.ctl.Command -e cmd nav -e to home"
        )),
        "{}",
        sent[0]
    );
}

#[test]
fn the_panel_says_what_the_device_needs() {
    assert_eq!(
        [0, 1, 3].map(devices::update_line),
        ["", "1 game needs an update", "3 games need an update"]
    );
    let tmp = scratch("panel");
    let data = tmp.join("data");
    let mut hub = Hub::new(&data, "");
    {
        let fake = FakeAdb::start(&tmp, THOR, Some(thor_shell(&tmp)));
        look(&mut hub, &fake.adb());
    }
    assert_eq!(hub.panel().rows[0].words, "The AYN Thor is here");
    assert_eq!(
        hub.panel().rows[0].detail,
        "Connected, Peanuts Native 0.1.11"
    );
    hub.reads_inventory = true; // the inventory follows DeviceReady
    assert_eq!(hub.panel().rows[0].words, "Looking at the AYN Thor…");
    for (count, words, lines) in [
        (0, "The AYN Thor is up to date", vec![]),
        (1, "The AYN Thor is here", vec!["1 game needs an update"]),
        (3, "The AYN Thor is here", vec!["3 games need an update"]),
    ] {
        let found = if count > 0 {
            vec![devices::update_line(count)]
        } else {
            vec![]
        };
        hub.set_findings(
            SERIAL,
            json!({"lines": found, "games": []})
                .as_object()
                .unwrap()
                .clone(),
        );
        let row = hub.panel().rows[0].clone();
        assert_eq!(
            (row.words.as_str(), row.lines.clone()),
            (
                words,
                lines.iter().map(|l| l.to_string()).collect::<Vec<_>>()
            )
        );
        assert_eq!(
            hub.panel().quiet,
            count == 0,
            "nothing to do: it closes by itself"
        );
        assert_eq!(
            one_card(&hub).line,
            lines.first().copied().unwrap_or("Up to date")
        );
    }
    assert_eq!(
        saved(&data)[0]["inventory"]["lines"],
        json!(["3 games need an update"])
    );
    hub.close_panel();
    assert!(!hub.panel().open);
}

#[test]
fn do_nothing_when_a_device_connects() {
    let tmp = scratch("nothing");
    let data = tmp.join("data");
    let fake = FakeAdb::start(&tmp, THOR, Some(thor_shell(&tmp)));
    let mut hub = Hub::new(&data, "");
    hub.on_connect = devices::NOTHING.into();
    look(&mut hub, &fake.adb());
    assert!(!hub.panel().open);
    assert!(!hub.take_events().contains(&HubEvent::Arrived));
    assert_eq!(one_card(&hub).state, "ready");
}

#[test]
fn rename_and_forget() {
    let tmp = scratch("rename");
    let data = tmp.join("data");
    let fake = FakeAdb::start(&tmp, THOR, Some(thor_shell(&tmp)));
    let mut hub = Hub::new(&data, "");
    look(&mut hub, &fake.adb());
    hub.rename(SERIAL, "  Living room Thor ");
    assert_eq!(one_card(&hub).name, "Living room Thor");
    assert_eq!(hub.phones()[0].name, "Living room Thor");
    hub.forget(SERIAL); // not while it is plugged in
    assert_eq!(hub.cards().len(), 1);
    fake.set_devices_quietly("");
    look(&mut hub, &fake.adb());
    assert_eq!(
        devices::load(&devices::devices_file(&data))[0]["name"],
        json!("Living room Thor"),
        "kept while it is away"
    );
    assert_eq!(
        Hub::new(&data, "").record(SERIAL).unwrap()["name"],
        json!("Living room Thor")
    );
    hub.forget(SERIAL);
    assert!(hub.cards().is_empty());
    assert!(saved(&data).is_empty());
    assert!(!::devices::device_dir(&data, SERIAL).exists());
    assert!(
        !fake.requests().iter().any(|r| r.contains("rm ")),
        "nothing on the device changes"
    );
}

#[test]
fn a_broken_record_file_is_set_aside() {
    let tmp = scratch("broken");
    let path = devices::devices_file(&tmp);
    write(&path, "{not json");
    assert!(devices::load(&path).is_empty());
    assert!(tmp.join("devices.json.broken").is_file());
}

#[test]
fn pairing_asks_the_server() {
    let tmp = scratch("pair");
    let fake = FakeAdb::start(&tmp, THOR, None);
    let mut hub = Hub::new(&tmp.join("data"), "");
    assert_eq!(hub.pair("12", "192.168.1.20:37123"), None); // not six digits: nothing is asked
    let request = hub.pair("123456", "192.168.1.20:37123").unwrap();
    let got = devices::pair(&fake.adb(), &request);
    hub.paired(got);
    assert_eq!(hub.busy(), "");
    let asked: Vec<_> = fake
        .requests()
        .into_iter()
        .filter(|r| r.starts_with("host:pair"))
        .collect();
    assert_eq!(asked, ["host:pair:123456:192.168.1.20:37123"]);
    let events = hub.take_events();
    assert!(events.contains(&HubEvent::Toast(
        "Type the six digits and the IP address and port the device shows".into()
    )));
    assert!(events.contains(&HubEvent::Paired(false)));
}

fn settled(events: &[HubEvent]) -> Vec<(String, String, String)> {
    events
        .iter()
        .filter_map(|e| match e {
            HubEvent::Settled {
                serial,
                transport,
                package,
            } => Some((serial.clone(), transport.clone(), package.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_inventory_fills_the_card_and_the_panel() {
    let tmp = scratch("inventory");
    let data = tmp.join("data");
    let status = json!({"app": {"version": "0.1.11", "keys": true, "firmware": true, "folders": {"game": {"path": ROMS}}}, "game": {"running": false},
        "library": [{"title_id": "0100000000A10000", "name": "Game One", "state": "ready", "pack": format!("{ROMS}/0100000000A10000-work/android-pack"),
                     "game": format!("{ROMS}/Game One [0100000000A10000][v65536].nup")},
                    {"title_id": "0100000000A20000", "name": "Game Two", "state": "build", "pack": null,
                     "game": format!("{ROMS}/Game Two [0100000000A20000][v0].nup")}]});
    let who = thor_shell(&tmp);
    let folder = FolderShell::new(&tmp, Some(status), RELEASE, false);
    let both: Shell = Arc::new(move |t: &str, c: &str| {
        let first = c.split_whitespace().next().unwrap_or("");
        if first == "getprop" || first == "pm" || c.starts_with("dumpsys package") {
            who(t, c)
        } else {
            folder.call(t, c)
        }
    });
    let at = |p: &str| tmp.join(p.trim_start_matches('/'));
    write(
        &at(&format!("{ROMS}/Game One [0100000000A10000][v65536].nup")),
        "n".repeat(4096),
    );
    write(
        &at(&format!(
            "{ROMS}/0100000000A10000-work/android-pack/pack.tsv"
        )),
        "title_id\t0100000000A10000\nversion\t65536\nmade_by\tPeanuts Native Builder 1.1.0\n",
    );
    write(
        &at(&format!("{ROMS}/Game Two [0100000000A20000][v0].nup")),
        "n",
    );
    write(&at(&format!("{ROMS}/Copy.nup.tmp")), "t".repeat(3000));
    write(&at(&format!("{ROMS}/Again.nup.tmp")), "t".repeat(100));

    let fake = FakeAdb::start(&tmp, THOR, Some(both.clone()));
    let adb = fake.adb();
    let mut hub = Hub::new(&data, "");
    let mut watch = Watch::new(&mut hub);
    let ctx = Context {
        peanuts: String::new(),
        packer: String::new(),
        chain: String::new(),
        repo: tmp.join("repo"),
        records: vec![],
        downloaded: Default::default(),
        phone_only: Arc::new(|_| String::new()),
        phone_only_batch: None,
    };
    let run_events = |hub: &mut Hub, watch: &mut Watch| -> Vec<HubEvent> {
        let events = hub.take_events();
        for e in &events {
            if let HubEvent::DeviceReady {
                serial,
                transport,
                package,
            } = e
                && let Some(job) = watch.look(serial, transport, package)
            {
                let got = watch.read(&adb, &data, &job, &ctx);
                watch.read_done(hub, &job, got);
            }
        }
        events
    };
    look(&mut hub, &adb);
    run_events(&mut hub, &mut watch);
    assert!(hub.extra[SERIAL].findings.is_some());
    assert_eq!(
        settled(&hub.take_events()),
        [(SERIAL.into(), SERIAL.into(), RELEASE.into())],
        "read, and no game runs"
    );

    watch.last.get_mut(SERIAL).unwrap().running = true; // a game ran at the last read; status.json says it was closed
    for job in watch.status_due(&hub) {
        let got = watch.read(&adb, &data, &job, &ctx);
        watch.read_done(&mut hub, &job, got);
    }
    assert_eq!(settled(&hub.take_events()).len(), 1);

    let card = one_card(&hub);
    let lines = hub.panel().rows[0].lines.clone();
    let (tmp_file, again) = (
        at(&format!("{ROMS}/Copy.nup.tmp")),
        at(&format!("{ROMS}/Again.nup.tmp")),
    );
    std::fs::write(&again, "t".repeat(200)).unwrap(); // a copy that runs again after the read: it changed
    fake::set_mtime(&again, fake::now() + 60);
    fake.set_shell(fake::files(&fake.state, Some(both))); // transfers' rm on the folder
    let job = watch.clean_up(&mut hub, SERIAL, &card.leftovers).unwrap(); // after its question: what it showed
    let got = transfers::remove(&adb, &job.transport, &job.package, &job.items, None);
    let next = watch.cleaned(&mut hub, &job, got).unwrap(); // it looks again
    let read = watch.read(&adb, &data, &next, &ctx);
    watch.read_done(&mut hub, &next, read);
    assert!(!tmp_file.exists());
    assert_eq!(hub.busy(), "");
    let names: Vec<_> = one_card(&hub)
        .leftovers
        .iter()
        .map(|x| x["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(names, ["Again.nup.tmp"]);
    assert!(again.exists(), "changed since the question: it stays");
    assert!(at(&format!("{ROMS}/Game Two [0100000000A20000][v0].nup")).exists());
    let games: Vec<_> = card
        .games
        .iter()
        .map(|g| (g["name"].as_str().unwrap(), g["state"].as_str().unwrap()))
        .collect();
    assert_eq!(games, [("Game One", "ready"), ("Game Two", "build")]);
    assert!(
        card.games[0]["line"]
            .as_str()
            .unwrap()
            .contains("Built on the PC")
    );
    let left: Vec<_> = card
        .leftovers
        .iter()
        .map(|x| (x["name"].as_str().unwrap(), x["clean"].as_bool().unwrap()))
        .collect();
    assert_eq!(left, [("Again.nup.tmp", true), ("Copy.nup.tmp", true)]);
    assert_eq!(card.leftovers[1]["stat"]["size"], json!(3000));
    assert_eq!(lines, ["1 game needs a build", "1 MB of leftovers"]);
    assert_eq!(card.line, "1 game needs a build");
    assert_eq!(
        saved(&data)[0]["inventory"]["games"][1]["state"],
        json!("build"),
        "kept while it is away"
    );
}

#[test]
fn card_shows_sd_cards_and_game_storage_free_uses_game_folder_volume() {
    let tmp = scratch("sd-storages");
    let data = tmp.join("data");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(device(&tmp, &[(RELEASE, "0.2.3")], false, "")),
    );
    let mut hub = Hub::new(&data, "0.2.3");
    look(&mut hub, &fake.adb());

    // Single SD card holding the game folder
    let spaces = vec![
        ::devices::inventory::Space {
            path: "/storage/emulated/0".into(),
            size: 128 << 30,
            free: 20 << 30,
        },
        ::devices::inventory::Space {
            path: "/storage/1234-ABCD".into(),
            size: 512 << 30,
            free: 300 << 30,
        },
    ];
    hub.set_storages(SERIAL, &spaces, "/storage/1234-ABCD/Peanut Roms");
    let card = one_card(&hub);
    assert_eq!(card.storages.len(), 2);
    assert_eq!(card.storages[0].label, "Internal storage");
    assert!(!card.storages[0].games_here);
    assert_eq!(card.storages[1].label, "SD card");
    assert!(card.storages[1].games_here);
    let rec = hub.record(SERIAL).unwrap();
    assert_eq!(devices::game_storage_free(rec), 300 << 30);

    // Two SD cards: labels include each card's folder name
    let two_sd = vec![
        spaces[0].clone(),
        spaces[1].clone(),
        ::devices::inventory::Space {
            path: "/storage/9999-EFGH".into(),
            size: 256 << 30,
            free: 100 << 30,
        },
    ];
    hub.set_storages(SERIAL, &two_sd, "/storage/9999-EFGH/Games");
    let card = one_card(&hub);
    assert_eq!(card.storages.len(), 3);
    assert_eq!(card.storages[1].label, "SD card (1234-ABCD)");
    assert_eq!(card.storages[2].label, "SD card (9999-EFGH)");
    assert!(card.storages[2].games_here);
    assert_eq!(
        devices::game_storage_free(hub.record(SERIAL).unwrap()),
        100 << 30
    );
}
