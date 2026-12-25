// Developed by @davdxpx
//! A build: the packer's command, its lines read as steps and progress, its problems in words, and the process it runs as.

use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

use crate::game::{Packer, RE_TITLE_ID};
use crate::{no_window, path_name, path_stem};

static RE_SPLIT: LazyLock<Regex> = re!(r"^progress:\s*(\d+)/(\d+)");
static RE_BUILD: LazyLock<Regex> = re!(r"^progress\s+(\d+)\s+(\d+)\s*(.*)");
static RE_MOD: LazyLock<Regex> = re!(r"^\s+(\S+):\s+(rewriting|done|unchanged|kept)");
static RE_PACK_OUT: LazyLock<Regex> = re!(r"^pack:\s+(.+?)(?:\s+\(([0-9A-Fa-f]{16})\))?\s*$");
static RE_GAME_OUT: LazyLock<Regex> = re!(r"^game:\s+(.+?)(?:\s+\(dry run:.*\))?\s*$");
static RE_IMPORT: LazyLock<Regex> = re!(r"^\s+\[\s*[\d.]+s\] .+?\s(\d+) / (\d+) MiB\s*$");

// ---- The command ----

/// What a build is asked to do; the packer's command is made from it.
#[derive(Clone, Debug, Default)]
pub struct BuildArgs {
    pub inputs: Vec<String>,
    pub keys: String,
    pub output: String,
    pub importer: Option<PathBuf>,
    pub update: String,
    pub jobs: String,
    pub no_shaders: bool,
    pub any_version: bool,
    pub force_nup: bool,
    pub dry_run: bool,
    pub push: bool,
    pub dest: String,
    pub serial: String,
    /// The kit's settings go into the pack as its profile.bin ([`Packer::own_profile`]).
    pub own_profile: bool,
    /// Several games in one: each gets its own pack.
    pub collection: bool,
    /// pack.tsv's made_by row: the inventory tells the PC's packs from the app's.
    pub made_by: String,
}

/// The packer's command line: `python -u peanuts_build.py <inputs> [options] [-- packer options]`.
pub fn build_command(packer: &Packer, a: &BuildArgs) -> Result<Vec<String>, String> {
    if a.inputs.is_empty() {
        return Err("Select at least one game file, .nup, or folder.".into());
    }
    let s = |v: &str| v.to_string();
    let mut cmd = vec![
        packer.python.to_string_lossy().into_owned(),
        s("-u"),
        packer.script().to_string_lossy().into_owned(),
    ];
    cmd.extend(a.inputs.iter().cloned());
    if !a.keys.trim().is_empty() {
        cmd.extend([s("--keys"), s(a.keys.trim())]);
    }
    if !a.update.trim().is_empty() {
        cmd.extend([s("--update"), s(a.update.trim())]);
    }
    let out = a.output.trim();
    let single = (a.inputs.len() == 1).then(|| Path::new(&a.inputs[0]));
    let direct = single.is_some_and(|p| {
        p.extension().is_some_and(|e| e.eq_ignore_ascii_case("nup"))
            || (p.is_dir() && (p.join("base").join("exefs").is_dir() || p.join("exefs").is_dir()))
    });
    if !out.is_empty() && !direct {
        cmd.extend([s("--nup"), s(out)]);
    }
    if let Some(imp) = a.importer.as_ref().filter(|p| p.is_file()) {
        cmd.extend([s("--importer"), imp.to_string_lossy().into_owned()]);
    }
    for (on, flag) in [
        (a.any_version, "--any-version"),
        (a.force_nup, "--force-nup"),
        (a.dry_run, "--dry-run"),
    ] {
        if on {
            cmd.push(s(flag));
        }
    }
    if a.push {
        cmd.push(s("--push"));
        if !a.dest.trim().is_empty() {
            cmd.extend([s("--dest"), s(a.dest.trim())]);
        }
        if !a.serial.trim().is_empty() {
            cmd.extend([s("--serial"), s(a.serial.trim())]);
        }
    }
    let mut extra: Vec<String> = Vec::new();
    // a collection's packs would overwrite each other in one folder: they go beside the .nup, each in its own
    if let (false, true, false, Some(single)) = (out.is_empty(), direct, a.collection, single) {
        let name = path_name(single);
        // the title ID where it is known: storage, the watched folders and the devices know a work folder by it
        let named = RE_TITLE_ID.captures(&name).map(|m| m[1].to_uppercase());
        let work = named
            .or_else(|| crate::game::nup_inside(single).map(|(id, _)| id))
            .unwrap_or_else(|| path_stem(single));
        let work = format!("{work}-work");
        extra.extend([
            s("--out"),
            Path::new(out)
                .join(work)
                .join("android-pack")
                .to_string_lossy()
                .into_owned(),
        ]);
    }
    if let Ok(j) = a.jobs.trim().parse::<u64>()
        && a.jobs.trim().bytes().all(|b| b.is_ascii_digit())
        && j > 0
    {
        extra.extend([s("-J"), j.to_string()]);
    }
    if a.no_shaders {
        extra.push(s("--no-shaders"));
    }
    if a.own_profile {
        extra.push(s("--own-profile"));
    }
    if !a.made_by.is_empty() {
        extra.extend([s("--made-by"), a.made_by.clone()]);
    }
    if !extra.is_empty() {
        cmd.push(s("--"));
        cmd.extend(extra);
    }
    Ok(cmd)
}

