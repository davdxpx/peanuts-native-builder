// Developed by @davdxpx
//! Signed `.pnk` kit feed client, local kit store, offline importer, and packer placement for `davdxpx/peanuts-kits`.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use pnk::feed::{
    AppSupport, FIXES_KIT_ID, FeedActionKind, InstalledKitState, KitChanges, KitVersion,
    filter_and_diff_feed_for_app, verify_and_evaluate_feed,
};
use pnk::ops::probe_kit_bytes;
use pnk_format::{
    BaselineWindow, BuildEntry, MAX_ARCHIVE_BYTES, ShaderResolutionMode, open_container,
    parse_kit_manifest,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::trust::{
    MAX_TRUST_BYTES, ROOT_KEYS_TOML, TrustManager, TrustStatus, now_ms, today_utc, write_atomic,
};
use crate::{Error, MAX_KIT, MAX_UNPACKED, consent, part_of, refused};

/// Canonical HTTPS base URL for the rolling `davdxpx/peanuts-kits` release assets.
pub const PNK_FEED_BASE: &str = "https://github.com/davdxpx/peanuts-kits/releases/latest/download/";
/// Repository page for Peanuts Kits.
pub const KITS_REPO_URL: &str = "https://github.com/davdxpx/peanuts-kits";
/// Baseline epoch window matching `igawa6/peanuts-native` (`crates/android-pack-jni/src/lib.rs`).
pub const EPOCH_FLOOR: u32 = 0;
pub const EPOCH_CURRENT: u32 = 3;
/// Maximum accepted size for `feed.json`.
pub const MAX_FEED_BYTES: u64 = 16 << 20;
/// Maximum accepted size for `feed.json.sig`.
pub const MAX_SIG_BYTES: u64 = 4096;
/// Maximum redirect hops followed for HTTPS feed/kit downloads.
const MAX_REDIRECTS: usize = 5;
const INSTALLED_META: &str = ".installed.json";
/// The kits a game had before or gets later: `<pnk_dir>/kept/<TITLE_ID>/<version>_<sha256>.pnk`.
const KEPT_DIR: &str = "kept";
/// How many of them a game keeps.
const KEPT_MAX: usize = 4;
/// `<pnk_dir>/holds.json`: the kits the user picked over the newest, {title ID: sha256}.
const HOLDS: &str = "holds.json";
const KIT_FILE: &str = "kit.pnk";
const BASE_SUFFIX: &str = ".pnk-base";

/// Shader table names a `.pnk` kit may place under `<games>/<TITLE_ID>/` (same allowlist as `PnkStore.java`).
const SHADER_TABLES: &[&str] = &[
    "shader_map.tsv",
    "shader_map.tsv.conflicts.tsv",
    "shader_facts.tsv",
    "shader_facts_manual.tsv",
    "shader_pairs.tsv",
    "shader_pairs_optional.tsv",
    "shader_files.tsv",
    "shader_optional.tsv",
    "pso_manifest.tsv",
    "pso_pairs.tsv",
    "pso_pairs_optional.tsv",
    "bf_want.tsv",
    "dual_want.tsv",
    "gl_capture.tsv",
    "vk_capture.tsv",
    "vk_delta.tsv",
    "geo_mesh.tsv",
];

/// Prewarm seed files a `.pnk` kit may place under `<games>/<TITLE_ID>/`.
const SEEDS: &[&str] = &["vk_prewarm.bin"];

/// Update impact classification matching `PnkFeedClient.UpdateImpact` upstream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateImpact {
    None,
    MetaOnly,
    PlayOnly,
    RebuildContent,
    RebuildShaders,
    RebuildCode,
    FreshInstall,
    NeedsNewerApp,
}

impl UpdateImpact {
    pub fn badge_label(&self) -> &'static str {
        match self {
            Self::PlayOnly => "Play update",
            Self::MetaOnly => "Info update",
            Self::RebuildContent | Self::RebuildShaders | Self::RebuildCode => "Rebuild needed",
            Self::NeedsNewerApp => "Needs newer app",
            Self::None | Self::FreshInstall => "",
        }
    }
}

/// Installed `.pnk` kit metadata stored in `<pnk_dir>/<TITLE_ID>/.installed.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledPnk {
    pub title_id: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub tier: String,
    pub tier_level: u8,
    pub engine_baseline: u32,
    pub core_api: u32,
    pub archive_sha256: String,
    pub size: u64,
    pub installed_at_ms: u64,
    #[serde(default)]
    pub builds: Vec<(u64, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
}

/// Reconciled entry from a verified `feed.json` snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedEntry {
    pub title_id: String,
    pub name: String,
    pub kit_version: String,
    pub tier: String,
    pub tier_level: u8,
    pub engine_baseline: u32,
    pub core_api: u32,
    pub sha256: String,
    pub download_url: String,
    pub min_app_version: Option<String>,
    pub size: u64,
    pub notes: Option<String>,
    pub installed: bool,
    pub installed_version: Option<String>,
    pub has_update: bool,
    pub compatible: bool,
    pub impact: UpdateImpact,
    pub action: FeedActionKind,
    pub reason: Option<String>,
    /// Every version the feed has, newest first. The entry itself is the newest this packer can build with.
    pub versions: Vec<KitVersion>,
    /// What the versions changed, newest first.
    pub changes: Vec<KitChanges>,
}

/// A version of a kit kept beside the one in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptKit {
    pub version: String,
    pub sha256: String,
    pub size: u64,
    pub path: PathBuf,
}

/// One version of a kit to get.
struct Wanted {
    version: String,
    sha256: String,
    /// "": only a kept one will do.
    url: String,
    size: u64,
    notes: Option<String>,
}

impl Wanted {
    fn newest(e: &FeedEntry) -> Self {
        Self {
            version: e.kit_version.clone(),
            sha256: e.sha256.to_ascii_lowercase(),
            url: e.download_url.clone(),
            size: e.size,
            notes: e.notes.clone(),
        }
    }
    /// A version the feed lists, and whether this packer builds with it.
    fn listed(e: &FeedEntry, sha256: &str) -> Option<(Self, bool)> {
        if e.sha256.eq_ignore_ascii_case(sha256) {
            return Some((Self::newest(e), e.compatible));
        }
        let v = e
            .versions
            .iter()
            .find(|v| v.sha256.eq_ignore_ascii_case(sha256))?;
        let wanted = Self {
            version: v.kit_version.clone(),
            sha256: v.sha256.to_ascii_lowercase(),
            url: v.download_url.clone(),
            size: v.size.unwrap_or(0),
            notes: None,
        };
        Some((wanted, v.usable))
    }
    fn kept(sha256: &str) -> Self {
        Self {
            version: String::new(),
            sha256: sha256.to_ascii_lowercase(),
            url: String::new(),
            size: 0,
            notes: None,
        }
    }
}

fn needs_newer(e: &FeedEntry) -> Error {
    let why = e.reason.clone().unwrap_or_else(|| {
        e.min_app_version.as_deref().map_or_else(
            || "requires a newer Peanuts Native version".into(),
            |v| format!("requires Peanuts Native {v}"),
        )
    });
    refused(format!("The kit of {} {why}", e.name))
}

/// Verified snapshot of the `peanuts-kits` `.pnk` feed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedSnapshot {
    pub signature_verified: bool,
    pub channel: String,
    pub generated_at: String,
    pub feed_serial: u64,
    pub fetched_at_ms: u64,
    pub entries: Vec<FeedEntry>,
    pub error: Option<String>,
    pub trust_note: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct FeedState {
    #[serde(default)]
    last_serial: u64,
    #[serde(default)]
    last_generated_at: String,
    #[serde(default)]
    last_fetched_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_error: Option<String>,
}

/// Client and local store for signed `.pnk` build kits from `davdxpx/peanuts-kits`.
#[derive(Clone, Debug)]
pub struct PnkFeed {
    pub pnk_dir: PathBuf,
    pub feed_dir: PathBuf,
    pub trust_dir: PathBuf,
    pub settings: PathBuf,
    pub base: String,
    pub app_version: Option<String>,
    root_keys: Vec<u8>,
    allow_http: bool,
}

impl PnkFeed {
    /// Production client using bundled root keys, HTTPS-only fetches, and `<data dir>/pnk*` storage.
    pub fn new(app_version: &str) -> Self {
        let data = base::data_dir();
        let trimmed = app_version.trim();
        Self {
            pnk_dir: data.join("pnk"),
            feed_dir: data.join("pnk-feed"),
            trust_dir: data.join("pnk-trust"),
            settings: base::settings_file(),
            base: PNK_FEED_BASE.to_string(),
            app_version: (!trimmed.is_empty()).then(|| trimmed.to_string()),
            root_keys: ROOT_KEYS_TOML.as_bytes().to_vec(),
            allow_http: false,
        }
    }

