// Developed by @davdxpx
//! The inventory against a device's storage in a temporary folder (tests/test_inventory.py of the Python builder).

mod common;

use adb::fake::{self, FakeAdb, FolderShell, THOR};
use common::*;
use devices::inventory::{self, FileStat, Game, Inventory, Judge, Leftover, PackInfo};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::Duration;

const PKG: &str = TEST;
const ROMS: &str = "/storage/emulated/0/Games/Switch/Peanut Roms";
const SD: &str = "/storage/1234-ABCD";
const PACKER: &str = "3d544a7b1c2d";
const CHAIN: &str = "0a1b2c3d";
const PEANUTS: &str = "0.1.11";
const A: &str = "0100000000A00000";
const B: &str = "0100000000B00000";
const C: &str = "0100000000C00000";
const D: &str = "0100000000D00000";
const E: &str = "0100000000E00000";
const F: &str = "0100000000F00000";

fn app() -> String {
    format!("/storage/emulated/0/Android/data/{PKG}/files")
}

struct Storage {
    tmp: PathBuf,
    status: Value,
}

impl Storage {
    fn new() -> Self {
        let tmp = scratch("inventory");
        std::fs::create_dir_all(tmp.join("storage/emulated/0")).unwrap();
        std::fs::create_dir_all(tmp.join("storage/self")).unwrap();
        let mut me = Self {
            tmp,
            status: Value::Null,
        };
        let mut rows = Vec::new();
        for (tid, state, version) in [
            (A, "ready", 720896),
            (B, "build", 0),
            (C, "ready", 65536),
            (D, "ready", 0),
            (E, "build", 0),
            (F, "building", 0),
        ] {
            let nup = format!("{ROMS}/Game {} [{tid}][v{version}].nup", &tid[10..12]);
            me.file(&nup, &"n".repeat(4096));
            let pack = format!("{ROMS}/{tid}-work/android-pack");
            let packer = if tid == D { "0ld0ld0ld0ld" } else { PACKER };
            me.pack(
                &pack,
                tid,
                version,
                packer,
                if tid == A {
                    "Peanuts Native Builder 1.1.0"
                } else {
                    "app 0.1.11"
                },
            );
            rows.push(
                json!({"title_id": tid, "name": format!("Game {}", &tid[10..12]), "state": state,
                             "game": nup.replace("/storage/emulated/0", "/sdcard"), "pack": pack}),
            );
        }
        me.status = json!({"schema": 1, "app": {"package": PKG, "version": PEANUTS, "keys": true, "firmware": false,
                                                "folders": {"game": {"path": "/sdcard/Games/Switch/Peanut Roms", "free": 1u64 << 30}}},
                           "library": rows, "game": {"running": false}});
        // what the app does not list
        me.pack(
            &format!("{}/packs/{A}", app()),
            A,
            720896,
            PACKER,
            "app 0.1.11",
        ); // a second pack of A
        me.file(&format!("{ROMS}/Game A0 [{A}].nsp"), &"x".repeat(2048)); // next to a ready game: Move to the PC
        me.file(&format!("{ROMS}/Game B0 [{B}].xci"), "x"); // the same folder, but B's, and B needs a build
        me.file(&format!("{ROMS}/Copy [{A}].nup.tmp"), &"t".repeat(100)); // a stopped copy
        me.file(&format!("{}/packs/tmp-1.tmp", app()), "t");
        me.file(&format!("{}/ctl/pc.json.tmp", app()), "{}"); // the PC link's write, mid-rename: not a leftover
        me.file("/storage/emulated/0/Download/movie.mp4.tmp", "t"); // not a place the PC copies to
        me.pack(
            &format!("{ROMS}/0100000000990000-work/android-pack"),
            "0100000000990000",
            0,
            PACKER,
            "",
        ); // its game is gone
        // the app's own work beside its games is no leftover: a -work with no pack, and the build folder's untagged .nup
        me.file(
            &format!("{ROMS}/0100000000980000-work/peanuts/job.json"),
            "{}",
        );
        me.file(
            &format!("{ROMS}/builds/0100000000970000/Some Game.nup"),
            "n",
        );
        me.pack(
            &format!("{ROMS}/builds/0100000000970000/0100000000970000-work/android-pack"),
            "0100000000970000",
            0,
            PACKER,
            "",
        );
        me.file(
            "/storage/emulated/0/Android/obb/hidden [0100000000770000].nsp",
            "x",
        ); // Android/ is skipped
        me.file("/storage/emulated/0/.trash/old.nsp", "x"); // hidden folders too
        me.file(&format!("{SD}/Switch/Other [0100000000880000].nsp"), "x"); // an SD card is searched
        me.file(
            &format!("{}/saves/{A}/0/save.bin", app()),
            &"s".repeat(3000),
        );
        me
    }

