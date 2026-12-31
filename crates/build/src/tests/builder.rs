// Developed by @davdxpx
//! test_builder_ui.py, test_build_queue.py and test_add_update.py without the window: reading, building, stopping, the list and
//! Add update or DLC, with a stand-in probe and a stand-in packer (a Python script that prints what the real one prints).

use super::*;
use crate::builder::{Builder, Copied, CopyError, Copying, Event, Phone, Setup};
use crate::game::{Importer, Packer, Title};
use crate::queue::Options;
use base::WatchedFile;
use std::time::{Duration, Instant};

const ONE: &str = "0100000000010000";
const TWO: &str = "0100000000020000";
const UPDATE: &str = "0100000000010800";

/// Stands in for the build: it prints what the real one prints. A game named Slow takes long, Wait a moment; Broken fails, and
/// so does any game built without shaders.
const PACKER: &str = "import os, sys, time
PC_DECODE = {}
def check_device_steps(app): pass
if __name__ != '__main__': raise ImportError
game = sys.argv[1]
print('+ python pack_android.py', flush=True)
print('progress 500 1000 code', flush=True)
for _ in range(600 if 'Slow' in game else 30 if 'Wait' in game else 0): time.sleep(0.05)
print('shaders: building the Vulkan library', flush=True)
print('progress 30 40 check', flush=True)
if 'Broken' in game or '--no-shaders' in sys.argv: sys.exit('[RED] no profile for X in dm/games: the pack cannot be made')
print('done: pack (1.0 MiB)')
print('game:   ' + game)
print('pack:   ' + os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(sys.argv[0])))))
";

/// The probe: a file named Second is the other game's base, one named update or with the update's title ID is the first game's
/// update (`update` its version), one named dlc its DLC, any other its base.
fn answer(update: u64) -> impl Fn(&str) -> Vec<Title> + Send + Sync {
    move |f: &str| {
        let name = path_name(Path::new(f));
        let (app, id, kind, version, game) = if name.contains("Second") {
            (TWO, TWO.to_string(), "base", 0, "Second Game")
        } else if name.contains("update") || name.contains(UPDATE) {
            (ONE, UPDATE.to_string(), "update", update, "First Game")
        } else if name.contains("dlc") {
            (ONE, format!("{}1001", &ONE[..12]), "dlc", 0, "First Game")
        } else {
            (ONE, ONE.to_string(), "base", 0, "First Game")
        };
        vec![title(f, app, &id, kind, version, game)]
    }
}

struct Bench {
    t: Temp,
    b: Builder,
    imp: Arc<FakeImporter>,
    events: Vec<Event>,
}

impl Bench {
    /// Both games' profiles build `versions` (game.tsv rows); the probe's update is `update`.
    fn new(versions: &str, update: u64) -> Self {
        let t = Temp::new();
        let repo = t.0.join("repo");
        for (app, name) in [(ONE, "First Game"), (TWO, "Second Game")] {
            put(
                &repo.join("dm/games").join(app).join("game.tsv"),
                format!("name\t{name}\n{versions}").as_bytes(),
            );
        }
        put(
            &repo.join("peanuts/scripts/peanuts_build.py"),
            PACKER.as_bytes(),
        );
        let keys = put(&t.0.join("prod.keys"), b"x");
        let imp = FakeImporter::new(answer(update));
        let b = Builder::new(Setup {
            packer: Packer {
                python: python(),
                repo,
                ..Packer::default()
            },
            importer: Some(imp.clone()),
            tools: None,
            data: t.0.join("data"),
            covers: t.0.join("covers"),
            keys: s(&keys),
            output: String::new(),
            jobs: String::new(),
            builder_version: "1.3.0".into(),
            peanuts: "0.1.11".into(),
        });
        Self {
            t,
            b,
            imp,
            events: Vec::new(),
        }
    }

    fn wait(&mut self, done: impl Fn(&Builder) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end && !done(&self.b) {
            self.events.extend(self.b.drain(&[]));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            done(&self.b),
            "state {}, log {:?}",
            self.b.state,
            self.b.log.lines
        );
    }

