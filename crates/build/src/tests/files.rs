// Developed by @davdxpx
//! test_library.py and test_storage.py, and the queue.json and log parts of test_build_queue.py: the files the builder keeps.

use super::*;
use crate::game::{Game, Indexed, Kit, Packer, Support, Tables};
use crate::library::{self, Built, Library};
use crate::queue::{self, Entry, Options, Queue};
use crate::storage::{self, Places};
use serde_json::{Value, json};

const APP: &str = "0100000000010000";

// ---- the library ----

struct Lib {
    t: Temp,
    repo: PathBuf,
    data: PathBuf,
}

impl Lib {
    fn new() -> Self {
        let t = Temp::new();
        let repo = t.0.join("repo");
        put(
            &repo.join("dm/games").join(APP).join("game.tsv"),
            b"name\tSample Game\nbuild\tv393216\t1.4.1\tmain=00\n",
        );
        put(&repo.join("peanuts/VERSION"), b"0.1.11\n");
        let data = t.0.join("data");
        Self { t, repo, data }
    }

    fn packer(&self) -> Packer {
        Packer {
            python: python(),
            repo: self.repo.clone(),
            ..Packer::default()
        }
    }

    fn open(&self) -> Library {
        Library::open(&self.data, "", &self.packer())
    }

    /// A game file and its pack in folder, and what a finished build says about them.
    fn built(&self, folder: &Path) -> Built {
        let game = put(
            &folder.join(format!("Sample Game [{APP}][v393216].nup")),
            b"NUP",
        );
        let pack = folder.join(format!("{APP}-work")).join("android-pack");
        put(
            &pack.join("pack.tsv"),
            format!("title_id\t{APP}\n").as_bytes(),
        );
        put(&pack.join("code.bin"), &[b'x'; 4096]);
        Built {
            app: APP.into(),
            name: "Sample Game".into(),
            version: "1.4.1".into(),
            kind: "nup".into(),
            dlc: 0,
            inputs: vec![s(&game)],
            pack: s(&pack),
            game: s(&game),
            options: json!({}),
            took: 75,
            finished: "2026-12-04T10:00:00".into(),
            builder: "1.0.0".into(),
            peanuts: "0.1.11".into(),
            kit: None,
        }
    }
}

#[test]
fn a_built_pack_becomes_a_record() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    put(&Path::new(&built.game).with_extension("png"), b""); // not a picture: no cover
    lib.add(&built, &l.repo, None).unwrap();
    let rows = lib.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].name.as_str(),
            rows[0].version.as_str(),
            rows[0].state.as_str(),
            rows[0].took.as_str()
        ),
        ("Sample Game", "1.4.1", "ready", "1 min 15 s")
    );
    assert_eq!(
        (rows[0].when.as_str(), rows[0].cover.as_str()),
        ("4 Dec 2026, 10:00", "")
    );
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(l.data.join("library.json")).unwrap())
            .unwrap();
    assert_eq!(
        saved["packs"][0]["profile"],
        library::profile_hash(&l.repo, APP)
    );
    assert_eq!(saved["packs"][0]["inputs"], json!(built.inputs));
    assert_eq!(library::text(&lib.records[0], "pack"), built.pack);
    assert_eq!(library::text(&lib.records[0], "id"), lib.records[0].id);
    assert_eq!(library::text(&lib.records[0], "game"), built.game);
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(lib.rows()[0].size, "1 MB");
}

#[test]
fn game_size_is_measured_apart_from_the_pack() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    let big = vec![b'g'; 2 * 1024 * 1024];
    std::fs::write(&built.game, &big).unwrap();
    let icon = Path::new(&built.game).with_extension("png");
    put(&icon, &vec![b'i'; 2 * 1024 * 1024]);
    lib.add(&built, &l.repo, None).unwrap();
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(lib.rows()[0].size, "1 MB");
    assert_eq!(lib.rows()[0].game_size, "4 MB");

    let saved_pack_stamp = lib.records[0].extra.get("stamp").cloned();
    let bigger = vec![b'g'; 120 * 1024 * 1024];
    std::fs::write(&built.game, &bigger).unwrap();
    // advance mtime if the filesystem has coarse timestamp resolution
    let next_time = std::fs::metadata(&built.game).unwrap().modified().unwrap()
        + std::time::Duration::from_secs(2);
    std::fs::File::options()
        .write(true)
        .open(&built.game)
        .unwrap()
        .set_modified(next_time)
        .unwrap();
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(lib.records[0].extra.get("stamp"), saved_pack_stamp.as_ref());
    assert_eq!(lib.rows()[0].size, "1 MB");
    assert_eq!(lib.rows()[0].game_size, "0.1 GB");

    std::fs::remove_file(&built.game).unwrap();
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(lib.rows()[0].size, "1 MB");
    assert_eq!(lib.rows()[0].game_size, "");
}

