// Developed by @davdxpx
//! test_builder_ui.py, test_build_queue.py and test_add_update.py without the window: reading, building, stopping, the list and
//! Add update or DLC, with a stand-in probe and a stand-in packer (a Python script that prints what the real one prints).

use super::*;
use crate::builder::{Builder, Copied, CopyError, Copying, Event, Phone, Setup};
use crate::game::{Packer, Title};
use crate::queue::Options;
use pnb_core::WatchedFile;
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
            self.events.extend(self.b.drain());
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
            self.events.extend(self.b.drain());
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
        ("failed", "This game has no profile yet")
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
    assert_eq!(first.reason, "This game has no profile yet");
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
        let nup = w.nup(&format!("Copied {i}"), ONE, 393216);
        w.drop(&[&nup]);
        w.b.set_options(Options {
            push: true,
            ..w.b.options.clone()
        });
        w.b.build("");
        w.wait(|b| b.progress.count == "31 MB/s · 30 s left");
        assert_eq!(w.b.progress.step, "copy");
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
    assert_eq!(w.b.state, "reading");
    w.wait(|b| b.state == "ready");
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
    assert!(w.b.drain().contains(&Event::MoreWanted));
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

#[test]
fn native_job_cooperative_cancel_exits_cleanly() {
    use crate::build::{Job, JobEvent};
    let t = Temp::new();
    let script = "import json, sys\nprint('ready', flush=True)\nfor line in sys.stdin:\n    if json.loads(line).get('cmd') == 'cancel':\n        print('cancelled', flush=True)\n        sys.exit(130)\n";
    let cmd = vec![
        python().to_string_lossy().into_owned(),
        "-u".into(),
        "-c".into(),
        script.into(),
    ];
    let env = BTreeMap::new();
    let job = Job::start_native(&cmd, &t.0, &env);
    let mut lines = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(JobEvent::Line(l)) = job.events.recv_timeout(Duration::from_millis(200)) {
            lines.push(l);
            if lines.iter().any(|l| l == "ready") {
                break;
            }
        }
    }
    assert!(lines.iter().any(|l| l == "ready"), "lines={lines:?}");
    let started = Instant::now();
    job.stop();
    let mut code = None;
    while Instant::now() < deadline {
        match job.events.recv_timeout(Duration::from_millis(200)) {
            Ok(JobEvent::Line(l)) => lines.push(l),
            Ok(JobEvent::Done(c)) => {
                code = Some(c);
                break;
            }
            Err(_) => {}
        }
    }
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(lines.iter().any(|l| l == "cancelled"), "lines={lines:?}");
    assert_eq!(code, Some(130));
}