    /// Custom client constructor (allows configuring test directories, root keys, and HTTP loopback servers).
    #[allow(clippy::too_many_arguments)]
    pub fn with(
        pnk_dir: PathBuf,
        feed_dir: PathBuf,
        trust_dir: PathBuf,
        settings: PathBuf,
        base: &str,
        app_version: Option<&str>,
        root_keys: &[u8],
        allow_http: bool,
    ) -> Self {
        let mut normalized = base.trim().to_string();
        if !normalized.is_empty() && !normalized.ends_with('/') {
            normalized.push('/');
        }
        Self {
            pnk_dir,
            feed_dir,
            trust_dir,
            settings,
            base: normalized,
            app_version: app_version
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from),
            root_keys: root_keys.to_vec(),
            allow_http,
        }
    }

    fn trust(&self) -> TrustManager {
        TrustManager::new(self.trust_dir.clone(), self.root_keys.clone())
    }

    fn state_path(&self) -> PathBuf {
        self.feed_dir.join("state.json")
    }

    fn read_state(&self) -> FeedState {
        base::read_json::<FeedState>(&self.state_path())
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    fn write_state(&self, state: &FeedState) -> io::Result<()> {
        fs::create_dir_all(&self.feed_dir)?;
        base::write_json(&self.state_path(), state, 1)
    }

    /// Current cached trust status (zero network I/O).
    pub fn trust_status(&self) -> TrustStatus {
        self.trust()
            .load_active()
            .map(|(_, s)| s)
            .unwrap_or_default()
    }

    /// When the feed was fetched last, in ms since 1970; 0 for never.
    pub fn fetched_ms(&self) -> u64 {
        self.read_state().last_fetched_ms
    }

    /// Synchronizes optional trust lists and the signed `feed.json` + `feed.json.sig`.
    /// Requires kit download consent. Leaves the cached feed untouched if verification or rollback checks fail.
    pub fn sync(&self) -> Result<FeedSnapshot, Error> {
        consent(&self.settings)?;
        require_allowed_url(&self.base, self.allow_http)?;

        let trust_mgr = self.trust();
        let mut trust_note: Option<String> = None;
        let del_bytes = match fetch_optional(
            &format!("{}delegations.toml", self.base),
            MAX_TRUST_BYTES,
            self.allow_http,
        ) {
            Ok(b) => b,
            Err(e) => {
                push_note(&mut trust_note, &format!("delegations.toml: {e}"));
                None
            }
        };
        let rev_bytes = match fetch_optional(
            &format!("{}revocations.toml", self.base),
            MAX_TRUST_BYTES,
            self.allow_http,
        ) {
            Ok(b) => b,
            Err(e) => {
                push_note(&mut trust_note, &format!("revocations.toml: {e}"));
                None
            }
        };
        if (del_bytes.is_some() || rev_bytes.is_some())
            && let Err(e) = trust_mgr.apply_remote(del_bytes.as_deref(), rev_bytes.as_deref())
        {
            push_note(&mut trust_note, &format!("trust update refused: {e}"));
        }

        let feed_bytes = fetch_required(
            &format!("{}feed.json", self.base),
            MAX_FEED_BYTES,
            self.allow_http,
        )?;
        let sig_bytes = fetch_required(
            &format!("{}feed.json.sig", self.base),
            MAX_SIG_BYTES,
            self.allow_http,
        )?;
        let sig_hex = normalize_signature_hex(&sig_bytes)?;
        let feed_json = std::str::from_utf8(&feed_bytes)
            .map_err(|e| refused(format!("feed.json is not valid UTF-8: {e}")))?;

        let (store, _) = trust_mgr.load_active()?;
        let active_keys = store.feed_pubkeys_hex(&today_utc());
        let installed = self.list_installed();
        let installed_json = encode_installed_json(&installed);

        let verified = verify_with_keys(
            feed_json,
            &sig_hex,
            &active_keys,
            &installed_json,
            self.app_version.as_deref(),
        )?;

        let prev = self.read_state();
        let serial = extract_feed_serial(feed_json);
        check_feed_rollback(&prev, serial, &verified.generated_at)?;

        let fetched_at_ms = now_ms();
        fs::create_dir_all(&self.feed_dir)?;
        write_atomic(&self.feed_dir.join("feed.json"), &feed_bytes)?;
        write_atomic(&self.feed_dir.join("feed.json.sig"), sig_hex.as_bytes())?;
        self.write_state(&FeedState {
            last_serial: prev.last_serial.max(serial),
            last_generated_at: verified.generated_at.clone(),
            last_fetched_ms: fetched_at_ms,
            last_error: trust_note.clone(),
        })?;

        let raw_impacts = parse_raw_impacts(feed_json);
        let entries = build_entries(&verified.entries, &installed, &raw_impacts);
        Ok(FeedSnapshot {
            signature_verified: true,
            channel: verified.channel,
            generated_at: verified.generated_at,
            feed_serial: serial,
            fetched_at_ms,
            entries,
            error: None,
            trust_note,
        })
    }

    /// Reads and re-verifies the cached `feed.json` snapshot without network I/O.
    /// Returns `None` if no cache exists or if the cached feed no longer verifies against active trust keys.
    pub fn cached_snapshot(&self) -> Option<FeedSnapshot> {
        let feed_path = self.feed_dir.join("feed.json");
        let sig_path = self.feed_dir.join("feed.json.sig");
        let feed_stamp = file_stamp(&feed_path)?;
        let sig_stamp = file_stamp(&sig_path)?;
        let trust_dir = &self.trust_dir;
        let trust_stamps = [
            file_stamp(&trust_dir.join("state.json")),
            file_stamp(&trust_dir.join("delegations.toml")),
            file_stamp(&trust_dir.join("revocations.toml")),
        ];
        let state_stamp = file_stamp(&self.feed_dir.join("state.json"));
        let installed = self.list_installed();
        let installed_stamp: Vec<(String, String, String)> = installed
            .iter()
            .map(|k| {
                (
                    k.title_id.clone(),
                    k.version.clone(),
                    k.archive_sha256.clone(),
                )
            })
            .collect();
        let day = today_utc();
        let cache_key = (self.feed_dir.clone(), self.app_version.clone());
        let stamp_key = (
            feed_stamp,
            sig_stamp,
            trust_stamps,
            state_stamp,
            day,
            installed_stamp,
        );
        if let Ok(cache) = FEED_CACHE.lock()
            && let Some((prev_stamp, snap)) = cache.get(&cache_key)
            && *prev_stamp == stamp_key
        {
            return Some(snap.clone());
        }

        let feed_bytes = fs::read(&feed_path).ok()?;
        let sig_bytes = fs::read(&sig_path).ok()?;
        if feed_bytes.is_empty() || feed_bytes.len() as u64 > MAX_FEED_BYTES {
            return None;
        }
        let sig_hex = normalize_signature_hex(&sig_bytes).ok()?;
        let feed_json = std::str::from_utf8(&feed_bytes).ok()?;
        let (store, _) = self.trust().load_active().ok()?;
        let active_keys = store.feed_pubkeys_hex(&stamp_key.4);
        let installed_json = encode_installed_json(&installed);

        let verified = verify_with_keys(
            feed_json,
            &sig_hex,
            &active_keys,
            &installed_json,
            self.app_version.as_deref(),
        )
        .ok()?;
        let state = self.read_state();
        let (serial, raw_impacts) = parse_feed_meta(feed_json);
        let entries = build_entries(&verified.entries, &installed, &raw_impacts);
        let snap = FeedSnapshot {
            signature_verified: true,
            channel: verified.channel,
            generated_at: verified.generated_at,
            feed_serial: serial.max(state.last_serial),
            fetched_at_ms: state.last_fetched_ms,
            entries,
            error: None,
            trust_note: state.last_error,
        };
        if let Ok(mut cache) = FEED_CACHE.lock() {
            cache.insert(cache_key, (stamp_key, snap.clone()));
        }
        Some(snap)
    }

    /// Lists all valid installed `.pnk` kits under `self.pnk_dir`, sorted by `title_id`.
    pub fn list_installed(&self) -> Vec<InstalledPnk> {
        let mut out = Vec::new();
        let Ok(dirs) = fs::read_dir(&self.pnk_dir) else {
            return out;
        };
        for entry in dirs.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if !path.join(KIT_FILE).is_file() {
                continue;
            }
            if let Some(Ok(meta)) = base::read_json::<InstalledPnk>(&path.join(INSTALLED_META)) {
                out.push(meta);
            }
        }
        out.sort_by(|a, b| a.title_id.cmp(&b.title_id));
        out
    }

    /// Returns the installed `.pnk` kit for `title_id`, if present and intact.
    pub fn installed(&self, title_id: &str) -> Option<InstalledPnk> {
        let id = canonical_kit_id(title_id).ok()?;
        let dir = self.pnk_dir.join(&id);
        if !dir.join(KIT_FILE).is_file() {
            return None;
        }
        base::read_json::<InstalledPnk>(&dir.join(INSTALLED_META)).and_then(Result::ok)
    }

    /// Path to `<pnk_dir>/<TITLE_ID>/kit.pnk`.
    pub fn kit_path(&self, title_id: &str) -> PathBuf {
        let id = canonical_kit_id(title_id).unwrap_or_else(|_| title_id.to_uppercase());
        self.pnk_dir.join(id).join(KIT_FILE)
    }

    /// What the app calls this kit once a device has it (`PnkStore.identity`): its id, version and the SHA-256 over its unpacked files,
    /// the compiled profile among them. Unpacked here by the same library call as there.
    pub fn identity(&self, title_id: &str) -> Result<String, Error> {
        let id = canonical_kit_id(title_id)?;
        let kit_path = self.kit_path(&id);
        let stamp = file_stamp(&kit_path);
        if let Some(st) = stamp
            && let Ok(cache) = IDENTITY_CACHE.lock()
            && let Some((prev, value)) = cache.get(&kit_path)
            && *prev == st
        {
            return Ok(value.clone());
        }
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("pnb-kit-{id}-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let named =
            pnk::install_kit_file(&kit_path, &dir, &pnk_format::TrustPolicy::default(), true)
                .map_err(|e| refused(format!("kit for {id} cannot be unpacked: {e}")))
                .and_then(|kit| {
                    Ok(format!(
                        "{} {} {}",
                        kit.id,
                        kit.version,
                        folder_digest(&dir)?
                    ))
                });
        let _ = fs::remove_dir_all(&dir);
        if let (Ok(value), Some(st)) = (&named, stamp)
            && let Ok(mut cache) = IDENTITY_CACHE.lock()
        {
            cache.insert(kit_path, (st, value.clone()));
        }
        named
    }

    /// Ensures the `.pnk` kit for `title_id` is installed: returns the local kit when its SHA-256 already
    /// matches the feed entry; otherwise downloads, verifies SHA-256 + Ed25519 signature + tier, and installs atomically.
    /// A kit on this PC (downloaded or imported) is used when no other can be had: offline, downloads not allowed, not in the feed.
    pub fn get(
        &self,
        title_id: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<InstalledPnk, Error> {
        let id = canonical_kit_id(title_id)?;
        let here = self.installed(&id);
        let snapshot = match self.cached_snapshot().map_or_else(|| self.sync(), Ok) {
            Ok(s) => s,
            Err(e) => return here.ok_or(e),
        };
        let Some(entry) = snapshot
            .entries
            .iter()
            .find(|e| e.title_id.eq_ignore_ascii_case(&id))
        else {
            return here.ok_or_else(|| refused(format!("no build kit is published for {id}")));
        };
        if !entry.compatible {
            return here.ok_or_else(|| needs_newer(entry));
        }
        if let Some(here) = &here
            && (here.archive_sha256.eq_ignore_ascii_case(&entry.sha256) || self.held(&id))
        {
            return Ok(here.clone());
        }
        match self.fetch(&id, &Wanted::newest(entry), progress) {
            Err(Error::Network(_) | Error::NotAllowed) if here.is_some() => Ok(here.unwrap()),
            got => got,
        }
    }

    /// Update: the newest version this packer builds with, also over a version the user went back to or a kit from a file.
    pub fn update(
        &self,
        title_id: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<InstalledPnk, Error> {
        let id = canonical_kit_id(title_id)?;
        let entry = self.entry(&id)?;
        if !entry.compatible {
            return Err(needs_newer(&entry));
        }
        let got = match self.installed(&id) {
            Some(k) if k.archive_sha256.eq_ignore_ascii_case(&entry.sha256) => k,
            _ => self.fetch(&id, &Wanted::newest(&entry), progress)?,
        };
        self.hold(&id, None)?;
        Ok(got)
    }

    /// Uses the version of the kit with this SHA-256: one the feed lists, or one kept on this PC. Builds stay on it until
    /// [`PnkFeed::update`], unless it is the newest they take anyway.
    pub fn switch_to(
        &self,
        title_id: &str,
        sha256: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<InstalledPnk, Error> {
        let id = canonical_kit_id(title_id)?;
        let entry = self.entry(&id).ok();
        let listed = entry.as_ref().and_then(|e| Wanted::listed(e, sha256));
        let wanted = match listed {
            Some((v, true)) => v,
            Some((_, false)) => return Err(needs_newer(entry.as_ref().expect("listed"))),
            None => Wanted::kept(sha256),
        };
        let got = match self.installed(&id) {
            Some(k) if k.archive_sha256.eq_ignore_ascii_case(sha256) => k,
            _ => self.fetch(&id, &wanted, progress)?,
        };
        let newest = entry.is_some_and(|e| e.compatible && e.sha256.eq_ignore_ascii_case(sha256));
        self.hold(&id, (!newest).then_some(sha256))?;
        Ok(got)
    }

    /// Gets a version that waits for a newer Peanuts Native now; a build takes it, without a download, once its packer is there.
    pub fn get_for_later(
        &self,
        title_id: &str,
        sha256: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<(), Error> {
        let id = canonical_kit_id(title_id)?;
        let entry = self.entry(&id)?;
        let (wanted, _) = Wanted::listed(&entry, sha256)
            .ok_or_else(|| refused(format!("no such version of the kit of {}", entry.name)))?;
        if self.kept(&id).iter().any(|k| k.sha256 == wanted.sha256) {
            return Ok(());
        }
        let bytes = self.download(&id, &wanted, progress)?;
        self.keep(&id, &wanted.version, &wanted.sha256, &bytes)?;
        Ok(())
    }

    /// Whether the user picked the kit on this PC over the newest one.
    /// Reads `holds.json` once so callers checking many games do not re-read it in a loop.
    pub fn all_holds(&self) -> BTreeMap<String, String> {
        self.holds()
    }

    pub fn held(&self, title_id: &str) -> bool {
        let Ok(id) = canonical_kit_id(title_id) else {
            return false;
        };
        let holds = self.holds();
        self.installed(&id).is_some_and(|k| {
            holds
                .get(&id)
                .is_some_and(|sha| k.archive_sha256.eq_ignore_ascii_case(sha))
        })
    }

    /// The versions kept beside the one in use, newest file first.
    pub fn kept(&self, title_id: &str) -> Vec<KeptKit> {
        let Ok(id) = canonical_kit_id(title_id) else {
            return Vec::new();
        };
        let mut found: Vec<(std::time::SystemTime, KeptKit)> =
            fs::read_dir(self.pnk_dir.join(KEPT_DIR).join(id))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    let (version, sha256) = name.strip_suffix(".pnk")?.rsplit_once('_')?;
                    let meta = e.metadata().ok()?;
                    let kit = KeptKit {
                        version: version.to_string(),
                        sha256: sha256.to_string(),
                        size: meta.len(),
                        path: e.path(),
                    };
                    Some((meta.modified().ok()?, kit))
                })
                .collect();
        found.sort_by_key(|k| std::cmp::Reverse(k.0));
        found.into_iter().map(|(_, k)| k).collect()
    }

    /// {title ID: (version, SHA-256)} of the kit a build takes now: the one picked, else the newest that fits, else the one here.
    pub fn next_kits(&self, snapshot: Option<&FeedSnapshot>) -> HashMap<String, (String, String)> {
        let holds = self.holds();
        let mut out: HashMap<String, (String, String)> = snapshot
            .iter()
            .flat_map(|s| &s.entries)
            .filter(|e| e.compatible)
            .map(|e| {
                (
                    e.title_id.clone(),
                    (e.kit_version.clone(), e.sha256.clone()),
                )
            })
            .collect();
        for k in self.list_installed() {
            let held = holds
                .get(&k.title_id)
                .is_some_and(|sha| k.archive_sha256.eq_ignore_ascii_case(sha));
            if held || !out.contains_key(&k.title_id) {
                out.insert(k.title_id, (k.version, k.archive_sha256));
            }
        }
        out
    }

    fn holds(&self) -> BTreeMap<String, String> {
        base::read_json(&self.pnk_dir.join(HOLDS))
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    fn hold(&self, id: &str, sha256: Option<&str>) -> io::Result<()> {
        let mut holds = self.holds();
        let before = holds.clone();
        match sha256 {
            Some(sha) => holds.insert(id.to_string(), sha.to_ascii_lowercase()),
            None => holds.remove(id),
        };
        if holds == before {
            return Ok(());
        }
        fs::create_dir_all(&self.pnk_dir)?;
        base::write_json(&self.pnk_dir.join(HOLDS), &holds, 1)
    }

    /// The feed's entry as last fetched, without asking the network.
    fn entry_here(&self, id: &str) -> Option<FeedEntry> {
        self.cached_snapshot()?
            .entries
            .into_iter()
            .find(|e| e.title_id.eq_ignore_ascii_case(id))
    }

    fn entry(&self, id: &str) -> Result<FeedEntry, Error> {
        self.cached_snapshot()
            .map_or_else(|| self.sync(), Ok)?
            .entries
            .into_iter()
            .find(|e| e.title_id.eq_ignore_ascii_case(id))
            .ok_or_else(|| refused(format!("no build kit is published for {id}")))
    }

    /// Installs a version, from the kits kept on this PC or downloaded.
    fn fetch(
        &self,
        id: &str,
        wanted: &Wanted,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<InstalledPnk, Error> {
        // a build and the Games page can want the same kit at once: lock per title ID so unrelated kits fetch concurrently
        type LockMap = std::sync::Mutex<
            std::collections::HashMap<String, std::sync::Arc<std::sync::Mutex<()>>>,
        >;
        static LOCKS: std::sync::LazyLock<LockMap> = std::sync::LazyLock::new(Default::default);
        let gate = {
            let mut map = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
            map.entry(id.to_ascii_uppercase())
                .or_insert_with(|| std::sync::Arc::new(std::sync::Mutex::new(())))
                .clone()
        };
        let _one = gate.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = self
            .installed(id)
            .filter(|k| k.archive_sha256 == wanted.sha256)
        {
            return Ok(k);
        }
        let kept = self
            .kept(id)
            .into_iter()
            .find(|k| k.sha256 == wanted.sha256)
            .and_then(|k| fs::read(k.path).ok())
            .filter(|b| sha256_bytes_hex(b) == wanted.sha256);
        let bytes = match kept {
            Some(b) => b,
            None => self.download(id, wanted, progress)?,
        };
        self.install_verified_bytes(&bytes, Some(&wanted.sha256), Some(id), wanted.notes.clone())
    }

    fn download(
        &self,
        id: &str,
        wanted: &Wanted,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Vec<u8>, Error> {
        if wanted.url.is_empty() {
            return Err(refused(format!(
                "this version of the kit of {id} is no longer on this PC"
            )));
        }
        consent(&self.settings)?;
        require_allowed_url(&wanted.url, self.allow_http)?;
        if wanted.size > MAX_KIT {
            return Err(refused(format!(
                "the kit of {id} is larger than {} MB",
                MAX_KIT >> 20
            )));
        }
        fs::create_dir_all(&self.pnk_dir)?;
        let part = part_of(&self.pnk_dir.join(format!("{id}.download.pnk")));
        let got = download_bytes_checked(
            &wanted.url,
            &part,
            wanted.size,
            &wanted.sha256,
            self.allow_http,
            progress,
        );
        let _ = fs::remove_file(&part);
        got
    }

    /// Keeps a kit beside the one in use, and the last few of them.
    fn keep(&self, id: &str, version: &str, sha256: &str, bytes: &[u8]) -> io::Result<()> {
        let dir = self.pnk_dir.join(KEPT_DIR).join(id);
        fs::create_dir_all(&dir)?;
        // the version comes from a signed kit, but it names a file here
        let version: String = version
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+'))
            .collect();
        write_atomic(
            &dir.join(format!("{version}_{}.pnk", sha256.to_ascii_lowercase())),
            bytes,
        )?;
        for old in self.kept(id).into_iter().skip(KEPT_MAX) {
            let _ = fs::remove_file(old.path);
        }
        Ok(())
    }

    /// Imports a local `.pnk` file offline (no network, no download consent required).
    /// Requires a valid container, zero `.py` files, and a verified Tier 0 or Tier 1 signature.
    pub fn import(&self, file: &Path) -> Result<InstalledPnk, Error> {
        let meta = fs::metadata(file)?;
        if !meta.is_file() {
            return Err(refused("picked path is not a regular file"));
        }
        if meta.len() > MAX_KIT {
            return Err(refused(format!(
                "kit file is larger than {} MB",
                MAX_KIT >> 20
            )));
        }
        let bytes = fs::read(file)?;
        let got = self.install_verified_bytes(&bytes, None, None, None)?;
        // a build keeps to the kit the user brought until they switch to the published one
        let published = self
            .entry_here(&got.title_id)
            .is_some_and(|e| e.compatible && e.sha256.eq_ignore_ascii_case(&got.archive_sha256));
        self.hold(
            &got.title_id,
            (!published).then_some(got.archive_sha256.as_str()),
        )?;
        Ok(got)
    }

    /// Removes the installed `.pnk` kit for `title_id` from this PC.
    pub fn remove(&self, title_id: &str) -> Result<bool, Error> {
        let id = canonical_kit_id(title_id)?;
        let dir = self.pnk_dir.join(&id);
        if !dir.exists() {
            return Ok(false);
        }
        fs::remove_dir_all(&dir)?;
        let _ = fs::remove_dir_all(self.pnk_dir.join(KEPT_DIR).join(&id));
        self.hold(&id, None)?;
        Ok(true)
    }

    /// Materializes an installed `.pnk` kit into `<repo>/games/<TITLE_ID>/` (or `dm/games/<TITLE_ID>/`)
    /// matching `PnkStore.java::placeForPack`. Preserves `<TITLE_ID>.pnk-base` so upstream `.py` files
    /// stay untouched and files dropped in newer kit versions are removed cleanly.
    pub fn place_for_pack(
        &self,
        title_id: &str,
        repo: &Path,
        build_selector: Option<&str>,
    ) -> Result<(), Error> {
        let id = canonical_kit_id(title_id)?;
        let kit_path = self.pnk_dir.join(&id).join(KIT_FILE);
        if !kit_path.is_file() {
            return Err(refused(format!("no installed .pnk kit for {id}")));
        }
        let file = File::open(&kit_path)?;
        let mut zip = zip::ZipArchive::new(file)
            .map_err(|e| refused(format!("installed kit for {id} is not a valid zip: {e}")))?;

        let mut total_unpacked = 0u64;
        let mut has_game_tsv = false;
        let mut kit_toml_bytes: Option<Vec<u8>> = None;
        let mut game_tsv_bytes: Option<Vec<u8>> = None;
        let mut shader_root_dirs: Vec<String> = Vec::new();

        for i in 0..zip.len() {
            let f = zip
                .by_index(i)
                .map_err(|e| refused(format!("kit entry error for {id}: {e}")))?;
            let n = f
                .name()
                .map_err(|e| refused(format!("kit entry name error for {id}: {e}")))?
                .into_owned();
            if f.enclosed_name().is_none() || n.contains('\\') {
                return Err(refused(format!("kit for {id} holds unsafe path {n}")));
            }
            if n.to_ascii_lowercase().ends_with(".py") {
                return Err(refused(format!(
                    "kit for {id} holds code ({n}), which no kit may bring"
                )));
            }
            if n == "game.tsv" || (n.ends_with("/game.tsv") && n != "profile/game.tsv") {
                return Err(refused(format!(
                    "kit for {id} holds game.tsv outside profile/ ({n})"
                )));
            }
            if n == "patches.tsv" || (n.ends_with("/patches.tsv") && n != "profile/patches.tsv") {
                return Err(refused(format!(
                    "kit for {id} holds patches.tsv outside profile/ ({n})"
                )));
            }
            if f.is_dir() {
                continue;
            }
            total_unpacked = total_unpacked.saturating_add(f.size());
            if total_unpacked > MAX_UNPACKED {
                return Err(refused(format!(
                    "kit for {id} unpacks to more than {} MB",
                    MAX_UNPACKED >> 20
                )));
            }
            if n == "kit.toml" {
                let mut b = Vec::new();
                f.take(1 << 20).read_to_end(&mut b)?;
                kit_toml_bytes = Some(b);
            } else if n == "profile/game.tsv" {
                has_game_tsv = true;
                let mut b = Vec::new();
                f.take(1 << 20).read_to_end(&mut b)?;
                game_tsv_bytes = Some(b);
            } else if let Some(rest) = n.strip_prefix("shaders/")
                && let Some((dir, _)) = rest.split_once('/')
                && !dir.is_empty()
                && !shader_root_dirs.iter().any(|d| d == dir)
            {
                shader_root_dirs.push(dir.to_string());
            }
        }

        if !has_game_tsv {
            return Err(refused(format!("kit for {id} has no profile/game.tsv")));
        }

        let manifest = kit_toml_bytes
            .as_deref()
            .and_then(|b| parse_kit_manifest(b).ok());
        let game_tsv_text = game_tsv_bytes
            .as_deref()
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let shader_dirs = resolve_shader_dirs(
            manifest.as_ref().map(|m| &m.builds),
            &game_tsv_text,
            &shader_root_dirs,
            build_selector,
        )?;

        let games_root = base::upstream_games(repo);
        fs::create_dir_all(&games_root)?;
        let dest = games_root.join(&id);
        let base_dir = games_root.join(format!("{id}{BASE_SUFFIX}"));
        let tmp = games_root.join(format!("{id}.pnk.tmp"));
        let backup = games_root.join(format!("{id}.pnk.bak"));

        let _ = fs::remove_dir_all(&tmp);
        if backup.is_dir() && !dest.exists() {
            fs::rename(&backup, &dest)?;
        }
        let _ = fs::remove_dir_all(&backup);

        // Preserve original folder as <ID>.pnk-base once before first overlay.
        if !base_dir.is_dir() {
            let base_tmp = games_root.join(format!("{id}{BASE_SUFFIX}.tmp"));
            let _ = fs::remove_dir_all(&base_tmp);
            fs::create_dir_all(&base_tmp)?;
            if dest.is_dir() {
                copy_dir_all(&dest, &base_tmp)?;
            }
            if let Err(e) = fs::rename(&base_tmp, &base_dir) {
                let _ = fs::remove_dir_all(&base_tmp);
                return Err(e.into());
            }
        }

        let stage_res = (|| -> Result<(), Error> {
            fs::create_dir_all(&tmp)?;
            if base_dir.is_dir() {
                copy_dir_all(&base_dir, &tmp)?;
            }
            // Deterministic layer order: shaders (base then delta), seeds, profile last.
            let mut file = File::open(&kit_path)?;
            let mut archive = zip::ZipArchive::new(&mut file)
                .map_err(|e| refused(format!("kit zip error for {id}: {e}")))?;

            let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
            for i in 0..archive.len() {
                let mut f = archive
                    .by_index(i)
                    .map_err(|e| refused(format!("kit entry error for {id}: {e}")))?;
                if f.is_dir() {
                    continue;
                }
                let name = f
                    .name()
                    .map_err(|e| refused(format!("kit entry name error for {id}: {e}")))?
                    .into_owned();
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                entries.push((name, buf));
            }

            // Shaders in resolved layer order
            for shader_dir in &shader_dirs {
                let prefix = format!("shaders/{shader_dir}/");
                if let Some(map) = join_shader_map(&entries, &prefix)? {
                    write_file(&tmp.join("shader_map.tsv"), &map)?;
                }
                for (name, buf) in &entries {
                    if let Some(rel) = name.strip_prefix(&prefix)
                        && !rel.contains('/')
                        && SHADER_TABLES.contains(&rel)
                    {
                        write_file(&tmp.join(rel), buf)?;
                    }
                }
            }

            // Seeds
            for (name, buf) in &entries {
                if let Some(rel) = name.strip_prefix("seeds/")
                    && !rel.contains('/')
                    && SEEDS.contains(&rel)
                {
                    write_file(&tmp.join(rel), buf)?;
                }
            }

            // Profile (exclude .toml, .py, .bin)
            for (name, buf) in &entries {
                if let Some(rel) = name.strip_prefix("profile/") {
                    let lower = rel.to_ascii_lowercase();
                    if rel.is_empty()
                        || lower.ends_with(".toml")
                        || lower.ends_with(".py")
                        || lower.ends_with(".bin")
                    {
                        continue;
                    }
                    write_file(&tmp.join(rel), buf)?;
                }
            }
            Ok(())
        })();

        if let Err(e) = stage_res {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }

        if dest.exists() {
            fs::rename(&dest, &backup)?;
        }
        if let Err(e) = fs::rename(&tmp, &dest) {
            if backup.exists() && !dest.exists() {
                let _ = fs::rename(&backup, &dest);
            }
            let _ = fs::remove_dir_all(&tmp);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&backup);
        Ok(())
    }

    fn install_verified_bytes(
        &self,
        bytes: &[u8],
        expected_sha256: Option<&str>,
        expected_title_id: Option<&str>,
        notes: Option<String>,
    ) -> Result<InstalledPnk, Error> {
        if bytes.len() as u64 > MAX_KIT {
            return Err(refused(format!(
                "kit archive exceeds {} MB limit",
                MAX_KIT >> 20
            )));
        }
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(refused("kit archive exceeds .pnk maximum size"));
        }
        let actual_sha = sha256_bytes_hex(bytes);
        if let Some(want) = expected_sha256
            && !actual_sha.eq_ignore_ascii_case(want)
        {
            return Err(refused(format!(
                "kit SHA-256 mismatch (got {actual_sha}, wanted {want})"
            )));
        }

        reject_python_in_zip(bytes)?;
        let container =
            open_container(bytes).map_err(|e| refused(format!("invalid .pnk container: {e}")))?;
        let manifest = parse_kit_manifest(container.kit_toml())
            .map_err(|e| refused(format!("invalid kit.toml: {e}")))?;
        let (store, _) = self.trust().load_active()?;
        let policy = store.policy_for_kit_bytes(bytes, &today_utc());
        let probe = probe_kit_bytes(
            bytes,
            &policy,
            Some(BaselineWindow::new(EPOCH_FLOOR, EPOCH_CURRENT)),
        )
        .map_err(|e| refused(format!("kit verification failed: {e}")))?;

        if probe.signature_state != "verified" {
            return Err(refused(format!(
                "kit signature is {} (must be verified)",
                probe.signature_state
            )));
        }
        if probe.tier_level > 1 {
            return Err(refused(format!(
                "kit trust tier {} is not allowed",
                probe.tier
            )));
        }

        let title_id = canonical_kit_id(&probe.title_id)?;
        if let Some(want_id) = expected_title_id
            && !title_id.eq_ignore_ascii_case(want_id)
        {
            return Err(refused(format!(
                "kit title ID {title_id} does not match expected {want_id}"
            )));
        }

        let builds = container
            .get("profile/game.tsv")
            .map(|b| parse_game_tsv_builds(&String::from_utf8_lossy(b)))
            .unwrap_or_default();

        let installed = InstalledPnk {
            title_id: title_id.clone(),
            id: probe.id,
            name: probe.name,
            version: probe.version,
            tier: probe.tier,
            tier_level: probe.tier_level,
            engine_baseline: probe.engine_baseline,
            core_api: manifest.abi.core_api,
            archive_sha256: actual_sha,
            size: bytes.len() as u64,
            installed_at_ms: now_ms(),
            builds,
            notes,
        };

        // the one in use so far stays on the PC, to go back to
        if let Some(old) = self.installed(&title_id)
            && old.archive_sha256 != installed.archive_sha256
        {
            let before = fs::read(self.kit_path(&title_id))?;
            self.keep(&title_id, &old.version, &old.archive_sha256, &before)?;
        }

        let dest = self.pnk_dir.join(&title_id);
        let staging = self
            .pnk_dir
            .join(format!("{title_id}.install.{}", std::process::id()));
        let backup = self
            .pnk_dir
            .join(format!("{title_id}.bak.{}", std::process::id()));
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&backup);
        fs::create_dir_all(&staging)?;

        let write_res = (|| -> io::Result<()> {
            fs::write(staging.join(KIT_FILE), bytes)?;
            base::write_json(&staging.join(INSTALLED_META), &installed, 1)?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_dir_all(&staging);
            return Err(e.into());
        }

        if dest.exists() {
            fs::rename(&dest, &backup)?;
        }
        if let Err(e) = fs::rename(&staging, &dest) {
            if backup.exists() && !dest.exists() {
                let _ = fs::rename(&backup, &dest);
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(e.into());
        }
        let _ = fs::remove_dir_all(&backup);
        Ok(installed)
    }
}

/// A shader map a kit brings in parts (`shader_map.part<i>-of-<n>.tsv`), joined in order, as `PnkStore.joinShaderMap`; None
/// when it has none.
fn join_shader_map(entries: &[(String, Vec<u8>)], prefix: &str) -> Result<Option<Vec<u8>>, Error> {
    let find = |name: &str| {
        entries
            .iter()
            .find(|(n, _)| n.strip_prefix(prefix) == Some(name))
    };
    let parts = entries
        .iter()
        .filter_map(|(n, _)| n.strip_prefix(prefix))
        .filter(|n| n.starts_with("shader_map.part") && n.ends_with(".tsv"))
        .count();
    if parts == 0 {
        return Ok(None);
    }
    if find("shader_map.tsv").is_some() {
        return Err(refused(format!(
            "{prefix} holds both shader_map.tsv and its parts"
        )));
    }
    let mut map = Vec::new();
    for i in 1..=parts {
        let name = format!("shader_map.part{i}-of-{parts}.tsv");
        match find(&name) {
            Some((_, part)) if !part.is_empty() => map.extend_from_slice(part),
            _ => return Err(refused(format!("{prefix}{name} is missing or empty"))),
        }
    }
    Ok(Some(map))
}

/// Validates a kit ID: 16 hex digits (returned uppercase) or `"fixes"`.
pub fn canonical_kit_id(raw: &str) -> Result<String, Error> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case(FIXES_KIT_ID) {
        return Ok(FIXES_KIT_ID.to_string());
    }
    if trimmed.len() == 16 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(trimmed.to_ascii_uppercase());
    }
    Err(refused(format!(
        "invalid kit ID {raw:?}: expected 16 hex digits or \"{FIXES_KIT_ID}\""
    )))
}

/// Parses `build\tv<num>\t<version>...` rows from a `game.tsv` file in order.
pub fn parse_game_tsv_builds(text: &str) -> Vec<(u64, String)> {
    let mut builds = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f.len() >= 3
            && f[0] == "build"
            && let Some(n) = f[1]
                .strip_prefix('v')
                .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            && let Ok(n) = n.parse()
        {
            let label = if f[2] != "?" { f[2] } else { f[1] }.to_string();
            builds.push((n, label));
        }
    }
    builds
}

fn parse_game_tsv_package(text: &str) -> Option<String> {
    for line in text.lines() {
        let mut f = line.split('\t');
        if f.next() == Some("package")
            && let Some(v) = f.next().map(str::trim).filter(|s| !s.is_empty())
        {
            return Some(v.to_string());
        }
    }
    None
}

fn resolve_shader_dirs(
    builds: Option<&BTreeMap<String, BuildEntry>>,
    game_tsv: &str,
    available_dirs: &[String],
    selector: Option<&str>,
) -> Result<Vec<String>, Error> {
    let Some(builds) = builds.filter(|b| !b.is_empty()) else {
        if available_dirs.is_empty() {
            return Ok(Vec::new());
        }
        if available_dirs.len() == 1 {
            return Ok(available_dirs.to_vec());
        }
        if available_dirs.iter().any(|d| d == "base") {
            return Ok(vec!["base".to_string()]);
        }
        return Err(refused(format!(
            "kit has {} shader sets without [builds] in kit.toml",
            available_dirs.len()
        )));
    };

    let mode = if let Some(sel) = selector.map(str::trim).filter(|s| !s.is_empty()) {
        match_build(builds, game_tsv, sel)
            .map(|b| b.shaders.clone())
            .unwrap_or(ShaderResolutionMode::Base)
    } else if let Some(shared) = shared_shader_mode(builds) {
        shared
    } else if let Some(pkg) = parse_game_tsv_package(game_tsv) {
        match_build(builds, game_tsv, &pkg)
            .map(|b| b.shaders.clone())
            .unwrap_or(ShaderResolutionMode::Base)
    } else {
        ShaderResolutionMode::Base
    };

    let dirs = match mode {
        ShaderResolutionMode::Base => {
            if available_dirs.iter().any(|d| d == "base") {
                vec!["base".to_string()]
            } else {
                Vec::new()
            }
        }
        ShaderResolutionMode::BasePlus(delta) => vec!["base".to_string(), delta],
        ShaderResolutionMode::Standalone(dir) => vec![dir],
        _ => return Err(refused("the kit's shaders need a newer builder")),
    };
    Ok(dirs)
}

fn shared_shader_mode(builds: &BTreeMap<String, BuildEntry>) -> Option<ShaderResolutionMode> {
    let mut iter = builds.values();
    let first = iter.next()?.shaders.clone();
    if iter.all(|b| b.shaders == first) {
        Some(first)
    } else {
        None
    }
}

fn match_build<'a>(
    builds: &'a BTreeMap<String, BuildEntry>,
    game_tsv: &str,
    selector: &str,
) -> Option<&'a BuildEntry> {
    if let Some(exact) = builds.get(selector) {
        return Some(exact);
    }
    let num_sel = selector
        .strip_prefix('v')
        .or_else(|| selector.strip_prefix('V'))
        .unwrap_or(selector);
    if !num_sel.is_empty() && num_sel.bytes().all(|b| b.is_ascii_digit()) {
        let want_v = format!("v{num_sel}");
        for line in game_tsv.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 3 && f[0] == "build" && f[1] == want_v {
                if let Some(found) = builds.get(f[2]) {
                    return Some(found);
                }
                for col in &f[3..] {
                    if let Some(main_id) = col.strip_prefix("main=")
                        && let Some(found) = match_by_main_id(builds, main_id)
                    {
                        return Some(found);
                    }
                }
            }
        }
    }
    match_by_main_id(builds, selector)
}