#[test]
fn a_cover_is_kept() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    put(
        &Path::new(&built.game).with_extension("png"),
        b"\x89PNG\r\n\x1a\nrest",
    );
    lib.add(&built, &l.repo, None).unwrap();
    assert!(l.data.join("covers").join(format!("{APP}.png")).is_file());
    assert!(lib.rows()[0].cover.ends_with(&format!("{APP}.png")));
}

#[test]
fn the_same_game_in_the_same_folder_replaces_its_record() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    lib.add(&built, &l.repo, None).unwrap();
    lib.add(
        &Built {
            finished: "2026-12-04T11:00:00".into(),
            ..built
        },
        &l.repo,
        None,
    )
    .unwrap();
    assert_eq!(lib.rows().len(), 1);
    lib.add(&l.built(&l.t.0.join("case").join("other")), &l.repo, None)
        .unwrap();
    assert_eq!(lib.rows().len(), 2);
}

#[test]
fn out_of_date_after_a_profile_change_and_a_new_peanuts_native() {
    let l = Lib::new();
    let mut lib = l.open();
    lib.add(&l.built(&l.t.0.join("case")), &l.repo, None)
        .unwrap();
    let profile = l.repo.join("dm/games").join(APP).join("game.tsv");
    let old = std::fs::read_to_string(&profile).unwrap();
    std::fs::write(&profile, format!("{old}build\tv458752\t1.5.0\tmain=00\n")).unwrap();
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(
        (lib.rows()[0].state.as_str(), lib.rows()[0].why.as_str()),
        ("old", "New profile since you built it")
    );
    std::fs::write(&profile, old).unwrap();
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(lib.rows()[0].state, "ready");
    assert_eq!(
        library::judge(&lib.records[0], &l.packer(), "0.1.12"),
        ("old".into(), "Built for Peanuts Native 0.1.11".into())
    );
}

#[test]
fn a_pack_built_again_without_a_kit_names_none() {
    let l = Lib::new();
    let pack = l.t.0.join("pack");
    std::fs::create_dir_all(&pack).unwrap();
    library::record_kit(&pack, "").unwrap();
    library::record_kit(&pack, "peanuts/one 1.0.0 ab").unwrap();
    assert!(pack.join("pnk.tsv").is_file());
    library::record_kit(&pack, "").unwrap();
    assert!(!pack.join("pnk.tsv").exists());
}

#[test]
fn a_newer_build_kit_is_told_apart_from_a_new_packer() {
    let l = Lib::new();
    let mut lib = l.open();
    let kit = |v: &str| Kit {
        version: v.into(),
        sha256: format!("sha{v}"),
        ..Kit::default()
    };
    let packer = |v: &str| {
        let game = Indexed {
            kit: Some(kit(v)),
            ..Indexed::default()
        };
        Packer {
            // a new packer's folder: no profile of the game in it, which says nothing about the pack
            repo: l.t.0.join("new packer"),
            tables: Tables::Index(Some(std::sync::Arc::new([(APP.to_string(), game)].into()))),
            ..Packer::default()
        }
    };
    let built = Built {
        kit: Some(kit("1.2.3")),
        ..l.built(&l.t.0.join("case"))
    };
    lib.add(&built, &l.repo, None).unwrap();
    lib.refresh(&packer("1.2.3"), "0.1.11");
    assert_eq!(
        (lib.rows()[0].state.as_str(), lib.rows()[0].kit.as_str()),
        ("ready", "1.2.3")
    );
    lib.refresh(&packer("1.2.4"), "0.1.11");
    assert_eq!(
        (lib.rows()[0].state.as_str(), lib.rows()[0].why.as_str()),
        ("kit", "Kit 1.2.4 is there, this pack has 1.2.3")
    );
    // the kit is known after a restart
    let again = l.open();
    assert_eq!(library::kit(&again.records[0]), Some(kit("1.2.3")));
}