#[test]
fn native_job_watchdog_kills_ignoring_process_and_spawns_once() {
    use crate::build::{Job, JobEvent};
    let t = Temp::new();
    let script = "import sys, time\nprint('ready', flush=True)\ntime.sleep(30)\n";
    let cmd = vec![
        python().to_string_lossy().into_owned(),
        "-u".into(),
        "-c".into(),
        script.into(),
    ];
    let job =
        Job::start_native_with_grace(&cmd, &t.0, &BTreeMap::new(), Duration::from_millis(120));
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut ready = false;
    while Instant::now() < deadline {
        if let Ok(JobEvent::Line(l)) = job.events.recv_timeout(Duration::from_millis(200))
            && l == "ready"
        {
            ready = true;
            break;
        }
    }
    assert!(ready);
    let started = Instant::now();
    job.stop();
    assert!(job.watchdog_started());
    job.stop();
    assert!(job.watchdog_started());
    let mut done = false;
    while Instant::now() < deadline {
        if let Ok(JobEvent::Done(_)) = job.events.recv_timeout(Duration::from_millis(200)) {
            done = true;
            break;
        }
    }
    assert!(done);
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// Compiles a tiny cross-platform stand-in `peanuts-pack` executable once into temp storage.
fn stub_peanuts_pack() -> PathBuf {
    static BIN: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    BIN.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("pnb-stub-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("stub.rs");
        let name = if cfg!(windows) {
            "peanuts-pack.exe"
        } else {
            "peanuts-pack"
        };
        let bin = dir.join(name);
        std::fs::write(
            &src,
            r#"use std::{env, fs, path::PathBuf, thread, time::Duration};
fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() { std::process::exit(2); }
    match args[0].as_str() {
        "can-build" => {
            let input = args.get(1).map(String::as_str).unwrap_or("");
            if input.contains("Timeout") {
                thread::sleep(Duration::from_secs(10));
                return;
            }
            if input.contains("BadJson") {
                println!("{{broken");
                return;
            }
            let force_hybrid = input.contains("Hybrid")
                || args.windows(2).any(|w| w[0] == "--env" && w[1] == "PN_RUST_SPLIT=0");
            let mode = if force_hybrid { "hybrid_python_split" } else { "native" };
            println!("{{\"mode\":\"{mode}\",\"input_kind\":\"nup\",\"reasons\":[],\"missing_formats\":[],\"needs_oodle\":false,\"needs_runtime_capture\":false,\"native_import_available\":true}}");
        }
        "build" => {
            let out = args.windows(2)
                .find(|w| w[0] == "--out")
                .map(|w| PathBuf::from(&w[1]))
                .unwrap_or_else(|| PathBuf::from("android-pack"));
            let _ = fs::create_dir_all(&out);
            let out_s = out.to_string_lossy().replace('\\', "\\\\");
            eprintln!("{{\"phase\":\"game\",\"step\":\"select\",\"done\":0,\"total\":0,\"elapsed_ms\":1,\"rss_mib\":0,\"title_id\":\"0100000000010000\",\"message\":\"0100000000010000 First Game\"}}");
            eprintln!("{{\"phase\":\"rewrite\",\"step\":\"modules\",\"done\":1,\"total\":2,\"elapsed_ms\":2,\"rss_mib\":0}}");
            eprintln!("{{\"phase\":\"shader_build\",\"step\":\"warning\",\"done\":0,\"total\":0,\"elapsed_ms\":3,\"rss_mib\":0,\"message\":\"cache cold\"}}");
            eprintln!("{{\"phase\":\"shader_build\",\"step\":\"translate\",\"done\":2,\"total\":2,\"elapsed_ms\":4,\"rss_mib\":0}}");
            eprintln!("{{\"phase\":\"pack\",\"step\":\"ready\",\"done\":0,\"total\":0,\"elapsed_ms\":5,\"rss_mib\":0,\"title_id\":\"0100000000010000\",\"pack_path\":\"{out_s}\"}}");
            eprintln!("{{\"phase\":\"done\",\"step\":\"complete\",\"done\":0,\"total\":0,\"elapsed_ms\":6,\"rss_mib\":0,\"title_id\":\"0100000000010000\",\"pack_path\":\"{out_s}\"}}");
            println!("{{\"ok\":true,\"dry_run\":false,\"total_elapsed_ms\":6,\"members\":[]}}");
        }
        _ => std::process::exit(2),
    }
}
"#,
        )
        .unwrap();
        let st = std::process::Command::new("rustc")
            .args([
                "--edition=2021",
                src.to_str().unwrap(),
                "-o",
                bin.to_str().unwrap(),
            ])
            .status()
            .expect("rustc must be available to compile stub");
        assert!(st.success(), "failed to compile stub peanuts-pack");
        bin
    })
    .clone()
}

fn install_stub(repo: &Path) {
    let stub = stub_peanuts_pack();
    let dst_name = if cfg!(windows) {
        "peanuts-pack.exe"
    } else {
        "peanuts-pack"
    };
    let dst = repo.join("bin").join(dst_name);
    std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
    std::fs::copy(&stub, &dst).unwrap();
}