/// A command as one line, quoted as Windows reads it (Python's `subprocess.list2cmdline`), for the log.
pub fn command_line(cmd: &[String]) -> String {
    cmd.iter()
        .map(|arg| {
            if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
                return arg.clone();
            }
            let mut out = String::from("\"");
            let mut slashes = 0;
            for c in arg.chars() {
                match c {
                    '\\' => slashes += 1,
                    '"' => {
                        out.push_str(&"\\".repeat(slashes * 2 + 1));
                        out.push('"');
                        slashes = 0;
                    }
                    _ => {
                        out.push_str(&"\\".repeat(slashes));
                        out.push(c);
                        slashes = 0;
                    }
                }
            }
            out.push_str(&"\\".repeat(slashes * 2));
            out.push('"');
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- Its lines ----

/// What one line of the packer says.
#[derive(Clone, Debug, PartialEq)]
pub enum Hint {
    /// A count in a step: done of total.
    Progress {
        step: &'static str,
        done: u64,
        total: u64,
    },
    /// A step started.
    Step(&'static str),
    /// A `[RED]` line: what stopped it.
    Problem(String),
    /// The pack it made.
    /// A pack's folder, and the title ID it is of when the game is a collection.
    PackOut(String, String),
    /// The game file the pack is for.
    GameOut(String),
}

pub fn parse_progress_line(line: &str) -> Option<Hint> {
    let n = |s: &str| s.parse().unwrap_or(0);
    if let Some(m) = RE_IMPORT.captures(line) {
        return Some(Hint::Progress {
            step: "import",
            done: n(&m[1]),
            total: n(&m[2]),
        });
    }
    if let Some(m) = RE_SPLIT.captures(line) {
        return Some(Hint::Progress {
            step: "find",
            done: n(&m[1]),
            total: n(&m[2]),
        });
    }
    if let Some(m) = RE_BUILD.captures(line) {
        // the packer counts its code step in thousandths; every other count is the shader library's
        let step = if m[3].trim() == "code" {
            "code"
        } else {
            "make"
        };
        return Some(Hint::Progress {
            step,
            done: n(&m[1]),
            total: n(&m[2]),
        });
    }
    if RE_MOD.is_match(line) {
        return Some(Hint::Step("code"));
    }
    for (start, step) in [
        ("shaders: splitting", "find"),
        ("shaders: building", "make"),
        ("done: ", "finish"),
    ] {
        if line.starts_with(start) {
            return Some(Hint::Step(step));
        }
    }
    if line.starts_with("+ ") {
        for (tool, step) in [
            ("push-pack.py", "copy"),
            ("pack_android.py", "code"),
            ("nximport_cli", "import"),
        ] {
            if line.contains(tool) {
                return Some(Hint::Step(step));
            }
        }
    }
    if let Some(text) = line.strip_prefix("[RED] ") {
        return Some(Hint::Problem(text.trim().into()));
    }
    if let Some(m) = RE_PACK_OUT.captures(line) {
        let of = m.get(2).map_or("", |id| id.as_str());
        return Some(Hint::PackOut(m[1].into(), of.to_uppercase()));
    }
    RE_GAME_OUT
        .captures(line)
        .map(|m| Hint::GameOut(m[1].into()))
}

/// The steps of a build in the app's own words (dev.peanuts.ui.BuildSteps), with the share of the whole each one takes.
// shortcut: fixed shares, measured times per game would be truer once the builder keeps a history
pub const STEPS: [(&str, &str, u32); 9] = [
    // with a KitSource: the packer kit and the game's build kit first; they pass at once when they are on the PC
    ("packer", "Fetching the packer", 3),
    ("unpack", "Unpacking the packer", 3),
    ("kit", "Fetching the game's kit", 1),
    ("import", "Importing the game", 20),
    ("code", "Converting the game's code", 10),
    ("find", "Finding the shaders", 15),
    ("make", "Making the shaders", 45),
    ("finish", "Finishing up", 5),
    ("copy", "Copying to the phone", 15),
];

/// The steps a build with a KitSource runs before the packer's own.
pub const KIT_STEPS: [&str; 3] = ["packer", "unpack", "kit"];

fn step_of(key: &str) -> Option<&'static (&'static str, &'static str, u32)> {
    STEPS.iter().find(|s| s.0 == key)
}

/// The steps this build runs, in order.
pub fn build_steps(needs_import: bool, no_shaders: bool, push: bool) -> Vec<&'static str> {
    STEPS
        .iter()
        .map(|s| s.0)
        .filter(|k| {
            !(KIT_STEPS.contains(k)
                || !needs_import && *k == "import"
                || no_shaders && (*k == "find" || *k == "make")
                || !push && *k == "copy")
        })
        .collect()
}

/// How far the whole build is, from the step it is in and how far that one is (0 to 1).
pub fn overall_fraction(steps: &[&str], current: &str, fraction: f64) -> f64 {
    let Some(at) = steps.iter().position(|s| *s == current) else {
        return 0.0;
    };
    let share = |k: &str| step_of(k).map(|s| s.2).unwrap_or(0) as f64;
    let before: f64 = steps[..at].iter().map(|k| share(k)).sum();
    let all: f64 = steps.iter().map(|k| share(k)).sum();
    (before + share(current) * fraction.clamp(0.0, 1.0)) / all
}

/// What stopped a build, in words a player reads first: (the [RED] line, what happened, what to do). The line stays in the log.
const PROBLEMS: [(&str, &str, &str); 16] = [
    (
        r"no keys file",
        "prod.keys is missing",
        "Choose your own prod.keys, then build again.",
    ),
    (
        r"no base game",
        "The base game is missing",
        "Add the base game's file together with its update and DLC.",
    ),
    (
        r"several games",
        "These files belong to several games",
        "Add the files of one game at a time.",
    ),
    (
        r"no profile for",
        "This game has no build kit yet",
        "Look for updates on the Games page. If it is still missing, the game is not supported yet.",
    ),
    (
        r"no ticket for its rights id",
        "A game file has no ticket",
        "It cannot be opened with keys alone, the log names it. Dump it again with its ticket, then choose it.",
    ),
    (
        r"personalized",
        "A game file is tied to one console",
        "Its ticket is personalized, the log names the file. Dump it again with a common ticket, then choose it.",
    ),
    (
        r"compressed block of \d+ bytes has no data",
        "A compressed game file is damaged",
        "The log names it. Compress it again, or choose the .nsp or .xci it was made from.",
    ),
    (
        r"patch_nso\.py ended with exit code \d+ on (?P<have>.+)",
        "The build kit does not fit this game",
        "A change of the kit did not go in: {have}. Look for an update of the kit, or go back to the one before on the Games page.",
    ),
    (
        r"has no build for update .*\(the profile supports: (?P<have>.+?)\); pass",
        "This update is not supported yet",
        "Supported: {have}. Add that update, or turn on Any update version under Advanced.",
    ),
    (
        r"computer cannot run|build it on the phone|Oodle",
        "This game has to be built on the device",
        "A step of it only works in the Peanuts app. Copy the game files to the device and use Build there.",
    ),
    (
        r"No space left|not enough space|os error 112",
        "There is not enough space",
        "Free some space on the drive, or choose another folder to save to.",
    ),
    (
        r"probe failed|found no title",
        "The game files could not be read",
        "Check that the files are complete and that prod.keys fits them.",
    ),
    (
        r"nup failed|verify failed|damaged",
        "The import did not finish",
        "A game file may be damaged or incomplete. Your files are unchanged, the log names the file.",
    ),
    (
        r"push-pack\.py failed",
        "The pack was not copied to the phone",
        "The pack itself is finished. Check the cable and that USB debugging is allowed, then build again.",
    ),
    (
        r"^stopped$",
        "The build was stopped",
        "Finished parts are kept. The next build goes on from there.",
    ),
    (
        r"No such file or directory: .*[\\/]upstream[\\/]",
        "A part of the builder is missing",
        "Extract the full archive again, or install the latest release. Your game files are unchanged.",
    ),
];

static PROBLEM_RES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    PROBLEMS
        .iter()
        .map(|p| Regex::new(&format!("(?i){}", p.0)).expect("a valid pattern"))
        .collect()
});

