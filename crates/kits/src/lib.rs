// Developed by @davdxpx
//! The packer kit and the build kits: fetch, check, place, remove.
//!
//! Build kits are Peanuts Native's own (`peanuts-docs/development/BUILD-KITS.md` upstream): a kit is used only when its SHA-256 is the one a manifest names
//! whose signature checks out with the releases' key, and it never brings code. The packer kit comes from this repository's release, checked
//! against `release.json` › `packer` or against `packers.json`, which is signed with the builder's own update keys (docs/specs/signing.md). Nothing is fetched before the user allowed it; kits already on the PC and kit files the user picked need
//! neither the network nor the yes.

pub mod pnk_feed;
pub mod tested;
pub mod trust;

pub use pnk::feed::{FeedActionKind, KitChanges, KitVersion};
pub use pnk_feed::{
    EPOCH_CURRENT, EPOCH_FLOOR, FeedEntry, FeedSnapshot, InstalledPnk, KITS_REPO_URL, KeptKit,
    PNK_FEED_BASE, PnkFeed, UpdateImpact, canonical_kit_id, normalize_signature_hex,
    parse_game_tsv_builds,
};
pub use trust::{
    ROOT_KEYS_TOML, TrustManager, TrustStatus, TrustStore, civil_date, now_ms, today_utc,
};

use base::Settings;
use base::signature::{self, Key};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The releases' public key, `kits/signing-key.pub` upstream (`peanuts/kits/` before the restructure day), as the app carries it.
pub const KEY: &str = "-----BEGIN PUBLIC KEY-----
MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEqiFdh7Ic5uuyMd0tgHXulOuZ6wxe
m+5QKSmoWn/CqFn4naBB2gByWWcYMVR2Ot5JiLeIFB4pKC32Puf2FTp31g==
-----END PUBLIC KEY-----
";
/// Where Peanuts Native's releases are downloaded; the build kits are on the pre-release `tag(app)` names.
pub const RELEASES: &str = "https://github.com/igawa6/peanuts-native/releases/download/";
/// A manifest naming a larger kit is not taken: a row never points at a download without end.
pub const MAX_KIT: u64 = 64 << 20;
/// A kit unpacks to at most this much (the largest unpacks to 26 MB today).
pub const MAX_UNPACKED: u64 = 256 << 20;
/// The settings key of the user's answer: "on" or "off"; missing until the window asked.
pub const ALLOWED: &str = "kits";

#[derive(Debug)]
pub enum Error {
    /// The user has not allowed kit downloads (or turned them off).
    NotAllowed,
    /// GitHub could not be reached, or answered with an error.
    Network(String),
    /// A file is refused: not signed, not the bytes named, code in a kit, no manifest names it.
    Refused(String),
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::NotAllowed => write!(f, "kit downloads are not allowed"),
            Error::Network(m) | Error::Refused(m) => write!(f, "{m}"),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

fn refused(m: impl Into<String>) -> Error {
    Error::Refused(m.into())
}

// ---- the user's yes ----

/// The user's answer: Some(true) allowed, Some(false) turned off, None not asked yet.
pub fn allowed(settings: &Path) -> Option<bool> {
    match Settings::load(settings).file.get(ALLOWED) {
        Some(Value::String(s)) if s == "on" => Some(true),
        Some(Value::String(s)) if s == "off" => Some(false),
        _ => None,
    }
}

/// Keeps the user's answer in the settings.
pub fn set_allowed(settings: &Path, on: bool) -> io::Result<()> {
    let mut s = Settings::load(settings);
    s.file.insert(
        ALLOWED.into(),
        Value::String(if on { "on" } else { "off" }.into()),
    );
    s.save(settings)
}

fn consent(settings: &Path) -> Result<(), Error> {
    if allowed(settings) == Some(true) {
        Ok(())
    } else {
        Err(Error::NotAllowed)
    }
}

// ---- the manifest ----

/// A manifest row: one game's kit.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub title_id: String,
    pub version: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
    /// Digests of what a build reads and of what play reads; "" when the manifest has none.
    pub build: String,
    pub play: String,
}

fn hex(s: &str, n: usize, upper: bool) -> bool {
    s.len() == n
        && s.bytes().all(|b| {
            b.is_ascii_digit()
                || if upper {
                    (b'A'..=b'F').contains(&b)
                } else {
                    (b'a'..=b'f').contains(&b)
                }
        })
}