#[test]
fn a_pack_folder_that_is_gone_is_missing() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    lib.add(&built, &l.repo, None).unwrap();
    std::fs::rename(&built.pack, format!("{}-moved", built.pack)).unwrap();
    lib.refresh(&l.packer(), "0.1.11");
    assert_eq!(lib.rows()[0].state, "missing");
}

#[test]
fn build_again_gives_the_files_or_names_the_gone_ones() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    lib.add(&built, &l.repo, None).unwrap();
    let id = lib.rows()[0].id.clone();
    assert_eq!(lib.build_again(&id), Ok(built.inputs.clone()));
    std::fs::remove_file(&built.game).unwrap();
    assert_eq!(lib.build_again(&id), Err(vec![built.game.clone()]));
}

#[test]
fn remove_keeps_the_pack_and_delete_takes_only_the_pack() {
    let l = Lib::new();
    let mut lib = l.open();
    let built = l.built(&l.t.0.join("case"));
    lib.add(&built, &l.repo, None).unwrap();
    lib.remove(&lib.rows()[0].id.clone(), false).unwrap();
    assert!(lib.rows().is_empty() && Path::new(&built.pack).is_dir());
    lib.add(&built, &l.repo, None).unwrap();
    lib.remove(&lib.rows()[0].id.clone(), true).unwrap();
    assert!(lib.rows().is_empty() && !Path::new(&built.pack).exists());
    assert!(Path::new(&built.game).is_file());
}

#[test]
fn a_pack_that_holds_its_own_game_files_is_never_deleted() {
    let l = Lib::new();
    let case = l.t.0.join("case");
    let built = l.built(&case);
    let inside = put(&Path::new(&built.pack).join("game.nsp"), b"NSP");
    let mut record = library::record_from(&built, &l.repo);
    record.extra.insert("inputs".into(), json!([s(&inside)]));
    assert!(library::delete_pack(&record).is_err());
    assert!(inside.is_file());
    let mut not_a_pack = library::record_from(&built, &l.repo);
    not_a_pack.pack = s(&case);
    assert!(library::delete_pack(&not_a_pack).is_err());
    assert!(Path::new(&built.game).is_file());
}

#[test]
fn a_broken_library_file_is_set_aside() {
    let l = Lib::new();
    put(&l.data.join("library.json"), b"{not json");
    assert!(l.open().records.is_empty());
    assert_eq!(
        std::fs::read_to_string(l.data.join("library.json.broken")).unwrap(),
        "{not json"
    );
}

#[test]
fn packs_built_before_the_library_are_found() {
    let l = Lib::new();
    let case = l.t.0.join("case");
    let built = l.built(&case);
    std::fs::create_dir_all(case.join("Other-work").join("android-pack")).unwrap(); // no title ID: it cannot be named
    let found = library::find_old_packs(&s(&case), &l.packer());
    assert_eq!(found.len(), 1);
    let f = &found[0];
    let got = (
        library::text(f, "app"),
        library::text(f, "name"),
        library::text(f, "version"),
        library::text(f, "game"),
    );
    assert_eq!(got, (APP, "Sample Game", "1.4.1", built.game.as_str()));
    assert_eq!(f.extra["before"], json!(true));
    assert_eq!(
        library::judge(f, &l.packer(), "0.1.12"),
        ("ready".into(), String::new())
    );
    // the first start finds them once
    let lib = Library::open(&l.data, &s(&case), &l.packer());
    assert_eq!(lib.records.len(), 1);
    assert!(l.data.join("library.json").is_file());
}

// ---- the task list's files ----

fn nup_game(name: &str, support: &str) -> Game {
    Game {
        kind: "nup".into(),
        app: APP.into(),
        name: name.into(),
        support: Support {
            support: support.into(),
            ..Support::default()
        },
        ..Game::default()
    }
}