/// (what happened, what to do) for a build that stopped, from the [RED] lines it printed.
pub fn explain_problem(lines: &[String]) -> (String, String) {
    for text in lines.iter().rev() {
        for (re, (_, title, advice)) in PROBLEM_RES.iter().zip(PROBLEMS.iter()) {
            if let Some(m) = re.captures(text) {
                let have = m.name("have").map(|h| h.as_str()).unwrap_or_default();
                return (title.to_string(), advice.replace("{have}", have));
            }
        }
    }
    (
        "The build did not finish".into(),
        "Your game files are unchanged. The log says where it stopped.".into(),
    )
}

// ---- Where it runs ----

/// The packer's environment: UTF-8 and unbuffered, its Python, .NET and the builder's tools first on PATH, and the upstream commit.
pub fn tool_env(
    packer: &Packer,
    tools: Option<&Path>,
    base: impl IntoIterator<Item = (String, String)>,
) -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = base.into_iter().collect();
    for (k, v) in [
        ("PYTHONUTF8", "1"),
        ("PYTHONIOENCODING", "utf-8"),
        ("PYTHONUNBUFFERED", "1"),
    ] {
        env.insert(k.into(), v.into());
    }
    let sep = if cfg!(windows) { ";" } else { ":" };
    let path_key = env
        .keys()
        .find(|k| k.eq_ignore_ascii_case("PATH"))
        .cloned()
        .unwrap_or_else(|| "PATH".into());
    let py_dir = packer
        .python
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    // conda's .NET: <env>/dotnet or <env>/Library/dotnet on Windows, <env>/lib/dotnet beside <env>/bin on Linux
    let env_dir = py_dir.parent().map(Path::to_path_buf).unwrap_or_default();
    let dotnet = [
        py_dir.join("dotnet"),
        py_dir.join("Library").join("dotnet"),
        env_dir.join("lib").join("dotnet"),
    ]
    .into_iter()
    .find(|p| p.is_dir());
    let mut bins = vec![
        py_dir.clone(),
        py_dir.join("Library").join("bin"),
        py_dir.join("Scripts"),
    ];
    bins.extend(dotnet.clone());
    if let Some(t) = tools.filter(|t| t.is_dir()) {
        bins.insert(0, t.to_path_buf());
    }
    let add: Vec<String> = bins
        .iter()
        .filter(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let existing = env.get(&path_key).cloned().unwrap_or_default();
    let mut parts = add.clone();
    parts.extend(
        existing
            .split(sep)
            .filter(|p| !p.is_empty() && !add.iter().any(|a| a == p))
            .map(String::from),
    );
    env.insert(path_key, parts.join(sep));
    if let Some(d) = dotnet {
        env.insert("DOTNET_ROOT".into(), d.to_string_lossy().into_owned());
        env.insert("DOTNET_MULTILEVEL_LOOKUP".into(), "0".into());
    }
    // what the packer kit brings ready made (.github/scripts/native_passes.sh): upstream's passes in C, which a PC without a compiler
    // runs in Python, and on Windows the shader check as a library in place of one program start per shader
    let native = packer.repo.with_file_name("native");
    let ext = if cfg!(windows) { "dll" } else { "so" };
    for (key, file) in [
        ("DMSH_VK_SPVN", format!("libdmsh_spvn.{ext}")),
        ("DM_REWRITE_NATIVE", format!("libdmsh_rwspin.{ext}")),
        ("SPIRV_VAL", "libSPIRV-Tools-shared.so".to_string()),
    ] {
        let file = native.join(file);
        if file.is_file() && !env.contains_key(key) {
            env.insert(key.into(), file.to_string_lossy().into_owned());
        }
    }
    env.insert(
        "PEANUTS_REPO".into(),
        packer.repo.to_string_lossy().into_owned(),
    );
    let sha = packer.profile_sha();
    if !sha.is_empty() && sha != "latest" && !env.contains_key("DM_PACKER_COMMIT") {
        env.insert("DM_PACKER_COMMIT".into(), sha);
    }
    env
}