/// A manifest of this app version, as the app reads it (`Kits.parse`); None when it is not one or any row is not well formed.
pub fn parse_manifest(text: &str, app: &str) -> Option<BTreeMap<String, Row>> {
    let mut lines = text.split('\n');
    let head: Vec<&str> = lines.next()?.split('\t').collect();
    let want_app = format!("app {app}");
    if !head.contains(&"# build kits")
        || !head.contains(&"format 1")
        || !head.contains(&want_app.as_str())
    {
        return None;
    }
    let mut out = BTreeMap::new();
    for l in lines.filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let c: Vec<&str> = l.split('\t').collect();
        let size_ok = c.len() >= 5
            && c[3].len() <= 10
            && c[3].bytes().all(|b| b.is_ascii_digit())
            && !c[3].starts_with('0');
        if !size_ok
            || !hex(c[0], 16, true)
            || base::version_key(c[1]).is_none()
            || !hex(c[4], 64, false)
        {
            return None;
        }
        let (build, play) = if c.len() > 6 { (c[5], c[6]) } else { ("", "") };
        if c.len() > 6 && !(hex(build, 64, false) && hex(play, 64, false)) {
            return None;
        }
        let size: u64 = c[3].parse().ok()?;
        // another game's kit, or a download without end
        if c[2] != format!("kit-{}-{}.zip", c[0], &c[4][..12]) || size > MAX_KIT {
            return None;
        }
        let row = Row {
            title_id: c[0].into(),
            version: c[1].into(),
            file: c[2].into(),
            size,
            sha256: c[4].into(),
            build: build.into(),
            play: play.into(),
        };
        out.insert(c[0].to_string(), row);
    }
    Some(out)
}

/// The notes of a game's kit version from the history: (kind, sentence), in the history's order.
pub fn notes(history: &str, title_id: &str, version: &str) -> Vec<(String, String)> {
    history
        .lines()
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(|c| c.len() >= 6 && c[0] == "note" && c[1] == title_id && c[3] == version)
        .map(|c| (c[4].to_string(), c[5].to_string()))
        .collect()
}

// ---- downloads ----

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(30))) // a stalled download ends, and Stop is heard
        .http_status_as_error(false)
        .user_agent("PeanutsNativeBuilder-kits")
        .build()
        .into()
}

/// A small file whole (a manifest, a signature): at most `max` bytes.
fn get(url: &str, max: u64) -> Result<Vec<u8>, Error> {
    fetch(url, max)?.ok_or_else(|| Error::Network(format!("{url}: HTTP 404")))
}

/// As [`get`], with None when the server has no such file (HTTP 404).
fn fetch(url: &str, max: u64) -> Result<Option<Vec<u8>>, Error> {
    let r = agent()
        .get(url)
        .header("Cache-Control", "no-cache")
        .call()
        .map_err(|e| Error::Network(format!("{url}: {e}")))?;
    match r.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        s => return Err(Error::Network(format!("{url}: HTTP {s}"))),
    }
    let mut b = Vec::new();
    r.into_body()
        .into_with_config()
        .limit(u64::MAX)
        .reader()
        .take(max + 1)
        .read_to_end(&mut b)
        .map_err(|e| Error::Network(format!("{url}: {e}")))?;
    if b.len() as u64 > max {
        return Err(refused(format!("{url} is larger than {max} bytes")));
    }
    Ok(Some(b))
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let (mut h, mut f, mut buf) = (Sha256::new(), File::open(path)?, vec![0; 1 << 16]);
    loop {
        match f.read(&mut buf)? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn part_of(dest: &Path) -> PathBuf {
    let mut n = dest.as_os_str().to_owned();
    n.push(".part");
    PathBuf::from(n)
}

/// Downloads `url` to `dest` through `dest.part`, resuming a part when the server allows it. `dest` appears only once it has exactly
/// `size` bytes with this SHA-256; a part that fails the check is deleted. `progress(done, total)` returning false stops it (the part stays).
pub fn download(
    url: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<(), Error> {
    if let Some(d) = dest.parent() {
        fs::create_dir_all(d)?;
    }
    let part = part_of(dest);
    let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if have > size {
        fs::remove_file(&part)?;
        have = 0;
    }
    if have < size {
        let mut req = agent().get(url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let r = req
            .call()
            .map_err(|e| Error::Network(format!("{url}: {e}")))?;
        match r.status().as_u16() {
            206 if have > 0 => {}
            200 => have = 0,                // the server sends it whole
            416 if have > 0 => have = size, // the part is whole already: the check below says
            s => return Err(Error::Network(format!("{url}: HTTP {s}"))),
        }
        if have < size {
            let mut out = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(have > 0)
                .truncate(have == 0)
                .open(&part)?;
            let mut body = r.into_body().into_with_config().limit(u64::MAX).reader();
            let mut buf = vec![0; 1 << 16];
            loop {
                let n = body
                    .read(&mut buf)
                    .map_err(|e| Error::Network(format!("{url}: {e}")))?;
                if n == 0 {
                    break;
                }
                have += n as u64;
                if have > size {
                    drop(out);
                    let _ = fs::remove_file(&part);
                    return Err(refused(format!(
                        "{url} has more bytes than the {size} named"
                    )));
                }
                out.write_all(&buf[..n])?;
                if !progress(have, size) {
                    return Err(Error::Network("stopped".into()));
                }
            }
            out.sync_all()?;
        }
    }
    let got = sha256_file(&part)?;
    if fs::metadata(&part)?.len() != size || got != sha256 {
        let _ = fs::remove_file(&part);
        return Err(refused(format!(
            "{url} is not the file named (SHA-256 {got}, wanted {sha256})"
        )));
    }
    fs::rename(&part, dest)?;
    Ok(())
}

/// What [`Packer::ensure`] says how far it is with: both count bytes of the kit's zip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Downloaded so far.
    Download,
    /// Read so far while unpacking: the files come out as their bytes are read.
    Unpack,
}

/// A file read through by the unzipping, saying how far: `progress(read, length)` at each new thousandth; false stops it.
struct Counted<'a> {
    file: File,
    read: u64,
    len: u64,
    shown: u64,
    progress: &'a mut dyn FnMut(u64, u64) -> bool,
}

impl Read for Counted<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(buf)?;
        // the bytes read, not the place: the archive's table at its end is read first
        self.read = (self.read + n as u64).min(self.len);
        let now = self.read * 1000 / self.len.max(1);
        if now > self.shown {
            self.shown = now;
            if !(self.progress)(self.read, self.len) {
                return Err(io::Error::other("stopped"));
            }
        }
        Ok(n)
    }
}