#[test]
fn the_waiting_games_come_back_after_a_restart() {
    let t = Temp::new();
    let mut q = Queue::open(&t.0);
    q.add(
        nup_game("Kept", "ready"),
        vec!["a.nup".into()],
        Options::default(),
        "",
    );
    q.add(
        nup_game("Also kept", "ready"),
        vec!["b.nup".into()],
        Options::default(),
        "",
    );
    q.add(
        nup_game("Skipped", "profile"),
        vec!["c.nup".into()],
        Options::default(),
        "",
    );
    let again = Queue::open(&t.0); // what the next start reads
    let got: Vec<(&str, &str)> = again
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.state.as_str()))
        .collect();
    assert_eq!(got, [("Kept", "waiting"), ("Also kept", "waiting")]);
    assert_eq!((again.restored, again.running), (2, false)); // they never start by themselves
    assert_eq!(again.entries[0].game.as_ref().unwrap().name, "Kept");
    put(&t.0.join("queue.json"), b"{half a fi");
    assert!(Queue::open(&t.0).entries.is_empty());
    assert!(t.0.join("queue.json.broken").is_file());
}

#[test]
fn a_game_that_cannot_be_built_is_marked() {
    let o = Options::default();
    assert_eq!(
        queue::skip_reason(&nup_game("x", "profile"), &o),
        "No profile for this game yet"
    );
    assert_eq!(
        queue::skip_reason(&nup_game("x", "phone"), &o),
        "Has to be built on the device"
    );
    assert_eq!(
        queue::skip_reason(&nup_game("x", "version"), &o),
        "This version is not supported yet"
    );
    assert_eq!(
        queue::skip_reason(
            &nup_game("x", "version"),
            &Options {
                any_version: true,
                ..o.clone()
            }
        ),
        ""
    );
    assert_eq!(
        queue::skip_reason(
            &Game {
                tight: Some(true),
                ..nup_game("x", "ready")
            },
            &o
        ),
        "Not enough space"
    );
    assert_eq!(
        queue::summary_words(&["ready", "failed", "copied"], "ready"),
        "2 ready, 1 failed"
    );
    assert_eq!(queue::summary_words(&[], "ready"), "Nothing was built");
}

#[test]
fn the_order_changes() {
    let t = Temp::new();
    let mut q = Queue::open(&t.0);
    let ids: Vec<String> = ["A", "B", "C"]
        .iter()
        .map(|n| {
            q.add(
                nup_game(n, "ready"),
                vec![format!("{n}.nup")],
                Options::default(),
                "",
            )
        })
        .collect();
    let names = |q: &Queue| q.entries.iter().map(|e| e.name.clone()).collect::<Vec<_>>();
    q.move_by(&ids[0], 1);
    q.move_by(&ids[2], -1);
    assert_eq!(names(&q), ["B", "C", "A"]);
    q.get_mut(&ids[1]).unwrap().state = "failed".into();
    assert!(!q.move_by(&ids[2], -1)); // never past a finished game
    assert_eq!(names(&q), ["B", "C", "A"]);
    q.remove(&ids[0]);
    assert_eq!(names(&q), ["B", "C"]);
    let saved: Value =
        serde_json::from_str(&std::fs::read_to_string(t.0.join("queue.json")).unwrap()).unwrap();
    assert_eq!(
        saved
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["C"]
    );
}

#[test]
fn a_device_task_and_a_1_0_build_are_kept_as_written() {
    let t = Temp::new();
    let saved = json!([
        {"id": "a", "inputs": ["x.nup"], "game": {"name": "Old"}, "options": {"update": 65536}},
        {"id": "b", "kind": "copy", "serial": "S1", "package": "p", "after": ["a"], "progress": {"fraction": 0.5}}
    ]);
    put(&t.0.join("queue.json"), saved.to_string().as_bytes());
    let q = Queue::open(&t.0);
    assert_eq!(
        (
            q.entries[0].kind.as_str(),
            q.entries[0].options.as_ref().unwrap().update.as_str()
        ),
        ("build", "65536")
    );
    assert_eq!(q.entries[1].extra["serial"], "S1");
    q.save();
    let back: Value =
        serde_json::from_str(&std::fs::read_to_string(t.0.join("queue.json")).unwrap()).unwrap();
    assert_eq!(back[1]["after"], json!(["a"]));
    assert!(back[1].get("progress").is_none() && back[1].get("inputs").is_none());
    let _: Entry = serde_json::from_value(back[0].clone()).unwrap();
}

#[test]
fn only_the_newest_logs_are_kept() {
    let t = Temp::new();
    let logs = t.0.join("logs");
    for i in 0..60 {
        let f = put(&logs.join(format!("old-{i:02}.log")), b"x");
        let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000 + i);
        std::fs::File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(when)
            .unwrap();
    }
    let mut q = Queue::open(&t.0);
    q.open_log("new", "build");
    q.log_line("a line");
    q.close_log();
    let mut kept: Vec<String> = std::fs::read_dir(&logs)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    kept.sort();
    assert_eq!(kept.len(), queue::KEEP_LOGS);
    assert!(kept.contains(&"new.log".into()) && !kept.contains(&"old-10.log".into()));
    assert_eq!(q.read_log("new"), ["$ build", "a line"]);
}

