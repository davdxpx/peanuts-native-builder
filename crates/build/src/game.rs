// Developed by @davdxpx
//! Reading game files: the importer's probe, what a game is, whether it can be built here, and the update it is missing.

use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use crate::{no_window, path_name, path_stem};

/// The game files the importer reads.
pub const IMPORT_EXTS: [&str; 4] = ["nsp", "xci", "nsz", "xcz"];

pub(crate) static RE_TAG: LazyLock<Regex> = re!(r"\s*\[[^\]]*\]");
pub(crate) static RE_TITLE_ID: LazyLock<Regex> = re!(r"\[([0-9A-Fa-f]{16})\]");
static RE_PROBE_FILE: LazyLock<Regex> = re!(r"^(.+)  \(\d+ titles?, [0-9.]+s\)$");
static RE_PROBE_TITLE: LazyLock<Regex> = re!(
    r#"^\s+title ([0-9A-Fa-f]{16})\s+app ([0-9A-Fa-f]{16})\s+kind (\S+)\s+version (\d+)\s+name "(.*)"\s+publisher "(.*)"\s*$"#,
);
static RE_PROBE_SIZE: LazyLock<Regex> = re!(r"^\s+size ([0-9A-Fa-f]{16})\s+(\d+)\s+unpack (\d+)");
static RE_TOOL: LazyLock<Regex> = re!(r"^(ok |\[RED\] )(.+?)(?:: (.*))?$");

/// A file the importer reads, by its extension.
pub fn is_game_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| IMPORT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

fn has_ext(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// The title ID in a name's `[…]` tag, upper case; "" without one.
pub fn title_id(name: &str) -> String {
    RE_TITLE_ID
        .captures(name)
        .map(|m| m[1].to_uppercase())
        .unwrap_or_default()
}

/// The title ID and the newest version a .nup names inside, for one whose name says neither: the first package records after its
/// superblock and TOC header (github.com/a55uka/nup SPEC.md). A program or update ID counts as its game's. None for any other file.
pub fn nup_inside(nup: &Path) -> Option<(String, u64)> {
    let mut f = std::fs::File::open(nup).ok()?;
    let mut head = [0u8; 0x80];
    f.read_exact(&mut head).ok()?;
    let u64_at = |b: &[u8], at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    if !head.starts_with(b"NUP\x01") {
        return None;
    }
    f.seek(SeekFrom::Start(u64_at(&head, 0x08).checked_add(0x30)?))
        .ok()?;
    let mut found: Option<(String, u64)> = None;
    for _ in 0..u32_at(&head, 0x48).min(1024) {
        let mut package = [0u8; 0x40];
        f.read_exact(&mut package).ok()?;
        // 0 the base, 1 an update; the others are add-ons
        if package[0x18] > 1 {
            continue;
        }
        let version = u64::from(u32_at(&package, 0x14));
        let newest = found.as_ref().map_or(0, |(_, v)| *v).max(version);
        found = Some((format!("{:016X}", u64_at(&package, 0) & !0xFFF), newest));
    }
    found
}

/// A path as Windows compares it: case and separators do not matter there.
pub fn same_file(path: &str) -> String {
    let p = path.replace('/', std::path::MAIN_SEPARATOR_STR);
    if cfg!(windows) { p.to_lowercase() } else { p }
}

/// The folder name for a game: its file name without the `[…]` tags.
pub fn clean_game_folder_name(path: &Path) -> String {
    let stem = path_stem(path);
    let cleaned = RE_TAG.replace_all(&stem, "").trim().to_string();
    if cleaned.is_empty() { stem } else { cleaned }
}

/// The title ID of a game's updates: its base title ID with 800 as its last three hex digits.
pub fn update_title(app: &str) -> String {
    if app.len() == 16 {
        format!("{}800", app[..13].to_uppercase())
    } else {
        String::new()
    }
}

// ---- The probe ----

/// One title in a game file, as the importer's probe names it.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Title {
    pub file: String,
    pub title: String,
    pub app: String,
    /// base, update or dlc.
    pub kind: String,
    pub version: u64,
    pub name: String,
    pub publisher: String,
    pub size: u64,
    pub unpack: u64,
}

/// The titles in nximport_cli's probe output.
pub fn parse_probe(text: &str) -> Vec<Title> {
    let mut titles: Vec<Title> = Vec::new();
    let mut path = String::new();
    for line in text.lines() {
        if let Some(m) = RE_PROBE_FILE.captures(line) {
            path = m[1].to_string();
        } else if let Some(m) = RE_PROBE_TITLE.captures(line) {
            titles.push(Title {
                file: path.clone(),
                title: m[1].to_uppercase(),
                app: m[2].to_uppercase(),
                kind: m[3].to_string(),
                version: m[4].parse().unwrap_or(0),
                name: m[5].to_string(),
                publisher: m[6].to_string(),
                size: 0,
                unpack: 0,
            });
        } else if let Some(m) = RE_PROBE_SIZE.captures(line) {
            let title = m[1].to_uppercase();
            for t in titles
                .iter_mut()
                .filter(|t| t.file == path && t.title == title)
            {
                t.size = m[2].parse().unwrap_or(0);
                t.unpack = m[3].parse().unwrap_or(0);
            }
        }
    }
    titles
}

/// Why the probe could not read `path`, in the importer's own words; None when it said nothing about it.
fn probe_why(text: &str, path: &str) -> Option<String> {
    let of_file = format!("{path}: ");
    let why = text.lines().find_map(|l| {
        l.strip_prefix(&of_file)
            .or_else(|| l.strip_prefix("keys: "))
    })?;
    // the importer names the file again in most of its errors
    Some(why.trim().replace(path, &path_name(Path::new(path))))
}

/// What is said of a file that could not be read. Only an error about keys, or none at all, points at prod.keys.
fn unread_words(path: &str, why: Option<&str>) -> String {
    let file = path_name(Path::new(path));
    match why {
        Some(w) if about_keys(Some(w)) => {
            format!("{file} could not be read: {w}. Check that prod.keys fits it.")
        }
        Some(w) => format!("{file} could not be read: {w}."),
        None => {
            format!(
                "{file} could not be read. Check that it is complete and that prod.keys fits it."
            )
        }
    }
}