    /// A short while for work that may run (a search) to come back.
    fn settle(&mut self) {
        let end = Instant::now() + Duration::from_millis(600);
        while Instant::now() < end {
            self.events.extend(self.b.drain(&[]));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn file(&self, folder: &str, name: &str) -> PathBuf {
        put(&self.t.0.join(folder).join(name), b"NSP")
    }

    fn nup(&self, name: &str, app: &str, version: u64) -> PathBuf {
        put(
            &self
                .t
                .0
                .join("nups")
                .join(format!("{name} [{app}][v{version}].nup")),
            b"NUP",
        )
    }

    fn drop(&mut self, paths: &[&Path]) {
        self.b.add_files(paths.iter().map(|p| s(p)).collect());
        self.wait(|b| b.state != "reading" && b.queue.entries.iter().all(|e| e.state != "reading"));
    }

    fn pick(&mut self, paths: &[&Path]) {
        self.b.add_more(paths.iter().map(|p| s(p)).collect());
        self.wait(|b| b.state != "reading" && !b.more.checking);
    }

    fn rows(&self) -> Vec<(String, String)> {
        self.b
            .queue
            .entries
            .iter()
            .map(|e| (e.name.clone(), e.state.clone()))
            .collect()
    }

    fn built(&self) -> Vec<crate::library::Built> {
        self.events
            .iter()
            .filter_map(|e| {
                if let Event::PackBuilt(b) = e {
                    Some((**b).clone())
                } else {
                    None
                }
            })
            .collect()
    }
}

const QUEUE_PROFILE: &str = "build\tv0\t1.0.0\tmain=00\nbuild\tv393216\t1.4.1\tmain=01\n";
const ADD_PROFILE: &str = "build\tv131072\t1.2.0\tmain=00\n";

fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

// ---- the page ----

#[test]
fn a_game_is_recognised_and_built() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    assert_eq!(
        (
            w.b.state,
            w.b.game.name.as_str(),
            w.b.game.version.as_str(),
            w.b.game.support.support.as_str()
        ),
        ("ready", "First Game", "1.4.1", "ready")
    );
    assert!(w.b.build(""));
    assert_eq!(w.b.state, "building");
    w.wait(|b| b.state != "building");
    assert_eq!(w.b.state, "done", "{:?}", w.b.log.lines);
    assert!(w.b.result.ready);
    assert_eq!(w.b.progress.rows.last().unwrap().state, "now");
    assert!(w.b.log.lines[0].starts_with("$ "));
    let built = w.built();
    assert_eq!(built.len(), 1); // announced once
    assert_eq!(
        (
            built[0].app.as_str(),
            built[0].name.as_str(),
            built[0].builder.as_str()
        ),
        (ONE, "First Game", "1.3.0")
    );
    assert_eq!(Path::new(&built[0].pack), w.t.0.join("repo"));
    assert_eq!(w.b.library.records.len(), 1); // the library has it
    assert!(w.events.contains(&Event::Finished));
    let logs: Vec<_> = std::fs::read_dir(w.t.0.join("data").join("logs"))
        .unwrap()
        .collect();
    assert_eq!(logs.len(), 1);
    // a stopped one says why
    w.b.clear_game();
    w.drop(&[&nup]);
    w.b.set_options(Options {
        no_shaders: true,
        ..w.b.options.clone()
    });
    w.b.build("");
    w.wait(|b| b.state != "building");
    assert_eq!(
        (w.b.state, w.b.problem.title.as_str()),
        ("failed", "This game has no build kit yet")
    );
    assert_eq!(w.b.log.lines.last().unwrap(), "Exited with code 1.");
}

#[test]
fn stop_ends_the_build_and_says_so() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("Slow Game", ONE, 393216);
    w.drop(&[&nup]);
    w.b.build("");
    w.wait(|b| b.log.lines.iter().any(|l| l.starts_with("progress 500")));
    assert!(w.b.building());
    let started = Instant::now();
    w.b.stop();
    assert!(w.b.progress.stopping);
    w.wait(|b| b.state != "building");
    assert!(started.elapsed() < Duration::from_secs(20)); // the 30 s sleep did not run out
    assert_eq!(
        (w.b.state, w.b.problem.title.as_str(), w.b.problem.stopped),
        ("failed", "The build was stopped", true)
    );
    assert_eq!(w.b.log.lines.last().unwrap(), "Stopped.");
    assert!(w.built().is_empty());
}

#[test]
fn the_output_folder_is_made_first() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let out = w.t.0.join("made").join("here");
    w.b.set_output(&s(&out));
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    w.b.build("");
    assert!(out.is_dir());
    w.wait(|b| b.state != "building");
    let cmd = &w.b.log.lines[0];
    assert!(cmd.contains("--out"), "{cmd}");
}

#[test]
fn a_nup_keeps_its_version_after_a_profile_update() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("Sample Game", ONE, 1);
    w.drop(&[&nup]);
    assert_eq!(w.b.game.support.support, "version");
    w.b.refresh_support(); // what a change of the game tables runs; it answers on a thread
    w.settle();
    w.settle();
    assert_eq!(w.b.game.support.support, "version");
}

#[test]
fn a_flat_dump_and_only_hex_title_ids() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let dump = w.t.0.join(format!("Sample Game [{ONE}]"));
    std::fs::create_dir_all(dump.join("exefs")).unwrap();
    w.drop(&[&dump]);
    assert_eq!(
        (w.b.state, w.b.game.kind.as_str(), w.b.game.app.as_str()),
        ("ready", "dump", ONE)
    );
    let odd = put(
        &w.t.0.join("Sample Game [NOTAHEXTITLEID!!][v1].nup"),
        b"NUP",
    );
    w.b.clear_game();
    w.drop(&[&odd]);
    assert_eq!(w.b.game.app, "");
}

#[test]
fn nothing_there_and_no_keys_say_why() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let txt = put(&w.t.0.join("notes.txt"), b"x");
    w.drop(&[&txt]);
    assert_eq!(
        (w.b.state, w.b.problem.title.as_str()),
        ("empty", "No game files there")
    );
    w.b.keys.clear();
    let f = w.file("keys", "First Game.nsp");
    w.drop(&[&f]);
    assert_eq!(
        (w.b.problem.title.as_str(), w.b.problem.keys),
        ("prod.keys is missing", true)
    );
    let keys = put(&w.t.0.join("mine.keys"), b"x");
    w.b.add_files(vec![s(&keys)]); // chosen keys: the files are read right after
    w.wait(|b| b.state == "ready");
    assert!(w.events.contains(&Event::Toast("prod.keys chosen".into())));
}

