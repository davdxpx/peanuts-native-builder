// Developed by @davdxpx
//! Integration tests for the signed `davdxpx/peanuts-kits` `.pnk` feed client, trust verification,
//! offline import, anti-rollback checks, and packer placement.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer as _, SigningKey};
use kits::{Error, PnkFeed, UpdateImpact, civil_date, normalize_signature_hex, today_utc};
use pnk_format::{
    DelegationEntry, DelegationRole, RevocationEntry, build_pnk_zip_with_cert,
    canonical_tree_digest, format_delegations_toml, format_revocations_toml, key_id_hex,
    sha256_hex, sign_kit_cert, sign_kit_toml, sign_signed_toml,
};
use sha2::Digest as _;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

const ID: &str = "0100000000010000";
const ID2: &str = "010051F0207B2000";

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Server {
    base: String,
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let files: Arc<Mutex<BTreeMap<String, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::new()));
        let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let f2 = files.clone();
        let r2 = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let head = String::from_utf8_lossy(&buf[..n]);
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .trim_start_matches('/')
                    .to_string();
                r2.lock().unwrap().push(path.clone());
                let body = f2.lock().unwrap().get(&path).cloned();
                let resp = match body {
                    Some(ref data) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        data.len()
                    ),
                    None => {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string()
                    }
                };
                let _ = stream.write_all(resp.as_bytes());
                if let Some(data) = body {
                    let _ = stream.write_all(&data);
                }
            }
        });
        Self {
            base: format!("http://{addr}/"),
            files,
            requests,
        }
    }

    fn put(&self, name: &str, bytes: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(name.to_string(), bytes.to_vec());
    }

    fn remove(&self, name: &str) {
        self.files.lock().unwrap().remove(name);
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

struct World {
    _tmp: Tmp,
    dir: PathBuf,
    server: Server,
    root_seed: [u8; 32],
    ci_seed: [u8; 32],
    other_seed: [u8; 32],
    root_toml: String,
    settings: PathBuf,
}

impl World {
    fn new(name: &str, allow: bool) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "pnb-pnk-feed-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let settings = dir.join("settings.json");
        if allow {
            kits::set_allowed(&settings, true).unwrap();
        }
        let root_seed = [0x11u8; 32];
        let ci_seed = [0x22u8; 32];
        let other_seed = [0x33u8; 32];
        let root_pk = SigningKey::from_bytes(&root_seed)
            .verifying_key()
            .to_bytes();
        let root_toml = format!(
            "[root_keys]\n{} = \"{}\"\n",
            key_id_hex(&root_pk),
            STANDARD.encode(root_pk)
        );
        Self {
            _tmp: Tmp(dir.clone()),
            dir,
            server: Server::new(),
            root_seed,
            ci_seed,
            other_seed,
            root_toml,
            settings,
        }
    }

    fn feed(&self, app_version: &str) -> PnkFeed {
        PnkFeed::with(
            self.dir.join("pnk"),
            self.dir.join("pnk-feed"),
            self.dir.join("pnk-trust"),
            self.settings.clone(),
            &self.server.base,
            Some(app_version),
            self.root_toml.as_bytes(),
            true,
        )
    }

    fn delegations(&self, serial: u64, seed: &[u8; 32], role: DelegationRole) -> Vec<u8> {
        let pk = SigningKey::from_bytes(seed).verifying_key().to_bytes();
        let mut entry = DelegationEntry::new(pk, role);
        entry.valid_from = Some("2020-01-01".into());
        entry.expires_at = Some("2035-12-31".into());
        let body = format_delegations_toml(serial, &[entry]);
        sign_signed_toml(&self.root_seed, body.as_bytes()).unwrap()
    }

    fn revocations(&self, serial: u64, revoked_seed: &[u8; 32]) -> Vec<u8> {
        let pk = SigningKey::from_bytes(revoked_seed)
            .verifying_key()
            .to_bytes();
        let mut entry = RevocationEntry::new(key_id_hex(&pk));
        entry.revoked_on = Some(today_utc());
        let body = format_revocations_toml(serial, &[entry]);
        sign_signed_toml(&self.root_seed, body.as_bytes()).unwrap()
    }

    fn sign_hex(seed: &[u8; 32], bytes: &[u8]) -> String {
        let sig = SigningKey::from_bytes(seed).sign(bytes);
        sig.to_bytes().iter().map(|b| format!("{b:02x}")).collect()
    }

    fn https_base(&self) -> String {
        self.server.base.replacen("http://", "https://", 1)
    }

    fn make_pnk(
        &self,
        title_id: &str,
        name: &str,
        version: &str,
        signer_seed: Option<&[u8; 32]>,
        with_cert: bool,
        payload: &[(&str, &[u8])],
    ) -> Vec<u8> {
        let digests = canonical_tree_digest(payload).unwrap();
        let mut mod_lines = String::new();
        for (m, d) in &digests {
            let impact = match m.as_str() {
                "profile" => "code",
                "shaders" => "shaders",
                "seeds" => "play",
                _ => "content",
            };
            mod_lines.push_str(&format!(
                "{m} = {{ sha256 = \"{d}\", impact = \"{impact}\" }}\n"
            ));
        }
        let manifest = format!(
            "format = \"pnk/1\"\n\
id = \"peanuts/{title_id}\"\n\
title_id = \"{title_id}\"\n\
name = \"{name}\"\n\
version = \"{version}\"\n\
\n\
[abi]\n\
core_api = 2\n\
min_app = \"0.2.3\"\n\
profile_schema = 8\n\
shader_chain = 2\n\
\n\
[game]\n\
program_id = \"{title_id}\"\n\
engine = \"nintendo\"\n\
\n\
[builds.\"1.0.0\"]\n\
main = \"11111111111111111111111111111111\"\n\
status = \"supported\"\n\
shaders = \"base\"\n\
\n\
[builds.\"1.1.0\"]\n\
main = \"22222222222222222222222222222222\"\n\
status = \"supported\"\n\
shaders = \"base+v110\"\n\
\n\
[capabilities]\n\
runtime_tuning = true\n\
\n\
[modules]\n\
{mod_lines}"
        );
        let zip_entries: Vec<(&str, &[u8], bool)> =
            payload.iter().map(|(p, b)| (*p, *b, false)).collect();
        match signer_seed {
            Some(seed) => {
                let sig = sign_kit_toml(seed, manifest.as_bytes());
                let cert = with_cert.then(|| {
                    let pk = SigningKey::from_bytes(seed).verifying_key().to_bytes();
                    sign_kit_cert(
                        &self.root_seed,
                        &pk,
                        DelegationRole::TrustedCi,
                        &[],
                        Some("2020-01-01"),
                        Some("2035-12-31"),
                    )
                    .unwrap()
                });
                build_pnk_zip_with_cert(
                    manifest.as_bytes(),
                    Some(&sig),
                    cert.as_deref(),
                    &zip_entries,
                )
                .unwrap()
            }
            None => build_pnk_zip_with_cert(manifest.as_bytes(), None, None, &zip_entries).unwrap(),
        }
    }

    fn publish_feed(&self, json: &serde_json::Value, signer_seed: &[u8; 32]) -> Vec<u8> {
        let bytes = serde_json::to_vec_pretty(json).unwrap();
        let sig = Self::sign_hex(signer_seed, &bytes);
        self.server.put("feed.json", &bytes);
        self.server.put("feed.json.sig", sig.as_bytes());
        bytes
    }
}