fn about_keys(why: Option<&str>) -> bool {
    why.is_none_or(|w| {
        let w = w.to_lowercase();
        w.contains("key") || w.contains("ticket")
    })
}

/// The game importer (nximport_cli). Tests put a stand-in here.
pub trait Importer: Send + Sync {
    /// The probe's output for these files, its errors (`<file>: <why>`) after it ("" when it cannot run).
    fn probe(&self, keys: &str, files: &[String]) -> String;
    /// Writes the game's icon to `out`; false when there is none.
    fn icon(&self, keys: &str, file: &str, app: &str, out: &Path) -> bool;
    /// The program, for the packer's `--importer` and the file check.
    fn path(&self) -> Option<&Path> {
        None
    }
}

/// The importer program itself.
pub struct ImporterExe(pub PathBuf);

impl ImporterExe {
    /// `NX_IMPORTER`, else tools/nximport_cli(.exe) under `root`.
    pub fn find(root: &Path) -> Option<Self> {
        let env = std::env::var("NX_IMPORTER").unwrap_or_default();
        let env = env.trim();
        if !env.is_empty() && Path::new(env).is_file() {
            return Some(Self(env.into()));
        }
        ["nximport_cli.exe", "nximport_cli"]
            .iter()
            .map(|n| root.join("tools").join(n))
            .find(|p| p.is_file())
            .map(Self)
    }

    fn run(&self, args: &[&str]) -> Option<std::process::Output> {
        no_window(Command::new(&self.0).args(args)).output().ok()
    }
}

impl Importer for ImporterExe {
    fn probe(&self, keys: &str, files: &[String]) -> String {
        let mut args = vec!["--keys", keys, "probe"];
        args.extend(files.iter().map(String::as_str));
        self.run(&args)
            .map(|o| {
                let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
                text.push('\n');
                text.push_str(&String::from_utf8_lossy(&o.stderr));
                text
            })
            .unwrap_or_default()
    }

    fn icon(&self, keys: &str, file: &str, app: &str, out: &Path) -> bool {
        let out_s = out.to_string_lossy();
        self.run(&["--keys", keys, "icon", file, app, &out_s])
            .is_some()
            && out.is_file()
    }

    fn path(&self) -> Option<&Path> {
        Some(&self.0)
    }
}

/// Files per probe call, so its command line stays short.
pub const PROBE_AT_ONCE: usize = 20;

/// The probe of each file: {path: its titles}; a file it cannot read has none. Empty without prod.keys.
pub fn probe(
    importer: &dyn Importer,
    paths: &[String],
    keys: &str,
) -> BTreeMap<String, Vec<Title>> {
    probe_told(importer, paths, keys).0
}

/// [`probe`], and what is said of each file it could not read.
pub fn probe_told(
    importer: &dyn Importer,
    paths: &[String],
    keys: &str,
) -> (BTreeMap<String, Vec<Title>>, BTreeMap<String, String>) {
    if keys.is_empty() {
        return Default::default();
    }
    let text: String = paths
        .chunks(PROBE_AT_ONCE)
        .map(|chunk| importer.probe(keys, chunk) + "\n")
        .collect();
    let titles = parse_probe(&text);
    let read: BTreeMap<String, Vec<Title>> = paths
        .iter()
        .map(|p| {
            let k = same_file(p);
            let own = titles
                .iter()
                .filter(|t| same_file(&t.file) == k)
                .cloned()
                .collect();
            (p.clone(), own)
        })
        .collect();
    let unread = read
        .iter()
        .filter(|(_, own)| own.is_empty())
        .map(|(p, _)| (p.clone(), unread_words(p, probe_why(&text, p).as_deref())))
        .collect();
    (read, unread)
}

// ---- Profiles ----

/// The game versions a profile supports, in the profile's order: {update number: the version players see}.
pub type Builds = IndexMap<u64, String>;

/// Parses `build\tv<num>\t<version>...` rows from a `game.tsv` file in order.
pub fn parse_game_tsv_builds(text: &str) -> Builds {
    let mut builds = Builds::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() >= 3
            && f[0] == "build"
            && let Some(n) = f[1]
                .strip_prefix('v')
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            && let Ok(n) = n.parse()
        {
            builds.insert(n, if f[2] != "?" { f[2] } else { f[1] }.to_string());
        }
    }
    builds
}

/// The versions `<games>/<app>/game.tsv` builds (`games/` or `dm/games/`); empty without a profile.
pub fn profile_builds(repo: &Path, app: &str) -> Builds {
    let Ok(bytes) = std::fs::read(base::upstream_games(repo).join(app).join("game.tsv")) else {
        return Builds::new();
    };
    parse_game_tsv_builds(&String::from_utf8_lossy(&bytes))
}

fn label(builds: &Builds, v: u64) -> String {
    builds.get(&v).cloned().unwrap_or_else(|| format!("v{v}"))
}

/// A game of the signed kit index: its name and the versions its build kit builds, in the index's order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Indexed {
    pub name: String,
    pub builds: Builds,
    /// The build kit a build takes now; None when none fits this packer.
    pub kit: Option<Kit>,
    /// The Peanuts Native version all its kits wait for; "" when one fits.
    pub waits: String,
}

/// A version of a game's build kit.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Kit {
    pub version: String,
    pub sha256: String,
    /// What the app calls this kit once it is installed (`PnkFeed::identity`), for the pack's own record; "" when it is not known.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub identity: String,
}

/// Where the game tables come from.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Tables {
    /// The packer folder's own games folder (`games` or `dm/games`, a copy run from source, a 1.2 bundle).
    #[default]
    Packer,
    /// A release: the games of the signed kit index (`kits-index-<version>.tsv`) by title ID; None while no index is on this PC.
    Index(Option<std::sync::Arc<BTreeMap<String, Indexed>>>),
}