/// A build stopped in its import leaves the .nup it was writing: <nup>.tmp, and a solid .nsz's unpacked copy beside it.
pub fn drop_unfinished_import(nup: &Path) {
    let name = path_name(nup);
    let dir = nup.parent().unwrap_or(Path::new(""));
    let _ = std::fs::remove_file(dir.join(format!("{name}.tmp")));
    let _ = std::fs::remove_dir_all(dir.join(format!(".{name}.tmp.unpack")));
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), to)?;
        }
    }
    Ok(())
}

/// Copies only the .nup (or the dump), its .png icon, and <title ID>-work/android-pack into dest/<Game Name>/.
pub fn export_for_phone(game: &str, pack: &Path, dest: &Path) -> io::Result<PathBuf> {
    let gp = Path::new(game);
    if !pack.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("Pack folder not found: {}", pack.display()),
        ));
    }
    let pack_parent = pack.parent().map(path_name).unwrap_or_default();
    let folder = if !game.is_empty() && gp.is_file() {
        crate::game::clean_game_folder_name(gp)
    } else if !game.is_empty() && gp.is_dir() {
        path_name(gp)
    } else {
        pack_parent.replace("-work", "")
    };
    let target = dest.join(folder);
    std::fs::create_dir_all(&target)?;
    if !game.is_empty() && gp.is_file() {
        std::fs::copy(gp, target.join(path_name(gp)))?;
        let icon = gp.with_extension("png");
        if icon.is_file() {
            std::fs::copy(&icon, target.join(path_name(&icon)))?;
        }
    } else if !game.is_empty() && gp.join("base").join("exefs").is_dir() {
        for sub in [Path::new("base").join("exefs"), PathBuf::from("dlc")] {
            if gp.join(&sub).is_dir() {
                copy_tree(&gp.join(&sub), &target.join(&sub))?;
            }
        }
        let newest = std::fs::read_dir(gp.join("updates"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .filter_map(|e| Some((e.file_name().to_str()?.parse::<u64>().ok()?, e.path())))
            .max_by_key(|(n, _)| *n);
        if let Some((_, up)) = newest {
            copy_tree(&up, &target.join("updates").join(path_name(&up)))?;
        }
    } else if !game.is_empty() && gp.join("exefs").is_dir() {
        copy_tree(&gp.join("exefs"), &target.join("exefs"))?;
    }
    let rel = if pack_parent.ends_with("-work") {
        Path::new(&pack_parent).join(path_name(pack))
    } else {
        path_name(pack).into()
    };
    let pack_dest = target.join(rel);
    if pack_dest.exists() {
        std::fs::remove_dir_all(&pack_dest)?;
    }
    copy_tree(pack, &pack_dest)?;
    Ok(target)
}

// ---- What the window shows of it ----

/// The lines the tools print. A count that goes on replaces its last line, so a long build stays readable.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Log {
    pub lines: Vec<String>,
    counting: String,
}