impl Seek for Counted<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

/// Unpacks the zip at `path` into `dir`; `progress(read, length)` follows the zip's bytes, false stops it.
fn unzip(path: &Path, dir: &Path, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<(), Error> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    if !progress(0, len) {
        return Err(Error::Network("stopped".into()));
    }
    let read = Counted {
        file,
        read: 0,
        len,
        shown: 0,
        progress: &mut *progress,
    };
    zip::ZipArchive::new(read)
        .and_then(|mut z| z.extract(dir))
        .map_err(|e| refused(e.to_string()))?;
    // a few bytes are never read (headers the archive's table already gave), so the end is said here
    progress(len, len);
    Ok(())
}

/// Writes a file whole or not at all.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let part = part_of(path);
    fs::write(&part, bytes)?;
    fs::rename(&part, path)
}

// ---- build kits ----

/// The kits release of a Peanuts Native version's line, as the app's `Kits.tag` reads it: `kits` for 0.1.x (and a version that does
/// not read), `kits-<major>.<minor>` from 0.2.0 on (`kits-0.2` for every 0.2.x).
pub fn tag(app: &str) -> String {
    let mut parts = app.split(['.', '-']).map(|p| p.parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) if major > 0 || minor > 1 => format!("kits-{major}.{minor}"),
        _ => "kits".into(),
    }
}

/// The build kits of one Peanuts Native version, kept in `<data dir>/kits`.
pub struct Kits {
    pub dir: PathBuf,
    pub settings: PathBuf,
    pub base: String,
    /// The Peanuts Native version the builder is based on (`release.json` › `peanuts`): only its manifest is taken.
    pub app: String,
    key: Key,
}

/// A game's kit on this PC, checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Kit {
    pub row: Row,
    pub path: PathBuf,
}

/// A kit on this PC, for Settings › Kits.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub title_id: String,
    /// The kit's version; "" when the manifest in hand no longer names it.
    pub version: String,
    pub size: u64,
    /// What's new in this version (kind, sentence).
    pub notes: Vec<(String, String)>,
    pub path: PathBuf,
}

impl Kits {
    /// The kits of this Peanuts Native version, in the data folder, from its line's kits release, checked with the releases' key.
    pub fn new(app: &str) -> Self {
        Self::with(
            base::data_dir().join("kits"),
            base::settings_file(),
            &format!("{RELEASES}{}/", tag(app)),
            app,
            KEY,
        )
        .expect("the releases' key")
    }

    /// Another place, release or key (tests).
    pub fn with(
        dir: PathBuf,
        settings: PathBuf,
        base: &str,
        app: &str,
        key_pem: &str,
    ) -> Result<Self, Error> {
        let key = signature::key(key_pem).map_err(refused)?;
        Ok(Self {
            dir,
            settings,
            base: base.into(),
            app: app.into(),
            key,
        })
    }