/// The games of a kit index of Peanuts Native `app` (`kits`, upstream's `Kits.overlay`); None when it is not one. Each row is a
/// game's `NX_PROFILES` row: title ID, name, two shader columns, then its builds, `<number> [@<version>] <module>=<build ID> …`
/// with `;` between them. A row that is not well formed is left out.
pub fn parse_index(text: &str, app: &str) -> Option<BTreeMap<String, Indexed>> {
    let mut lines = text.split('\n');
    let head: Vec<&str> = lines.next()?.split('\t').collect();
    let want_app = format!("app {app}");
    if !head.contains(&"# build kit index")
        || !head.contains(&"format 1")
        || !head.contains(&want_app.as_str())
    {
        return None;
    }
    let mut games = BTreeMap::new();
    for line in lines.filter(|l| !l.starts_with('#')) {
        let c: Vec<&str> = line.split('\t').collect();
        let id_ok = c[0].len() == 16
            && c[0]
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b));
        if c.len() < 5 || !id_ok {
            continue;
        }
        let mut builds = Builds::new();
        for build in c[4].split(';') {
            let mut words = build.split(' ');
            let Some(n) = words
                .next()
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|n| n.parse::<u64>().ok())
            else {
                continue;
            };
            let version = words
                .find_map(|w| w.strip_prefix('@'))
                .filter(|v| !v.is_empty() && *v != "?")
                .map_or_else(|| format!("v{n}"), String::from);
            builds.insert(n, version);
        }
        games.insert(
            c[0].to_string(),
            Indexed {
                name: c[1].trim().to_string(),
                builds,
                ..Indexed::default()
            },
        );
    }
    Some(games)
}

/// The upstream packer: its Python and the folder with its scripts and game tables (the packer kit, or `upstream/` in 1.2), and
/// where the game tables come from.
#[derive(Clone, Debug, Default)]
pub struct Packer {
    pub python: PathBuf,
    pub repo: PathBuf,
    pub tables: Tables,
    /// The Peanuts Native version it is of; empty when it is the builder's own release.
    pub peanuts: String,
    /// {title ID: the build kit placed for the build that runs}; empty for a copy run from source.
    pub kits: BTreeMap<String, Kit>,
}

/// A game in a collection.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Member {
    pub app: String,
    pub name: String,
}

/// The title IDs the programs of an application can have; none for a program's own ID.
pub fn programs(app: &str) -> impl Iterator<Item = String> + use<> {
    let id = u64::from_str_radix(app, 16)
        .ok()
        .filter(|n| app.len() == 16 && n & 0xF == 0);
    id.into_iter()
        .flat_map(|a| (1..0x10).map(move |n| format!("{:016X}", a + n)))
}

// shortcut: one Python start per question, as 1.2 imports the script each time; cache per app when it is felt
const RULES: &str = r#"
import importlib.util, sys
spec = importlib.util.spec_from_file_location("peanuts_build_rules", sys.argv[1])
try:
    rules = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(rules)
except (Exception, SystemExit):
    sys.exit(0)
for app in sys.argv[2:]:
    try:
        rules.check_device_steps(app)
        # Peanuts Native 0.2.0 on: the game's pc_build.tsv; before it the PC_DECODE table (True: Oodle, False: Unreal with LZ4)
        if hasattr(rules, "pc_build"):
            decode = rules.pc_build(app)[0] == "oodle"
        else:
            decode = bool(rules.PC_DECODE.get(app))
    except SystemExit as stop:
        print(app, "STOP " + " ".join(str(stop).split()), sep="\t")
    except Exception:
        pass
    else:
        if decode:
            print(app, "DECODE", sep="\t")
"#;

/// Whether a game whose shaders the PC cannot unpack has to be built on the device: on Windows, unless an own worker
/// (`DM_OODLE_OOZ`) unpacks them here.
pub fn oodle_blocks(decode: bool, windows: bool, ooz: &str) -> bool {
    decode && windows && ooz.is_empty()
}

impl Packer {
    /// The kit a pack is built with: that of the game in it (`of`, "" for a single game), else the build's own.
    pub fn kit_of(&self, of: &str, app: &str) -> Option<&Kit> {
        self.kits.get(of).or_else(|| self.kits.get(app))
    }

    /// Whether a .pnk kit lies over the game's folder and this packer writes its settings into the pack (Peanuts Native 0.2.3 on).
    /// Without them the app plays the game with the settings it came with, and a game it does not know not at all.
    pub fn own_profile(&self, app: &str) -> bool {
        let games = base::upstream_games(&self.repo);
        let has = |id: &str| !id.is_empty() && games.join(format!("{id}.pnk-base")).is_dir(); // kits' place_for_pack leaves it
        (has(app) || self.members(app).iter().any(|m| has(&m.app)))
            && std::fs::read_to_string(self.script().with_file_name("pack_android.py"))
                .is_ok_and(|t| t.contains("--own-profile"))
    }

    /// The games in a collection: the programs of an application that has no build kit of its own but whose programs have
    /// (peanuts_build.py's members); empty for every other game.
    pub fn members(&self, app: &str) -> Vec<Member> {
        let app = app.to_uppercase();
        let own = |id: &str| match &self.tables {
            Tables::Index(Some(games)) => games.get(id).map(|g| g.name.clone()),
            Tables::Index(None) => None,
            Tables::Packer => (!profile_builds(&self.repo, id).is_empty()).then(String::new),
        };
        programs(&app)
            .filter(|_| own(&app).is_none())
            .filter_map(|id| {
                let name = own(&id)?;
                Some(Member { app: id, name })
            })
            .collect()
    }

    pub fn script(&self) -> PathBuf {
        base::upstream_file(
            &self.repo,
            "scripts/peanuts_build.py",
            "peanuts/scripts/peanuts_build.py",
        )
    }

    /// Why the packer's build script refuses this game on this computer ("" = it builds here), in its own words.
    pub fn phone_only_reason(&self, app: &str) -> String {
        self.phone_only(&[app]).remove(app).unwrap_or_default()
    }