fn game_tsv(title_id: &str, name: &str) -> String {
    format!(
        "title_id\t{title_id}\n\
name\t{name}\n\
build\tv0\t1.0.0\tmain=11111111111111111111111111111111\n\
build\tv65536\t1.1.0\tmain=22222222222222222222222222222222\n\
package\tv0\n"
    )
}

#[test]
fn sync_verifies_delegated_feed_caches_and_reconciles() {
    let w = World::new("sync", true);
    w.server.put(
        "delegations.toml",
        &w.delegations(1, &w.ci_seed, DelegationRole::TrustedCi),
    );
    let tsv = game_tsv(ID, "Sample Game");
    let pnk = w.make_pnk(
        ID,
        "Sample Game",
        "1.0.0",
        Some(&w.ci_seed),
        true,
        &[
            ("profile/game.tsv", tsv.as_bytes()),
            ("shaders/base/shader_map.tsv", b"base\t1\n"),
            ("shaders/base/bf_want.tsv", b"bf\t1\n"),
            ("shaders/v110/shader_map.tsv", b"v110\t2\n"),
            ("seeds/vk_prewarm.bin", b"SEED"),
        ],
    );
    w.server.put("sample-1.0.0.pnk", &pnk);
    let sha = sha256_hex(&pnk);
    let feed_json = serde_json::json!({
        "version": 1,
        "channel": "stable",
        "generated_at": "2026-12-20T12:00:00Z",
        "kits": [
            {
                "title_id": ID,
                "name": "Sample Game",
                "kit_version": "1.0.0",
                "tier": "official",
                "engine_baseline": 0,
                "core_api": 2,
                "sha256": sha,
                "download_url": format!("{}sample-1.0.0.pnk", w.https_base()),
                "min_app_version": "0.2.3",
                "size": pnk.len(),
            },
            {
                "title_id": ID2,
                "name": "Future Game",
                "kit_version": "2.0.0",
                "tier": "official",
                "engine_baseline": 0,
                "core_api": 2,
                "sha256": "b".repeat(64),
                "download_url": format!("{}future-2.0.0.pnk", w.https_base()),
                "min_app_version": "0.2.5",
                "size": 1000,
            }
        ]
    });
    w.publish_feed(&feed_json, &w.ci_seed);

    let feed = w.feed("0.2.3");
    let snap = feed.sync().unwrap();
    assert!(snap.signature_verified);
    assert_eq!(snap.entries.len(), 2);
    assert!(snap.entries[0].compatible);
    assert!(!snap.entries[1].compatible);
    assert_eq!(snap.entries[1].impact, UpdateImpact::NeedsNewerApp);
    assert_eq!(feed.trust_status().delegations_serial, 1);

    // Download blocked for incompatible entry
    let err = feed.get(ID2, &mut |_, _| true).unwrap_err();
    assert!(matches!(err, Error::Refused(_)));

    // Download + install + cache short-circuit
    let inst = feed.get(ID, &mut |_, _| true).unwrap();
    assert_eq!(inst.version, "1.0.0");
    assert_eq!(
        inst.builds,
        vec![(0, "1.0.0".into()), (65536, "1.1.0".into())]
    );
    let reqs_before = w.server.requests().len();
    let again = feed.get(ID, &mut |_, _| true).unwrap();
    assert_eq!(again.archive_sha256, inst.archive_sha256);
    assert_eq!(
        w.server.requests().len(),
        reqs_before,
        "already installed kit hits no network"
    );

    // What the app calls this kit on a device: every file of the kit and the profile compiled from it, in path order
    let mut files = std::collections::BTreeMap::new();
    let bytes = fs::read(feed.kit_path(ID)).unwrap();
    for (name, data) in pnk_format::open_container(&bytes).unwrap().entries {
        files.insert(name.to_string(), data.to_vec());
    }
    let named = feed.identity(ID).unwrap();
    let words: Vec<&str> = named.split(' ').collect();
    assert_eq!((words[0], words[1]), (inst.id.as_str(), &*inst.version));
    let unpacked = w.dir.join("unpacked");
    let policy = pnk_format::TrustPolicy::default();
    pnk::install_kit_file(&feed.kit_path(ID), &unpacked, &policy, true).unwrap();
    let profile = fs::read(unpacked.join("profile/profile.bin")).unwrap();
    files.insert("profile/profile.bin".into(), profile);
    let mut sha = sha2::Sha256::new();
    for (name, data) in &files {
        sha.update(name.as_bytes());
        sha.update([0]);
        sha.update(data);
    }
    let want: String = sha.finalize().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(words[2], want);
    assert!(feed.identity("0100FFFFFFFFF000").is_err());

    // Place for pack: base + delta shader resolution + upstream .py preserved
    let repo = w.dir.join("upstream");
    let orig = repo.join("games").join(ID);
    fs::create_dir_all(&orig).unwrap();
    fs::write(orig.join("helper.py"), b"# keep me").unwrap();
    fs::write(orig.join("stale.tsv"), b"old").unwrap();
    feed.place_for_pack(ID, &repo, Some("1.0.0")).unwrap();
    assert_eq!(fs::read(orig.join("helper.py")).unwrap(), b"# keep me");
    assert_eq!(fs::read(orig.join("shader_map.tsv")).unwrap(), b"base\t1\n");
    assert_eq!(fs::read(orig.join("bf_want.tsv")).unwrap(), b"bf\t1\n");
    assert_eq!(fs::read(orig.join("vk_prewarm.bin")).unwrap(), b"SEED");
    assert!(orig.join("game.tsv").is_file());

    // Delta overlay for 1.1.0 replaces shader_map.tsv while keeping bf_want.tsv from base
    feed.place_for_pack(ID, &repo, Some("1.1.0")).unwrap();
    assert_eq!(fs::read(orig.join("shader_map.tsv")).unwrap(), b"v110\t2\n");
    assert_eq!(fs::read(orig.join("bf_want.tsv")).unwrap(), b"bf\t1\n");
    assert!(repo.join("games").join(format!("{ID}.pnk-base")).is_dir());
}