#[test]
fn export_copies_the_pack_and_its_game() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    let pack = w.t.0.join(format!("{ONE}-work")).join("android-pack");
    put(&pack.join("pack.tsv"), b"x");
    w.b.result.pack = s(&pack);
    w.b.result.packs = vec![(String::new(), s(&pack))];
    w.b.result.game = s(&nup);
    w.b.export_to(&s(&w.t.0.join("export")));
    assert_eq!(w.b.busy, "export");
    w.wait(|b| b.busy.is_empty());
    let out = PathBuf::from(&w.b.result.exported);
    assert_eq!(path_name(&out), "First Game");
    assert!(
        out.join(path_name(&nup)).is_file()
            && out
                .join(format!("{ONE}-work/android-pack/pack.tsv"))
                .is_file()
    );
    assert_eq!(w.b.output_folder(), Some(out));
}

// ---- the list ----

#[test]
fn one_game_works_as_before() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let (base, update) = (
        w.file("files", "First Game.nsp"),
        w.file("files", "First Game update.nsp"),
    );
    w.drop(&[&base, &update]);
    assert_eq!(
        (w.b.state, w.b.game.name.as_str(), w.rows()),
        ("ready", "First Game", vec![])
    );
    w.b.add_current();
    assert_eq!(w.b.state, "empty");
    let e = &w.b.queue.entries[0];
    assert_eq!(
        (
            e.name.as_str(),
            e.state.as_str(),
            e.inputs.as_ref().unwrap().len()
        ),
        ("First Game", "waiting", 2)
    );
}

#[test]
fn files_of_two_games_become_two_entries() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let files = [
        w.file("files", "First Game.nsp"),
        w.file("files", "Second Game.nsp"),
        w.file("files", "First Game update.nsp"),
    ];
    w.drop(&files.iter().map(PathBuf::as_path).collect::<Vec<_>>());
    assert_eq!(w.b.state, "empty");
    let got: BTreeMap<String, Vec<String>> =
        w.b.queue
            .entries
            .iter()
            .map(|e| {
                let mut names: Vec<String> = e
                    .inputs
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(|p| path_name(Path::new(p)))
                    .collect();
                names.sort();
                (e.name.clone(), names)
            })
            .collect();
    let want: BTreeMap<String, Vec<String>> = [
        (
            "First Game".to_string(),
            vec![
                "First Game update.nsp".to_string(),
                "First Game.nsp".to_string(),
            ],
        ),
        (
            "Second Game".to_string(),
            vec!["Second Game.nsp".to_string()],
        ),
    ]
    .into_iter()
    .collect();
    assert_eq!(got, want);
    assert!(
        w.b.queue
            .entries
            .iter()
            .all(|e| e.state == "waiting" && e.game.as_ref().unwrap().kind == "files")
    );
}

#[test]
fn a_folder_is_looked_through_one_level() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let folder = w.t.0.join("games");
    std::fs::create_dir_all(folder.join(format!("Dumped [{TWO}]")).join("exefs")).unwrap();
    put(
        &folder
            .join("deeper")
            .join(format!("Hidden [{ONE}][v393216].nup")),
        b"NUP",
    );
    put(&folder.join(format!("Packed [{ONE}][v393216].nup")), b"NUP");
    w.drop(&[&folder]);
    let mut got: Vec<(String, String)> =
        w.b.queue
            .entries
            .iter()
            .map(|e| (e.name.clone(), e.game.as_ref().unwrap().kind.clone()))
            .collect();
    got.sort();
    assert_eq!(got, [pair("Dumped", "dump"), pair("Packed", "nup")]);
}

#[test]
fn a_game_that_cannot_be_built_is_marked_on_the_list() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let (unknown, known) = (
        w.nup("Unknown", "0100000000099000", 393216),
        w.nup("Known", ONE, 393216),
    );
    w.drop(&[&unknown, &known]);
    let mut got: Vec<(String, String, String)> =
        w.b.queue
            .entries
            .iter()
            .map(|e| (e.name.clone(), e.state.clone(), e.reason.clone()))
            .collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("Known".into(), "waiting".into(), String::new()),
            (
                "Unknown".into(),
                "skipped".into(),
                "No profile for this game yet".into()
            )
        ]
    );
}

#[test]
fn a_failed_build_moves_on_and_each_build_has_its_log() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let (broken, fine) = (w.nup("Broken", ONE, 393216), w.nup("Fine", ONE, 393216));
    w.drop(&[&broken, &fine]);
    w.b.start_list();
    w.wait(|b| !b.queue.running);
    assert_eq!(w.rows(), [pair("Broken", "failed"), pair("Fine", "ready")]);
    let first = w.b.queue.entries[0].clone();
    assert_eq!(first.reason, "This game has no build kit yet");
    assert_eq!(
        w.b.queue.summary.as_ref().unwrap().words,
        "1 ready, 1 failed"
    );
    let log =
        std::fs::read_to_string(w.t.0.join("data/logs").join(format!("{}.log", first.id))).unwrap();
    assert!(log.contains("[RED] no profile for X"));
    w.b.open_entry(&first.id);
    assert_eq!((w.b.state, w.b.game.name.as_str()), ("failed", "Broken"));
    assert!(w.b.log.lines.iter().any(|l| l.contains("[RED]")));
    assert_eq!(
        w.events.iter().filter(|e| **e == Event::Finished).count(),
        1
    ); // once, when the list is done
}