    /// Whether the releases' key signed these bytes (`.sig`: DER, as openssl writes it).
    pub fn signed(&self, text: &[u8], sig: &[u8]) -> bool {
        signature::check(std::slice::from_ref(&self.key), text, sig)
    }

    fn manifest_name(&self) -> String {
        format!("kits-{}.tsv", self.app)
    }

    /// Fetches this version's manifest, game index and history, each with its signature. Nothing is kept unless all three are signed
    /// with the releases' key and well formed.
    pub fn refresh(&self) -> Result<(), Error> {
        consent(&self.settings)?;
        let names = [
            self.manifest_name(),
            format!("kits-index-{}.tsv", self.app),
            "kits-history.tsv".to_string(),
        ];
        let mut got = Vec::new();
        for name in &names {
            let text = get(&format!("{}{name}", self.base), 4 << 20)?;
            let sig = get(
                &format!("{}{name}.sig", self.base),
                signature::MAX_SIGNATURE,
            )?;
            if !self.signed(&text, &sig) {
                return Err(refused(format!(
                    "{name} is not signed with the releases' key"
                )));
            }
            got.push((name, text, sig));
        }
        let first = |b: &[u8]| {
            String::from_utf8_lossy(b)
                .lines()
                .next()
                .unwrap_or("")
                .to_string()
        };
        if parse_manifest(&String::from_utf8_lossy(&got[0].1), &self.app).is_none() {
            return Err(refused(format!(
                "{} is not a manifest of {}",
                names[0], self.app
            )));
        }
        let index = first(&got[1].1);
        if !index.starts_with("# build kit index")
            || !index.split('\t').any(|c| c == format!("app {}", self.app))
        {
            return Err(refused(format!(
                "{} is not a game index of {}",
                names[1], self.app
            )));
        }
        if !first(&got[2].1).starts_with("# build kit history") {
            return Err(refused("kits-history.tsv is not a history"));
        }
        fs::create_dir_all(&self.dir)?;
        for (name, text, sig) in got {
            replace(&self.dir.join(format!("{name}.sig")), &sig)?;
            replace(&self.dir.join(name), &text)?;
        }
        Ok(())
    }

    /// A kept file whose signature still checks out.
    fn kept(&self, name: &str) -> Option<String> {
        let text = fs::read(self.dir.join(name)).ok()?;
        let sig = fs::read(self.dir.join(format!("{name}.sig"))).ok()?;
        self.signed(&text, &sig)
            .then(|| String::from_utf8_lossy(&text).into_owned())
    }

    /// The signed manifest in hand, by title ID; None without one.
    pub fn manifest(&self) -> Option<BTreeMap<String, Row>> {
        parse_manifest(&self.kept(&self.manifest_name())?, &self.app)
    }

    /// The signed game index in hand (`kits-index-<version>.tsv`, the games' tables a build reads); None without one. Its signature
    /// is checked here; `build::game::parse_index` reads it.
    pub fn index(&self) -> Option<String> {
        self.kept(&format!("kits-index-{}.tsv", self.app))
    }