#[test]
fn tampered_wrong_key_revocation_and_rollback_are_refused() {
    let w = World::new("security", true);
    w.server.put(
        "delegations.toml",
        &w.delegations(2, &w.ci_seed, DelegationRole::TrustedCi),
    );
    let feed_v1 = serde_json::json!({
        "version": 1,
        "feed_serial": 5,
        "channel": "stable",
        "generated_at": "2026-12-20T12:00:00Z",
        "kits": [{
            "title_id": ID,
            "name": "Sample",
            "kit_version": "1.0.0",
            "tier": "official",
            "engine_baseline": 0,
            "core_api": 2,
            "sha256": "a".repeat(64),
            "download_url": format!("{}a.pnk", w.https_base()),
            "size": 100
        }]
    });
    w.publish_feed(&feed_v1, &w.ci_seed);
    let feed = w.feed("0.2.3");
    assert!(feed.sync().is_ok());

    // Tampered byte refused & cache preserved
    let mut bad = serde_json::to_vec_pretty(&feed_v1).unwrap();
    bad[0] = b' ';
    w.server.put("feed.json", &bad);
    assert!(matches!(feed.sync(), Err(Error::Refused(_))));
    assert!(feed.cached_snapshot().is_some());

    // Wrong key refused
    w.publish_feed(&feed_v1, &w.other_seed);
    assert!(matches!(feed.sync(), Err(Error::Refused(_))));

    // Feed serial rollback refused
    let older_serial = serde_json::json!({
        "version": 1,
        "feed_serial": 4,
        "channel": "stable",
        "generated_at": "2026-12-21T00:00:00Z",
        "kits": []
    });
    w.publish_feed(&older_serial, &w.ci_seed);
    assert!(matches!(feed.sync(), Err(Error::Refused(_))));

    // Feed timestamp rollback refused
    let older_ts = serde_json::json!({
        "version": 1,
        "feed_serial": 5,
        "channel": "stable",
        "generated_at": "2026-12-19T00:00:00Z",
        "kits": []
    });
    w.publish_feed(&older_ts, &w.ci_seed);
    assert!(matches!(feed.sync(), Err(Error::Refused(_))));

    // Delegations rollback refused (keeps serial 2)
    w.server.put(
        "delegations.toml",
        &w.delegations(1, &w.ci_seed, DelegationRole::TrustedCi),
    );
    w.publish_feed(&feed_v1, &w.ci_seed);
    let snap = feed.sync().unwrap();
    assert!(
        snap.trust_note
            .as_deref()
            .unwrap()
            .contains("trust update refused")
    );
    assert_eq!(feed.trust_status().delegations_serial, 2);

    // Revoking CI key invalidates both sync and cached_snapshot!
    w.server.remove("delegations.toml");
    w.server
        .put("revocations.toml", &w.revocations(1, &w.ci_seed));
    w.publish_feed(&feed_v1, &w.ci_seed);
    assert!(matches!(feed.sync(), Err(Error::Refused(_))));
    assert!(
        feed.cached_snapshot().is_none(),
        "revoked signer invalidates cached snapshot"
    );
}