#[test]
fn stop_this_game_against_stop_all() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let (slow, next) = (w.nup("Slow one", ONE, 393216), w.nup("Next", ONE, 393216));
    w.drop(&[&slow, &next]);
    w.b.start_list();
    w.wait(|b| b.state == "building" && b.has_job() && b.log.lines.len() > 2);
    w.b.stop();
    w.wait(|b| !b.queue.running);
    assert_eq!(
        w.rows().iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["stopped", "ready"]
    );

    w.b.queue.clear_finished();
    let (slow, later) = (w.nup("Slow two", ONE, 393216), w.nup("Later", ONE, 393216));
    w.drop(&[&slow, &later]);
    w.b.start_list();
    w.wait(|b| b.state == "building" && b.log.lines.len() > 2);
    w.b.stop_all();
    w.wait(|b| !b.has_job());
    assert_eq!(
        w.rows().iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["stopped", "waiting"]
    );
    assert!(!w.b.queue.running);
}

#[test]
fn the_built_pack_names_its_own_game_while_another_is_read() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let first = w.nup("Wait for it", ONE, 393216);
    w.drop(&[&first]);
    w.b.start_list();
    w.wait(|b| b.state == "building");
    let second = w.nup("Dropped meanwhile", TWO, 393216);
    w.drop(&[&second]); // read while the first one builds
    assert_eq!(w.b.game.name, "Wait for it");
    assert_eq!(
        w.rows().iter().map(|r| r.1.as_str()).collect::<Vec<_>>(),
        ["building", "waiting"]
    );
    w.wait(|b| !b.queue.running);
    let got: Vec<(String, String)> = w
        .built()
        .iter()
        .map(|b| (b.name.clone(), b.app.clone()))
        .collect();
    assert_eq!(
        got,
        [pair("Wait for it", ONE), pair("Dropped meanwhile", TWO)]
    );
}

/// The devices: one phone that copies (or says why it could not).
struct FakePhone {
    outcome: Result<Copied, CopyError>,
    calls: Mutex<Vec<PathBuf>>,
}

impl Phone for FakePhone {
    fn any_ready(&self) -> bool {
        true
    }

    fn to_phone(
        &self,
        _serial: &str,
        pack: &Path,
        _game: Option<&Path>,
        progress: &dyn Fn(Copying),
        _stop: &dyn Fn() -> bool,
    ) -> Result<Copied, CopyError> {
        self.calls.lock().unwrap().push(pack.into());
        progress(Copying {
            done: 10,
            total: 30,
            words: "31 MB/s · 30 s left".into(),
        });
        std::thread::sleep(Duration::from_millis(300));
        self.outcome.clone()
    }
}

#[test]
fn copy_to_the_phone_runs_after_the_build() {
    let outcomes = [
        Ok(Copied {
            files: 3,
            sent: "30 B".into(),
            took: 2.0,
            note: String::new(),
        }),
        Err(CopyError::Transfer(
            "Needs 2.1 GB more on the AYN Thor".into(),
        )),
    ];
    for (i, outcome) in outcomes.into_iter().enumerate() {
        let mut w = Bench::new(QUEUE_PROFILE, 393216);
        let phone = Arc::new(FakePhone {
            outcome: outcome.clone(),
            calls: Mutex::new(Vec::new()),
        });
        w.b.phone = Some(phone.clone());
        let kit = crate::game::Kit {
            identity: "peanuts/first 1.2.3 ab12".into(),
            ..Default::default()
        };
        w.b.packer.kits = [(ONE.to_string(), kit)].into();
        let nup = w.nup(&format!("Copied {i}"), ONE, 393216);
        w.drop(&[&nup]);
        w.b.set_options(Options {
            push: true,
            ..w.b.options.clone()
        });
        w.b.build("");
        w.wait(|b| b.progress.count == "31 MB/s · 30 s left");
        assert_eq!(w.b.progress.step, "copy");
        let record = Path::new(&w.b.result.packs[0].1).join("pnk.tsv");
        assert_eq!(
            std::fs::read_to_string(&record).unwrap(),
            "kit\tpeanuts/first 1.2.3 ab12\nmade\tpc\n",
            "the pack names its kit before it goes to the device"
        );
        w.wait(|b| matches!(b.state, "done" | "failed"));
        if outcome.is_ok() {
            assert_eq!((w.b.state, w.b.result.pushed), ("done", true));
        } else {
            assert_eq!(w.b.state, "failed");
            assert_eq!(
                w.b.problem.advice,
                "The pack itself is finished. Needs 2.1 GB more on the AYN Thor."
            );
        }
        assert_eq!(phone.calls.lock().unwrap().len(), 1);
        assert_eq!(w.built().len(), 1); // the pack is in the library even when the copy failed
        assert!(!w.b.log.lines.iter().any(|l| l.contains("--push")));
    }
}