impl Log {
    /// bad, warn, quiet or "": how a line is drawn.
    pub fn tone(line: &str) -> &'static str {
        if line.starts_with("[RED]") || line.starts_with("[ERROR]") {
            "bad"
        } else if line.starts_with("[YELLOW]") {
            "warn"
        } else if line.starts_with("+ ") || line.starts_with("$ ") {
            "quiet"
        } else {
            ""
        }
    }

    pub fn add(&mut self, line: &str, counting: &str) {
        if !counting.is_empty()
            && counting == self.counting
            && let Some(last) = self.lines.last_mut()
        {
            *last = line.into();
            return;
        }
        self.counting = counting.into();
        self.lines.push(line.into());
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.counting.clear();
    }
}

/// One step of the build in the window: its label, done, now or next, and how long it took.
#[derive(Clone, Debug, PartialEq)]
pub struct StepRow {
    pub label: String,
    pub state: &'static str,
    pub took: String,
}

/// How far a build or a check is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub step: String,
    pub label: String,
    pub rows: Vec<StepRow>,
    /// When each step started.
    pub times: HashMap<String, Instant>,
    pub fraction: f64,
    pub counted: bool,
    pub count: String,
    pub overall: f64,
    pub percent: u32,
    pub stopping: bool,
}

fn minutes(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

/// 12,345 as Python's `f"{n:,}"` writes it.
pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Progress {
    /// The progress once `step` is at done of total. None when nothing changes: a step this build does not run, or a late count
    /// of a step that is over. `building`: the build already runs (its times go on).
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &self,
        steps: &[&str],
        building: bool,
        step: &str,
        done: u64,
        total: u64,
        count: &str,
        now: Instant,
    ) -> Option<Self> {
        let at = steps.iter().position(|s| *s == step)?;
        if building
            && let Some(before) = steps.iter().position(|s| *s == self.step)
            && at < before
        {
            return None;
        }
        let mut times = if building {
            self.times.clone()
        } else {
            HashMap::new()
        };
        times.entry(step.to_string()).or_insert(now);
        let fraction = if total > 0 {
            (done as f64 / total as f64).min(1.0)
        } else {
            0.0
        };
        let rows = steps
            .iter()
            .enumerate()
            .map(|(i, key)| {
                let took = match times.get(*key) {
                    Some(&start) if i < at => {
                        let end = times
                            .values()
                            .filter(|&&t| t > start)
                            .min()
                            .copied()
                            .unwrap_or(now);
                        minutes(end.duration_since(start).as_secs())
                    }
                    _ => String::new(),
                };
                let state = if i < at {
                    "done"
                } else if i == at {
                    "now"
                } else {
                    "next"
                };
                StepRow {
                    label: step_of(key).map(|s| s.1).unwrap_or_default().into(),
                    state,
                    took,
                }
            })
            .collect();
        let overall = overall_fraction(steps, step, fraction);
        let count = if !count.is_empty() {
            count.to_string()
        } else if total > 0 && (step == "find" || step == "make") {
            format!("{} of {}", thousands(done), thousands(total))
        } else {
            String::new()
        };
        Some(Self {
            step: step.into(),
            label: step_of(step).map(|s| s.1).unwrap_or_default().into(),
            rows,
            times,
            fraction,
            counted: total > 0,
            count,
            overall,
            percent: (overall * 100.0) as u32,
            stopping: false,
        })
    }

    /// m:ss since `started`, for the window's clock.
    pub fn elapsed(started: Option<Instant>) -> String {
        minutes(started.map(|s| s.elapsed().as_secs()).unwrap_or(0))
    }
}