#[test]
fn offline_import_accepts_signed_pnk_and_refuses_unsigned_or_code() {
    let w = World::new("import", false);
    let tsv = game_tsv(ID, "Sample Game");
    let signed = w.make_pnk(
        ID,
        "Sample Game",
        "1.0.0",
        Some(&w.ci_seed),
        true,
        &[("profile/game.tsv", tsv.as_bytes())],
    );
    let signed_path = w.dir.join("signed.pnk");
    fs::write(&signed_path, &signed).unwrap();

    let feed = w.feed("0.2.3");
    let inst = feed.import(&signed_path).unwrap();
    assert_eq!(inst.title_id, ID);
    assert_eq!(inst.tier, "official");

    let unsigned = w.make_pnk(
        ID2,
        "Unsigned",
        "1.0.0",
        None,
        false,
        &[("profile/game.tsv", tsv.as_bytes())],
    );
    let unsigned_path = w.dir.join("unsigned.pnk");
    fs::write(&unsigned_path, &unsigned).unwrap();
    assert!(matches!(
        feed.import(&unsigned_path),
        Err(Error::Refused(_))
    ));

    let with_py = w.make_pnk(
        ID2,
        "Evil",
        "1.0.0",
        Some(&w.ci_seed),
        true,
        &[
            ("profile/game.tsv", tsv.as_bytes()),
            ("profile/evil.py", b"print(1)"),
        ],
    );
    let py_path = w.dir.join("evil.pnk");
    fs::write(&py_path, &with_py).unwrap();
    assert!(matches!(feed.import(&py_path), Err(Error::Refused(_))));
}