    /// {title ID: why} for the games of these the packer's build script refuses on this computer.
    pub fn phone_only(&self, apps: &[&str]) -> std::collections::HashMap<String, String> {
        let script = self.script();
        let out = no_window(
            Command::new(&self.python)
                .arg("-c")
                .arg(RULES)
                .arg(&script)
                .args(apps)
                .env("PYTHONIOENCODING", "utf-8"),
        )
        .output();
        let Ok(out) = out else {
            return Default::default(); // the build itself still says no
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let ooz = std::env::var("DM_OODLE_OOZ").unwrap_or_default();
        text.lines()
            .filter_map(|line| {
                let (app, what) = line.split_once('\t')?;
                let why = match what.strip_prefix("STOP ") {
                    Some(why) => why.to_string(),
                    None if oodle_blocks(what == "DECODE", cfg!(windows), &ooz) => {
                        "Its shaders are packed in a way only the device can read.".into()
                    }
                    None => return None,
                };
                Some((app.to_string(), why))
            })
            .collect()
    }

    /// The build kit a build of this game takes now, in a release with the kit feed.
    pub fn next_kit(&self, app: &str) -> Option<&Kit> {
        match &self.tables {
            Tables::Index(Some(games)) => games.get(&app.to_uppercase())?.kit.as_ref(),
            _ => None,
        }
    }

    /// The versions a game builds: in a release the signed kit index's, else its `game.tsv`'s; empty without either.
    pub fn builds(&self, app: &str) -> Builds {
        if let Some(first) = self.members(app).first() {
            return self.builds(&first.app);
        }
        match &self.tables {
            Tables::Packer => profile_builds(&self.repo, app),
            Tables::Index(Some(games)) => games
                .get(&app.to_uppercase())
                .map(|g| g.builds.clone())
                .unwrap_or_default(),
            Tables::Index(None) => Builds::new(),
        }
    }

    /// Whether this version of a game can be built here (version None: not known). "newer" when every kit of it waits for a
    /// newer Peanuts Native (`needs`), "kits" while a release has no kit index yet:
    /// whether the game builds is not known before it is fetched.
    pub fn support(&self, app: &str, version: Option<u64>) -> Support {
        let members = self.members(app);
        if !members.is_empty() {
            // a collection builds when each game in it does
            let each: Vec<Support> = members
                .iter()
                .map(|m| self.support(&m.app, version))
                .collect();
            let bad = each.iter().find(|s| s.support != "ready");
            return Support {
                members,
                ..bad.or(each.first()).cloned().unwrap_or_default()
            };
        }
        let builds = self.builds(app);
        let in_index = matches!(
            &self.tables,
            Tables::Index(Some(games)) if games.contains_key(&app.to_uppercase())
        );
        if let Tables::Index(Some(games)) = &self.tables
            && let Some(g) = games
                .get(&app.to_uppercase())
                .filter(|g| !g.waits.is_empty())
        {
            return Support {
                support: "newer".into(),
                needs: g.waits.clone(),
                ..Support::default()
            };
        }
        let supported = builds.values().cloned().collect::<Vec<_>>().join(", ");
        let mut s = Support {
            supported,
            ..Support::default()
        };
        if builds.is_empty() {
            if in_index {
                s.support = if !self.phone_only_reason(app).is_empty() {
                    "phone"
                } else {
                    "ready"
                }
                .into();
            } else {
                s.support = if self.tables == Tables::Index(None) {
                    "kits"
                } else {
                    "profile"
                }
                .into();
            }
            s.supported.clear();
        } else if !self.phone_only_reason(app).is_empty() {
            s.support = "phone".into();
        } else if let Some(v) = version.filter(|v| !builds.contains_key(v)) {
            s.support = "version".into();
            (s.wanted, s.needs) = wanted_update(&builds, app, v);
        } else {
            s.support = "ready".into();
        }
        s
    }

    /// Every game with a profile: title ID, name and the versions it supports, by name.
    pub fn list_games(&self) -> Vec<ProfileGame> {
        if let Tables::Index(games) = &self.tables {
            let mut list: Vec<ProfileGame> = games
                .iter()
                .flat_map(|g| g.iter())
                .map(|(app, g)| ProfileGame {
                    app: app.clone(),
                    name: if g.name.is_empty() {
                        app.clone()
                    } else {
                        g.name.clone()
                    },
                    versions: g.builds.values().cloned().collect::<Vec<_>>().join(", "),
                })
                .collect();
            list.sort_by_key(|g| g.name.to_lowercase());
            return list;
        }
        let names: BTreeMap<String, String> = std::fs::read_to_string(base::upstream_file(
            &self.repo,
            "release/games.json",
            "peanuts/games.json",
        ))
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.get("games").and_then(Value::as_array).cloned())
        .map(|games| {
            games
                .iter()
                .filter_map(|g| {
                    Some((
                        g.get("title_id")?.as_str()?.to_string(),
                        g.get("name")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
        let name_line = Regex::new(r"(?m)^name\t(.+)$").expect("a pattern");
        let mut games = Vec::new();
        let Ok(dirs) = std::fs::read_dir(base::upstream_games(&self.repo)) else {
            return games;
        };
        for d in dirs.flatten() {
            let tsv = d.path().join("game.tsv");
            if !tsv.is_file() {
                continue;
            }
            let app = d.file_name().to_string_lossy().into_owned();
            let mut name = names.get(&app).cloned().unwrap_or_default();
            if name.is_empty() {
                let text =
                    String::from_utf8_lossy(&std::fs::read(&tsv).unwrap_or_default()).into_owned();
                name = name_line
                    .captures(&text)
                    .map(|m| m[1].trim().to_string())
                    .unwrap_or_else(|| app.clone());
            }
            let versions = self
                .builds(&app)
                .values()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            games.push(ProfileGame {
                app,
                name,
                versions,
            });
        }
        games.sort_by_key(|g| g.name.to_lowercase());
        games
    }

    /// The upstream commit the game tables come from (`.builder_upstream.json`'s sha); "" when not known.
    pub fn profile_sha(&self) -> String {
        use std::sync::{LazyLock, Mutex};
        type ShaCache = Mutex<std::collections::HashMap<PathBuf, (u64, u128, String)>>;
        static CACHE: LazyLock<ShaCache> = LazyLock::new(Default::default);
        let path = self.repo.join(".builder_upstream.json");
        let Ok(meta) = std::fs::metadata(&path) else {
            return String::new();
        };
        let len = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        if let Ok(cache) = CACHE.lock()
            && let Some((clen, cmtime, sha)) = cache.get(&path)
            && *clen == len
            && *cmtime == mtime
        {
            return sha.clone();
        }
        let sha = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).ok())
            .and_then(|v| {
                v.get("sha").map(|s| {
                    s.as_str()
                        .map(String::from)
                        .unwrap_or_else(|| s.to_string())
                })
            })
            .unwrap_or_default();
        if let Ok(mut cache) = CACHE.lock() {
            cache.insert(path, (len, mtime, sha.clone()));
        }
        sha
    }

    /// What the window says about the chosen files: the game, its versions, and whether it can be built here.
    pub fn describe_game(&self, titles: &[Title]) -> Game {
        let mut bases: IndexMap<&str, &Title> = IndexMap::new();
        for t in titles.iter().filter(|t| t.kind == "base") {
            bases.entry(&t.app).or_insert(t);
        }
        if bases.len() != 1 {
            let problem = if bases.is_empty() { "base" } else { "several" };
            return Game {
                problem: problem.into(),
                ..Game::default()
            };
        }
        let (app, base) = bases.into_iter().next().expect("one base");
        let mut updates: BTreeMap<u64, &Title> = BTreeMap::new();
        for t in titles.iter().filter(|t| t.kind == "update" && t.app == app) {
            updates.insert(t.version, t);
        }
        let newest = updates.keys().max().copied().unwrap_or(0);
        let builds = self.builds(app);
        let own: Vec<&Title> = titles
            .iter()
            .filter(|t| t.app == app && (t.kind != "update" || t.version == newest))
            .collect();
        let (parts, contents) = game_parts(titles, app, &builds);
        let name = [
            base.name.as_str(),
            updates.get(&newest).unwrap_or(&base).name.as_str(),
            app,
        ]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default();
        Game {
            app: app.into(),
            name: name.into(),
            publisher: base.publisher.clone(),
            base_file: base.file.clone(),
            version: if newest > 0 || builds.contains_key(&newest) {
                label(&builds, newest)
            } else {
                String::new()
            },
            updates: updates
                .keys()
                .rev()
                .map(|&v| Update {
                    version: v,
                    label: label(&builds, v),
                })
                .collect(),
            dlc: dlc_count(titles, app),
            size: own.iter().map(|t| t.size).sum(),
            unpack: own.iter().map(|t| t.unpack).sum(),
            parts: Some(parts),
            contents: Some(contents),
            support: self.support(app, Some(newest)),
            ..Game::default()
        }
    }
}

/// One game a profile exists for.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ProfileGame {
    pub app: String,
    pub name: String,
    pub versions: String,
}

/// Whether a game can be built here: support is ready, version, profile, kits or phone. For version, wanted is the update the
/// profile wants (its newest) and needs says so in words.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Support {
    #[serde(default)]
    pub support: String,
    #[serde(default)]
    pub supported: String,
    #[serde(default)]
    pub wanted: Wanted,
    #[serde(default)]
    pub needs: String,
    /// The games of a collection, each built into a pack of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<Member>,
}

/// The update a profile wants; `{}` when none.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
}

/// The update a profile wants for a version it does not support, in words: its newest update; when it supports only the base
/// game, the update in the files is too much.
pub fn wanted_update(builds: &Builds, app: &str, version: u64) -> (Wanted, String) {
    let Some(newest) = builds.keys().filter(|&&v| v > 0).max().copied() else {
        let lowest = builds
            .keys()
            .min()
            .map(|v| builds[v].clone())
            .unwrap_or_default();
        return (
            Wanted::default(),
            format!(
                "Only the base game {lowest} is supported. Remove the update from the game's files."
            ),
        );
    };
    let label = builds[&newest].clone();
    let mut needs = format!("Needs update {label} (v{newest}).");
    if version > newest {
        needs += &format!(" The files have a newer one, v{version}.");
    }
    (
        Wanted {
            version: Some(newest),
            label,
            title: update_title(app),
        },
        needs,
    )
}

fn dlc_count(titles: &[Title], app: &str) -> u64 {
    titles
        .iter()
        .filter(|t| t.app == app && t.kind != "base" && t.kind != "update")
        .map(|t| &t.title)
        .collect::<HashSet<_>>()
        .len() as u64
}

/// What is in one file of a game.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Part {
    pub file: String,
    pub name: String,
    pub words: String,
    pub base: bool,
}