#[test]
fn native_builder_end_to_end_and_fallbacks() {
    use crate::build::{CanBuildMode, query_can_build, query_can_build_with_timeout};

    // 1. Happy path: native can-build -> native build -> JSONL events -> library.add
    let mut w = Bench::new(QUEUE_PROFILE, 393216);
    install_stub(&w.b.packer.repo);
    let out_dir = w.t.0.join("out");
    w.b.set_output(&s(&out_dir));
    let nup = w.nup("First Game", ONE, 393216);
    w.drop(&[&nup]);
    assert!(w.b.build(""));
    w.wait(|b| b.state != "building");
    assert_eq!(w.b.state, "done", "{:?}", w.b.log.lines);
    assert!(w.b.result.ready);
    assert_eq!(w.b.result.game, s(&nup));
    assert!(
        w.b.log
            .lines
            .iter()
            .any(|l| l.contains("[YELLOW] cache cold"))
    );
    assert_eq!(w.b.library.records.len(), 1);
    assert!(w.b.log.lines[0].contains("--events jsonl"));

    // 2. Fallback on hybrid_python_split & invalid JSON
    for label in ["Hybrid Game", "BadJson Game"] {
        let mut wf = Bench::new(QUEUE_PROFILE, 393216);
        install_stub(&wf.b.packer.repo);
        let nup_f = wf.nup(label, ONE, 393216);
        wf.drop(&[&nup_f]);
        assert!(wf.b.build(""));
        wf.wait(|b| b.state != "building");
        assert_eq!(wf.b.state, "done", "label={label} log={:?}", wf.b.log.lines);
        assert!(
            !wf.b.log.lines[0].contains("--events jsonl"),
            "expected Python fallback for {label}, got {}",
            wf.b.log.lines[0]
        );
    }

    // 3. Fallback on untagged .nup (empty game.app)
    let mut wu = Bench::new(QUEUE_PROFILE, 393216);
    install_stub(&wu.b.packer.repo);
    let untagged = put(&wu.t.0.join("nups/Untagged.nup"), b"NUP");
    wu.drop(&[&untagged]);
    assert!(wu.b.game.app.is_empty());
    assert!(wu.b.build(""));
    wu.wait(|b| b.state != "building");
    assert_eq!(wu.b.state, "done", "{:?}", wu.b.log.lines);
    assert!(!wu.b.log.lines[0].contains("--events jsonl"));

    // 4. Fallback on multi-program .nup
    let mut wm = Bench::new(QUEUE_PROFILE, 393216);
    install_stub(&wm.b.packer.repo);
    let mut buf = vec![0u8; 0x80 + 0x30 + 2 * 0x40];
    buf[0..4].copy_from_slice(b"NUP\x01");
    buf[8..16].copy_from_slice(&0x80u64.to_le_bytes());
    buf[72..76].copy_from_slice(&2u32.to_le_bytes());
    buf[0x80..0x84].copy_from_slice(b"TOC\x01");
    buf[0xB0..0xB8].copy_from_slice(&0x0100_0000_0001_0000u64.to_le_bytes());
    buf[0xF0..0xF8].copy_from_slice(&0x0100_0000_0002_0000u64.to_le_bytes());
    let multi = put(
        &wm.t.0.join(format!("nups/Multi [{ONE}][v393216].nup")),
        &buf,
    );
    wm.drop(&[&multi]);
    assert!(wm.b.build(""));
    wm.wait(|b| b.state != "building");
    assert_eq!(wm.b.state, "done", "{:?}", wm.b.log.lines);
    assert!(!wm.b.log.lines[0].contains("--events jsonl"));

    // 5. Env flag forwarding via --env
    let rep = query_can_build(
        &w.b.packer,
        &nup,
        None,
        &[("PN_RUST_SPLIT".into(), "0".into())],
    )
    .unwrap();
    assert_eq!(rep.mode, CanBuildMode::HybridPythonSplit);

    // 6. query_can_build timeout cleans up cleanly
    let timeout_nup = w.nup("Timeout Game", ONE, 393216);
    let t0 = Instant::now();
    let res = query_can_build_with_timeout(
        &w.b.packer,
        &timeout_nup,
        None,
        &[],
        Duration::from_millis(150),
    );
    assert_eq!(res, None);
    assert!(t0.elapsed() < Duration::from_secs(5));
}