#[test]
fn https_enforcement_and_signature_normalization() {
    let w = World::new("https", true);
    let prod = PnkFeed::with(
        w.dir.join("pnk"),
        w.dir.join("pnk-feed"),
        w.dir.join("pnk-trust"),
        w.settings.clone(),
        "http://example.invalid/",
        Some("0.2.3"),
        w.root_toml.as_bytes(),
        false,
    );
    assert!(matches!(prod.sync(), Err(Error::Refused(_))));

    let raw = [0xabu8; 64];
    let hex_from_raw = normalize_signature_hex(&raw).unwrap();
    assert_eq!(hex_from_raw, "ab".repeat(64));
    assert_eq!(
        normalize_signature_hex(format!("{}\n", "CD".repeat(64)).as_bytes()).unwrap(),
        "cd".repeat(64)
    );
    assert_eq!(civil_date(20_804), "2026-12-17");
}

#[test]
fn only_kits_on_this_pc_have_updates() {
    let w = World::new("update-installed", true);
    w.server.put(
        "delegations.toml",
        &w.delegations(1, &w.ci_seed, DelegationRole::TrustedCi),
    );
    let tsv1 = game_tsv(ID, "Sample One");
    let tsv2 = game_tsv(ID2, "Sample Two");
    let pnk1_v1 = w.make_pnk(
        ID,
        "Sample One",
        "1.0.0",
        Some(&w.ci_seed),
        true,
        &[("profile/game.tsv", tsv1.as_bytes())],
    );
    let pnk2_v1 = w.make_pnk(
        ID2,
        "Sample Two",
        "1.0.0",
        Some(&w.ci_seed),
        true,
        &[("profile/game.tsv", tsv2.as_bytes())],
    );
    w.server.put("one-1.0.0.pnk", &pnk1_v1);
    w.server.put("two-1.0.0.pnk", &pnk2_v1);
    let feed_v1 = serde_json::json!({
        "version": 1,
        "feed_serial": 1,
        "channel": "stable",
        "generated_at": "2026-12-20T10:00:00Z",
        "kits": [
            {
                "title_id": ID,
                "name": "Sample One",
                "kit_version": "1.0.0",
                "tier": "official",
                "engine_baseline": 0,
                "core_api": 2,
                "sha256": sha256_hex(&pnk1_v1),
                "download_url": format!("{}one-1.0.0.pnk", w.https_base()),
                "min_app_version": "0.2.3",
                "size": pnk1_v1.len(),
            },
            {
                "title_id": ID2,
                "name": "Sample Two",
                "kit_version": "1.0.0",
                "tier": "official",
                "engine_baseline": 0,
                "core_api": 2,
                "sha256": sha256_hex(&pnk2_v1),
                "download_url": format!("{}two-1.0.0.pnk", w.https_base()),
                "min_app_version": "0.2.3",
                "size": pnk2_v1.len(),
            }
        ]
    });
    w.publish_feed(&feed_v1, &w.ci_seed);

    let feed = w.feed("0.2.3");
    feed.sync().unwrap();
    feed.get(ID, &mut |_, _| true).unwrap();
    assert!(feed.installed(ID).is_some());
    assert!(feed.installed(ID2).is_none());

    let pnk1_v2 = w.make_pnk(
        ID,
        "Sample One",
        "1.0.1",
        Some(&w.ci_seed),
        true,
        &[("profile/game.tsv", tsv1.as_bytes())],
    );
    let pnk2_v2 = w.make_pnk(
        ID2,
        "Sample Two",
        "1.0.1",
        Some(&w.ci_seed),
        true,
        &[("profile/game.tsv", tsv2.as_bytes())],
    );
    w.server.put("one-1.0.1.pnk", &pnk1_v2);
    w.server.put("two-1.0.1.pnk", &pnk2_v2);
    let feed_v2 = serde_json::json!({
        "version": 1,
        "feed_serial": 2,
        "channel": "stable",
        "generated_at": "2026-12-20T12:00:00Z",
        "kits": [
            {
                "title_id": ID,
                "name": "Sample One",
                "kit_version": "1.0.1",
                "tier": "official",
                "engine_baseline": 0,
                "core_api": 2,
                "sha256": sha256_hex(&pnk1_v2),
                "download_url": format!("{}one-1.0.1.pnk", w.https_base()),
                "min_app_version": "0.2.3",
                "size": pnk1_v2.len(),
            },
            {
                "title_id": ID2,
                "name": "Sample Two",
                "kit_version": "1.0.1",
                "tier": "official",
                "engine_baseline": 0,
                "core_api": 2,
                "sha256": sha256_hex(&pnk2_v2),
                "download_url": format!("{}two-1.0.1.pnk", w.https_base()),
                "min_app_version": "0.2.3",
                "size": pnk2_v2.len(),
            }
        ]
    });
    w.publish_feed(&feed_v2, &w.ci_seed);

    let updates: Vec<String> = feed
        .sync()
        .unwrap()
        .entries
        .into_iter()
        .filter(|e| e.has_update)
        .map(|e| e.title_id)
        .collect();
    assert_eq!(updates, [ID]);
    feed.update(ID, &mut |_, _| true).unwrap();
    assert_eq!(feed.installed(ID).unwrap().version, "1.0.1");
    assert!(feed.installed(ID2).is_none());
}