#[test]
fn copy_to_phone_from_done_card_keeps_build_result_and_handles_failure() {
    let outcomes = [
        Ok(Copied {
            files: 2,
            sent: "20 B".into(),
            took: 1.0,
            note: String::new(),
        }),
        Err(CopyError::Transfer("No phone found".into())),
    ];
    for outcome in outcomes {
        let ok = outcome.is_ok();
        let mut w = Bench::new(QUEUE_PROFILE, 393216);
        let phone = Arc::new(FakePhone {
            outcome,
            calls: Mutex::new(Vec::new()),
        });
        w.b.phone = Some(phone.clone());
        let nup = w.nup("Done Game", ONE, 393216);
        w.drop(&[&nup]);
        w.b.build("");
        w.wait(|b| b.state == "done");
        let took_before = w.b.result.took.clone();
        assert!(!w.b.result.pushed);
        assert_eq!(w.built().len(), 1);

        w.b.copy_to_phone();
        assert_eq!(w.b.state, "building");
        w.wait(|b| b.state != "building");

        assert_eq!(w.b.state, "done");
        assert_eq!(w.b.result.pushed, ok);
        assert_eq!(w.b.result.took, took_before);
        assert_eq!(w.built().len(), 1);
        assert_eq!(phone.calls.lock().unwrap().len(), 1);
    }
}

#[test]
fn a_restored_list_waits_and_storage_waits_for_the_list() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let (a, b) = (w.nup("Kept", ONE, 393216), w.nup("Also kept", TWO, 393216));
    w.drop(&[&a, &b]);
    let again = crate::queue::Queue::open(&w.t.0.join("data"));
    assert_eq!(again.restored, 2);
    assert!(!w.b.building());
    w.b.queue.running = true; // between two builds of the list
    assert!(w.b.building());
    w.b.queue.running = false;
    assert_eq!(w.b.fraction(), None);
}

// ---- Add update or DLC ----

#[test]
fn joining_an_update_makes_the_version_supported() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let base = w.file("join", "First Game.nsp");
    w.drop(&[&base]);
    let g = &w.b.game;
    assert_eq!(
        (w.b.state, g.support.support.as_str(), g.contents.as_deref()),
        ("ready", "version", Some("Base v0"))
    );
    assert_eq!(
        (
            g.support.wanted.version,
            g.support.wanted.label.as_str(),
            g.support.wanted.title.as_str()
        ),
        (Some(131072), "1.2.0", UPDATE)
    );
    let update = w.file("elsewhere", "First Game update.nsp");
    w.pick(&[&update]);
    let g = &w.b.game;
    assert_eq!(
        (w.b.state, g.support.support.as_str(), g.contents.as_deref()),
        ("ready", "ready", Some("Base v0 · Update 1.2.0"))
    );
    assert_eq!(w.b.inputs.len(), 2);
}

#[test]
fn add_update_or_dlc_reads_on_the_card_and_never_leaves_it() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let base = w.file("card", "First Game.nsp");
    w.drop(&[&base]);
    let update = w.file("card", "First Game update.nsp");
    w.b.add_more(vec![s(&update)]);
    assert!(w.b.more.checking);
    // nothing is built or queued from a card that is being read
    assert!(!w.b.build(""));
    w.b.add_current();
    assert!(w.b.queue.entries.is_empty());
    let mut seen = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end && (w.b.more.checking || w.b.game.support.support != "ready") {
        w.events.extend(w.b.drain(&[]));
        seen.push((w.b.state, w.b.game.name.clone()));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        seen.iter()
            .all(|(state, name)| *state == "ready" && name == "First Game"),
        "{seen:?}"
    );
    assert_eq!(
        (w.b.more.checking, w.b.game.contents.as_deref()),
        (false, Some("Base v0 · Update 1.2.0"))
    );
}

#[test]
fn a_kit_index_fetched_later_reads_the_game_again_on_its_card() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    w.b.packer.tables = crate::game::Tables::Index(None);
    let (base, update) = (
        w.file("index", "First Game.nsp"),
        w.file("index", "First Game update.nsp"),
    );
    w.drop(&[&base, &update]);
    assert_eq!(
        (w.b.game.support.support.as_str(), w.b.game.version.as_str()),
        ("kits", "v131072")
    );
    let index = crate::game::parse_index(
        &format!(
            "# build kit index	format 1	app 0.1.11
{ONE}	First Game	1	ab	131072 @1.2.0 main=00
"
        ),
        "0.1.11",
    )
    .unwrap();
    let tables = crate::game::Tables::Index(Some(Arc::new(index)));
    w.b.set_tables(tables.clone());
    assert_eq!((w.b.state, w.b.more.checking), ("ready", true));
    w.wait(|b| !b.more.checking);
    assert_eq!(
        (
            w.b.state,
            w.b.game.support.support.as_str(),
            w.b.game.version.as_str()
        ),
        ("ready", "ready", "1.2.0")
    );
    let probed = w.imp.probed().len();
    w.b.set_tables(tables); // the same index again: nothing is read
    assert!(!w.b.more.checking);
    assert_eq!(w.imp.probed().len(), probed);
}