    /// The game's kit, ready for a build: the one on this PC when the manifest in hand names it, else downloaded (with the user's yes).
    /// With downloads allowed, a newer manifest is looked for first; without the network the one in hand is used.
    pub fn get(
        &self,
        title_id: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Kit, Error> {
        let fetched = if allowed(&self.settings) == Some(true) {
            self.refresh()
        } else {
            Err(Error::NotAllowed)
        };
        let manifest = match (self.manifest(), fetched) {
            (Some(m), _) => m,
            (None, Err(e)) => return Err(e),
            (None, Ok(())) => return Err(refused("the manifest fetched is not kept")),
        };
        let row = manifest.get(title_id).ok_or_else(|| {
            refused(format!(
                "Peanuts Native {} has no build kit for {title_id}",
                base::shown(&self.app)
            ))
        })?;
        self.fetch(row, progress)
    }

    /// The kit a manifest row names: the one on this PC, else downloaded (with the user's yes), checked. The game's older kits go:
    /// the PC keeps one kit per game.
    fn fetch(&self, row: &Row, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<Kit, Error> {
        let path = self.dir.join(&row.file);
        if !(path.is_file() && sha256_file(&path)? == row.sha256) {
            consent(&self.settings)?;
            download(
                &format!("{}{}", self.base, row.file),
                &path,
                row.size,
                &row.sha256,
                progress,
            )?;
        }
        if let Err(e) = check_kit(&path, &row.title_id) {
            let _ = fs::remove_file(&path);
            return Err(e);
        }
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name != row.file && kit_title(&name) == Some(row.title_id.as_str()) {
                let _ = fs::remove_file(e.path());
            }
        }
        Ok(Kit {
            row: row.clone(),
            path,
        })
    }

    /// Update profiles: every game with a kit on this PC gets the kit the manifest in hand names (call `refresh` first); the
    /// number fetched.
    pub fn update(&self) -> Result<usize, Error> {
        let manifest = self.manifest().unwrap_or_default();
        let mut ids: Vec<String> = self.list().into_iter().map(|l| l.title_id).collect();
        ids.dedup();
        let mut fetched = 0;
        for row in ids.iter().filter_map(|id| manifest.get(id)) {
            let new = !self.dir.join(&row.file).is_file();
            self.fetch(row, &mut |_, _| true)?;
            fetched += usize::from(new);
        }
        Ok(fetched)
    }

    /// Puts the game's kit where the packer reads it: `<repo>/games/<title ID>/` when `<repo>/games` exists (the B layout), else
    /// `<repo>/dm/games/<title ID>/` (0.2.x and earlier), keeping the packer's own `patches.py` and `pc_build.tsv` (no kit carries
    /// either). `repo` is the packer kit's `upstream` folder.
    pub fn place(&self, kit: &Kit, repo: &Path) -> Result<(), Error> {
        let id = &kit.row.title_id;
        check_kit(&kit.path, id)?;
        let dest = base::upstream_games(repo).join(id);
        if dest.is_dir() {
            for e in fs::read_dir(&dest)? {
                let e = e?;
                if e.file_name() == "patches.py" || e.file_name() == "pc_build.tsv" {
                    continue;
                }
                if e.file_type()?.is_dir() {
                    fs::remove_dir_all(e.path())?
                } else {
                    fs::remove_file(e.path())?
                }
            }
        }
        let prefixes = [format!("dm/games/{id}/"), format!("games/{id}/")];
        let mut z = zip::ZipArchive::new(File::open(&kit.path)?)
            .map_err(|e| refused(format!("{}: {e}", kit.row.file)))?;
        let mut remaining = MAX_UNPACKED;
        for i in 0..z.len() {
            let mut f = z
                .by_index(i)
                .map_err(|e| refused(format!("{}: {e}", kit.row.file)))?;
            let name = f
                .name()
                .map_err(|e| refused(format!("{}: {e}", kit.row.file)))?
                .into_owned();
            let Some(rel) = prefixes
                .iter()
                .find_map(|p| name.strip_prefix(p.as_str()))
                .map(str::to_string)
            else {
                continue;
            };
            if f.is_dir() || rel.is_empty() {
                continue;
            }
            let out = dest.join(&rel);
            fs::create_dir_all(out.parent().unwrap_or(&dest))?;
            let wrote = io::copy(&mut (&mut f).take(remaining + 1), &mut File::create(&out)?)?;
            if wrote > remaining {
                let _ = fs::remove_file(&out);
                return Err(refused(format!(
                    "{}: unpacked kit exceeds {} MB limit",
                    kit.row.file,
                    MAX_UNPACKED >> 20
                )));
            }
            remaining -= wrote;
        }
        Ok(())
    }

    /// The kits on this PC, with their size and what's new in each.
    pub fn list(&self) -> Vec<Listed> {
        let manifest = self.manifest().unwrap_or_default();
        let history = self.kept("kits-history.tsv").unwrap_or_default();
        let mut out = Vec::new();
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = kit_title(&name) else { continue };
            let version = manifest
                .get(id)
                .filter(|r| r.file == name)
                .map(|r| r.version.clone())
                .unwrap_or_default();
            let notes = if version.is_empty() {
                Vec::new()
            } else {
                notes(&history, id, &version)
            };
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(Listed {
                title_id: id.to_string(),
                version,
                size,
                notes,
                path: e.path(),
            });
        }
        out.sort_by(|a, b| a.title_id.cmp(&b.title_id));
        out
    }

