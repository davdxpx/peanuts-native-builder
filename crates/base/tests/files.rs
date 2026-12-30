// Developed by @davdxpx
//! Every file the Python builder writes (tests/fixtures, made by make_fixtures.py) is read, written back and compared field for
//! field, unknown fields included. Then the broken files.

use base::*;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

fn fixture(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(rel)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("base-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// Reads a fixture with `load`, writes it with `save` and checks the result is the same JSON, and as ASCII as Python's.
fn round_trip<T>(rel: &str, load: impl Fn(&Path) -> T, save: impl Fn(&T, &Path)) -> T {
    let out = scratch(&rel.replace(['/', '.'], "-")).join("out.json");
    let read = load(&fixture(rel));
    save(&read, &out);
    assert_eq!(
        json(&out),
        json(&fixture(rel)),
        "{rel} changed on its way through"
    );
    assert!(
        fs::read_to_string(&out).unwrap().is_ascii(),
        "{rel}: Python writes non-ASCII as \\u escapes"
    );
    assert!(!out.with_extension("json.tmp").exists());
    read
}

#[test]
fn settings_round_trip() {
    let s = round_trip("home/.peanuts_builder_win.json", Settings::load, |s, p| {
        s.save(p).unwrap()
    });
    assert_eq!(
        (s.theme.as_str(), s.output.as_str(), s.on_connect.as_str()),
        ("Dark", "D:\\Packs", "Show what it needs")
    );
    assert_eq!(s.file["future"]["ü"], "ö");
}

#[test]
fn library_round_trip() {
    let lib = round_trip(
        "data/library.json",
        |p| Library::load(p).0,
        |l, p| l.save(p).unwrap(),
    );
    assert_eq!(lib.packs.len(), 2);
    assert_eq!(lib.packs[0].extra["name"], "Süper Game ™");
    assert_eq!(lib.packs[0].extra["size"], Value::Null);
    assert_eq!(lib.packs[1].extra["size"], 123456789012u64);
}

#[test]
fn devices_round_trip() {
    let d = round_trip("data/devices.json", Devices::load, |d, p| {
        d.save(p).unwrap()
    });
    assert_eq!(d.devices[1].serial, "192.168.1.20:5555");
}

#[test]
fn queue_round_trip() {
    let path = fixture("data/queue.json");
    let tasks = Task::load_all(&path);
    assert_eq!(
        tasks.iter().map(|t| t.kind.as_str()).collect::<Vec<_>>(),
        ["build", "build", "copy"]
    );
    let out = scratch("queue").join("queue.json");
    Task::save_all(&out, &tasks).unwrap();
    // 1.2 reads a 1.0 build as {"kind": "build", ...} and writes it so: that is the one change.
    let mut want = json(&path);
    want[1]
        .as_object_mut()
        .unwrap()
        .shift_insert(0, "kind".into(), "build".into());
    assert_eq!(json(&out), want);
}

#[test]
fn watched_round_trip() {
    let w = round_trip("data/watched.json", Watched::load, |w, p| {
        w.save(p).unwrap()
    });
    let f = w.file("D:\\Downloads\\game [v131072].nsp").unwrap();
    assert_eq!(
        (f.kind.as_str(), f.version, f.mtime.as_f64()),
        ("update", 131072, Some(1733300000.123456))
    );
}

#[test]
fn saves_round_trip() {
    let index = round_trip("data/saves/seen.json", SavesIndex::load, |s, p| {
        s.save(p).unwrap()
    });
    let seen = index.seen("R5CT1234ABC");
    assert_eq!(
        seen["0100000000010000"].id.as_deref(),
        Some("R5CT1234ABC/1733400000")
    );
    assert_eq!(
        seen["0100000000010000"].no.as_deref(),
        Some("192.168.1.20_5555/1733300000")
    );

    let rec = round_trip(
        "data/saves/0100000000010000/R5CT1234ABC/1733400000.json",
        |p| SaveRecord::load(p).unwrap(),
        |r, p| r.save(p).unwrap(),
    );
    let files = rec.saved_files();
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[0].1.time.as_u64(),
        Some(1733399000),
        "an int time stays an int"
    );
}

#[test]
fn see_notes_like_python() {
    let mut index = SavesIndex::default();
    index.see("A:1", "0100abc", Some("A_1/1"), None);
    index.see("A:1", "0100ABC", None, Some("B/2"));
    let seen = index.seen("A:1");
    assert_eq!(
        (seen["0100ABC"].id.as_deref(), seen["0100ABC"].no.as_deref()),
        (Some("A_1/1"), Some("B/2"))
    );
    assert!(index.seen("other").is_empty());
}

#[test]
fn watched_leaves_out_entries_that_lack_a_field() {
    let dir = scratch("watched-less");
    let path = dir.join("watched.json");
    fs::write(
        &path,
        r#"{"folders": ["D:\\Downloads"], "files": {"a.nsp": {"size": 1}}}"#,
    )
    .unwrap();
    let w = Watched::load(&path);
    assert_eq!((w.folders.len(), w.files.len()), (1, 0));
}

#[test]
fn broken_files_are_set_aside() {
    let dir = scratch("broken");
    let broken = |name: &str, text: &str| {
        let path = dir.join(name);
        fs::write(&path, text).unwrap();
        path
    };
    let set_aside = |path: &Path| {
        let mut b = path.as_os_str().to_owned();
        b.push(".broken");
        assert!(
            !path.exists() && Path::new(&b).exists(),
            "{} was not set aside",
            path.display()
        );
    };

    let p = broken("library.json", "{\"packs\": [");
    assert_eq!(Library::load(&p), (Library::default(), true));
    set_aside(&p);
    let p = broken("library2.json", r#"{"packs": [{"id": "", "pack": "x"}]}"#);
    assert!(Library::load(&p).0.packs.is_empty());
    set_aside(&p);
    assert_eq!(
        Library::load(&dir.join("none.json")),
        (Library::default(), false)
    );

    let p = broken("devices.json", r#"{"devices": [{"name": "no serial"}]}"#);
    assert!(Devices::load(&p).devices.is_empty());
    set_aside(&p);

    let p = broken(
        "queue.json",
        r#"[{"id": "1", "kind": "copy", "serial": "S"}]"#,
    );
    assert!(Task::load_all(&p).is_empty());
    set_aside(&p);
    let p = broken("queue2.json", r#"{"not": "a list"}"#);
    assert!(Task::load_all(&p).is_empty());
    set_aside(&p);

    let p = broken("watched.json", r#"{"folders": [1], "files": {}}"#);
    assert_eq!(Watched::load(&p), Watched::default());
    set_aside(&p);

    // As in 1.2, the settings and seen.json give their defaults and stay where they are; a broken backup is left out.
    let p = broken("settings.json", "[1, 2");
    assert_eq!(Settings::load(&p), Settings::default());
    assert!(p.exists());
    let p = broken("seen.json", "\u{feff}{}");
    assert_eq!(SavesIndex::load(&p), SavesIndex::default());
    assert!(p.exists());
    let p = broken("1.json", r#"{"files": []}"#);
    assert!(SaveRecord::load(&p).is_none());
    assert!(p.exists());
}

#[test]
fn settings_ignore_values_that_are_not_strings() {
    let dir = scratch("settings-types");
    let path = dir.join("s.json");
    fs::write(&path, r#"{"theme": 3, "jobs": "2", "x": [1]}"#).unwrap();
    let mut s = Settings::load(&path);
    assert_eq!((s.theme.as_str(), s.jobs.as_str()), ("System", "2"));
    s.motion = "Reduced".into();
    s.save(&path).unwrap();
    let back = json(&path);
    assert_eq!(
        (back["theme"].as_str(), back["motion"].as_str(), &back["x"]),
        (Some("System"), Some("Reduced"), &serde_json::json!([1]))
    );
}

#[test]
fn writing_is_whole_and_makes_its_folder() {
    let dir = scratch("write");
    let path = dir.join("deep/er/devices.json");
    let d = Devices {
        devices: vec![Device {
            serial: "S".into(),
            extra: Default::default(),
        }],
        extra: Default::default(),
    };
    d.save(&path).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "{\n  \"devices\": [\n    {\n      \"serial\": \"S\"\n    }\n  ]\n}"
    );
    d.save(&path).unwrap(); // replacing a file that is there
    assert_eq!(Devices::load(&path), d);
    assert!(!dir.join("deep/er/devices.json.tmp").exists());
}

#[test]
fn data_dir_follows_the_variable() {
    // The only test that sets the variable; the others pass paths.
    unsafe { std::env::set_var("PEANUTS_BUILDER_DATA", "  /somewhere/data ") };
    assert_eq!(data_dir(), PathBuf::from("/somewhere/data"));
    assert_eq!(queue_file(), PathBuf::from("/somewhere/data/queue.json"));
    assert_eq!(
        device_dir("192.168.1.20:5555"),
        PathBuf::from("/somewhere/data/devices/192.168.1.20_5555")
    );
    unsafe { std::env::set_var("PEANUTS_BUILDER_DATA", " ") };
    let fallback = if base::LINUX {
        PathBuf::from("PeanutsNativeBuilder")
    } else {
        Path::new("PeanutsNativeBuilder").join("data")
    };
    assert!(data_dir().ends_with(fallback));
}

/// The variables a test gives; every other one is unset.
fn vars(set: &[(&str, &str)]) -> impl Fn(&str) -> Option<std::ffi::OsString> {
    let set: Vec<(String, String)> = set
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    move |name| set.iter().find(|(k, _)| k == name).map(|(_, v)| v.into())
}

fn root(p: &str) -> PathBuf {
    // an absolute path on every system the tests run on
    if cfg!(windows) {
        PathBuf::from(format!("C:{p}"))
    } else {
        PathBuf::from(p)
    }
}

#[test]
fn linux_folders_follow_xdg() {
    let home = root("/home/pea");
    let h = home.to_string_lossy().into_owned();
    let home_vars = [("HOME", h.as_str()), ("USERPROFILE", h.as_str())];
    let share = home.join(".local/share/PeanutsNativeBuilder");
    let config = home.join(".config/PeanutsNativeBuilder/settings.json");
    // unset, empty or relative: the home folder's defaults
    for xdg in [None, Some(""), Some("relative/data"), Some("./data")] {
        let mut set = home_vars.to_vec();
        if let Some(x) = xdg {
            set.extend([("XDG_DATA_HOME", x), ("XDG_CONFIG_HOME", x)]);
        }
        assert_eq!(data_dir_from(&vars(&set), true), share, "{xdg:?}");
        assert_eq!(settings_file_from(&vars(&set), true), config, "{xdg:?}");
    }
    // absolute: taken
    let data = root("/xdg/data");
    let conf = root("/xdg/config");
    let (d, c) = (
        data.to_string_lossy().into_owned(),
        conf.to_string_lossy().into_owned(),
    );
    let mut set = home_vars.to_vec();
    set.extend([
        ("XDG_DATA_HOME", d.as_str()),
        ("XDG_CONFIG_HOME", c.as_str()),
    ]);
    assert_eq!(
        data_dir_from(&vars(&set), true),
        data.join("PeanutsNativeBuilder")
    );
    assert_eq!(
        settings_file_from(&vars(&set), true),
        conf.join("PeanutsNativeBuilder").join("settings.json")
    );
    // PEANUTS_BUILDER_DATA wins over XDG; one of spaces does not count
    set.push(("PEANUTS_BUILDER_DATA", " /moved/data "));
    assert_eq!(
        data_dir_from(&vars(&set), true),
        PathBuf::from("/moved/data")
    );
    set.pop();
    set.push(("PEANUTS_BUILDER_DATA", "  "));
    assert_eq!(
        data_dir_from(&vars(&set), true),
        data.join("PeanutsNativeBuilder")
    );
}

#[test]
fn windows_folders_stay_as_12_keeps_them() {
    let home = root("/Users/pea");
    let h = home.to_string_lossy().into_owned();
    let local = root("/Users/pea/AppData/Local");
    let l = local.to_string_lossy().into_owned();
    let set = [
        ("HOME", h.as_str()),
        ("USERPROFILE", h.as_str()),
        ("LOCALAPPDATA", l.as_str()),
        ("XDG_DATA_HOME", "/xdg"),
    ];
    assert_eq!(
        data_dir_from(&vars(&set), false),
        local.join("PeanutsNativeBuilder").join("data")
    );
    assert_eq!(
        settings_file_from(&vars(&set), false),
        home.join(".peanuts_builder_win.json")
    );
    let moved = [
        ("LOCALAPPDATA", l.as_str()),
        ("PEANUTS_BUILDER_DATA", "/moved"),
    ];
    assert_eq!(data_dir_from(&vars(&moved), false), PathBuf::from("/moved"));
}

#[test]
fn write_json_overwrites_existing_file_cleanly() {
    let path = scratch("overwrite").join("state.json");
    base::write_json(&path, &serde_json::json!({ "v": 1 }), 1).unwrap();
    base::write_json(&path, &serde_json::json!({ "v": 2 }), 1).unwrap();
    let got: serde_json::Value = base::read_json(&path).unwrap().unwrap();
    assert_eq!(got["v"], 2);
}
