// Developed by @davdxpx
//! The session reports fetched from a device's storage in a temporary folder.

mod common;

use adb::fake::{self, FakeAdb, FolderShell, THOR};
use common::*;
use devices::sessions;
use serde_json::json;

const PKG: &str = TEST;

#[test]
fn a_devices_sessions_are_fetched_once_and_again_when_they_went_on() {
    let tmp = scratch("sessions");
    let root = tmp.join("device");
    let folder = root.join(format!(
        "storage/emulated/0/Android/data/{PKG}/files/reports"
    ));
    let report = |name: &str, played: u64, mtime: u64| {
        let r = json!({ "report": 1, "title_id": "0100AA0000010000", "name": "Moss Knight", "played_s": played, "fps_avg": 29.8, "fps": [30.0, 29.5] });
        let p = folder.join(name);
        write(&p, r.to_string());
        fake::set_mtime(&p, mtime);
    };
    report("0100AA0000010000-20261223-2140.json", 600, 1_798_000_000);
    report("0100AA0000010000-20261224-1320.json", 120, 1_798_060_000);
    report("latest.json", 120, 1_798_060_000);
    write(&folder.join("0100AA0000010000-20261224-1320.txt"), "words");
    let shell = FolderShell::new(&root, None, PKG, false);
    let fake = FakeAdb::start(&root, THOR, Some(shell.shell()));
    let (adb, data) = (fake.adb(), tmp.join("data"));
    let fetch = || sessions::fetch(&adb, &data, SERIAL, SERIAL, PKG).unwrap();
    assert_eq!(fetch(), 2);
    assert_eq!(fetch(), 0, "nothing new");
    report("0100AA0000010000-20261224-1320.json", 180, 1_798_060_060);
    assert_eq!(fetch(), 1, "the session went on");
    let list = sessions::list(&data, SERIAL);
    assert_eq!(list.len(), 2);
    assert_eq!(
        (&list[0]["id"], &list[0]["played"]),
        (&json!("0100AA0000010000-20261224-1320"), &json!("3 min"))
    );
    assert_eq!(list[1]["average"], "29.8");
}