// ---- storage ----

const A: &str = "0100000000010000";
const B: &str = "0100000000020000";
const C: &str = "0100000000030000";
const D: &str = "0100000000040000";

fn sized(path: &Path, size: usize) -> PathBuf {
    put(path, &vec![b'x'; size])
}

struct Store {
    t: Temp,
    save: PathBuf,
    games: PathBuf,
    data: PathBuf,
    builder: PathBuf,
    temp: PathBuf,
    nup_a: PathBuf,
    pack_a: PathBuf,
    nup_c: PathBuf,
    nsp: PathBuf,
    keys: PathBuf,
}

impl Store {
    fn new() -> Self {
        let t = Temp::new();
        let r = t.0.clone();
        let (save, games, data, builder, temp) = (
            r.join("save"),
            r.join("games"),
            r.join("data"),
            r.join("builder"),
            r.join("temp"),
        );
        // the save folder: an import with its icon and work folder, a stopped import, a .nup the builder did not name
        let nup_a = sized(&save.join(format!("Game A [{A}][v65536].nup")), 1000);
        sized(&save.join(format!("Game A [{A}][v65536].png")), 5);
        let work = save.join(format!("{A}-work"));
        let pack_a = sized(&work.join("android-pack/main.so"), 300);
        sized(&work.join("android-shaders/lib/v-1/dmsh_vk.lib"), 200);
        sized(&work.join("android-shaders/pkg/shaders.bin"), 400);
        sized(&work.join("android-shaders/work/dmshvk_1/t.spv"), 20);
        sized(&work.join("android-nro/nro.tsv"), 7);
        sized(&work.join("android-nro.key"), 3);
        sized(&work.join("nro_collect.log"), 4);
        sized(&save.join(format!("Game B [{B}][v0].nup.tmp")), 600);
        sized(
            &save.join(format!(".Game B [{B}][v0].nup.tmp.unpack/base.nsp")),
            50,
        );
        sized(&save.join("Someone's own.nup"), 70);
        // beside the game files of a library record: the user's own files stay out of every count
        let nsp = sized(&games.join(format!("Game C [{C}].nsp")), 900);
        let keys = sized(&games.join("prod.keys"), 2);
        let nup_c = sized(&games.join(format!("Game C [{C}][v0].nup")), 800);
        sized(&games.join(format!("{C}-work/android-pack/main.so")), 100);
        sized(
            &games.join(format!("{C}-work/android-shaders/pkg/s.bin")),
            90,
        );
        sized(&games.join(format!("Game D [{D}].xci")), 9);
        sized(&games.join(format!("Game D [{D}][v0].nup")), 9); // imported before the library knew it: listed, its folder is a known place
        let library = json!({"packs": [
            {"app": C, "name": "Game C", "kind": "files", "game": s(&nup_c), "pack": s(&games.join(format!("{C}-work")).join("android-pack"))},
            {"app": D, "name": "Game D", "kind": "nup", "game": s(&r.join("elsewhere").join(format!("Mine [{D}][v0].nup"))), "pack": ""},
        ]});
        put(&data.join("library.json"), library.to_string().as_bytes());
        sized(&data.join("logs/1.log"), 11);
        sized(&data.join(format!("covers/{C}.png")), 5);
        sized(
            &builder.join("peanuts/.build/pc-translator/abc/ready-1/dmsh_xlate.dll"),
            120,
        );
        sized(&builder.join("dm/gfx/peanuts_keep_x/a"), 6);
        sized(&temp.join(format!("peanuts_cover_old/{A}.png")), 8);
        sized(&temp.join(format!("peanuts_cover_mine/{A}.png")), 8);
        sized(&temp.join("someone_else/a"), 8);
        Self {
            t,
            save,
            games,
            data,
            builder,
            temp,
            nup_a,
            pack_a,
            nup_c,
            nsp,
            keys,
        }
    }

    fn places(&self) -> Places {
        Places {
            output: s(&self.save),
            data: self.data.clone(),
            builder: self.builder.clone(),
            temp: self.temp.clone(),
            keep: vec![s(&self.temp.join("peanuts_cover_mine"))],
            names: Default::default(),
        }
    }

