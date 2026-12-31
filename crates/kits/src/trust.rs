// Developed by @davdxpx
//! Root keys, root-signed `delegations.toml`, and `revocations.toml` verification for `.pnk` kits and feeds.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use pnk_format::{
    DelegationEntry, DelegationRole, PnkError, TrustPolicy, check_date_window,
    check_serial_not_rolled_back, open_container, parse_and_verify_delegations,
    parse_and_verify_revocations, parse_kit_manifest, parse_root_keys_bytes,
};
use serde::{Deserialize, Serialize};

use crate::{Error, refused};

/// Maximum accepted size for `delegations.toml` or `revocations.toml`.
pub const MAX_TRUST_BYTES: u64 = 4 << 20;

/// Canonical bundled root keys for `davdxpx/peanuts-kits` (same file as `app/src/main/assets/pnk-trust/root_keys.toml`).
pub const ROOT_KEYS_TOML: &str = "\
# Root public keys for .pnk trust (managed by pnk-keys).
[root_keys]
# peanuts-root, created 2026-12-17
4a264e92aec74b19 = \"m1SfvQaoOdRbCh+xG7WIG0TtqNrXZ9RhaQgYAOpOvlk=\"
";

/// Persisted trust metadata and rollback watermarks (`<data dir>/pnk-trust/state.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustStatus {
    #[serde(default)]
    pub root_key_id: String,
    #[serde(default)]
    pub delegations_serial: u64,
    #[serde(default)]
    pub revocations_serial: u64,
    #[serde(default)]
    pub last_updated_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Verified root + delegation + revocation snapshot.
#[derive(Clone, Debug)]
pub struct TrustStore {
    root_keys: HashMap<String, [u8; 32]>,
    delegations: Vec<DelegationEntry>,
    revoked: HashSet<String>,
    pub delegations_serial: u64,
    pub revocations_serial: u64,
}

impl TrustStore {
    /// Verifies optional `delegations.toml` and `revocations.toml` against `root_keys_toml`.
    /// Rejects serial rollbacks below `min_delegations_serial` / `min_revocations_serial`.
    pub fn load(
        root_keys_toml: &[u8],
        delegations: Option<&[u8]>,
        revocations: Option<&[u8]>,
        min_delegations_serial: u64,
        min_revocations_serial: u64,
    ) -> Result<Self, PnkError> {
        let root_keys = parse_root_keys_bytes(root_keys_toml)?;
        let rev_doc = revocations
            .map(|b| parse_and_verify_revocations(b, &root_keys, &HashSet::new()))
            .transpose()?;
        let revocations_serial = rev_doc.as_ref().map_or(0, |d| d.serial);
        check_serial_not_rolled_back(
            revocations_serial,
            min_revocations_serial,
            "revocations.toml",
        )?;
        let revoked = rev_doc.as_ref().map(|d| d.key_id_set()).unwrap_or_default();
        if let Some(d) = &rev_doc
            && d.signed_by_root_key_ids
                .iter()
                .all(|id| revoked.contains(id))
        {
            return Err(PnkError::new(
                "revoked",
                "revocations.toml is signed only by root keys it revokes",
            ));
        }

        let del_doc = delegations
            .map(|b| parse_and_verify_delegations(b, &root_keys, &revoked))
            .transpose()?;
        let delegations_serial = del_doc.as_ref().map_or(0, |d| d.serial);
        check_serial_not_rolled_back(
            delegations_serial,
            min_delegations_serial,
            "delegations.toml",
        )?;
        let delegations = del_doc.map(|d| d.entries).unwrap_or_default();

        Ok(Self {
            root_keys,
            delegations,
            revoked,
            delegations_serial,
            revocations_serial,
        })
    }