    fn file(&self, device: &str, text: &str) {
        write(&self.tmp.join(device.trim_start_matches('/')), text);
    }

    fn pack(&self, device: &str, tid: &str, version: u64, packer: &str, made_by: &str) {
        let mut rows = vec![
            ("format", "3".to_string()),
            ("title_id", tid.to_string()),
            ("version", version.to_string()),
            ("build", "main=abc".into()),
            ("shaders", format!("shaders/v-{CHAIN}/dmsh_vk.lib")),
            ("packer", packer.into()),
        ];
        if !made_by.is_empty() {
            rows.push(("made_by", made_by.into()));
        }
        self.file(
            &format!("{device}/pack.tsv"),
            &rows
                .iter()
                .map(|(k, v)| format!("{k}\t{v}\n"))
                .collect::<String>(),
        );
        self.file(&format!("{device}/main.patched.bin"), &"p".repeat(5000));
    }

    fn read(&self, game: bool) -> (Inventory, FakeAdb) {
        let shell = FolderShell::new(&self.tmp, Some(self.status.clone()), PKG, game);
        let fake = FakeAdb::start(&self.tmp, THOR, Some(shell.shell()));
        let inv = inventory::read(&fake.adb(), SERIAL, PKG, None, Duration::from_secs(30));
        (inv, fake)
    }
}

fn judge(pc: &[(&str, u64)], phone_only: &[&str], peanuts: &str, chain: &str) -> Judge {
    Judge {
        peanuts: peanuts.into(),
        packer: PACKER.into(),
        chain: chain.into(),
        pc: pc.iter().map(|(t, n)| (t.to_string(), *n)).collect(),
        phone_only: phone_only
            .iter()
            .map(|t| {
                (
                    t.to_string(),
                    "Its shaders are made while it runs.".to_string(),
                )
            })
            .collect(),
    }
}

fn states(inv: &Inventory, j: &Judge) -> HashMap<String, String> {
    inv.games
        .iter()
        .map(|g| (g.title_id.clone(), inventory::state(g, inv, j, false).state))
        .collect()
}

fn game<'a>(inv: &'a Inventory, tid: &str) -> &'a Game {
    inv.games.iter().find(|g| g.title_id == tid).unwrap()
}

fn kinds(inv: &Inventory) -> BTreeSet<(String, String)> {
    inv.leftovers
        .iter()
        .map(|x| {
            let parts: Vec<&str> = x.path.rsplitn(3, '/').collect();
            (x.kind.clone(), format!("{}/{}", parts[1], parts[0]))
        })
        .collect()
}

// -- the states --

#[test]
fn each_state() {
    let st = Storage::new();
    let (inv, fake) = st.read(false);
    assert_eq!(inv.stale, "");
    let asked = fake
        .requests()
        .iter()
        .filter(|r| {
            r.starts_with(&format!(
                "shell:am start -n {PKG}/dev.peanuts.ctl.Command -e cmd status"
            ))
        })
        .count();
    assert_eq!(asked, 1);
    let want: HashMap<String, String> = [
        (A, "ready"),
        (B, "build"),
        (C, "update_pc"),
        (D, "newer"),
        (E, "device_only"),
        (F, "building"),
    ]
    .iter()
    .map(|(t, s)| (t.to_string(), s.to_string()))
    .collect();
    assert_eq!(
        states(&inv, &judge(&[(C, 131072)], &[E], PEANUTS, CHAIN)),
        want
    );
    let a = game(&inv, A);
    assert_eq!(
        inventory::state(a, &inv, &judge(&[], &[], PEANUTS, CHAIN), true).state,
        "copying"
    );
    let older: BTreeSet<String> = states(&inv, &judge(&[(C, 131072)], &[E], "0.1.12", CHAIN))
        .into_values()
        .collect();
    assert_eq!(older, BTreeSet::from(["update_app".to_string()]));
    let newer: BTreeSet<String> = states(&inv, &judge(&[(C, 131072)], &[E], "0.1.10", CHAIN))
        .into_values()
        .collect();
    assert_eq!(newer, BTreeSet::from(["update_builder".to_string()]));
    assert!(inventory::made_on_pc(a));
    assert!(!inventory::made_on_pc(game(&inv, C)));
    let mut j = judge(&[], &[], PEANUTS, CHAIN);
    j.phone_only.insert(E.into(), "Phone only.".into());
    assert!(
        inventory::state(game(&inv, E), &inv, &j, false)
            .why
            .contains("firmware")
    );
}