// ---- The process ----

/// What a running tool says: a line of its output, then its end with its exit code (-1 when it could not start).
#[derive(Clone, Debug, PartialEq)]
pub enum JobEvent {
    Line(String),
    Done(i32),
}

/// A tool that runs, with everything it starts. Its lines and its end come through `events`, in order.
pub struct Job {
    pid: Arc<Mutex<Option<u32>>>,
    stopping: Arc<AtomicBool>,
    pub events: Receiver<JobEvent>,
}

impl Job {
    /// Starts `cmd` in `cwd` with exactly `env`; stdout and stderr come as one stream of lines.
    pub fn start(cmd: &[String], cwd: &Path, env: &BTreeMap<String, String>) -> Self {
        let (tx, events) = channel();
        let pid = Arc::new(Mutex::new(None));
        let stopping = Arc::new(AtomicBool::new(false));
        let job = Self {
            pid: pid.clone(),
            stopping: stopping.clone(),
            events,
        };
        let (cmd, cwd, env) = (cmd.to_vec(), cwd.to_path_buf(), env.clone());
        std::thread::spawn(move || {
            let code = match run(&cmd, &cwd, &env, &pid, &stopping, &tx) {
                Ok(code) => code,
                Err(e) => {
                    let _ = tx.send(JobEvent::Line(format!("[ERROR] {e}")));
                    -1
                }
            };
            let _ = tx.send(JobEvent::Done(code));
        });
        job
    }