/// What is in each file of a game, base first, then updates, then DLC, and all of it in one line (Base v0 · Update 1.2.0 · 2 DLC).
pub fn game_parts(titles: &[Title], app: &str, builds: &Builds) -> (Vec<Part>, String) {
    let mut by: IndexMap<&str, Vec<&Title>> = IndexMap::new();
    for t in titles.iter().filter(|t| t.app == app) {
        by.entry(&t.file).or_default().push(t);
    }
    let mut parts: Vec<(u8, Part)> = by
        .iter()
        .map(|(file, own)| {
            let base = own.iter().find(|t| t.kind == "base");
            let ups: std::collections::BTreeSet<u64> = own
                .iter()
                .filter(|t| t.kind == "update")
                .map(|t| t.version)
                .collect();
            let dlc = own
                .iter()
                .filter(|t| t.kind != "base" && t.kind != "update")
                .map(|t| &t.title)
                .collect::<HashSet<_>>()
                .len();
            let mut words: Vec<String> = base
                .map(|b| format!("Base v{}", b.version))
                .into_iter()
                .collect();
            words.extend(ups.iter().map(|&v| format!("Update {}", label(builds, v))));
            if dlc > 0 {
                words.push(if dlc > 1 {
                    format!("{dlc} DLC")
                } else {
                    "DLC".into()
                });
            }
            let order = if base.is_some() {
                0
            } else if !ups.is_empty() {
                1
            } else {
                2
            };
            let name = path_name(Path::new(file));
            (
                order,
                Part {
                    file: file.to_string(),
                    name,
                    words: words.join(" · "),
                    base: base.is_some(),
                },
            )
        })
        .collect();
    parts.sort_by_key(|(order, _)| *order);
    let base = titles.iter().find(|t| t.app == app && t.kind == "base");
    let ups: std::collections::BTreeSet<u64> = titles
        .iter()
        .filter(|t| t.app == app && t.kind == "update")
        .map(|t| t.version)
        .collect();
    let dlc = dlc_count(titles, app);
    let mut line: Vec<String> = base
        .map(|b| format!("Base v{}", b.version))
        .into_iter()
        .collect();
    if !ups.is_empty() {
        let labels: Vec<String> = ups.iter().map(|&v| label(builds, v)).collect();
        line.push(format!(
            "{}{}",
            if ups.len() == 1 {
                "Update "
            } else {
                "Updates "
            },
            labels.join(", ")
        ));
    }
    if dlc > 0 {
        line.push(format!("{dlc} DLC"));
    }
    (
        parts.into_iter().map(|(_, p)| p).collect(),
        line.join(" · "),
    )
}