#[test]
fn a_file_of_another_game_is_refused() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let base = w.file("refuse", "First Game.nsp");
    w.drop(&[&base]);
    let (second, copy) = (
        w.file("refuse", "Second Game.nsp"),
        w.file("refuse", "First Game copy.nsp"),
    );
    w.pick(&[&second, &copy]);
    assert_eq!((w.b.state, w.b.inputs.clone()), ("ready", vec![s(&base)]));
    assert_eq!(
        w.b.more.refused,
        [
            "Second Game.nsp belongs to Second Game, not to First Game.",
            "First Game copy.nsp is the base game, not an update or DLC of First Game.",
        ]
    );
    let dlc = w.file("refuse", "First Game dlc.nsp");
    w.pick(&[&second, &dlc]); // the good one joins, the other is named
    assert_eq!(w.b.game.contents.as_deref(), Some("Base v0 · 1 DLC"));
    assert_eq!(
        w.b.more.refused,
        ["Second Game.nsp belongs to Second Game, not to First Game."]
    );
    w.pick(&[&dlc]);
    assert_eq!(w.b.more.refused, ["These files are in this game already."]);
}

#[test]
fn the_update_next_to_the_base_is_found_by_its_name() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let base = w.file("next", &format!("First Game [{ONE}][v0].nsp"));
    let near = w.file("next", &format!("First Game [{UPDATE}][v131072].nsp"));
    w.file("next", "Unrelated Game.nsp");
    w.file("next", "notes.txt");
    w.drop(&[&base]);
    w.wait(|b| b.more.found.is_some());
    let found = w.b.more.found.clone().unwrap();
    assert_eq!(
        (
            found.file.as_str(),
            found.label.as_str(),
            found.place.as_str()
        ),
        (s(&near).as_str(), "1.2.0", "next to it")
    );
    assert_eq!(w.imp.probed(), [vec![s(&base)], vec![s(&near)]]); // the base when it was chosen, then only the candidate
    w.b.add_found();
    w.wait(|b| b.state == "ready" && b.game.support.support == "ready");
    assert_eq!(w.b.game.contents.as_deref(), Some("Base v0 · Update 1.2.0"));
}

#[test]
fn the_update_in_a_watched_folder_is_found() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let base = w.file("watched-base", "First Game.nsp");
    let far = w.file("downloads", "patch 1.2.0 update.nsp");
    let other = w.file("downloads", "Second Game.nsp");
    let file = |app: &str, title: &str, kind: &str, version: u64, name: &str| WatchedFile {
        size: 3,
        mtime: 0.into(),
        app: app.into(),
        kind: kind.into(),
        version,
        name: name.into(),
        extra: [("title".to_string(), serde_json::Value::from(title))]
            .into_iter()
            .collect(),
    };
    w.b.watched.files = [
        (s(&far), file(ONE, UPDATE, "update", 131072, "First Game")),
        (s(&other), file(TWO, TWO, "base", 0, "Second Game")),
    ]
    .into_iter()
    .collect();
    w.drop(&[&base]);
    w.wait(|b| b.more.found.is_some());
    let found = w.b.more.found.clone().unwrap();
    assert_eq!(
        (found.file, found.place.as_str()),
        (s(&far), "in a watched folder")
    );
    assert_eq!(w.imp.probed(), [vec![s(&base)], vec![s(&far)]]);
}

#[test]
fn nothing_joins_and_nothing_is_read_without_a_candidate() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let base = w.file("alone", "First Game.nsp");
    w.drop(&[&base]);
    w.file("alone", "Unrelated Game.nsp");
    w.settle();
    assert_eq!(w.b.more.found, None);
    assert_eq!(w.imp.probed().len(), 1);
    assert_eq!(w.b.inputs.len(), 1);
}

#[test]
fn removing_a_file_reads_the_game_again() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let (base, update, dlc) = (
        w.file("remove", "First Game.nsp"),
        w.file("remove", "First Game update.nsp"),
        w.file("remove", "First Game dlc.nsp"),
    );
    w.drop(&[&base, &update, &dlc]);
    let g = w.b.game.clone();
    assert_eq!(
        (g.support.support.as_str(), g.contents.as_deref()),
        ("ready", Some("Base v0 · Update 1.2.0 · 1 DLC"))
    );
    assert_eq!(
        g.parts
            .unwrap()
            .iter()
            .map(|p| p.words.as_str())
            .collect::<Vec<_>>(),
        ["Base v0", "Update 1.2.0", "DLC"]
    );
    let before = w.imp.probed().len();
    w.b.remove_file(&s(&update));
    // read again on its card: the page stays on the game
    assert_eq!((w.b.state, w.b.more.checking), ("ready", true));
    w.wait(|b| !b.more.checking);
    assert_eq!(w.b.state, "ready");
    let g = w.b.game.clone();
    assert_eq!(
        (
            g.support.support.as_str(),
            g.contents.as_deref(),
            g.parts.unwrap().len()
        ),
        ("version", Some("Base v0 · 1 DLC"), 2)
    );
    assert_eq!(w.imp.probed()[before], [s(&base), s(&dlc)]);
}

#[test]
fn a_queue_entry_stuck_on_its_version_gets_add_update_or_dlc() {
    let mut w = Bench::new(ADD_PROFILE, 131072);
    let (first, second) = (
        w.file("queue", "First Game.nsp"),
        w.file("queue", "Second Game.nsp"),
    );
    w.drop(&[&first, &second]); // two games: two entries
    let stuck =
        w.b.queue
            .entries
            .iter()
            .find(|e| e.name == "First Game")
            .unwrap()
            .clone();
    assert_eq!(stuck.reason, "This version is not supported yet");
    w.b.add_to(&stuck.id);
    assert_eq!((w.b.state, w.b.game.name.as_str()), ("ready", "First Game"));
    assert!(w.b.drain(&[]).contains(&Event::MoreWanted));
    assert_eq!(
        w.b.queue
            .entries
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["Second Game"]
    );
    let update = w.file("queue", "First Game update.nsp");
    w.pick(&[&update]);
    assert_eq!(w.b.game.support.support, "ready");
}