#[test]
fn an_older_packer_gets_the_kit_that_fits_it_and_a_kit_on_this_pc_builds_offline() {
    let w = World::new("older", true);
    w.server.put(
        "delegations.toml",
        &w.delegations(1, &w.ci_seed, DelegationRole::TrustedCi),
    );
    let tsv = game_tsv(ID, "Sample One");
    let files: &[(&str, &[u8])] = &[("profile/game.tsv", tsv.as_bytes())];
    let old = w.make_pnk(ID, "Sample One", "1.0.0", Some(&w.ci_seed), true, files);
    let new = w.make_pnk(ID, "Sample One", "1.1.0", Some(&w.ci_seed), true, files);
    w.server.put("one-1.0.0.pnk", &old);
    w.server.put("one-1.1.0.pnk", &new);
    let release = |version: &str, bytes: &[u8], app: &str, needs: &[&str]| {
        serde_json::json!({
            "title_id": ID,
            "name": "Sample One",
            "tier": "official",
            "kit_version": version,
            "engine_baseline": 0,
            "core_api": 2,
            "sha256": sha256_hex(bytes),
            "download_url": format!("{}one-{version}.pnk", w.https_base()),
            "min_app_version": app,
            "size": bytes.len(),
            "needs": needs,
        })
    };
    let mut kit = release("1.1.0", &new, "0.2.4", &["kit.later"]);
    kit["older"] = serde_json::json!([release("1.0.0", &old, "0.2.3", &[])]);
    kit["changes"] = serde_json::json!([{ "version": "1.1.0", "date": "2026-12-24",
        "lines": [{ "kind": "fixed", "text": "A picture", "authors": ["someone"] }] }]);
    w.publish_feed(
        &serde_json::json!({ "version": 1, "feed_serial": 1, "channel": "stable",
            "generated_at": "2026-12-24T10:00:00Z", "kits": [kit] }),
        &w.ci_seed,
    );

    let feed = w.feed("0.2.3");
    let entry = feed.sync().unwrap().entries.remove(0);
    assert!(entry.compatible);
    assert_eq!(entry.kit_version, "1.0.0");
    let versions: Vec<_> = entry
        .versions
        .iter()
        .map(|v| (v.kit_version.as_str(), v.usable))
        .collect();
    assert_eq!(versions, [("1.1.0", false), ("1.0.0", true)]);
    assert_eq!(entry.changes[0].lines[0].text, "A picture");
    assert_eq!(feed.get(ID, &mut |_, _| true).unwrap().version, "1.0.0");

    // a newer packer takes the newer kit, with the same builder; without the download it keeps the one it has
    let later = w.feed("0.2.4");
    assert_eq!(later.sync().unwrap().entries[0].kit_version, "1.1.0");
    w.server.put("one-1.1.0.pnk", &[]);
    assert!(later.get(ID, &mut |_, _| true).is_err()); // what came is not the kit: never used, never hidden
    w.server.put("one-1.1.0.pnk", &new);
    assert_eq!(later.get(ID, &mut |_, _| true).unwrap().version, "1.1.0");

    // no kit fits an older packer than all of them: the one on this PC is still used
    assert_eq!(
        w.feed("0.2.2.1").get(ID, &mut |_, _| true).unwrap().version,
        "1.1.0"
    );
}