fn match_by_main_id<'a>(
    builds: &'a BTreeMap<String, BuildEntry>,
    raw_id: &str,
) -> Option<&'a BuildEntry> {
    let norm = raw_id.trim();
    if norm.len() < 16 || !norm.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = norm.to_ascii_lowercase();
    builds.values().find(|b| {
        let m = b.main.to_ascii_lowercase();
        m == lower || (lower.len() >= 16 && m.starts_with(&lower))
    })
}

fn reject_python_in_zip(bytes: &[u8]) -> Result<(), Error> {
    let mut zip = zip::ZipArchive::new(io::Cursor::new(bytes))
        .map_err(|e| refused(format!("kit is not a valid zip: {e}")))?;
    for i in 0..zip.len() {
        let f = zip
            .by_index(i)
            .map_err(|e| refused(format!("kit entry error: {e}")))?;
        let name = f
            .name()
            .map_err(|e| refused(format!("kit entry name error: {e}")))?;
        if name.to_ascii_lowercase().ends_with(".py") {
            return Err(refused(format!(
                "kit holds code ({name}), which no kit may bring"
            )));
        }
    }
    Ok(())
}

fn copy_dir_all(src: &Path, dst: &Path) -> io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let out = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_all(&entry.path(), &out)?;
        } else {
            fs::copy(entry.path(), out)?;
        }
    }
    Ok(())
}

fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)
}

fn push_note(slot: &mut Option<String>, note: &str) {
    match slot {
        Some(existing) => {
            existing.push_str("; ");
            existing.push_str(note);
        }
        None => *slot = Some(note.to_string()),
    }
}

fn verify_with_keys(
    feed_json: &str,
    sig_hex: &str,
    keys: &[String],
    installed_json: &str,
    app_version: Option<&str>,
) -> Result<pnk::feed::FeedVerificationResult, Error> {
    if keys.is_empty() {
        return Err(refused("no trusted feed signing keys are loaded"));
    }
    let mut last_err = "feed signature did not verify against any active trusted key".to_string();
    for key in keys {
        // no `features`: a kit's min_app_version is the release its needs came with, and the packer is a release of that number,
        // so a newer packer takes newer kits without a new builder
        let mut app = AppSupport::default();
        app.epoch_floor = EPOCH_FLOOR;
        app.epoch_current = EPOCH_CURRENT;
        app.version = app_version;
        let res = verify_and_evaluate_feed(feed_json, sig_hex, key, installed_json, &app);
        if res.ok && res.signature_verified {
            return Ok(res);
        }
        if let Some(err) = res.error {
            last_err = err;
        }
    }
    Err(refused(last_err))
}

fn encode_installed_json(installed: &[InstalledPnk]) -> String {
    let states: Vec<InstalledKitState> = installed
        .iter()
        .map(|k| {
            let title_id = if k.title_id.eq_ignore_ascii_case(FIXES_KIT_ID) {
                FIXES_KIT_ID.to_string()
            } else {
                k.title_id.to_ascii_lowercase()
            };
            let sha256 = k.archive_sha256.to_ascii_lowercase();
            InstalledKitState::new(title_id, k.version.clone(), sha256, k.engine_baseline)
        })
        .collect();
    serde_json::to_string(&states).unwrap_or_else(|_| "[]".to_string())
}