/// A stand-in for app's kits: it answers with what it is given, after saying how far it is.
struct Kits {
    answer: Result<Packer, (String, String)>,
    asked: std::sync::Mutex<Vec<String>>,
    /// Waits until it is stopped (a slow download).
    slow: bool,
}

impl crate::builder::KitSource for Kits {
    fn prepare(
        &self,
        title_id: &str,
        progress: &dyn Fn(&'static str, u64, u64),
        stop: &dyn Fn() -> bool,
    ) -> Result<Packer, (String, String)> {
        self.asked.lock().unwrap().push(title_id.into());
        progress("packer", 50, 100);
        progress("packer", 100, 100);
        progress("unpack", 30, 100);
        while self.slow && !stop() {
            std::thread::sleep(Duration::from_millis(10));
        }
        progress("kit", 1, 1);
        self.answer.clone()
    }
}

fn kits(answer: Result<Packer, (String, String)>, slow: bool) -> Arc<Kits> {
    Arc::new(Kits {
        answer,
        asked: std::sync::Mutex::new(Vec::new()),
        slow,
    })
}

#[test]
fn the_kits_come_first_and_the_build_runs_with_their_packer() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    let source = kits(Ok(w.b.packer.clone()), false);
    w.b.kits = Some(source.clone());
    let index = crate::game::Tables::Index(Some(Arc::default()));
    w.b.packer.tables = index.clone();
    assert!(w.b.build(""));
    assert_eq!(w.b.state, "building");
    w.wait(|b| b.state != "building");
    assert_eq!(w.b.state, "done", "{:?}", w.b.log.lines);
    assert_eq!(*source.asked.lock().unwrap(), vec![ONE.to_string()]);
    assert_eq!(
        w.b.packer.tables, index,
        "the kits' packer reads the same game tables"
    );
    let rows: Vec<(&str, &str)> =
        w.b.progress
            .rows
            .iter()
            .take(3)
            .map(|r| (r.label.as_str(), r.state))
            .collect();
    assert_eq!(
        rows,
        vec![
            ("Fetching the packer", "done"),
            ("Unpacking the packer", "done"),
            ("Fetching the game's kit", "done")
        ]
    );
}

#[test]
fn kits_that_cannot_be_fetched_stop_the_build_with_their_words() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    let words = (
        "The kits could not be fetched".to_string(),
        "Connect to the internet once, or import kits in Settings › Kits".to_string(),
    );
    w.b.kits = Some(kits(Err(words.clone()), false));
    assert!(w.b.build(""));
    w.wait(|b| b.state != "building");
    assert_eq!(
        (
            w.b.state,
            w.b.problem.title.clone(),
            w.b.problem.advice.clone()
        ),
        ("failed", words.0, words.1)
    );
    assert!(
        !w.b.log.lines.iter().any(|l| l.starts_with("$ ")),
        "the packer did not run"
    );
    assert!(!w.b.problem.stopped);
}

#[test]
fn stop_ends_the_fetching_of_the_kits() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    w.b.kits = Some(kits(Ok(w.b.packer.clone()), true));
    assert!(w.b.build(""));
    w.wait(|b| b.progress.step == "unpack");
    // the unpacking is a step of its own, counted: the download's 100 % is not what the page shows meanwhile
    let p = &w.b.progress;
    assert_eq!(
        (p.label.as_str(), p.fraction, p.counted),
        ("Unpacking the packer", 0.3, true)
    );
    assert_eq!(
        p.rows
            .iter()
            .take(2)
            .map(|r| (r.label.as_str(), r.state))
            .collect::<Vec<_>>(),
        [
            ("Fetching the packer", "done"),
            ("Unpacking the packer", "now")
        ]
    );
    assert!(w.b.building());
    w.b.stop();
    w.wait(|b| b.state != "building");
    assert_eq!(
        (w.b.state, w.b.problem.title.as_str(), w.b.problem.stopped),
        ("failed", "The build was stopped", true)
    );
}

/// The stand-in importer with a program for Check files.
struct Runs(Arc<FakeImporter>, PathBuf);

impl Importer for Runs {
    fn probe(&self, keys: &str, files: &[String]) -> String {
        self.0.probe(keys, files)
    }

    fn icon(&self, _keys: &str, _file: &str, _app: &str, _out: &Path) -> bool {
        false
    }

    fn path(&self) -> Option<&Path> {
        Some(&self.1)
    }
}