    /// Removes the game's kits from this PC; the number removed. A pack built with one stays as it is.
    pub fn remove(&self, title_id: &str) -> io::Result<usize> {
        let mut n = 0;
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if kit_title(name.trim_end_matches(".part")) == Some(title_id) {
                fs::remove_file(e.path())?;
                n += usize::from(!name.ends_with(".part"));
            }
        }
        Ok(n)
    }

    /// A kit file the user picked: taken only when the signed manifest in hand names its SHA-256, and it holds no code. No network.
    pub fn import(&self, file: &Path) -> Result<Kit, Error> {
        let manifest = self.manifest().ok_or_else(|| {
            refused("no signed manifest on this PC to check the kit file against")
        })?;
        let size = fs::metadata(file)?.len();
        let sha = sha256_file(file)?;
        let row = manifest
            .values()
            .find(|r| r.sha256 == sha && r.size == size)
            .ok_or_else(|| refused("no signed manifest names this kit file"))?;
        check_kit(file, &row.title_id)?;
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(&row.file);
        let part = part_of(&path);
        fs::copy(file, &part)?;
        fs::rename(&part, &path)?;
        Ok(Kit {
            row: row.clone(),
            path,
        })
    }
}

/// The title ID of a kit's file name `kit-<title ID>-<12 hex>.zip`.
fn kit_title(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("kit-")?.strip_suffix(".zip")?;
    let (id, sha) = rest.split_once('-')?;
    (hex(id, 16, true) && hex(sha, 12, false)).then_some(id)
}

/// A kit holds only its `kit.tsv` of this game, the game's tables with its `game.tsv`, and its play files: never code, nothing elsewhere.
pub fn check_kit(path: &Path, title_id: &str) -> Result<(), Error> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut z = zip::ZipArchive::new(File::open(path)?)
        .map_err(|e| refused(format!("{name} is not a zip: {e}")))?;
    let (old_tables, new_tables, play) = (
        format!("dm/games/{title_id}/"),
        format!("games/{title_id}/"),
        format!("profiles/{title_id}."),
    );
    let mut total = 0u64;
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|e| refused(format!("{name}: {e}")))?;
        let n = f
            .name()
            .map_err(|e| refused(format!("{name}: {e}")))?
            .into_owned();
        if n.to_ascii_lowercase().ends_with(".py") {
            return Err(refused(format!(
                "{name} holds code ({n}), which no kit may bring"
            )));
        }
        let ours = n == "kit.tsv"
            || n.starts_with(&old_tables)
            || n.starts_with(&new_tables)
            || n.starts_with(&play) && !n[play.len()..].contains('/');
        if f.enclosed_name().is_none() || n.contains('\\') || !ours {
            return Err(refused(format!(
                "{name} holds {n}, which is not its game's"
            )));
        }
        total += f.size();
    }
    if total > MAX_UNPACKED {
        return Err(refused(format!(
            "{name} unpacks to more than {} MB",
            MAX_UNPACKED >> 20
        )));
    }
    let mut tsv = String::new();
    z.by_name("kit.tsv")
        .map_err(|_| refused(format!("{name} has no kit.tsv")))?
        .take(1 << 20)
        .read_to_string(&mut tsv)?;
    if !tsv.lines().any(|l| l == format!("title_id\t{title_id}")) {
        return Err(refused(format!("{name} is not the kit of {title_id}")));
    }
    if z.by_name(&format!("{old_tables}game.tsv")).is_err()
        && z.by_name(&format!("{new_tables}game.tsv")).is_err()
    {
        return Err(refused(format!("{name} has no game.tsv")));
    }
    Ok(())
}

// ---- the packer kit ----

/// The packer kits' own release: `packer-<upstream commit>.zip` for each Peanuts Native version, and `packers.json` listing them.
pub const PACKERS: &str =
    "https://github.com/davdxpx/peanuts-native-builder/releases/download/packer/";
/// The packer kit's form this builder drives (`FORMAT` in `packer_kit.py`): raised only when the builder must change to drive the
/// packer (its command line, its folder layout).
pub const PACKER_FORMAT: u32 = 1;
/// This system's listing of packer kits on the `packer` release: Windows' kits stay in `packers.json`, which 1.3.0 reads; Linux's
/// are in `packers-linux-<arch>.json`, so a Windows builder never takes a Linux kit (docs/plan/linux.md).
pub fn packers_list() -> String {
    packers_list_for(base::LINUX)
}

pub fn packers_list_for(linux: bool) -> String {
    if linux {
        format!("packers-linux-{}.json", std::env::consts::ARCH)
    } else {
        "packers.json".into()
    }
}

/// What follows `packer-<upstream commit>` in this system's kit names: `.zip` on Windows, `-linux-<arch>.zip` on Linux.
pub fn packer_suffix() -> String {
    packer_suffix_for(base::LINUX)
}

pub fn packer_suffix_for(linux: bool) -> String {
    if linux {
        format!("-linux-{}.zip", std::env::consts::ARCH)
    } else {
        ".zip".into()
    }
}