// ---- A game ----

/// One version of a game a profile knows.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Update {
    pub version: u64,
    pub label: String,
}

/// What the Build page and the list know about a game: read from its files (kind files), a .nup (nup) or a dump folder (dump).
/// Written into queue.json as `game`, with the names 1.2 writes; fields it does not name stay in `extra`.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    /// "" or, from describe_game, base (no base game) or several (more than one).
    #[serde(default)]
    pub problem: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub publisher: String,
    /// The file with the base game (kind files).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base_file: String,
    /// The version players see, or v<number>.
    #[serde(default)]
    pub version: String,
    /// A .nup's update number, from its `[v<n>]` tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    #[serde(default)]
    pub updates: Vec<Update>,
    #[serde(default)]
    pub dlc: u64,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub unpack: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<Part>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contents: Option<String>,
    #[serde(flatten)]
    pub support: Support,
    /// How many files (kind files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture_file: Option<String>,
    /// What the import writes and what is free where it writes (kind files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub need: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tight: Option<bool>,
    /// The file check's verdict: "", good or bad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// What a read found: a game and the files it is in, or why those files cannot be built (what happened, what to do).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub game: Game,
    pub inputs: Vec<String>,
    pub problem: Option<(String, String)>,
    /// The problem goes away with (other) prod.keys.
    pub need_keys: bool,
    /// Files picked with the game that could not be read, so they are not in it, each with why.
    pub unread: Vec<String>,
}

pub fn is_dump(path: &Path) -> bool {
    path.is_dir() && (path.join("base").join("exefs").is_dir() || path.join("exefs").is_dir())
}

fn dedup(v: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    v.into_iter().filter(|p| seen.insert(p.clone())).collect()
}

fn sorted_children(dir: &Path) -> Vec<PathBuf> {
    let mut kids: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    kids.sort();
    kids
}

/// What was dropped, by kind: (.nup files, dump folders, game files). A folder that is no dump is looked through one level deep.
pub fn sort_inputs(inputs: &[String]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let (mut nups, mut dumps, mut files) = (vec![], vec![], vec![]);
    fn take(
        p: &Path,
        deeper: bool,
        out: &mut (&mut Vec<String>, &mut Vec<String>, &mut Vec<String>),
    ) {
        let s = p.to_string_lossy().into_owned();
        if is_dump(p) {
            out.1.push(s);
        } else if p.is_dir() && deeper {
            for child in sorted_children(p) {
                if !path_name(&child).starts_with('.') {
                    take(&child, false, out);
                }
            }
        } else if p.is_file() && has_ext(p, "nup") {
            out.0.push(s);
        } else if p.is_file() && is_game_file(p) {
            out.2.push(s);
        }
    }
    for raw in inputs {
        take(
            Path::new(raw),
            true,
            &mut (&mut nups, &mut dumps, &mut files),
        );
    }
    (dedup(nups), dedup(dumps), dedup(files))
}

/// The game files among the inputs and, for a folder that is no dump, right in it.
pub fn collect_import_files(inputs: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for raw in inputs {
        let p = Path::new(raw);
        if p.is_file() && is_game_file(p) {
            found.push(raw.clone());
        } else if p.is_dir() && !p.join("base").join("exefs").is_dir() {
            for child in sorted_children(p) {
                if child.is_file() && !path_name(&child).starts_with('.') && is_game_file(&child) {
                    found.push(child.to_string_lossy().into_owned());
                }
            }
        }
    }
    dedup(found)
}

/// The probe's titles by base game (their application id), each with the files they are in, in the order they came.
pub fn group_titles(titles: &[Title], files: &[String]) -> Vec<(Vec<Title>, Vec<String>)> {
    let mut groups: IndexMap<&str, Vec<Title>> = IndexMap::new();
    for t in titles {
        groups.entry(&t.app).or_default().push(t.clone());
    }
    let named: BTreeMap<String, &String> = files.iter().map(|f| (same_file(f), f)).collect();
    groups
        .into_values()
        .map(|group| {
            let own = dedup(
                group
                    .iter()
                    .map(|t| {
                        named
                            .get(&same_file(&t.file))
                            .map(|f| f.to_string())
                            .unwrap_or_else(|| t.file.clone())
                    })
                    .collect(),
            );
            (group, own)
        })
        .collect()
}

/// The problem explained in words, for a phrase a tool prints.
fn problem(line: &str) -> Option<(String, String)> {
    Some(crate::build::explain_problem(&[line.to_string()]))
}

/// What reads the chosen files: the packer's game tables, the importer and prod.keys, and where icons go.
pub struct Reader<'a> {
    pub packer: &'a Packer,
    pub importer: Option<&'a dyn Importer>,
    pub keys: &'a str,
    /// Where a game's icon is written (the Build page's covers).
    pub covers: &'a Path,
}