#[test]
fn check_files_runs_before_the_first_build_fetched_the_packer() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let base = w.file("games", "First Game.nsp");
    let update = w.file("games", "First Game update.nsp");
    w.drop(&[&base, &update]);
    assert_eq!(w.b.state, "ready");
    // a fresh setup: the packer comes with the first build, so its folder is not there yet
    w.b.packer.repo = w.t.0.join("data/packer/663e598b/upstream");
    // Python stands in for the importer: without keys it runs `check` from the folder the check runs in
    w.b.importer = Some(Arc::new(Runs(w.imp.clone(), python())));
    w.b.keys = String::new();
    put(
        &w.b.data.join("check"),
        concat!(
            "import sys\n",
            "for n in (1, 2): print(f'  [  0.{n}s] 0123456789abcdef.nca  {n} / 2 MiB', flush=True)\n",
            "print('checked', len(sys.argv) - 1, 'files')\n",
        )
        .as_bytes(),
    );
    w.b.check_files();
    assert_eq!(w.b.busy, "check");
    w.wait(|b| b.busy.is_empty());
    assert_eq!(
        (w.b.game.checked.as_deref(), w.b.progress.fraction),
        (Some("good"), 1.0),
        "{:?}",
        w.b.log.lines
    );
    assert!(w.b.log.lines.contains(&"checked 2 files".to_string()));
    assert!(!w.b.packer.repo.exists());
}

#[test]
fn a_check_that_could_not_start_never_calls_the_files_damaged() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let base = w.file("games", "First Game.nsp");
    w.drop(&[&base]);
    let gone = w.t.0.join("tools").join("nximport_cli.exe");
    w.b.importer = Some(Arc::new(Runs(w.imp.clone(), gone)));
    w.b.check_files();
    w.wait(|b| b.busy.is_empty());
    assert_eq!(w.b.game.checked, None, "{:?}", w.b.log.lines);
    assert!(w.b.log.lines.iter().any(|l| l.starts_with("[ERROR] ")));
    assert!(w.events.contains(&Event::Toast(
        "The file check could not start. The log says why".into()
    )));
}

#[test]
fn a_list_build_that_cannot_start_after_its_kits_lets_the_list_go_on() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    w.b.kits = Some(kits(Ok(w.b.packer.clone()), false));
    let file = w.file("queue", "not a folder");
    w.b.set_output(&s(&file.join("packs"))); // as a drive that is gone: the folder cannot be made
    w.b.start_list();
    w.wait(|b| !b.queue.running);
    let e = &w.b.queue.entries[0];
    assert_ne!(e.state, "building");
    assert_eq!(e.problem.title, "The build did not start");
    assert_eq!(w.b.queue.current, "");
}

#[test]
fn removing_a_restored_waiting_entry_caps_restored_count() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    w.b.add_current();
    let id = w.b.queue.entries[0].id.clone();
    w.b.queue.restored = 1;
    assert!(w.b.queue.remove(&id));
    assert_eq!(w.b.queue.restored, 0);
}

#[test]
fn queue_is_not_idle_while_an_entry_is_reading() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let e = crate::queue::Entry::build("Reading", vec![], Options::default(), None, "reading", "");
    w.b.queue.push(e);
    assert!(!w.b.queue.idle());
}

#[test]
fn run_queued_keeps_the_ready_game_on_the_build_page() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let first = w.nup("First Game", ONE, 393216);
    let second = w.nup("Second Game", TWO, 393216);
    w.drop(&[&first]);
    assert_eq!((w.b.state, w.b.game.name.as_str()), ("ready", "First Game"));
    let second_entry = crate::queue::Entry::build(
        "Second Game",
        vec![s(&second)],
        Options::default(),
        Some(crate::game::Game {
            name: "Second Game".into(),
            app: TWO.into(),
            kind: "nup".into(),
            support: crate::game::Support {
                support: "ready".into(),
                ..crate::game::Support::default()
            },
            ..crate::game::Game::default()
        }),
        "waiting",
        "",
    );
    w.b.queue.push(second_entry);
    w.b.run_queued();
    w.wait(|b| !b.queue.running);
    assert_eq!(w.b.queue.entries.len(), 1);
    assert_eq!(w.b.queue.entries[0].name, "Second Game");
    assert_eq!(w.b.queue.entries[0].state, "ready");
}

#[test]
fn open_entry_clears_previous_progress_steps() {
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    let first = w.nup("First Game", ONE, 393216);
    w.drop(&[&first]);
    w.b.add_current();
    let id = w.b.queue.entries[0].id.clone();
    w.b.queue.entries[0].state = "failed".into();
    w.b.progress = crate::build::Progress {
        label: "Finishing up".into(),
        rows: vec![crate::build::StepRow {
            label: "Finishing up".into(),
            state: "now",
            took: String::new(),
        }],
        ..crate::build::Progress::default()
    };
    w.b.open_entry(&id);
    assert_eq!(w.b.state, "failed");
    assert!(w.b.progress.rows.is_empty());
    assert!(w.b.progress.label.is_empty());
}

#[test]
fn game_output_dir_sanitizes_per_game_subfolders() {
    use crate::builder::{game_output_dir, safe_game_folder};
    let mut g = crate::game::Game {
        app: ONE.into(),
        name: "My: Game*?".into(),
        ..crate::game::Game::default()
    };
    assert_eq!(game_output_dir("/out", false, &g), "/out");
    assert_eq!(game_output_dir("", true, &g), "");
    assert_eq!(
        game_output_dir("/out", true, &g),
        Path::new("/out")
            .join("My_ Game__")
            .to_string_lossy()
            .into_owned()
    );
    assert_eq!(safe_game_folder("CON", ONE), "CON_");
    assert_eq!(safe_game_folder("nul.txt", ONE), "nul.txt_");
    assert_eq!(safe_game_folder("Game... ", ONE), "Game");
    g.name.clear();
    assert_eq!(safe_game_folder(&g.name, &g.app), ONE);
}