type FileStamp = (u64, u128);
type FeedCacheKey = (PathBuf, Option<String>);
type FeedStampKey = (
    FileStamp,
    FileStamp,
    [Option<FileStamp>; 3],
    Option<FileStamp>,
    String,
    Vec<(String, String, String)>,
);

static FEED_CACHE: std::sync::LazyLock<
    std::sync::Mutex<HashMap<FeedCacheKey, (FeedStampKey, FeedSnapshot)>>,
> = std::sync::LazyLock::new(Default::default);
static IDENTITY_CACHE: std::sync::LazyLock<
    std::sync::Mutex<HashMap<PathBuf, (FileStamp, String)>>,
> = std::sync::LazyLock::new(Default::default);

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    Some((meta.len(), mtime))
}

fn parse_feed_meta(feed_json: &str) -> (u64, HashMap<String, String>) {
    let Ok(v) = serde_json::from_str::<Value>(feed_json) else {
        return (0, HashMap::new());
    };
    let mut serial = 0u64;
    for key in ["serial", "feed_serial"] {
        if let Some(s) = v.get(key).and_then(Value::as_u64) {
            serial = s;
            break;
        }
    }
    if serial == 0 {
        serial = v.get("version").and_then(Value::as_u64).unwrap_or(0);
    }
    let mut impacts = HashMap::new();
    if let Some(arr) = v.get("kits").and_then(Value::as_array) {
        for item in arr {
            let Some(tid) = item.get("title_id").and_then(Value::as_str) else {
                continue;
            };
            if let Some(imp) = item.get("impact").and_then(Value::as_str) {
                let key = if tid.eq_ignore_ascii_case(FIXES_KIT_ID) {
                    FIXES_KIT_ID.to_string()
                } else {
                    tid.to_ascii_uppercase()
                };
                impacts.insert(key, imp.to_string());
            }
        }
    }
    (serial, impacts)
}

