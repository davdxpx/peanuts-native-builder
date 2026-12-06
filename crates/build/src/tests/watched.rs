// Developed by @davdxpx
//! test_watched.py: one read of the folders, and the folders followed with a stand-in probe and a clock the test moves.

use super::*;
use crate::game::Title;
use crate::library::Pack;
use crate::watched::{self, DeviceGames, Watched};
use regex::Regex;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const HARBOR: &str = "0100AAAA00010000";
const MOSS: &str = "0100AAAA00020000";

/// What the probe would say, from the file's name: "<name> [<game>][<kind>][v<n>].nsp"; nothing for any other name.
fn fake_titles(path: &str) -> Vec<Title> {
    let re = Regex::new(r"^(.+?) \[([0-9A-F]{16})\]\[(base|update|dlc)\]\[v(\d+)\]").unwrap();
    let name = path_name(Path::new(path));
    let Some(m) = re.captures(&name) else {
        return vec![];
    };
    let app = &m[2];
    let id = match &m[3] {
        "base" => app.to_string(),
        "update" => format!("{}800", &app[..13]),
        _ => format!("{}001", &app[..13]),
    };
    vec![title(path, app, &id, &m[3], m[4].parse().unwrap(), &m[1])]
}

fn sized(folder: &Path, name: &str, size: usize) -> PathBuf {
    put(&folder.join(name), &vec![b'x'; size])
}

fn look(
    root: &Path,
    folders: &[&Path],
    now: f64,
    cache: &BTreeMap<String, base::WatchedFile>,
    seen: &HashMap<String, (u64, f64)>,
    skip: &[&Path],
) -> watched::Looked {
    let read = |paths: &[String]| paths.iter().map(|p| (p.clone(), fake_titles(p))).collect();
    let folders: Vec<String> = folders.iter().map(|f| s(f)).collect();
    let skip: Vec<String> = skip.iter().map(|f| s(f)).collect();
    let packer = crate::game::Packer {
        repo: root.into(),
        ..Default::default()
    };
    watched::look(&folders, &skip, cache, seen, now, &read, &[], &packer)
}

#[test]
fn the_builders_own_folders_and_work_folders_are_left_out() {
    let t = Temp::new();
    let (down, out) = (t.0.join("Downloads"), t.0.join("Downloads").join("Packs"));
    let mine = sized(&down, &format!("Moss Knight [{MOSS}][base][v0].nsp"), 10);
    sized(&out, &format!("Moss Knight [{MOSS}][base][v0].xci"), 10);
    sized(&down.join(format!("{MOSS}-work")), "leftover.nsz", 10);
    sized(&down.join(".hidden"), "x.nsp", 10);
    let got = look(
        &t.0,
        &[&down],
        100.0,
        &BTreeMap::new(),
        &HashMap::new(),
        &[&out],
    );
    assert_eq!(got.seen.keys().cloned().collect::<Vec<_>>(), [s(&mine)]);
    assert!(!got.dirs[&s(&down)].contains(&s(&out)));
}

#[test]
fn a_file_counts_once_it_kept_its_size_for_30_s() {
    let t = Temp::new();
    let down = t.0.join("Downloads");
    let f = sized(&down, &format!("Moss Knight [{MOSS}][base][v0].nsp"), 10);
    let none = BTreeMap::new();
    let got = look(&t.0, &[&down], 0.0, &none, &HashMap::new(), &[]);
    assert_eq!((got.files.len(), got.waiting), (0, 1));
    let got = look(&t.0, &[&down], 29.0, &none, &got.seen, &[]);
    assert!(got.files.is_empty());
    let got = look(&t.0, &[&down], 30.0, &none, &got.seen, &[]);
    let file = &got.files[&s(&f)];
    assert_eq!(
        (
            file.app.as_str(),
            file.kind.as_str(),
            got.waiting,
            got.seen.len()
        ),
        (MOSS, "base", 0, 0)
    );
    let again = look(&t.0, &[&down], 31.0, &got.files, &HashMap::new(), &[]); // known by its size and time: not probed again
    assert_eq!(again.files, got.files);
}

#[test]
fn a_file_the_probe_cannot_read_is_kept_and_not_probed_again() {
    let t = Temp::new();
    let down = t.0.join("Downloads");
    let f = sized(&down, "Random.nsp", 10);
    let first = look(&t.0, &[&down], 0.0, &BTreeMap::new(), &HashMap::new(), &[]);
    let got = look(&t.0, &[&down], 40.0, &BTreeMap::new(), &first.seen, &[]);
    assert_eq!(got.files[&s(&f)].app, "");
    assert!(watched::groups(&got.files, &got.facts, &[], &HashSet::new()).is_empty());
}