impl Reader<'_> {
    /// What the chosen files are: one Found per game; a single Found with a problem when there is nothing to build.
    pub fn inspect(&self, inputs: &[String]) -> Vec<Found> {
        let (nups, dumps, files) = sort_inputs(inputs);
        let mut games: Vec<Found> = Vec::new();
        for p in &nups {
            games.push(Found {
                game: self.inspect_nup(Path::new(p)),
                inputs: vec![p.clone()],
                ..Found::default()
            });
        }
        for p in &dumps {
            games.push(Found {
                game: self.inspect_dump(Path::new(p)),
                inputs: vec![p.clone()],
                ..Found::default()
            });
        }
        if !files.is_empty() {
            games.extend(self.inspect_files(&files));
        }
        if games.is_empty() {
            return vec![Found {
                game: Game { name: inputs.first().map(|p| path_name(Path::new(p))).unwrap_or_default(), ..Game::default() },
                inputs: inputs.to_vec(),
                problem: Some((
                    "No game files there".into(),
                    "Add .nsp, .xci, .nsz or .xcz files, a .nup, or a dump folder with exefs or base/exefs.".into(),
                )),
                ..Found::default()
            }];
        }
        games
    }

    /// One game for each base game in the files, with its updates and DLC.
    fn inspect_files(&self, files: &[String]) -> Vec<Found> {
        let stuck = |problem: (String, String), need_keys: bool| Found {
            game: Game {
                name: path_name(Path::new(&files[0])),
                ..Game::default()
            },
            inputs: files.to_vec(),
            problem: Some(problem),
            need_keys,
            ..Found::default()
        };
        let Some(importer) = self.importer else {
            return vec![stuck(
                (
                    "The importer is missing".into(),
                    "Extract the full archive again, or install the latest release.".into(),
                ),
                false,
            )];
        };
        if self.keys.is_empty() {
            return vec![stuck(
                (
                    "prod.keys is missing".into(),
                    "Choose your own prod.keys, the files are read right after.".into(),
                ),
                true,
            )];
        }
        let (read, unread) = probe_told(importer, files, self.keys);
        let titles: Vec<Title> = files.iter().flat_map(|f| read[f].clone()).collect();
        let unread: Vec<String> = files
            .iter()
            .filter_map(|f| unread.get(f).cloned())
            .collect();
        if titles.is_empty() {
            let (title, advice) = problem("probe failed").expect("words");
            let advice = unread.first().cloned().unwrap_or(advice);
            let need_keys = advice.contains("prod.keys");
            return vec![stuck((title, advice), need_keys)];
        }
        let mut games: Vec<Found> = group_titles(&titles, files)
            .into_iter()
            .map(|(group, own)| {
                let mut game = self.packer.describe_game(&group);
                if !game.problem.is_empty() {
                    return Found {
                        game: Game {
                            name: path_name(Path::new(&own[0])),
                            ..Game::default()
                        },
                        inputs: own,
                        problem: problem("no base game"),
                        ..Found::default()
                    };
                }
                game.kind = "files".into();
                game.files = Some(own.len() as u64);
                game.picture_file = Some(self.read_cover(importer, &game));
                Found {
                    game,
                    inputs: own,
                    ..Found::default()
                }
            })
            .collect();
        games[0].unread = unread; // not in any game, so said once
        games
    }

    /// The game's icon in the covers folder; "" when there is none.
    fn read_cover(&self, importer: &dyn Importer, game: &Game) -> String {
        let out = self.covers.join(format!("{}.png", game.app));
        if !out.is_file() {
            let _ = std::fs::create_dir_all(self.covers);
            importer.icon(self.keys, &game.base_file, &game.app, &out);
        }
        if is_picture(&out) {
            out.to_string_lossy().into_owned()
        } else {
            String::new()
        }
    }

    pub fn inspect_nup(&self, nup: &Path) -> Game {
        let stem = path_stem(nup);
        let (mut app, mut number) = (title_id(&stem), tag_number(&stem));
        if (app.is_empty() || number.is_none())
            && let Some((inside, version)) = nup_inside(nup)
        {
            if app.is_empty() {
                app = inside;
            }
            number = number.or(Some(version));
        }
        let picture = nup.with_extension("png");
        let builds = if app.is_empty() {
            Builds::new()
        } else {
            self.packer.builds(&app)
        };
        Game {
            kind: "nup".into(),
            number,
            name: clean_game_folder_name(nup),
            version: number
                .map(|n| label(&builds, n))
                .filter(|_| number.is_some_and(|n| n > 0 || builds.contains_key(&n)))
                .unwrap_or_default(),
            size: std::fs::metadata(nup).map(|m| m.len()).unwrap_or(0),
            picture_file: Some(if is_picture(&picture) {
                picture.to_string_lossy().into_owned()
            } else {
                String::new()
            }),
            support: self.support_of(&app, number),
            app,
            ..Game::default()
        }
    }

    pub fn inspect_dump(&self, dump: &Path) -> Game {
        let app = title_id(&path_name(dump));
        let builds = if app.is_empty() {
            Builds::new()
        } else {
            self.packer.builds(&app)
        };
        let mut numbers: Vec<u64> = std::fs::read_dir(dump.join("updates"))
            .map(|r| {
                r.flatten()
                    .filter(|e| e.path().is_dir())
                    .filter_map(|e| {
                        e.file_name()
                            .to_str()
                            .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))?
                            .parse()
                            .ok()
                    })
                    .collect()
            })
            .unwrap_or_default();
        numbers.sort_unstable_by(|a, b| b.cmp(a));
        let newest = numbers.first().copied();
        Game {
            kind: "dump".into(),
            name: clean_game_folder_name(dump),
            version: newest
                .filter(|&n| n > 0 || builds.contains_key(&n))
                .map(|n| label(&builds, n))
                .unwrap_or_default(),
            updates: numbers
                .iter()
                .map(|&n| Update {
                    version: n,
                    label: label(&builds, n),
                })
                .collect(),
            support: self.support_of(&app, newest),
            app,
            ..Game::default()
        }
    }

    fn support_of(&self, app: &str, version: Option<u64>) -> Support {
        if app.is_empty() {
            Support {
                support: "ready".into(),
                ..Support::default()
            }
        } else {
            self.packer.support(app, version)
        }
    }
}

/// The number of a `[v<n>]` tag in a name.
pub fn tag_number(stem: &str) -> Option<u64> {
    RE_TAG.find_iter(stem).find_map(|t| {
        let t = t.as_str().trim();
        let inner = t.get(1..t.len() - 1)?;
        let n = inner.strip_prefix('v')?;
        (!n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .then(|| n.parse().ok())
            .flatten()
    })
}

/// shortcut: a picture is a file that starts as a PNG does; the window decodes it, a broken one shows the first letter then
pub fn is_picture(path: &Path) -> bool {
    use std::io::Read;
    let mut buf = [0u8; 8];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut buf))
        .is_ok_and(|()| buf == *b"\x89PNG\r\n\x1a\n")
}

/// What an import of these files writes against what is free where it writes.
pub fn space(game: &Game, output: &str) -> (String, String, bool) {
    let need = game.size + game.unpack;
    let at = if output.is_empty() {
        Path::new(&game.base_file).parent().map(Path::to_path_buf)
    } else {
        Some(output.into())
    };
    let free = at
        .filter(|p| !p.as_os_str().is_empty())
        .and_then(|p| fs4::available_space(p).ok());
    let words = |n: u64| format!("{:.1} GB", n as f64 / 1073741824.0);
    (
        words(need),
        free.map(words).unwrap_or_default(),
        free.is_some_and(|f| f < need),
    )
}