fn parse_raw_impacts(feed_json: &str) -> HashMap<String, String> {
    parse_feed_meta(feed_json).1
}

fn build_entries(
    actions: &[pnk::feed::FeedAction],
    installed: &[InstalledPnk],
    raw_impacts: &HashMap<String, String>,
) -> Vec<FeedEntry> {
    let inst_map: HashMap<String, &InstalledPnk> = installed
        .iter()
        .map(|k| {
            let key = if k.title_id.eq_ignore_ascii_case(FIXES_KIT_ID) {
                FIXES_KIT_ID.to_string()
            } else {
                k.title_id.to_ascii_uppercase()
            };
            (key, k)
        })
        .collect();

    actions
        .iter()
        .map(|a| {
            let key = if a.title_id.eq_ignore_ascii_case(FIXES_KIT_ID) {
                FIXES_KIT_ID.to_string()
            } else {
                a.title_id.to_ascii_uppercase()
            };
            let inst = inst_map.get(&key).copied();
            let is_installed = inst.is_some() || a.installed_version.is_some();
            let compatible = !matches!(
                a.action,
                FeedActionKind::IncompatibleEpoch | FeedActionKind::RequiresNewerApp
            );
            let has_update = is_installed && compatible && a.action == FeedActionKind::Update;
            let impact = resolve_impact(
                a.action,
                raw_impacts.get(&key).map(String::as_str),
                is_installed,
                compatible,
            );
            FeedEntry {
                title_id: key,
                name: a.name.clone(),
                kit_version: a.kit_version.clone(),
                tier: a.tier.clone(),
                tier_level: tier_level_of(&a.tier),
                engine_baseline: a.engine_baseline,
                core_api: a.core_api,
                sha256: a.sha256.to_ascii_lowercase(),
                download_url: a.download_url.clone(),
                min_app_version: a.min_app_version.clone(),
                size: a.size.unwrap_or(0),
                notes: a.notes.clone(),
                installed: is_installed,
                installed_version: inst
                    .map(|k| k.version.clone())
                    .or_else(|| a.installed_version.clone()),
                has_update,
                compatible,
                impact,
                action: a.action,
                reason: a.reason.clone(),
                versions: a.versions.clone(),
                changes: a.changes.clone(),
            }
        })
        .collect()
}