#[test]
fn a_watched_json_that_cannot_be_read_is_set_aside() {
    let t = Temp::new();
    put(&t.0.join("watched.json"), b"{not json");
    let w = Watched::open(&t.0, Arc::new(|_: &[String], _: &str| BTreeMap::new()));
    assert!(w.folders.is_empty() && w.files.is_empty());
    assert!(t.0.join("watched.json.broken").is_file());
    put(
        &t.0.join("watched.json"),
        json!({"folders": ["D:\\Downloads"], "files": {"a.nsp": {"size": 1}}})
            .to_string()
            .as_bytes(),
    );
    let w = Watched::open(&t.0, Arc::new(|_: &[String], _: &str| BTreeMap::new()));
    assert_eq!(
        (w.folders.clone(), w.files.len()),
        (vec!["D:\\Downloads".to_string()], 0)
    ); // an entry with less is read again
}

#[test]
fn probe_groups_the_titles_by_file() {
    let t = Temp::new();
    let (a, b) = (s(&t.0.join("A [x].nsp")), s(&t.0.join("B.nsp")));
    let a2 = a.clone();
    let imp = FakeImporter::new(move |f| {
        if f == a2 {
            vec![
                title(f, MOSS, MOSS, "base", 0, "Moss Knight"),
                title(
                    f,
                    MOSS,
                    &format!("{}800", &MOSS[..13]),
                    "update",
                    65536,
                    "Moss Knight",
                ),
            ]
        } else {
            vec![]
        }
    });
    let got = crate::game::probe(imp.as_ref(), &[a.clone(), b.clone()], "prod.keys");
    assert!(crate::game::probe(imp.as_ref(), std::slice::from_ref(&a), "").is_empty()); // no prod.keys: nothing is probed
    assert_eq!(imp.probed().len(), 1);
    assert_eq!(
        got[&a].iter().map(|t| t.kind.as_str()).collect::<Vec<_>>(),
        ["base", "update"]
    );
    assert!(got[&b].is_empty());
    let (_, _, kind, version, _) = watched::describe(&got[&a]);
    assert_eq!((kind.as_str(), version), ("base", 65536));
}

// ---- the folders followed ----

struct Bench {
    t: Temp,
    w: Watched,
    now: Arc<Mutex<f64>>,
    probed: Arc<Mutex<Vec<String>>>,
    repo: PathBuf,
    records: Vec<Pack>,
    devices: Vec<DeviceGames>,
    down: PathBuf,
    base: PathBuf,
    old: PathBuf,
}

impl Bench {
    fn new() -> Self {
        let t = Temp::new();
        let repo = t.0.join("repo");
        put(
            &repo.join("dm/games").join(HARBOR).join("game.tsv"),
            b"name\tStar Harbor\nbuild\tv65536\t1.1.0\nbuild\tv131072\t1.2.0\n",
        );
        let probed: Arc<Mutex<Vec<String>>> = Arc::default();
        let seen = probed.clone();
        let mut w = Watched::open(
            &t.0.join("data"),
            Arc::new(move |paths: &[String], _: &str| {
                seen.lock().unwrap().extend(paths.iter().cloned());
                paths.iter().map(|p| (p.clone(), fake_titles(p))).collect()
            }),
        );
        let now = Arc::new(Mutex::new(1000.0));
        let clock = now.clone();
        w.clock = Arc::new(move || *clock.lock().unwrap());
        // the library: Star Harbor 1.1.0, built from its base file and the update before
        let games = t.0.join("Games");
        let base = sized(
            &games,
            &format!("Star Harbor [{HARBOR}][base][v0].nsp"),
            100,
        );
        let old = sized(
            &games,
            &format!("Star Harbor [{HARBOR}][update][v65536].nsp"),
            50,
        );
        let pack = games.join(format!("{HARBOR}-work")).join("android-pack");
        std::fs::create_dir_all(&pack).unwrap();
        let extra = json!({"app": HARBOR, "name": "Star Harbor", "version": "1.1.0", "kind": "files", "dlc": 0,
            "inputs": [s(&base), s(&old)], "game": "", "options": {"update": "65536"}, "took": 600});
        let records = vec![Pack {
            id: "r1".into(),
            pack: s(&pack),
            extra: extra.as_object().unwrap().clone(),
        }];
        // Thor has 1.1.0, Pixel already 1.2.0, Odin has not got the game
        let devices = [
            ("thor", Some(65536)),
            ("pixel", Some(131072)),
            ("odin", None),
        ]
        .into_iter()
        .map(|(serial, v)| DeviceGames {
            serial: serial.into(),
            name: format!("{}{}", serial[..1].to_uppercase(), &serial[1..]),
            games: v
                .map(|v| [(HARBOR.to_string(), Some(v))].into_iter().collect())
                .unwrap_or_default(),
        })
        .collect();
        let down = t.0.join("Downloads");
        std::fs::create_dir_all(&down).unwrap();
        Self {
            t,
            w,
            now,
            probed,
            repo,
            records,
            devices,
            down,
            base,
            old,
        }
    }