#[test]
fn a_version_picked_stays_until_the_next_update() {
    let w = World::new("versions", true);
    w.server.put(
        "delegations.toml",
        &w.delegations(1, &w.ci_seed, DelegationRole::TrustedCi),
    );
    let tsv = game_tsv(ID, "Sample One");
    let files: &[(&str, &[u8])] = &[("profile/game.tsv", tsv.as_bytes())];
    let kit = |v: &str| {
        let bytes = w.make_pnk(ID, "Sample One", v, Some(&w.ci_seed), true, files);
        w.server.put(&format!("one-{v}.pnk"), &bytes);
        bytes
    };
    let (a, b, c, own) = (kit("1.0.0"), kit("1.0.1"), kit("1.1.0"), kit("0.9.0"));
    let release = |v: &str, bytes: &[u8], app: &str| {
        serde_json::json!({
            "title_id": ID, "name": "Sample One", "tier": "official", "kit_version": v, "engine_baseline": 0, "core_api": 2,
            "sha256": sha256_hex(bytes), "download_url": format!("{}one-{v}.pnk", w.https_base()), "min_app_version": app,
            "size": bytes.len(),
        })
    };
    let mut newest = release("1.1.0", &c, "0.2.4");
    newest["older"] =
        serde_json::json!([release("1.0.1", &b, "0.2.3"), release("1.0.0", &a, "0.2.3")]);
    w.publish_feed(
        &serde_json::json!({ "version": 1, "feed_serial": 1, "channel": "stable",
            "generated_at": "2026-12-24T10:00:00Z", "kits": [newest] }),
        &w.ci_seed,
    );
    let feed = w.feed("0.2.3");
    feed.sync().unwrap();
    let go = &mut |_: u64, _: u64| true;
    assert_eq!(feed.get(ID, go).unwrap().version, "1.0.1");
    let next = |f: &PnkFeed| f.next_kits(f.cached_snapshot().as_ref())[ID].0.clone();

    // back to 1.0.0: builds stay on it, the one before is kept
    assert_eq!(
        feed.switch_to(ID, &sha256_hex(&a), go).unwrap().version,
        "1.0.0"
    );
    assert!(feed.held(ID));
    assert_eq!(feed.get(ID, go).unwrap().version, "1.0.0");
    assert_eq!(next(&feed), "1.0.0");
    assert_eq!(feed.kept(ID)[0].version, "1.0.1");

    // an update takes the newest again, from the kept one: nothing is downloaded
    w.server.remove("one-1.0.1.pnk");
    assert_eq!(feed.update(ID, go).unwrap().version, "1.0.1");
    assert!(!feed.held(ID));

    // a version for a newer app waits, and its packer takes it without a download
    assert!(feed.switch_to(ID, &sha256_hex(&c), go).is_err());
    feed.get_for_later(ID, &sha256_hex(&c), go).unwrap();
    assert_eq!(feed.installed(ID).unwrap().version, "1.0.1");
    w.server.remove("one-1.1.0.pnk");
    assert_eq!(w.feed("0.2.4").get(ID, go).unwrap().version, "1.1.0");

    // a kit from a file is used until the user updates
    let file = w.dir.join("own.pnk");
    std::fs::write(&file, &own).unwrap();
    feed.import(&file).unwrap();
    assert_eq!(feed.get(ID, go).unwrap().version, "0.9.0");
    assert_eq!(feed.update(ID, go).unwrap().version, "1.0.1");

    // removed: no version stays behind
    assert!(feed.remove(ID).unwrap());
    assert!(feed.installed(ID).is_none() && feed.kept(ID).is_empty() && !feed.held(ID));
}