    fn scan(&self) -> storage::Scan {
        storage::scan(&self.places())
    }

    fn rel(&self, p: &str) -> String {
        Path::new(p)
            .strip_prefix(&self.t.0)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn kinds(&self, lines: &[storage::Line]) -> BTreeMap<String, Vec<String>> {
        let mut got: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for l in lines {
            got.entry(l.kind.clone())
                .or_default()
                .push(self.rel(&l.path));
        }
        for v in got.values_mut() {
            v.sort();
        }
        got
    }
}

fn sorted(v: &[String]) -> Vec<String> {
    let mut v = v.to_vec();
    v.sort();
    v
}

#[test]
fn counting_each_kind() {
    let st = Store::new();
    let got = st.scan();
    let want: BTreeMap<String, Vec<String>> = [
        (
            "imports",
            sorted(&[
                format!("save/Game A [{A}][v65536].nup"),
                format!("save/Game A [{A}][v65536].png"),
                format!("games/Game C [{C}][v0].nup"),
                format!("games/Game D [{D}][v0].nup"),
            ]),
        ),
        (
            "packs",
            sorted(&[
                format!("save/{A}-work/android-pack"),
                format!("games/{C}-work/android-pack"),
            ]),
        ),
        ("caches", vec![format!("save/{A}-work/android-shaders/lib")]),
        (
            "translator",
            vec!["builder/peanuts/.build/pc-translator".into()],
        ),
        (
            "work",
            sorted(&[
                format!("save/{A}-work/android-shaders/pkg"),
                format!("save/{A}-work/android-shaders/work"),
                format!("save/{A}-work/android-nro"),
                format!("save/{A}-work/android-nro.key"),
                format!("save/{A}-work/nro_collect.log"),
                format!("games/{C}-work/android-shaders/pkg"),
            ]),
        ),
        (
            "leftovers",
            sorted(&[
                format!("save/Game B [{B}][v0].nup.tmp"),
                format!("save/.Game B [{B}][v0].nup.tmp.unpack"),
                "temp/peanuts_cover_old".into(),
                "builder/dm/gfx/peanuts_keep_x".into(),
            ]),
        ),
        ("logs", vec!["data/logs".into()]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    assert_eq!(st.kinds(&got.lines), want);
    let size = |rel: &str| {
        got.lines
            .iter()
            .find(|l| st.rel(&l.path) == rel)
            .unwrap()
            .size
    };
    assert_eq!(
        (
            size(&format!("save/{A}-work/android-pack")),
            size(&format!("save/{A}-work/android-shaders/lib")),
            size("data/logs")
        ),
        (300, 200, 11)
    );
    let work_a: u64 = got
        .lines
        .iter()
        .filter(|l| l.kind == "work" && l.path.contains(A))
        .map(|l| l.size)
        .sum();
    assert_eq!(work_a, 400 + 20 + 7 + 3 + 4);
    let name = |app: &str| {
        got.lines
            .iter()
            .find(|l| l.app == app)
            .unwrap()
            .name
            .clone()
    };
    assert_eq!(
        (name(A), name(C)),
        ("Game A".to_string(), "Game C".to_string())
    );
    assert_eq!(got.pictures.keys().cloned().collect::<Vec<_>>(), [A, C]);
    assert!(got.pictures[C].ends_with(&format!("{C}.png")) && got.pictures[C].contains("covers"));
}

#[test]
fn game_files_and_keys_are_never_listed() {
    let st = Store::new();
    let paths: Vec<String> = st
        .scan()
        .lines
        .iter()
        .map(|l| l.path.to_lowercase())
        .collect();
    for p in [
        &st.nsp,
        &st.keys,
        &st.games.join(format!("Game D [{D}].xci")),
        &st.save.join("Someone's own.nup"),
    ] {
        assert!(!paths.contains(&s(p).to_lowercase()));
    }
    assert!(
        !paths
            .iter()
            .any(|p| p.ends_with(".nsp") || p.ends_with(".xci") || p.ends_with(".keys"))
    );
}

/// A junction on Windows, a link elsewhere; false where the system makes neither.
fn junction(link: &Path, target: &Path) -> bool {
    #[cfg(windows)]
    return std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link).is_ok();
}

#[test]
fn a_junction_is_not_followed() {
    let st = Store::new();
    let outside = st.t.0.join("outside");
    let target = sized(&outside.join("keep/big.bin"), 5000)
        .parent()
        .unwrap()
        .to_path_buf();
    sized(&outside.join("work/android-pack/x"), 5000);
    if !(junction(
        &st.save.join(format!("{A}-work/android-shaders/pkg/link")),
        &target,
    ) && junction(&st.save.join(format!("{D}-work")), &outside.join("work"))
        && junction(&st.save.join("linked"), &outside))
    {
        return; // this system makes no junctions or links
    }
    let lines = st.scan().lines;
    assert!(
        !lines
            .iter()
            .any(|l| l.path.contains(&format!("{D}-work")) || l.path.contains("outside"))
    );
    let shaders = sized(&outside.join("shaders/lib/v-1/dmsh_vk.lib"), 5000)
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    sized(&st.save.join(format!("{B}-work/android-pack/a")), 1);
    let mut lines = lines;
    if junction(&st.save.join(format!("{B}-work/android-shaders")), &shaders) {
        lines = st.scan().lines;
        assert!(
            !lines
                .iter()
                .any(|l| l.path.contains("android-shaders") && l.path.contains(B))
        );
    }
    let pkg = lines
        .iter()
        .find(|l| l.path.ends_with("pkg") && l.path.contains(A))
        .unwrap()
        .clone();
    assert_eq!(pkg.size, 400);
    storage::delete(
        std::slice::from_ref(&pkg.path),
        &lines,
        || false,
        |_, _, _| (),
    );
    assert!(target.join("big.bin").is_file());
}

#[test]
fn free_leaves_packs_and_imports_alone() {
    let st = Store::new();
    let lines = st.scan().lines;
    let plan = storage::freeable(&lines, false);
    let kinds: std::collections::BTreeSet<&str> = plan.iter().map(|l| l.kind.as_str()).collect();
    assert_eq!(
        kinds.into_iter().collect::<Vec<_>>(),
        ["leftovers", "logs", "work"]
    );
    let all: Vec<String> = lines.iter().map(|l| l.path.clone()).collect();
    let got = storage::delete(&all, &plan, || false, |_, _, _| ());
    assert!(got.skipped.is_empty());
    assert!(st.pack_a.is_file() && st.nup_a.is_file() && st.nup_c.is_file());
    assert!(
        st.save
            .join(format!("{A}-work/android-shaders/lib/v-1/dmsh_vk.lib"))
            .is_file()
    );
    assert!(
        !st.save
            .join(format!("{A}-work/android-shaders/pkg"))
            .exists()
    );
    assert!(!st.temp.join("peanuts_cover_old").exists());
    assert!(st.temp.join("peanuts_cover_mine").exists() && st.temp.join("someone_else").exists());
    assert!(
        st.data.join("logs").is_dir()
            && std::fs::read_dir(st.data.join("logs"))
                .unwrap()
                .next()
                .is_none()
    );
    assert!(st.nsp.is_file() && st.keys.is_file());
    // with caches: the shader library and the translator go too, the packs still stay
    let lines = st.scan().lines;
    let all: Vec<String> = lines.iter().map(|l| l.path.clone()).collect();
    storage::delete(
        &all,
        &storage::freeable(&lines, true),
        || false,
        |_, _, _| (),
    );
    assert!(
        !st.save
            .join(format!("{A}-work/android-shaders/lib"))
            .exists()
    );
    assert!(!st.builder.join("peanuts/.build/pc-translator").exists());
    assert!(st.pack_a.is_file());
}

#[test]
fn a_pack_and_an_unlisted_path_are_never_deleted() {
    let st = Store::new();
    let lines = st.scan().lines;
    let pack = lines
        .iter()
        .find(|l| l.kind == "packs")
        .unwrap()
        .path
        .clone();
    let got = storage::delete(
        &[pack.clone(), s(&st.games), s(&st.nsp)],
        &lines,
        || false,
        |_, _, _| (),
    );
    assert_eq!(got.freed, 0);
    assert!(Path::new(&pack).is_dir() && st.nsp.is_file());
}

#[cfg(windows)]
#[test]
fn a_file_in_use_is_skipped() {
    use std::os::windows::fs::OpenOptionsExt;
    let st = Store::new();
    let lines = st.scan().lines;
    let busy = st.save.join(format!("{A}-work/nro_collect.log"));
    let paths: Vec<String> = storage::freeable(&lines, false)
        .iter()
        .map(|l| l.path.clone())
        .collect();
    let open = std::fs::File::options()
        .read(true)
        .share_mode(1)
        .open(&busy)
        .unwrap(); // others may read, not delete
    let got = storage::delete(&paths, &lines, || false, |_, _, _| ());
    drop(open);
    assert_eq!(got.skipped, [s(&busy)]);
    assert!(busy.is_file());
    assert!(!st.save.join(format!("{A}-work/android-nro")).exists());
}

#[test]
fn deleting_stops_between_files() {
    let st = Store::new();
    let lines = st.scan().lines;
    let asked = std::cell::Cell::new(0);
    let all: Vec<String> = lines.iter().map(|l| l.path.clone()).collect();
    let got = storage::delete(
        &all,
        &storage::freeable(&lines, false),
        || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        },
        |_, _, _| (),
    );
    assert!(got.stopped);
    let left = storage::freeable(&st.scan().lines, false);
    assert!(left.len() + 1 >= storage::freeable(&lines, false).len());
}

#[test]
fn counts_and_frees_in_the_sections_rows() {
    let t = Temp::new();
    let save = t.0.join("save");
    sized(&save.join(format!("Game A [{A}][v0].nup")), 100);
    sized(&save.join(format!("{A}-work/android-pack/a")), 50);
    sized(&save.join(format!("{A}-work/android-shaders/pkg/a")), 70);
    sized(&save.join(format!("Game A [{A}][v0].png")), 5);
    sized(&save.join(format!("{A}-work/nro_collect.log")), 4);
    let places = Places {
        output: s(&save),
        data: t.0.join("data"),
        builder: t.0.join("repo"),
        temp: t.0.join("temp"),
        ..Places::default()
    };
    let got = storage::scan(&places);
    let sum = storage::summarise(&got);
    assert_eq!(
        sum.games
            .iter()
            .map(|g| g.name.as_str())
            .collect::<Vec<_>>(),
        ["Game A"]
    );
    let rows: BTreeMap<&str, &storage::Row> = sum.games[0]
        .rows
        .iter()
        .map(|r| (r.kind.as_str(), r))
        .collect();
    assert_eq!(
        rows.keys().copied().collect::<Vec<_>>(),
        ["imports", "packs", "work"]
    ); // the icon joins its .nup, the work files are one row
    assert_eq!(
        (rows["imports"].paths.len(), rows["imports"].size),
        (2, 105)
    );
    assert_eq!(
        (
            rows["work"].paths.len(),
            rows["work"].size,
            rows["work"].path.clone()
        ),
        (2, 74, s(&save.join(format!("{A}-work"))))
    );
    let (paths, size) = storage::plan(&got.lines, false);
    assert_eq!((paths.len(), size), (2, 74));
    let freed = storage::delete(
        &paths,
        &storage::scan(&places).lines,
        || false,
        |_, _, _| (),
    );
    assert_eq!(freed.freed, 74);
    assert!(save.join(format!("{A}-work/android-pack/a")).is_file());
    assert_eq!(
        (
            storage::gigabytes(0),
            storage::gigabytes(2048),
            storage::gigabytes(3 << 20)
        ),
        ("0 KB".into(), "2 KB".into(), "3 MB".into())
    );
}

#[test]
fn the_translator_cache_is_found_in_either_layout() {
    // peanuts/.build/ before the restructure day of Peanuts Native 0.2.1, .build/ after it
    for (layout, rel) in [
        ("old", "peanuts/.build/pc-translator"),
        ("new", ".build/pc-translator"),
    ] {
        let t = Temp::new();
        let repo = t.0.join("repo");
        sized(&repo.join(rel).join("abc/ready-1/dmsh_xlate.dll"), 120);
        let places = Places {
            data: t.0.join("data"),
            builder: repo.clone(),
            temp: t.0.join("temp"),
            ..Places::default()
        };
        let got: Vec<(String, String)> = storage::scan(&places)
            .lines
            .into_iter()
            .map(|l| (l.kind, l.path))
            .collect();
        assert_eq!(
            got,
            [(
                "translator".to_string(),
                s(&rel.split('/').fold(repo.clone(), |p, part| p.join(part)))
            )],
            "{layout}"
        );
    }
}