    fn read(&mut self) {
        self.w.read(
            Vec::new(),
            self.records.clone(),
            crate::game::Packer {
                repo: self.repo.clone(),
                ..Default::default()
            },
            "prod.keys".into(),
        );
        let end = Instant::now() + Duration::from_secs(10);
        while self.w.reading && Instant::now() < end {
            self.w.drain(&self.devices);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!self.w.reading);
    }

    fn watch(&mut self, folder: &Path) {
        assert!(self.w.add_folder(&s(folder)));
        self.read();
    }

    /// A read, and one 30 s later: what is there now counts.
    fn settle(&mut self) {
        self.read();
        *self.now.lock().unwrap() += 31.0;
        self.read();
    }

    fn title(&self) -> String {
        self.w
            .notice
            .as_ref()
            .map(|n| n.title.clone())
            .unwrap_or_default()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.w.close(); // before the folders go: Windows keeps a watched one open
    }
}

#[test]
fn a_file_that_is_still_growing_waits() {
    let mut b = Bench::new();
    let f = sized(
        &b.down,
        &format!("Star Harbor [{HARBOR}][update][v131072].nsp"),
        10,
    );
    let down = b.down.clone();
    b.watch(&down);
    assert!(b.w.notice.is_none() && b.probed.lock().unwrap().is_empty());
    *b.now.lock().unwrap() += 20.0;
    std::fs::write(&f, b"xxxxxxxxxxmore").unwrap();
    b.read();
    *b.now.lock().unwrap() += 25.0; // 45 s after it appeared, 25 s after it last grew
    b.read();
    assert!(b.w.notice.is_none() && b.probed.lock().unwrap().is_empty());
    *b.now.lock().unwrap() += 6.0;
    b.read();
    assert_eq!(*b.probed.lock().unwrap(), [s(&f)]);
    assert_eq!(b.title(), "Update 1.2.0 for Star Harbor · on the Thor");
    let rows = b.w.folder_rows();
    assert_eq!(
        (rows[0].path.clone(), rows[0].words.as_str()),
        (s(&b.down), "1 game file")
    );
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(b.t.0.join("data/watched.json")).unwrap())
            .unwrap();
    assert_eq!(saved["folders"], json!([s(&b.down)]));
    let file = &saved["files"][s(&f)];
    assert_eq!(
        (
            file["size"].clone(),
            file["app"].clone(),
            file["kind"].clone(),
            file["version"].clone(),
            file["dismissed"].clone()
        ),
        (
            json!(14),
            json!(HARBOR),
            json!("update"),
            json!(131072),
            json!(false)
        )
    );
}

#[test]
fn an_update_for_a_game_in_the_library_offers_the_right_devices() {
    let mut b = Bench::new();
    let f = sized(
        &b.down,
        &format!("Star Harbor [{HARBOR}][update][v131072].nsp"),
        10,
    );
    let down = b.down.clone();
    b.watch(&down);
    b.settle();
    let notice = b.w.notice.clone().unwrap();
    assert!(notice.copy);
    assert_eq!(notice.detail, path_name(&f));
    // Bring it up to date builds the update with the files the library built from
    let records = b.w.records();
    assert_eq!(records.len(), 1);
    let r = &records[0];
    assert_eq!(r.id, format!("watched-{HARBOR}"));
    assert_eq!(crate::library::inputs(r), [s(&b.base), s(&b.old), s(&f)]);
    assert_eq!(
        (
            r.extra["version"].clone(),
            r.extra["options"]["update"].clone()
        ),
        (json!("1.2.0"), json!(""))
    ); // the newest update, not the one before
    assert_eq!(
        b.w.versions(),
        [(HARBOR.to_string(), 131072)].into_iter().collect()
    );
    assert_eq!(b.w.groups[0].devices, ["thor"]);
    // Build and copy takes them: no notice any more
    let taken = b.w.take(&b.devices.clone());
    assert_eq!(taken.len(), 1);
    assert!(b.w.notice.is_none());
}