    /// Root key IDs, sorted ascending.
    pub fn root_key_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.root_keys.keys().cloned().collect();
        ids.sort();
        ids
    }

    /// Hex-encoded Ed25519 public keys authorized to sign the global `feed.json` on `today`:
    /// unrevoked root keys plus unrevoked, unexpired, unscoped `official_catalog` / `trusted_ci` delegated keys.
    pub fn feed_pubkeys_hex(&self, today: &str) -> Vec<String> {
        let mut keys = Vec::new();
        let mut root_ids: Vec<&String> = self.root_keys.keys().collect();
        root_ids.sort();
        for id in root_ids {
            if !self.revoked.contains(id) {
                keys.push(bytes_to_hex(&self.root_keys[id]));
            }
        }
        for e in &self.delegations {
            if !matches!(
                e.role,
                DelegationRole::OfficialCatalog | DelegationRole::TrustedCi
            ) {
                continue;
            }
            if !e.scope_title_ids.is_empty() || self.revoked.contains(&e.key_id) {
                continue;
            }
            if check_date_window(
                e.valid_from.as_deref(),
                e.expires_at.as_deref(),
                Some(today),
                "delegation",
            )
            .is_err()
            {
                continue;
            }
            let hex = bytes_to_hex(&e.pubkey);
            if !keys.contains(&hex) {
                keys.push(hex);
            }
        }
        keys
    }

    /// Builds a [`TrustPolicy`] scoped to `title_id` on `today` (UTC `YYYY-MM-DD`).
    pub fn policy_for(&self, title_id: &str, today: &str) -> TrustPolicy {
        let mut policy = TrustPolicy::default();
        policy.root_keys = self.root_keys.clone();
        policy.revoked_key_ids = self.revoked.clone();
        policy.now_utc_date = Some(today.to_string());
        for e in &self.delegations {
            if self.revoked.contains(&e.key_id) {
                continue;
            }
            if check_date_window(
                e.valid_from.as_deref(),
                e.expires_at.as_deref(),
                Some(today),
                "delegation",
            )
            .is_err()
            {
                continue;
            }
            if !e.scope_title_ids.is_empty()
                && !e
                    .scope_title_ids
                    .iter()
                    .any(|t| t.eq_ignore_ascii_case(title_id))
            {
                continue;
            }
            let keys = match e.role {
                DelegationRole::OfficialCatalog | DelegationRole::TrustedCi => {
                    &mut policy.official_keys
                }
                DelegationRole::Maintainer => &mut policy.trusted_creator_keys,
                _ => continue, // a role this builder does not know signs nothing
            };
            keys.insert(e.key_id.clone(), e.pubkey);
        }
        policy
    }

    /// Extracts `title_id` from `.pnk` archive bytes and returns the scoped [`TrustPolicy`].
    pub fn policy_for_kit_bytes(&self, bytes: &[u8], today: &str) -> TrustPolicy {
        let title_id = open_container(bytes)
            .ok()
            .and_then(|c| parse_kit_manifest(c.kit_toml()).ok())
            .map(|m| m.title_id)
            .unwrap_or_default();
        self.policy_for(&title_id, today)
    }
}

/// Manages cached root-signed trust documents under `<data dir>/pnk-trust/`.
#[derive(Clone, Debug)]
pub struct TrustManager {
    pub dir: PathBuf,
    pub root_keys: Vec<u8>,
}

impl TrustManager {
    pub fn new(dir: PathBuf, root_keys: Vec<u8>) -> Self {
        Self { dir, root_keys }
    }

    pub fn default_bundled() -> Self {
        Self::new(
            base::data_dir().join("pnk-trust"),
            ROOT_KEYS_TOML.as_bytes().to_vec(),
        )
    }

    fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn read_status(&self) -> TrustStatus {
        base::read_json::<TrustStatus>(&self.state_path())
            .and_then(Result::ok)
            .unwrap_or_default()
    }