    /// Ends the tool and everything it started; once it ended, its Done comes.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        if let Some(pid) = *self.pid.lock().expect("pid") {
            end_tree(pid);
        }
    }
}

fn run(
    cmd: &[String],
    cwd: &Path,
    env: &BTreeMap<String, String>,
    pid: &Mutex<Option<u32>>,
    stopping: &AtomicBool,
    tx: &Sender<JobEvent>,
) -> io::Result<i32> {
    if !cwd.is_dir() {
        // Windows' own words for it are "the directory name is invalid" (os error 267)
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("the folder it runs in is missing: {}", cwd.display()),
        ));
    }
    let (mut reader, writer) = io::pipe()?;
    let mut child = {
        let mut c = Command::new(cmd.first().ok_or_else(|| io::Error::other("no command"))?);
        c.args(&cmd[1..])
            .current_dir(cwd)
            .env_clear()
            .envs(env)
            .stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer);
        no_window(&mut c);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000 | 0x0000_0200); // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0); // its own group: Stop ends everything it started
        }
        c.spawn()?
    }; // the command's copies of the pipe go here, so the end of the output comes when the tool's last process ends
    *pid.lock().expect("pid") = Some(child.id());
    if stopping.load(Ordering::SeqCst) {
        end_tree(child.id());
    }
    let mut buf = [0u8; 8192];
    let mut line: Vec<u8> = Vec::new();
    let send = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line).into_owned();
        line.clear();
        if !text.trim().is_empty() {
            let _ = tx.send(JobEvent::Line(text));
        }
    };
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                send(&mut line);
            } else {
                line.push(b);
            }
        }
    }
    send(&mut line);
    let status = child.wait()?;
    *pid.lock().expect("pid") = None;
    Ok(status.code().unwrap_or(-1))
}

/// Ends a process and everything it started. On Windows at once: a Ctrl+Break never reaches a tool started without a console.
pub fn end_tree(pid: u32) {
    #[cfg(windows)]
    let _ =
        no_window(Command::new("taskkill").args(["/F", "/T", "/PID", &pid.to_string()])).output();
    #[cfg(unix)]
    {
        let ok = Command::new("kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            let _ = Command::new("kill")
                .args(["-KILL", &pid.to_string()])
                .output();
        }
    }
}