impl Game {
    /// Sets need, free and tight (only a game from its files is imported).
    pub fn with_space(mut self, output: &str) -> Self {
        let (need, free, tight) = space(&self, output);
        (self.need, self.free, self.tight) = (Some(need), Some(free), Some(tight));
        self
    }
}

// ---- Add update or DLC ----

/// Where a found update is, in the card's words.
pub fn where_words(place: &str) -> &'static str {
    match place {
        "folder" => "next to it",
        "watched" => "in a watched folder",
        _ => "in the library's files",
    }
}

/// Which picked files join the game: (the files, why each other one does not). read: the probe's titles of each file, unread:
/// what is said of those it could not read.
pub fn judge_added(
    read: &BTreeMap<String, Vec<Title>>,
    unread: &BTreeMap<String, String>,
    paths: &[String],
    game: &Game,
) -> (Vec<String>, Vec<String>) {
    let (mut ok, mut refused) = (vec![], vec![]);
    let name = if game.name.is_empty() {
        "this game"
    } else {
        &game.name
    };
    for p in paths {
        let titles = read.get(p).map(Vec::as_slice).unwrap_or_default();
        let file = path_name(Path::new(p));
        if titles.is_empty() {
            refused.push(
                unread
                    .get(p)
                    .cloned()
                    .unwrap_or_else(|| unread_words(p, None)),
            );
        } else if let Some(other) = titles.iter().find(|t| t.app != game.app) {
            let theirs = if other.name.is_empty() {
                &other.app
            } else {
                &other.name
            };
            refused.push(format!("{file} belongs to {theirs}, not to {name}."));
        } else if titles.iter().any(|t| t.kind == "base") {
            refused.push(format!(
                "{file} is the base game, not an update or DLC of {name}."
            ));
        } else {
            ok.push(p.clone());
        }
    }
    (ok, refused)
}

/// Files that may be the update a game needs, with where they are (folder, watched, library): files next to the base file whose
/// name has the update's or the base's title ID, the watched folders' files of the game, and the library's files of the game.
/// Only names and what is recorded are looked at; nothing is read.
pub fn update_candidates(
    game: &Game,
    inputs: &[String],
    watched_files: &BTreeMap<String, base::WatchedFile>,
    records: &[base::Pack],
) -> Vec<(String, &'static str)> {
    let app = game.app.to_uppercase();
    let names = [app.to_lowercase(), update_title(&app).to_lowercase()];
    let have: HashSet<String> = inputs.iter().map(|p| same_file(p)).collect();
    let mut found: IndexMap<String, (String, &'static str)> = IndexMap::new();
    let mut take = |path: &str, place: &'static str| {
        let k = same_file(path);
        if !have.contains(&k)
            && !found.contains_key(&k)
            && is_game_file(Path::new(path))
            && Path::new(path).is_file()
        {
            found.insert(k, (path.to_string(), place));
        }
    };
    let named = |n: &str| {
        names
            .iter()
            .any(|x| !x.is_empty() && n.to_lowercase().contains(x.as_str()))
    };
    if let Some(folder) = Path::new(&game.base_file).parent()
        && let Ok(entries) = std::fs::read_dir(folder)
    {
        for e in entries.flatten() {
            if named(&e.file_name().to_string_lossy()) {
                take(&e.path().to_string_lossy(), "folder");
            }
        }
    }
    for (path, f) in watched_files {
        if (f.app.to_uppercase() == app && f.kind == "update") || named(&path_name(Path::new(path)))
        {
            take(path, "watched");
        }
    }
    for r in records {
        if r.extra
            .get("app")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_uppercase()
            == app
        {
            for path in r
                .extra
                .get("inputs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                take(path, "library");
            }
        }
    }
    found.into_values().collect()
}

/// An update found for the game: the file, its name, the version players see, its number and where it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct FoundUpdate {
    pub file: String,
    pub name: String,
    pub label: String,
    pub version: u64,
    #[serde(rename = "where")]
    pub place: String,
}

/// The candidate that is an update the profile supports, the one it wants first.
pub fn pick_update(
    read: &BTreeMap<String, Vec<Title>>,
    candidates: &[(String, &str)],
    game: &Game,
    builds: &Builds,
) -> Option<FoundUpdate> {
    let wanted = game.support.wanted.version;
    let mut best: Option<((bool, u64), FoundUpdate)> = None;
    for (path, place) in candidates {
        for t in read.get(path).into_iter().flatten() {
            if t.app == game.app && t.kind == "update" && builds.contains_key(&t.version) {
                let rank = (Some(t.version) == wanted, t.version);
                if best.as_ref().is_none_or(|(r, _)| rank > *r) {
                    best = Some((
                        rank,
                        FoundUpdate {
                            file: path.clone(),
                            name: path_name(Path::new(path)),
                            label: builds[&t.version].clone(),
                            version: t.version,
                            place: where_words(place).into(),
                        },
                    ));
                }
            }
        }
    }
    best.map(|(_, f)| f)
}

// ---- Tools ----

/// One row of the packer's tool check.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ToolRow {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

/// The rows of the packer environment's check (scripts/packer_env.py; scripts/bananative_env.py before the restructure day).
pub fn parse_tool_check(text: &str) -> Vec<ToolRow> {
    text.lines()
        .filter_map(|line| RE_TOOL.captures(line))
        .filter(|m| !m[2].starts_with("Tk")) // Tk drew an older packer window, nothing here uses it
        .map(|m| ToolRow {
            name: m[2].trim().into(),
            ok: &m[1] == "ok ",
            detail: m
                .get(3)
                .map(|d| d.as_str().trim().to_string())
                .unwrap_or_default(),
        })
        .collect()
}

/// The importer's file check of these game files.
pub fn build_check_command(
    importer: &Path,
    keys: &str,
    files: &[String],
) -> Result<Vec<String>, String> {
    if files.is_empty() {
        return Err("No importable .nsp/.xci/.nsz/.xcz files to check.".into());
    }
    let mut cmd = vec![importer.to_string_lossy().into_owned()];
    if !keys.trim().is_empty() {
        cmd.extend(["--keys".into(), keys.trim().into()]);
    }
    cmd.push("check".into());
    cmd.extend(files.iter().cloned());
    Ok(cmd)
}