fn resolve_impact(
    action: FeedActionKind,
    raw_impact: Option<&str>,
    installed: bool,
    compatible: bool,
) -> UpdateImpact {
    if !compatible || action == FeedActionKind::IncompatibleEpoch {
        return UpdateImpact::NeedsNewerApp;
    }
    if matches!(
        action,
        FeedActionKind::UpToDate | FeedActionKind::DowngradeBlocked
    ) {
        return UpdateImpact::None;
    }
    if action == FeedActionKind::Install && !installed {
        return UpdateImpact::FreshInstall;
    }
    if let Some(raw) = raw_impact {
        match raw.trim().to_ascii_lowercase().as_str() {
            "meta" | "meta_only" => return UpdateImpact::MetaOnly,
            "play" | "play_only" => return UpdateImpact::PlayOnly,
            "shaders" | "rebuild_shaders" => return UpdateImpact::RebuildShaders,
            "code" | "rebuild_code" => return UpdateImpact::RebuildCode,
            "content" | "rebuild_content" => return UpdateImpact::RebuildContent,
            _ => {}
        }
    }
    if installed {
        UpdateImpact::RebuildContent
    } else {
        UpdateImpact::FreshInstall
    }
}

fn tier_level_of(tier: &str) -> u8 {
    match tier.trim().to_ascii_lowercase().as_str() {
        "official" | "tier0" => 0,
        "trusted_creator" | "trusted" | "tier1" => 1,
        _ => 2,
    }
}

/// Reads `serial` (pnk-crates 1.0) or `feed_serial` if present, otherwise falls back to `version` (matching `PnkFeedClient.java`).
fn extract_feed_serial(feed_json: &str) -> u64 {
    let Ok(v) = serde_json::from_str::<Value>(feed_json) else {
        return 0;
    };
    for key in ["serial", "feed_serial"] {
        if let Some(s) = v.get(key).and_then(Value::as_u64) {
            return s;
        }
    }
    v.get("version").and_then(Value::as_u64).unwrap_or(0)
}

fn check_feed_rollback(
    prev: &FeedState,
    incoming_serial: u64,
    incoming_generated_at: &str,
) -> Result<(), Error> {
    if incoming_serial == 0 {
        return Err(refused("feed serial must be a positive integer"));
    }
    let incoming_ts = parse_rfc3339_epoch(incoming_generated_at)
        .ok_or_else(|| refused("feed generated_at is not a valid RFC 3339 timestamp"))?;
    if incoming_serial < prev.last_serial {
        return Err(refused(format!(
            "feed serial rollback refused ({incoming_serial} < {})",
            prev.last_serial
        )));
    }
    if !prev.last_generated_at.is_empty()
        && let Some(prev_ts) = parse_rfc3339_epoch(&prev.last_generated_at)
        && incoming_ts < prev_ts
    {
        return Err(refused(format!(
            "feed timestamp rollback refused ({incoming_generated_at} < {})",
            prev.last_generated_at
        )));
    }
    Ok(())
}

/// Converts a validated RFC 3339 timestamp (`YYYY-MM-DDTHH:MM:SS[.frac](Z|±HH:MM)`) into UTC epoch seconds.
fn parse_rfc3339_epoch(raw: &str) -> Option<i64> {
    let s = raw.trim();
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: i64 = s[5..7].parse().ok()?;
    let day: i64 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let min: i64 = s[14..16].parse().ok()?;
    let sec: i64 = s[17..19].parse().ok()?;
    if !(1..=12).contains(&month) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    if !(1..=max_day).contains(&day) {
        return None;
    }
    let mut i = 19usize;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            return None;
        }
    }
    let offset_secs: i64 = if i == b.len() - 1 && matches!(b[i], b'Z' | b'z') {
        0
    } else if i + 6 == b.len() && matches!(b[i], b'+' | b'-') && b[i + 3] == b':' {
        let oh: i64 = s[i + 1..i + 3].parse().ok()?;
        let om: i64 = s[i + 4..i + 6].parse().ok()?;
        if oh > 23 || om > 59 {
            return None;
        }
        let mag = oh * 3600 + om * 60;
        if b[i] == b'+' { mag } else { -mag }
    } else {
        return None;
    };
    let days = days_from_civil(year, month, day);
    Some(days * 86_400 + hour * 3600 + min * 60 + sec - offset_secs)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Normalizes `feed.json.sig` (either 128 ASCII hex chars with optional whitespace, or 64 raw signature bytes).