/// What Settings › Kits says while newer packer kits need a newer builder.
pub const UPDATE_NEEDED: &str = "A builder update is needed for newer games";
/// Why `packers.json` was not taken (docs/specs/signing.md), as Settings › Kits says it.
pub const LIST_UNSIGNED: &str = "The list of newer packers is not signed";
pub const LIST_NOT_OURS: &str = "The list of newer packers is not signed with the builder's key";
pub const LIST_UNREADABLE: &str = "The list of newer packers could not be read";

fn this_format() -> u32 {
    PACKER_FORMAT
}

/// A packer kit: an entry of `packers.json`, or `release.json` › `packer`, the floor a builder release starts from.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct PackerKit {
    pub name: String,
    pub sha256: String,
    pub size: u64,
    /// `release.json` › `packer` has none: the builder's own.
    #[serde(default = "this_format")]
    pub format: u32,
    /// The Peanuts Native version whose build kits go with it; for the floor, `release.json` › `peanuts`.
    #[serde(default)]
    pub peanuts: String,
    #[serde(default)]
    pub upstream: String,
}

/// The packer kit to build with (`Kits::new(&kit.peanuts)` for its build kits), where to fetch it, and whether newer ones
/// need a newer builder.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Follow {
    pub kit: PackerKit,
    pub url: String,
    pub update_needed: bool,
    /// Why `packers.json` was refused this time ([`LIST_UNSIGNED`] and the like); empty when it was taken or not asked for.
    #[serde(skip)]
    pub refused: String,
}

impl PackerKit {
    /// The upstream commit it is built from: `packer-<commit>` and this system's [`packer_suffix`]; None for any other name, so a
    /// kit of the other system is never taken.
    pub fn commit(&self) -> Option<&str> {
        self.commit_for(base::LINUX)
    }

    pub fn commit_for(&self, linux: bool) -> Option<&str> {
        let c = self
            .name
            .strip_prefix("packer-")?
            .strip_suffix(packer_suffix_for(linux).as_str())?;
        ((7..=40).contains(&c.len())
            && c.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
        .then_some(c)
    }

    /// Where a builder release publishes it.
    pub fn url(&self, builder: &str) -> String {
        format!(
            "https://github.com/davdxpx/peanuts-native-builder/releases/download/v{builder}/{}",
            self.name
        )
    }
}

/// The packer kits, unpacked in `<data dir>/packer/<commit>/`.
pub struct Packer {
    pub dir: PathBuf,
    pub settings: PathBuf,
    /// Where `packers.json` and its kits are.
    pub base: String,
    /// The keys `packers.json` must be signed with: the builder's update keys.
    pub keys: Vec<Key>,
}

impl Default for Packer {
    fn default() -> Self {
        Self {
            dir: base::data_dir().join("packer"),
            settings: base::settings_file(),
            base: PACKERS.into(),
            keys: signature::update_keys(),
        }
    }
}

impl Packer {
    /// Before a build: the newest packer kit this builder drives whose Peanuts Native version has a verified kit feed
    /// (`ready(version)`), so a new game needs no builder release. With downloads allowed this reads `packers.json`, signed with the
    /// builder's update keys; offline, not allowed or with the list refused (`refused` says why), the one followed last while its
    /// kit is on this PC, else `floor` (`release.json` › `packer` with its `peanuts` set, at `floor_url`).
    pub fn follow(
        &self,
        floor: PackerKit,
        floor_url: &str,
        ready: &dyn Fn(&str) -> bool,
    ) -> Follow {
        let file = self.dir.join("followed.json");
        let last = base::read_json::<Follow>(&file)
            .and_then(Result::ok)
            .filter(|f| self.path(&f.kit).is_some());
        let floor = Follow {
            kit: floor,
            url: floor_url.into(),
            update_needed: last.as_ref().is_some_and(|f| f.update_needed),
            refused: String::new(),
        };
        let newer = |a: Follow, b: Follow| {
            if base::version_key(&b.kit.peanuts) > base::version_key(&a.kit.peanuts) {
                b
            } else {
                a
            }
        };
        let offline = last
            .clone()
            .map_or(floor.clone(), |l| newer(floor.clone(), l));
        if allowed(&self.settings) != Some(true) {
            return offline;
        }
        let (found, update_needed) = match self.published(ready) {
            Ok(got) => got,
            Err(Error::Refused(why)) => {
                return Follow {
                    refused: why,
                    ..offline
                };
            }
            Err(_) => return offline,
        };
        let mut chosen = found.map_or(offline.clone(), |f| newer(floor, f));
        chosen.update_needed = update_needed;
        let _ = fs::create_dir_all(&self.dir).and_then(|()| base::write_json(&file, &chosen, 1));
        chosen
    }