#[test]
fn the_apps_build_wins() {
    let (inv, _) = Storage::new().read(false);
    let b = game(&inv, B);
    assert_eq!(
        b.pack_info.as_ref().unwrap().packer.as_deref(),
        Some(PACKER)
    ); // a pack the PC would call current
    assert_eq!(
        inventory::state(b, &inv, &judge(&[(B, 999999)], &[], PEANUTS, CHAIN), false).state,
        "build"
    );
}

#[test]
fn a_newer_shader_library() {
    let (inv, _) = Storage::new().read(false);
    assert_eq!(
        inventory::state(
            game(&inv, A),
            &inv,
            &judge(&[], &[], PEANUTS, "ffff0000"),
            false
        )
        .state,
        "newer"
    );
}

#[test]
fn an_app_that_never_ran_a_game() {
    let mut st = Storage::new();
    st.status["game"] = Value::Null; // a fresh install writes null until its first game
    let (inv, _) = st.read(false);
    assert!(!inv.running);
    assert!(!inv.games.is_empty());
}

#[test]
fn what_is_read() {
    let (inv, _) = Storage::new().read(false);
    let a = game(&inv, A);
    assert_eq!(a.version, Some(720896));
    assert_eq!(a.game, format!("{ROMS}/Game A0 [{A}][v720896].nup")); // /sdcard spelled as the storage it links to
    assert_eq!(a.sizes, (Some(4096), Some(6144)));
    assert_eq!(a.save.unwrap().0, 3000);
    assert!(a.save.unwrap().1 > fake::now() - 600);
    assert_eq!(
        inv.space
            .iter()
            .map(|s| s.path.as_str())
            .collect::<Vec<_>>(),
        ["/storage/emulated/0", SD]
    );
    assert_eq!(inv.space[0].free, 20 << 30);
    assert_eq!((inv.battery.level, inv.battery.charging), (Some(80), true));
    assert_eq!(inv.app["version"], json!(PEANUTS));
}

// -- leftovers --

#[test]
fn each_kind_of_leftover() {
    let (inv, _) = Storage::new().read(false);
    let want: BTreeSet<(String, String)> = [
        ("tmp", format!("Peanut Roms/Copy [{A}].nup.tmp")),
        ("tmp", "packs/tmp-1.tmp".into()),
        ("orphan", "0100000000990000-work/android-pack".into()),
        ("second", format!("packs/{A}")),
        ("game", format!("Peanut Roms/Game A0 [{A}].nsp")),
    ]
    .into_iter()
    .map(|(k, p)| (k.to_string(), p))
    .collect();
    assert_eq!(kinds(&inv), want);
    assert!(
        inv.leftovers
            .iter()
            .filter(|x| x.kind == "game")
            .all(|x| x.action == "move")
    );
    assert!(
        inv.leftovers
            .iter()
            .filter(|x| x.kind != "game")
            .all(|x| x.action == "clean")
    );
    assert!(inv.leftovers.iter().all(|x| x.size.unwrap_or(0) > 0));
    assert!(inv.leftovers.iter().all(|x| x.stat.unwrap().mtime > 0)); // read with the inventory, for Clean up
}

#[test]
fn game_files_next_to_a_game_that_is_not_ready_stay() {
    let mut st = Storage::new();
    let (inv, _) = st.read(false);
    assert!(
        !inv.leftovers
            .iter()
            .any(|x| x.path.contains(B) && x.kind == "game")
    );
    st.status["library"][0]["state"] = json!("build");
    let (inv, _) = st.read(false);
    assert!(!inv.leftovers.iter().any(|x| x.kind == "game"));
}