#[test]
fn a_known_file_and_a_dismissed_one_are_ignored() {
    let mut b = Bench::new();
    sized(&b.down, &path_name(&b.old), 50); // the update the library built from, downloaded again: same game and size
    let games = b.t.0.join("Games");
    b.watch(&games); // the library's own files
    let down = b.down.clone();
    b.watch(&down);
    b.settle();
    assert!(b.w.notice.is_none());
    let new = sized(
        &b.down.join("later"),
        &format!("Star Harbor [{HARBOR}][update][v131072].nsp"),
        70,
    );
    b.settle();
    assert!(b.w.notice.is_some());
    b.w.dismiss(&b.devices.clone());
    assert!(b.w.notice.is_none());
    b.settle();
    assert!(b.w.notice.is_none());
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(b.t.0.join("data/watched.json")).unwrap())
            .unwrap();
    assert_eq!(saved["files"][s(&new)]["dismissed"], json!(true));
    assert_eq!(
        b.w.versions(),
        [(HARBOR.to_string(), 131072)].into_iter().collect()
    ); // dismissed for the notice; the PC still has it
}

#[test]
fn several_files_give_one_notice() {
    let mut b = Bench::new();
    for n in 0..3 {
        sized(
            &b.down.join("Star Harbor DLC"),
            &format!("Star Harbor [{HARBOR}][dlc][v{n}].nsp"),
            10,
        );
    }
    let down = b.down.clone();
    b.watch(&down);
    b.settle();
    assert_eq!(
        b.title(),
        "3 DLC for Star Harbor · on the Thor and the Pixel"
    );
    let n = b.w.notice.clone().unwrap();
    assert_eq!(
        (n.count, n.detail.as_str()),
        (3, "3 files, in Star Harbor DLC")
    );
    sized(&b.down, &format!("Moss Knight [{MOSS}][base][v0].nsp"), 10);
    b.settle();
    assert_eq!(
        b.title(),
        "New files for 2 games: Moss Knight and Star Harbor · on the Thor and the Pixel"
    );
    assert_eq!(b.w.notice.as_ref().unwrap().count, 4);
}

#[test]
fn a_new_game_is_offered_to_build_and_not_to_copy() {
    let mut b = Bench::new();
    let f = sized(&b.down, &format!("Moss Knight [{MOSS}][base][v0].nsp"), 10);
    let down = b.down.clone();
    b.watch(&down);
    b.settle();
    assert_eq!(b.title(), "New game found: Moss Knight");
    assert!(!b.w.notice.as_ref().unwrap().copy);
    let taken = b.w.take(&b.devices.clone());
    assert_eq!(taken[0].inputs, [s(&f)]);
    assert!(b.w.notice.is_none());
}

#[test]
fn a_removed_folder_stops_being_read() {
    let mut b = Bench::new();
    let other = b.t.0.join("Other");
    std::fs::create_dir_all(&other).unwrap();
    let down = b.down.clone();
    b.watch(&down);
    b.watch(&other);
    assert!(b.w.following.contains(&s(&b.down)));
    b.w.remove_folder(&s(&b.down), &b.devices.clone());
    assert!(!b.w.following.contains(&s(&b.down)));
    assert_eq!(
        b.w.folder_rows()
            .iter()
            .map(|f| f.path.clone())
            .collect::<Vec<_>>(),
        [s(&other)]
    );
    sized(&b.down, &format!("Moss Knight [{MOSS}][base][v0].nsp"), 10);
    b.settle();
    b.settle();
    assert!(b.w.notice.is_none() && b.probed.lock().unwrap().is_empty() && b.w.seen.is_empty());
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(b.t.0.join("data/watched.json")).unwrap())
            .unwrap();
    assert_eq!(saved["folders"], json!([s(&other)]));
}

#[test]
fn a_change_the_system_reports_starts_a_read() {
    let mut b = Bench::new();
    let down = b.down.clone();
    b.watch(&down);
    sized(&b.down.join("sub"), "x.txt", 1); // a new folder is followed from the next read on
    let end = Instant::now() + Duration::from_secs(10);
    let sub = s(&b.down.join("sub"));
    while !b.w.following.contains(&sub) && Instant::now() < end {
        if b.w.due() {
            b.read();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(b.w.following.contains(&sub));
    let f = sized(
        &b.down.join("sub"),
        &format!("Moss Knight [{MOSS}][base][v0].nsp"),
        10,
    );
    while !b.w.seen.contains_key(&s(&f)) && Instant::now() < end + Duration::from_secs(10) {
        if b.w.due() {
            b.read();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(b.w.seen.contains_key(&s(&f)));
}

#[test]
fn a_folder_with_too_many_folders_is_read_every_10_minutes() {
    let mut b = Bench::new();
    for n in 0..4 {
        std::fs::create_dir_all(b.down.join(format!("d{n}"))).unwrap();
    }
    b.w.most = 3;
    let down = b.down.clone();
    b.watch(&down);
    assert!(b.w.following.is_empty());
    assert!(b.w.polling());
    assert!(b.w.folder_rows()[0].words.contains("every 10 minutes"));
    b.w.remove_folder(&s(&b.down), &b.devices.clone());
    assert!(!b.w.polling());
}