    fn write_status(&self, status: &TrustStatus) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        base::write_json(&self.state_path(), status, 1)
    }

    fn read_cached_toml(&self, name: &str) -> Option<Vec<u8>> {
        let path = self.dir.join(name);
        let meta = fs::metadata(&path).ok()?;
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_TRUST_BYTES {
            return None;
        }
        fs::read(&path).ok()
    }

    /// Loads the active [`TrustStore`] from bundled root keys and any cached trust lists.
    /// If cached trust lists are invalid or corrupt, falls back to bundled root keys alone and records the error.
    pub fn load_active(&self) -> Result<(TrustStore, TrustStatus), Error> {
        let mut status = self.read_status();
        let del = self.read_cached_toml("delegations.toml");
        let rev = self.read_cached_toml("revocations.toml");
        if status.revocations_serial > 0 && rev.is_none() {
            return Err(refused(
                "cached revocation list is missing; connect online to refresh trust before trusting delegated keys",
            ));
        }
        match TrustStore::load(
            &self.root_keys,
            del.as_deref(),
            rev.as_deref(),
            status.delegations_serial,
            status.revocations_serial,
        ) {
            Ok(store) => {
                if status.root_key_id.is_empty() {
                    status.root_key_id =
                        store.root_key_ids().into_iter().next().unwrap_or_default();
                }
                status.delegations_serial = status.delegations_serial.max(store.delegations_serial);
                status.revocations_serial = status.revocations_serial.max(store.revocations_serial);
                Ok((store, status))
            }
            Err(err) => {
                if status.revocations_serial > 0 {
                    return Err(refused(format!(
                        "cached revocation list is missing or invalid ({err}); connect online to refresh trust before trusting delegated keys"
                    )));
                }
                let fallback = TrustStore::load(&self.root_keys, None, None, 0, 0)
                    .map_err(|e| refused(format!("bundled root keys are invalid: {e}")))?;
                status.root_key_id = fallback
                    .root_key_ids()
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                status.last_error = Some(err.to_string());
                Ok((fallback, status))
            }
        }
    }

    /// Validates and atomically installs remotely fetched `delegations.toml` and/or `revocations.toml`.
    /// Leaves existing cached files and watermarks untouched if verification or rollback checks fail.
    pub fn apply_remote(
        &self,
        delegations: Option<&[u8]>,
        revocations: Option<&[u8]>,
    ) -> Result<TrustStatus, Error> {
        if delegations.is_none() && revocations.is_none() {
            return Ok(self.read_status());
        }
        if let Some(d) = delegations
            && d.len() as u64 > MAX_TRUST_BYTES
        {
            return Err(self.record_error("delegations.toml exceeds 4 MiB limit"));
        }
        if let Some(r) = revocations
            && r.len() as u64 > MAX_TRUST_BYTES
        {
            return Err(self.record_error("revocations.toml exceeds 4 MiB limit"));
        }

        let prev = self.read_status();
        let prev_del = self.read_cached_toml("delegations.toml");
        let prev_rev = self.read_cached_toml("revocations.toml");
        let cand_del = delegations.or(prev_del.as_deref());
        let cand_rev = revocations.or(prev_rev.as_deref());

        let store = match TrustStore::load(
            &self.root_keys,
            cand_del,
            cand_rev,
            prev.delegations_serial,
            prev.revocations_serial,
        ) {
            Ok(s) => s,
            Err(e) => return Err(self.record_error(&e.to_string())),
        };

        fs::create_dir_all(&self.dir)?;
        if let Some(d) = delegations {
            write_atomic(&self.dir.join("delegations.toml"), d)?;
        }
        if let Some(r) = revocations {
            write_atomic(&self.dir.join("revocations.toml"), r)?;
        }

        let next = TrustStatus {
            root_key_id: store
                .root_key_ids()
                .into_iter()
                .next()
                .unwrap_or(prev.root_key_id),
            delegations_serial: prev.delegations_serial.max(store.delegations_serial),
            revocations_serial: prev.revocations_serial.max(store.revocations_serial),
            last_updated_ms: now_ms().max(prev.last_updated_ms),
            last_error: None,
        };
        self.write_status(&next)?;
        Ok(next)
    }

    fn record_error(&self, message: &str) -> Error {
        let mut status = self.read_status();
        status.last_error = Some(message.to_string());
        let _ = self.write_status(&status);
        refused(message)
    }
}

pub(crate) fn write_atomic(dest: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp = dest.as_os_str().to_owned();
    tmp.push(format!(".tmp.{}.{n}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let res = fs::File::create(&tmp)
        .and_then(|mut f| {
            use std::io::Write;
            f.write_all(bytes)?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, dest));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Current UTC calendar date as `YYYY-MM-DD`.
pub fn today_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0) as i64;
    civil_date(secs.div_euclid(86_400))
}

/// Converts days since `1970-01-01` to `YYYY-MM-DD` (Howard Hinnant's algorithm).
pub fn civil_date(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

fn bytes_to_hex(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_atomic_overwrites_existing_file_cleanly() {
        let dir = std::env::temp_dir().join(format!("pnb-trust-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("feed.json");
        write_atomic(&path, br#"{"v":1}"#).unwrap();
        write_atomic(&path, br#"{"v":2}"#).unwrap();
        assert_eq!(fs::read(&path).unwrap(), br#"{"v":2}"#);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_active_fails_closed_when_revocations_missing_or_corrupt() {
        let dir = std::env::temp_dir().join(format!("pnb-trust-failclosed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mgr = TrustManager::new(dir.clone(), Vec::new());
        let state = TrustStatus {
            revocations_serial: 2,
            ..TrustStatus::default()
        };
        mgr.write_status(&state).unwrap();
        assert!(matches!(mgr.load_active(), Err(Error::Refused(_))));
        fs::write(dir.join("revocations.toml"), b"not valid toml {{{").unwrap();
        assert!(matches!(mgr.load_active(), Err(Error::Refused(_))));
        let _ = fs::remove_dir_all(&dir);
    }
}