#[test]
fn a_shader_map_in_parts_is_put_together_in_order() {
    let w = World::new("parts", true);
    let tsv = game_tsv(ID, "Sample One");
    let kit = |parts: &[(&str, &[u8])]| {
        let mut files: Vec<(&str, &[u8])> = vec![("profile/game.tsv", tsv.as_bytes())];
        files.extend_from_slice(parts);
        let bytes = w.make_pnk(ID, "Sample One", "1.0.0", Some(&w.ci_seed), true, &files);
        let file = w.dir.join("parts.pnk");
        std::fs::write(&file, bytes).unwrap();
        file
    };
    let feed = w.feed("0.2.3");
    let repo = w.dir.join("repo");
    std::fs::create_dir_all(repo.join("games").join(ID)).unwrap();

    feed.import(&kit(&[
        ("shaders/base/shader_map.part1-of-2.tsv", b"a\t1\n"),
        ("shaders/base/shader_map.part2-of-2.tsv", b"b\t2\n"),
    ]))
    .unwrap();
    feed.place_for_pack(ID, &repo, None).unwrap();
    let map = repo.join("games").join(ID).join("shader_map.tsv");
    assert_eq!(std::fs::read(&map).unwrap(), b"a\t1\nb\t2\n");

    // a part is missing: the build stops, it is not made without a map
    feed.import(&kit(&[(
        "shaders/base/shader_map.part2-of-2.tsv",
        b"b\t2\n",
    )]))
    .unwrap();
    assert!(feed.place_for_pack(ID, &repo, None).is_err());
}