#[test]
fn no_pack_is_judged_without_the_apps_list() {
    let st = Storage::new();
    let shell = FolderShell::new(&st.tmp, None, PKG, false); // an app that never answers
    let fake = FakeAdb::start(&st.tmp, THOR, Some(shell.shell()));
    // half waits for the answer; the read itself needs the rest on a busy PC
    let inv = inventory::read(&fake.adb(), SERIAL, PKG, None, Duration::from_secs(6));
    assert_eq!(inv.stale, "");
    assert!(inv.note.contains("no answer"), "{}", inv.note);
    let found: BTreeSet<&str> = inv.leftovers.iter().map(|x| x.kind.as_str()).collect();
    assert_eq!(found, BTreeSet::from(["tmp"])); // only the app folder's .tmp: the game folder is not known either
}

#[test]
fn the_search_skips_android_and_hidden_folders() {
    let st = Storage::new();
    let command = inventory::search_command(&["/storage/emulated/0".into(), SD.into()], &app());
    assert!(command.contains("-path /storage/emulated/0/Android"));
    assert!(!command.contains("/sdcard"));
    let found = FolderShell::new(&st.tmp, None, PKG, false)
        .call(SERIAL, &command)
        .out;
    assert!(found.contains(&format!("{SD}/Switch/Other [0100000000880000].nsp")));
    assert!(found.contains(&format!("{}/packs/{A}/pack.tsv", app()))); // the app's own folder is searched on its own
    assert!(!found.contains("obb"));
    assert!(!found.contains(".trash"));
}

// -- running games and failures --

#[test]
fn nothing_is_sent_while_a_game_runs() {
    let (inv, fake) = Storage::new().read(true);
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:am")));
    assert!(inv.running);
    assert_eq!(
        inv.note,
        "A game is running and the app has not written its status yet"
    );
    assert!(inv.games.is_empty());
}

#[test]
fn a_status_left_while_a_game_runs_is_read_as_it_is() {
    let st = Storage::new();
    st.read(false); // the app wrote its file once
    let (inv, fake) = st.read(true);
    assert!(!fake.requests().iter().any(|r| r.starts_with("shell:am")));
    assert_eq!(inv.games.len(), 6);
    assert_eq!(inv.note, "");
}

#[test]
fn a_timeout_keeps_the_last_inventory() {
    let st = Storage::new();
    let (last, _) = st.read(false);
    let shell = FolderShell::new(&st.tmp, Some(st.status.clone()), PKG, false);
    let slow = fake::shell(move |serial, command| {
        if command.starts_with("find") {
            std::thread::sleep(Duration::from_millis(2500));
        }
        shell.call(serial, command)
    });
    let fake = FakeAdb::start(&st.tmp, THOR, Some(slow));
    let inv = inventory::read(
        &fake.adb(),
        SERIAL,
        PKG,
        Some(&last),
        Duration::from_secs(2),
    );
    assert_eq!(inv.stale, "Could not read everything");
    assert_eq!(inv.games, last.games);
    assert_eq!(inv.read, last.read);
}

#[test]
fn a_game_gone_from_the_device_is_forgotten() {
    let st = Storage::new();
    let data = st.tmp.join("data");
    let path = devices::transfers::records_file(&data, SERIAL);
    base::write_json(
        &path,
        &json!({"games": {A: {"files": {}}, "0100000000990000": {"files": {}}}}),
        1,
    )
    .unwrap();
    let (inv, _) = st.read(false);
    let stale = Inventory {
        stale: inventory::STALE.into(),
        ..inv.clone()
    };
    assert!(inventory::forget_gone(&data, SERIAL, &stale).is_empty()); // a failed read forgets nothing
    let no_app = Inventory {
        app: Map::new(),
        ..inv.clone()
    };
    assert!(inventory::forget_gone(&data, SERIAL, &no_app).is_empty()); // nor one without the app's status
    assert_eq!(
        inventory::forget_gone(&data, SERIAL, &inv),
        ["0100000000990000"]
    );
    let left: Vec<String> = devices::transfers::read_records(&data, SERIAL)
        .games
        .keys()
        .cloned()
        .collect();
    assert_eq!(left, [A]);
}

#[test]
fn a_pc_update_from_the_library() {
    let st = Storage::new();
    let repo = st.tmp.join("repo");
    write(
        &repo.join("dm/games").join(C).join("game.tsv"),
        "build\tv131072\t1.2.0\tmain=x\n",
    );
    let pack = st.tmp.join("pc-pack");
    std::fs::create_dir_all(&pack).unwrap();
    let records = [
        json!({"app": C, "version": "1.2.0", "pack": pack.to_string_lossy()}),
        json!({"app": D, "version": "v5", "pack": st.tmp.join("gone").to_string_lossy()}),
    ]
    .map(|r| r.as_object().unwrap().clone());
    assert_eq!(
        inventory::pc_versions(&records, &repo),
        HashMap::from([(C.to_string(), 131072)])
    );
}