pub fn normalize_signature_hex(raw: &[u8]) -> Result<String, Error> {
    if raw.is_empty() {
        return Err(refused("feed signature is empty"));
    }
    if raw.len() == 64 && !raw.iter().all(|b| b.is_ascii_hexdigit()) {
        return Ok(raw.iter().map(|b| format!("{b:02x}")).collect());
    }
    let text = std::str::from_utf8(raw)
        .map_err(|_| refused("feed signature is not valid hex or 64 raw bytes"))?
        .trim();
    if text.len() != 128 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(refused(format!(
            "invalid feed signature length ({} hex chars, expected 128)",
            text.len()
        )));
    }
    Ok(text.to_ascii_lowercase())
}

fn pnk_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("PeanutsNativeBuilder-pnk")
        .build()
        .into()
}

fn require_allowed_url(url: &str, allow_http: bool) -> Result<(), Error> {
    let trimmed = url.trim();
    let ok = trimmed.starts_with("https://") || (allow_http && trimmed.starts_with("http://"));
    if !ok || trimmed.contains(char::is_whitespace) {
        return Err(refused(format!("non-HTTPS URL refused: {url}")));
    }
    Ok(())
}

fn resolve_redirect(base: &str, loc: &str) -> Option<String> {
    let loc = loc.trim();
    if loc.starts_with("https://") || loc.starts_with("http://") {
        return Some(loc.to_string());
    }
    let (scheme, rest) = base.split_once("://")?;
    let authority = rest.split('/').next()?;
    if loc.starts_with("//") {
        return Some(format!("{scheme}:{loc}"));
    }
    if loc.starts_with('/') {
        return Some(format!("{scheme}://{authority}{loc}"));
    }
    let dir_end = base.rfind('/')?;
    Some(format!("{}/{loc}", &base[..dir_end]))
}

fn open_checked_get(
    url: &str,
    allow_http: bool,
) -> Result<ureq::http::Response<ureq::Body>, Error> {
    open_checked_get_range(url, allow_http, None)
}

fn open_checked_get_range(
    url: &str,
    allow_http: bool,
    range_from: Option<u64>,
) -> Result<ureq::http::Response<ureq::Body>, Error> {
    let agent = pnk_agent();
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        require_allowed_url(&current, allow_http)?;
        // Test-only loopback servers speak HTTP while feed.json entries must still use https://
        let connect_url = if allow_http && current.starts_with("https://127.0.0.1:") {
            format!("http://{}", &current["https://".len()..])
        } else {
            current.clone()
        };
        let mut req = agent.get(&connect_url).header("Cache-Control", "no-cache");
        if let Some(offset) = range_from {
            req = req.header("Range", &format!("bytes={offset}-"));
        }
        let resp = req
            .call()
            .map_err(|e| Error::Network(format!("{current}: {e}")))?;
        let status = resp.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let loc = resp
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| Error::Network(format!("{current}: redirect without Location")))?;
            let next = resolve_redirect(&current, loc)
                .ok_or_else(|| refused(format!("invalid redirect target: {loc}")))?;
            require_allowed_url(&next, allow_http)?;
            current = next;
            continue;
        }
        return Ok(resp);
    }
    Err(Error::Network(format!("{url}: too many redirects")))
}

fn fetch_required(url: &str, max: u64, allow_http: bool) -> Result<Vec<u8>, Error> {
    fetch_optional(url, max, allow_http)?.ok_or_else(|| Error::Network(format!("{url}: HTTP 404")))
}

fn fetch_optional(url: &str, max: u64, allow_http: bool) -> Result<Option<Vec<u8>>, Error> {
    let resp = open_checked_get(url, allow_http)?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Ok(None),
        s => return Err(Error::Network(format!("{url}: HTTP {s}"))),
    }
    let mut buf = Vec::new();
    resp.into_body()
        .into_with_config()
        .limit(u64::MAX)
        .reader()
        .take(max + 1)
        .read_to_end(&mut buf)
        .map_err(|e| Error::Network(format!("{url}: {e}")))?;
    if buf.len() as u64 > max {
        return Err(refused(format!("{url} is larger than {max} bytes")));
    }
    Ok(Some(buf))
}

fn download_bytes_checked(
    url: &str,
    part: &Path,
    expected_size: u64,
    expected_sha256: &str,
    allow_http: bool,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Vec<u8>, Error> {
    let limit = if expected_size > 0 {
        expected_size.min(MAX_KIT)
    } else {
        MAX_KIT
    };
    let mut have = if expected_size > 0 {
        fs::metadata(part).map(|m| m.len()).unwrap_or(0)
    } else {
        0
    };
    if expected_size > 0 && have > expected_size {
        have = 0;
        let _ = fs::remove_file(part);
    }
    let resp = if have > 0 && have < expected_size {
        let got = open_checked_get_range(url, allow_http, Some(have))?;
        if got.status().as_u16() != 206 {
            have = 0;
        }
        got
    } else {
        have = 0;
        open_checked_get(url, allow_http)?
    };
    let status = resp.status().as_u16();
    if status != 200 && status != 206 {
        return Err(Error::Network(format!("{url}: HTTP {status}")));
    }
    let content_len = resp
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
        .unwrap_or(0);
    let total = if expected_size > 0 {
        expected_size
    } else {
        content_len
    };
    let resumed = status == 206 && have > 0;
    let mut out = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(resumed)
        .truncate(!resumed)
        .open(part)?;
    let mut body = resp.into_body().into_with_config().limit(u64::MAX).reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut written = if resumed { have } else { 0 };
    loop {
        let n = body
            .read(&mut buf)
            .map_err(|e| Error::Network(format!("{url}: {e}")))?;
        if n == 0 {
            break;
        }
        written += n as u64;
        if written > limit {
            return Err(refused(format!(
                "{url} is larger than expected ({limit} bytes)"
            )));
        }
        out.write_all(&buf[..n])?;
        if !progress(written, if total > 0 { total.max(written) } else { 0 }) {
            return Err(Error::Network("stopped".into()));
        }
    }
    out.sync_all()?;
    drop(out);
    if expected_size > 0 && written != expected_size {
        return Err(refused(format!(
            "{url} size mismatch (got {written} bytes, wanted {expected_size})"
        )));
    }
    let data = fs::read(part)?;
    let got = sha256_bytes_hex(&data);
    if !got.eq_ignore_ascii_case(expected_sha256) {
        return Err(refused(format!(
            "{url} SHA-256 mismatch (got {got}, wanted {expected_sha256})"
        )));
    }
    Ok(data)
}

/// SHA-256 over a folder's files in path order, each as its path, NUL, its bytes (`PnkStore.contentDigest`).
fn folder_digest(dir: &Path) -> io::Result<String> {
    fn walk(top: &Path, dir: &Path, out: &mut BTreeMap<String, PathBuf>) -> io::Result<()> {
        for e in fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                walk(top, &p, out)?;
            } else if let Ok(rel) = p.strip_prefix(top) {
                out.insert(rel.to_string_lossy().replace('\\', "/"), p);
            }
        }
        Ok(())
    }
    let mut files = BTreeMap::new();
    walk(dir, dir, &mut files)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    for (rel, p) in files {
        hasher.update(rel.as_bytes());
        hasher.update([0]);
        let mut f = File::open(p)?;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn sha256_bytes_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Re-export helper for tests needing pure feed-diffing against a manifest JSON without touching disk.
pub fn filter_manifest_for_test(
    manifest: &pnk::feed::PnkFeedManifest,
    installed: &[InstalledKitState],
    app_version: Option<&str>,
) -> Result<pnk::feed::FeedEvaluationReport, String> {
    filter_and_diff_feed_for_app(manifest, installed, EPOCH_FLOOR, EPOCH_CURRENT, app_version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rfc3339_epoch_validates_calendar_days_and_leap_years() {
        assert!(parse_rfc3339_epoch("2026-02-31T00:00:00Z").is_none());
        assert!(parse_rfc3339_epoch("2025-02-29T00:00:00Z").is_none());
        assert!(parse_rfc3339_epoch("2026-04-31T00:00:00Z").is_none());
        assert!(parse_rfc3339_epoch("2024-02-29T12:00:00Z").is_some());
    }
}
