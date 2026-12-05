// Developed by @davdxpx
//! The files 1.2 left in the data folder are read as they are, and written back as 1.2 writes them: devices.json, a device's
//! copies.json and runs.json, and the saves store. The copies and runs fixtures are written by tests/fixtures/make_fixtures.py with
//! the Python builder's code; the devices and saves are pnb-core's fixtures.

mod common;

use common::*;
use pnb_devices::devices::{self, Hub};
use pnb_devices::{reports, saves, transfers};
use serde_json::json;
use std::path::{Path, PathBuf};

const ZELDA: &str = "0100F2C0115B6000";
const KART: &str = "0100152000022000";

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

fn core_data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../pnb-core/tests/fixtures/data")
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        if e.path().is_dir() {
            copy_tree(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn a_copy_record_of_1_2_is_read_and_written_as_1_2_writes_it() {
    let data = scratch("copies").join("data");
    let path = transfers::records_file(&data, SERIAL);
    write(&path, std::fs::read(fixture("copies.json")).unwrap());
    let records = transfers::read_records(&data, SERIAL);
    assert_eq!(records.games.keys().collect::<Vec<_>>(), [ZELDA, KART]);
    assert_eq!(records.speed(), Some(31457280));
    transfers::forget(&data, SERIAL, KART);
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        std::fs::read_to_string(fixture("copies.after.json")).unwrap(),
        "what 1.2's forget() leaves (1.2 on Windows ends its lines with CRLF; both read the same)"
    );
}

#[test]
fn the_runs_of_1_2_are_read_and_written_as_1_2_writes_them() {
    let data = scratch("runs").join("data");
    write(
        &reports::logs_dir(&data, SERIAL).join("runs.json"),
        std::fs::read(fixture("runs.json")).unwrap(),
    );
    let runs = reports::read_runs(&data, SERIAL);
    assert_eq!(runs.len(), 2);
    let stops = reports::stops(&data, SERIAL);
    assert_eq!(stops.keys().collect::<Vec<_>>(), [ZELDA]);
    assert_eq!(stops[ZELDA].ended_as, "native");
    reports::write_runs(&data, SERIAL, &runs).unwrap();
    assert_eq!(
        std::fs::read_to_string(reports::logs_dir(&data, SERIAL).join("runs.json")).unwrap(),
        std::fs::read_to_string(fixture("runs.json")).unwrap()
    );
}

#[test]
fn the_devices_of_1_2_keep_what_this_builder_does_not_know() {
    let data = scratch("devices").join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::copy(
        core_data().join("devices.json"),
        devices::devices_file(&data),
    )
    .unwrap();
    let before = read_json(&devices::devices_file(&data));
    let mut hub = Hub::new(&data, "0.1.12");
    let names: Vec<String> = hub.cards().into_iter().map(|c| c.name).collect();
    assert!(names.contains(&"Galaxy S23".to_string()), "{names:?}");
    hub.rename("R5CT1234ABC", "My phone");
    let mut after = read_json(&devices::devices_file(&data));
    assert_eq!(after["devices"][0]["name"], json!("My phone"));
    after["devices"][0]["name"] = before["devices"][0]["name"].clone();
    assert_eq!(
        after, before,
        "every other field as 1.2 wrote it, unknown ones too"
    );
}

#[test]
fn the_saves_of_1_2_are_listed() {
    let data = scratch("saves").join("data");
    copy_tree(&core_data().join("saves"), &saves::store(&data));
    std::fs::copy(
        core_data().join("devices.json"),
        devices::devices_file(&data),
    )
    .unwrap();
    let found = saves::backups(&data, "0100000000010000");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].id.as_str(), found[0].device.as_str()),
        ("R5CT1234ABC/1733400000", "Galaxy S23")
    );
    assert!(saves::seen(&data, "R5CT1234ABC").contains_key("0100000000010000"));
    assert!(saves::last_played(&data, "R5CT1234ABC").contains_key("0100000000010000"));
}