#[test]
fn chain_and_profile_builds_work_in_either_layout() {
    for (layout, header, games) in [
        ("0.2.x", "dm/gfx/nvn/dmsh_chain_vk.h", "dm/games"),
        ("B", "engine/gfx/nvn/dmsh_chain_vk.h", "games"),
    ] {
        let st = Storage::new();
        let repo = st.tmp.join(layout);
        write(
            &repo.join(header),
            "// header\n#define DMSH_VK_CHAIN \"cbe3ef255d8a\"\n",
        );
        write(
            &repo.join(games).join(C).join("game.tsv"),
            "build\tv131072\t1.2.0\tmain=x\n",
        );
        assert_eq!(inventory::chain(&repo), "cbe3ef255d8a", "{layout}");
        assert_eq!(
            inventory::profile_builds(&repo, C),
            BTreeMap::from([(131072, "1.2.0".to_string())]),
            "{layout}"
        );
    }
}

// -- describe --

fn described(extra_leftovers: bool) -> Inventory {
    let g = |tid: &str, state: &str, made: &str| Game {
        title_id: tid.into(),
        name: tid.into(),
        app_state: state.into(),
        game: format!("{ROMS}/{tid}.nup"),
        pack: format!("{ROMS}/{tid}-work/android-pack"),
        pack_info: Some(PackInfo {
            packer: Some(PACKER.into()),
            made_by: (!made.is_empty()).then(|| made.into()),
            ..PackInfo::default()
        }),
        version: Some(1),
        sizes: (Some(1 << 30), Some(0)),
        save: None,
    };
    let x = |path: String, kind: &str, action: &str, size: u64, stat: bool| Leftover {
        path,
        kind: kind.into(),
        title_id: String::new(),
        action: action.into(),
        size: Some(size),
        stat: stat.then_some(FileStat { size: 1, mtime: 5 }),
    };
    let status = json!({"version": PEANUTS, "folders": {"game": {"path": ROMS}}})
        .as_object()
        .unwrap()
        .clone();
    Inventory {
        package: PKG.into(),
        app: status,
        games: vec![
            g(A, "ready", "Peanuts Native Builder 1.1.0"),
            g(B, "build", ""),
            g(C, "ready", "app 0.1.11"),
            g(D, "build", ""),
        ],
        leftovers: if extra_leftovers {
            vec![
                x(format!("{ROMS}/x.tmp"), "tmp", "clean", 300 << 20, true),
                x(
                    format!("{}/packs/{A}", app()),
                    "second",
                    "clean",
                    200 << 20,
                    true,
                ),
                x(
                    format!("/storage/emulated/0/Builds/{A}/pack"),
                    "second",
                    "clean",
                    900 << 20,
                    true,
                ),
                x(format!("{ROMS}/{A}.nsp"), "game", "move", 6 << 30, true),
                x(format!("{ROMS}/y.tmp"), "tmp", "clean", 1 << 20, false),
            ]
        } else {
            vec![]
        },
        ..Inventory::default()
    }
}

#[test]
fn the_lines_and_the_rows() {
    let f = inventory::describe(&described(true), &judge(&[(C, 2)], &[], PEANUTS, ""));
    assert_eq!(
        f.lines,
        [
            "1 game needs an update",
            "2 games need a build",
            "500 MB of leftovers",
            "6.0 GB of game files can move to the PC"
        ]
    );
    let lines: Vec<&str> = f.games[..3].iter().map(|g| g.line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "Ready · Built on the PC",
            "Needs a build · The pack does not start this game",
            "Update on the PC · Built on the device"
        ]
    );
    assert_eq!(f.games[0].size, "1.0 GB");
    assert_eq!(f.clean_size, "500 MB");
}

#[test]
fn clean_up_offers_only_the_folders_the_pc_looks_after() {
    let f = inventory::describe(&described(true), &judge(&[], &[], PEANUTS, ""));
    let got: Vec<(&str, bool, &str)> = f
        .leftovers
        .iter()
        .map(|x| (x.kind.as_str(), x.clean, x.action.as_str()))
        .collect();
    // the last one's stat is unknown: Clean up could not tell whether it changed
    assert_eq!(
        got,
        [
            ("tmp", true, "clean"),
            ("second", true, "clean"),
            ("second", false, ""),
            ("game", false, "move"),
            ("tmp", false, "")
        ]
    );
}