    /// The newest entry of `packers.json` this builder drives and whose kit feed checks out, and whether a newer one needs a
    /// newer builder.
    fn published(&self, ready: &dyn Fn(&str) -> bool) -> Result<(Option<Follow>, bool), Error> {
        let raw = self.signed_list()?;
        let mut all: Vec<PackerKit> =
            serde_json::from_slice(&raw).map_err(|_| refused(LIST_UNREADABLE))?;
        all.retain(|k| k.commit().is_some() && base::version_key(&k.peanuts).is_some());
        all.sort_by_key(|k| std::cmp::Reverse(base::version_key(&k.peanuts)));
        let mut update_needed = false;
        for kit in all {
            if kit.format > PACKER_FORMAT {
                update_needed = true;
            } else if kit.format == PACKER_FORMAT && ready(&kit.peanuts) {
                let url = format!("{}{}", self.base, kit.name);
                return Ok((
                    Some(Follow {
                        kit,
                        url,
                        update_needed,
                        refused: String::new(),
                    }),
                    update_needed,
                ));
            }
        }
        Ok((None, update_needed))
    }

    /// This system's `packers.json` as published, taken only when one of the builder's update keys signed its exact bytes.
    fn signed_list(&self) -> Result<Vec<u8>, Error> {
        let unreadable = |e| match e {
            Error::Refused(_) => refused(LIST_UNREADABLE),
            e => e,
        };
        // this system's listing (packers_list): a Linux builder reads packers-linux-<arch>.json and its own signature
        let list = packers_list();
        let raw = get(&format!("{}{list}", self.base), 1 << 20).map_err(unreadable)?;
        let sig = fetch(
            &format!("{}{list}.sig", self.base),
            signature::MAX_SIGNATURE,
        )
        .map_err(unreadable)?
        .ok_or_else(|| refused(LIST_UNSIGNED))?;
        if !signature::check(&self.keys, &raw, &sig) {
            return Err(refused(LIST_NOT_OURS));
        }
        Ok(raw)
    }

    fn folder(&self, kit: &PackerKit) -> Result<PathBuf, Error> {
        Ok(self.dir.join(
            kit.commit()
                .ok_or_else(|| refused(format!("{} is not a packer kit's name", kit.name)))?,
        ))
    }

    /// The unpacked kit when it is on this PC.
    pub fn path(&self, kit: &PackerKit) -> Option<PathBuf> {
        self.folder(kit).ok().filter(|p| p.is_dir())
    }

    /// The packer kit, unpacked: the one on this PC, else downloaded from `url` (with the user's yes), checked and unpacked.
    /// `progress(stage, done, total)` follows the download, then the unpacking; false stops either.
    pub fn ensure(
        &self,
        kit: &PackerKit,
        url: &str,
        progress: &mut dyn FnMut(Stage, u64, u64) -> bool,
    ) -> Result<PathBuf, Error> {
        let dest = self.folder(kit)?;
        if dest.is_dir() {
            return Ok(dest);
        }
        consent(&self.settings)?;
        let zip_path = self.dir.join(&kit.name);
        download(url, &zip_path, kit.size, &kit.sha256, &mut |done, total| {
            progress(Stage::Download, done, total)
        })?;
        let new = dest.with_extension("new");
        let _ = fs::remove_dir_all(&new);
        let unpacked = unzip(&zip_path, &new, &mut |done, total| {
            progress(Stage::Unpack, done, total)
        })
        .map_err(|e| match e {
            Error::Refused(m) => refused(format!("{}: {m}", kit.name)),
            e => e,
        });
        let _ = fs::remove_file(&zip_path);
        if let Err(e) = unpacked {
            let _ = fs::remove_dir_all(&new);
            return Err(e);
        }
        fs::rename(&new, &dest)?;
        Ok(dest)
    }

    /// Removes every packer kit but this one; call it only while no build runs. A kit still in use stays.
    pub fn remove_old(&self, keep: &PackerKit) -> usize {
        let keep = keep.commit().unwrap_or_default();
        let mut n = 0;
        for e in fs::read_dir(&self.dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == keep || !e.path().is_dir() {
                continue;
            }
            // renamed away first: a folder in use cannot be, so it is never left half removed
            let target = if name.ends_with(".old") {
                e.path()
            } else {
                let gone = self.dir.join(format!("{name}.old"));
                if fs::rename(e.path(), &gone).is_err() {
                    continue;
                }
                gone
            };
            n += usize::from(fs::remove_dir_all(target).is_ok());
        }
        n
    }
}