#[test]
fn nothing_to_do_and_a_stale_read() {
    let mut inv = described(false);
    inv.games.truncate(1);
    let j = judge(&[], &[], PEANUTS, "");
    assert!(inventory::describe(&inv, &j).lines.is_empty());
    let stale = Inventory {
        stale: inventory::STALE.into(),
        ..inv.clone()
    };
    assert_eq!(
        inventory::describe(&stale, &j).lines,
        ["Could not read everything"]
    );
    assert_eq!(
        inventory::describe(&inv, &judge(&[], &[], "0.1.12", "")).lines,
        ["Update Peanuts Native on the device first"]
    );
}

#[test]
fn the_findings_as_the_hub_keeps_them() {
    let f = inventory::describe(&described(true), &judge(&[], &[], PEANUTS, ""));
    let m = f.to_map();
    let keys: Vec<&str> = m.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        ["lines", "games", "leftovers", "cleanSize", "stale", "note"]
    );
    let row = m["leftovers"][0].as_object().unwrap();
    let keys: Vec<&str> = row.keys().map(String::as_str).collect();
    assert_eq!(
        keys,
        [
            "path",
            "name",
            "kind",
            "words",
            "size",
            "sizeWords",
            "clean",
            "stat",
            "when",
            "action"
        ]
    );
    assert_eq!(m["leftovers"][4]["stat"], json!({}));
}

#[test]
fn leftovers_skip_save_restore_tmp_files() {
    let app_dir = format!("/storage/emulated/0/Android/data/{TEST}/files");
    let found = vec![
        format!("{app_dir}/saves/part.tmp"),
        format!("{app_dir}/ctl/pc.json.tmp"),
        format!("{app_dir}/packs/leftover.tmp"),
    ];
    let app = json!({ "folders": { "game": { "path": "/sdcard/Peanut Roms" } } })
        .as_object()
        .cloned()
        .unwrap();
    let got = inventory::leftovers(&found, &[], &BTreeMap::new(), &app, &app_dir);
    let paths: Vec<&str> = got.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(paths, [format!("{app_dir}/packs/leftover.tmp")]);
}

#[test]
fn watch_reuses_batched_phone_only_cache_until_packer_changes() {
    use devices::inventory::{Context, Watch};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let tmp = scratch("phone_only");
    let app_dir = app();
    std::fs::create_dir_all(tmp.join(app_dir.trim_start_matches('/'))).unwrap();
    let shell = FolderShell::new(&tmp, None, TEST, false);
    let fake = FakeAdb::start(&tmp, THOR, Some(shell.shell()));
    let adb = fake.adb();
    let calls = Arc::new(AtomicUsize::new(0));
    let make_ctx = |packer: &str| {
        let calls_ref = calls.clone();
        Context {
            peanuts: String::new(),
            packer: packer.into(),
            chain: String::new(),
            repo: tmp.join("repo"),
            records: vec![],
            downloaded: Default::default(),
            phone_only: Arc::new(|_| panic!("batch should be used")),
            phone_only_batch: Some(Arc::new(move |apps: &[&str]| {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                apps.iter()
                    .map(|&a| (a.to_string(), "phone only".into()))
                    .collect()
            })),
        }
    };
    let mut inv = Inventory {
        package: TEST.into(),
        ..Inventory::default()
    };
    for tid in [A, B] {
        inv.games.push(Game {
            title_id: tid.into(),
            ..Game::default()
        });
    }
    let look = inventory::Look {
        serial: SERIAL.into(),
        transport: SERIAL.into(),
        package: TEST.into(),
        last: Some(inv),
        status_only: true,
    };
    let main_watch = Watch::default();
    let w1 = Watch::with_cache(main_watch.cache());
    let _ = w1.read(&adb, &tmp, &look, &make_ctx("sha1")).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let w2 = Watch::with_cache(main_watch.cache());
    let _ = w2.read(&adb, &tmp, &look, &make_ctx("sha1")).unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "second read hits shared cache"
    );
    let w3 = Watch::with_cache(main_watch.cache());
    let _ = w3.read(&adb, &tmp, &look, &make_ctx("sha2")).unwrap();
    assert_eq!(
        calls.load(Ordering::SeqCst),
        2,
        "new packer sha invalidates cache"
    );
}
