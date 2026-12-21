// Developed by @davdxpx
//! The kits against a local stand-in for GitHub, with a test key pair.

use kits::{Error, Kits, Packer, PackerKit, Stage};
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::pkcs8::{EncodePublicKey, LineEnding};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;

const APP: &str = "0.1.11";
const ID: &str = "0100000011D90000";

type Files = Arc<Mutex<HashMap<String, Vec<u8>>>>;
type Log = Arc<Mutex<Vec<String>>>;

/// GitHub's stand-in: serves the files by name, with byte ranges; logs each request as "<name> <range>".
fn serve(files: Files) -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/", listener.local_addr().unwrap());
    let log: Log = Arc::default();
    let seen = log.clone();
    thread::spawn(move || {
        for s in listener.incoming() {
            let mut s = s.unwrap();
            let mut req = Vec::new();
            let mut b = [0u8; 1];
            while !req.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 {
                req.push(b[0]);
            }
            let req = String::from_utf8_lossy(&req).to_string();
            let name = req
                .split(' ')
                .nth(1)
                .unwrap_or("/")
                .trim_start_matches('/')
                .to_string();
            let from: Option<usize> = req.lines().find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("range: bytes=")
                    .map(|r| r.trim_end_matches('-').parse().unwrap())
            });
            seen.lock().unwrap().push(format!(
                "{name} {}",
                from.map(|f| f.to_string()).unwrap_or_default()
            ));
            let (status, body) = match (files.lock().unwrap().get(&name).cloned(), from) {
                (None, _) => ("404 Not Found", Vec::new()),
                (Some(f), Some(n)) if n >= f.len() => ("416 Range Not Satisfiable", Vec::new()),
                (Some(f), Some(n)) => ("206 Partial Content", f[n..].to_vec()),
                (Some(f), None) => ("200 OK", f),
            };
            let _ = write!(
                s,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(&body);
        }
    });
    (base, log)
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn key() -> SigningKey {
    SigningKey::from_slice(&[7u8; 32]).unwrap()
}

fn sign(k: &SigningKey, text: &[u8]) -> Vec<u8> {
    let s: Signature = k.sign(text);
    s.to_der().as_bytes().to_vec()
}

/// The builder's update keys in the tests: the current one and the next.
fn update_key() -> SigningKey {
    SigningKey::from_slice(&[11u8; 32]).unwrap()
}

fn next_key() -> SigningKey {
    SigningKey::from_slice(&[13u8; 32]).unwrap()
}

fn public(k: &SigningKey) -> base::signature::Key {
    base::signature::key(&k.verifying_key().to_public_key_pem(LineEnding::LF).unwrap()).unwrap()
}

/// A kit as nxKits writes it, with these extra entries.
fn kit(id: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let tsv = format!("format\t1\ntitle_id\t{id}\n");
    let files: Vec<(String, Vec<u8>)> = [
        ("kit.tsv".to_string(), tsv.into_bytes()),
        (
            format!("dm/games/{id}/game.tsv"),
            b"name\tA game\nbuild\tv0\t1.0.0\n".to_vec(),
        ),
        (format!("dm/games/{id}/shader_map.tsv"), b"a\tb\n".to_vec()),
        (format!("profiles/{id}.seed"), vec![1, 2, 3]),
    ]
    .into_iter()
    .chain(extra.iter().map(|(n, b)| (n.to_string(), b.to_vec())))
    .collect();
    for (n, b) in files {
        w.start_file(n, o).unwrap();
        w.write_all(&b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

struct World {
    tmp: Tmp,
    kits: Kits,
    files: Files,
    log: Log,
    signer: SigningKey,
    pem: String,
}

struct Tmp(PathBuf);
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tmp(name: &str) -> Tmp {
    let p = std::env::temp_dir().join(format!("kits-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    Tmp(p)
}

impl World {
    fn new(name: &str, allowed: bool) -> Self {
        let t = tmp(name);
        let files: Files = Arc::default();
        let (base, log) = serve(files.clone());
        let signer = key();
        let pem = signer
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        let settings = t.0.join("settings.json");
        if allowed {
            kits::set_allowed(&settings, true).unwrap();
        }
        let kits = Kits::with(t.0.join("kits"), settings, &base, APP, &pem).unwrap();
        let w = World {
            tmp: t,
            kits,
            files,
            log,
            signer,
            pem,
        };
        w.publish(&kit(ID, &[]));
        w
    }

    fn put(&self, name: &str, b: &[u8]) {
        self.files.lock().unwrap().insert(name.into(), b.to_vec());
    }

    /// The packer release's `packers.json`, signed with the builder's update key.
    fn put_list(&self, list: &[PackerKit]) -> Vec<u8> {
        let json = serde_json::to_vec(list).unwrap();
        self.put(
            &format!("{}.sig", kits::packers_list()),
            &sign(&update_key(), &json),
        );
        self.put(&kits::packers_list(), &json);
        json
    }

    /// The kits release: this kit, and the manifest, index and history naming it, signed.
    fn publish(&self, zip: &[u8]) -> String {
        self.publish_for(APP, zip)
    }

    /// The same for another Peanuts Native version.
    fn publish_for(&self, app: &str, zip: &[u8]) -> String {
        let h = sha(zip);
        let file = format!("kit-{ID}-{}.zip", &h[..12]);
        let manifest = format!(
            "# build kits\tformat 1\tapp {app}\tcommit 663e598b3c93\n# title ID\tversion\tfile\tsize\tsha256\n{ID}\t1.3.2\t{file}\t{}\t{h}\n",
            zip.len()
        );
        let index = format!("# build kit index\tformat 1\tapp {app}\n{ID}\tA game\t1\t2\t3\n");
        let history = format!(
            "# build kit history\tformat 1\nversion\t{ID}\t-\t1.3.2\t2026-11-28\t{app}\nnote\t{ID}\t-\t1.3.2\tfixed\tIt no longer flickers.\tigawa6\n"
        );
        for (name, text) in [
            (format!("kits-{app}.tsv"), manifest),
            (format!("kits-index-{app}.tsv"), index),
            ("kits-history.tsv".into(), history),
        ] {
            self.put(&format!("{name}.sig"), &sign(&self.signer, text.as_bytes()));
            self.put(&name, text.as_bytes());
        }
        self.put(&file, zip);
        file
    }

    fn requests(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

fn go(_: u64, _: u64) -> bool {
    true
}

fn on(_: Stage, _: u64, _: u64) -> bool {
    true
}

#[test]
fn a_good_kit_is_fetched_checked_placed_listed_and_removed() {
    let w = World::new("good", true);
    let k = w.kits.get(ID, &mut go).unwrap();
    assert_eq!(k.row.version, "1.3.2");

    // placed where the packer reads it, the packer's own patches.py kept, the old tables gone
    let repo = w.tmp.0.join("packer/upstream");
    let game = repo.join("dm/games").join(ID);
    fs::create_dir_all(&game).unwrap();
    fs::write(game.join("patches.py"), "code").unwrap();
    fs::write(game.join("pc_build.tsv"), "decode\toodle\n").unwrap();
    fs::write(game.join("old.tsv"), "old").unwrap();
    w.kits.place(&k, &repo).unwrap();
    assert_eq!(fs::read_to_string(game.join("patches.py")).unwrap(), "code");
    assert_eq!(
        fs::read_to_string(game.join("pc_build.tsv")).unwrap(),
        "decode\toodle\n"
    );
    assert!(game.join("game.tsv").is_file() && game.join("shader_map.tsv").is_file());
    assert!(!game.join("old.tsv").exists());
    assert!(
        !repo.join("profiles").exists(),
        "only dm/games/<title ID>/ is placed"
    );

    let listed = w.kits.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (listed[0].title_id.as_str(), listed[0].version.as_str()),
        (ID, "1.3.2")
    );
    assert_eq!(listed[0].size, fs::metadata(&k.path).unwrap().len());
    assert_eq!(
        listed[0].notes,
        vec![("fixed".to_string(), "It no longer flickers.".to_string())]
    );

    assert_eq!(w.kits.remove(ID).unwrap(), 1);
    assert!(w.kits.list().is_empty());
    assert!(
        game.join("game.tsv").is_file(),
        "removing a kit leaves what was built with it"
    );
}

#[test]
fn a_kit_places_into_either_layout_and_keeps_local_files() {
    let w = World::new("dual-layout", true);
    let k = w.kits.get(ID, &mut go).unwrap();

    // B layout: <repo>/games exists, published kit has dm/games/<id>/ entries
    let repo_b = w.tmp.0.join("b-layout/upstream");
    let game_b = repo_b.join("games").join(ID);
    fs::create_dir_all(&game_b).unwrap();
    fs::write(game_b.join("patches.py"), "code-b").unwrap();
    fs::write(game_b.join("pc_build.tsv"), "decode\toodle\n").unwrap();
    fs::write(game_b.join("old.tsv"), "old").unwrap();
    w.kits.place(&k, &repo_b).unwrap();
    assert_eq!(
        fs::read_to_string(game_b.join("patches.py")).unwrap(),
        "code-b"
    );
    assert_eq!(
        fs::read_to_string(game_b.join("pc_build.tsv")).unwrap(),
        "decode\toodle\n"
    );
    assert!(game_b.join("game.tsv").is_file() && game_b.join("shader_map.tsv").is_file());
    assert!(!game_b.join("old.tsv").exists());
    assert!(!repo_b.join("dm").exists(), "never creates dm/ in B layout");

    // B layout with a game not yet present in <repo>/games/: still unpacks into <repo>/games/<id>/
    let repo_b_new = w.tmp.0.join("b-layout-new/upstream");
    fs::create_dir_all(repo_b_new.join("games")).unwrap();
    w.kits.place(&k, &repo_b_new).unwrap();
    assert!(repo_b_new.join("games").join(ID).join("game.tsv").is_file());
    assert!(!repo_b_new.join("dm").exists());

    // A kit with games/<id>/ entries works in both layouts too
    let b_zip = {
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in [
            (
                "kit.tsv".to_string(),
                format!("format\t1\ntitle_id\t{ID}\n").into_bytes(),
            ),
            (
                format!("games/{ID}/game.tsv"),
                b"name\tB game\nbuild\tv0\t1.0.0\n".to_vec(),
            ),
            (format!("games/{ID}/shader_map.tsv"), b"x\ty\n".to_vec()),
        ] {
            z.start_file(name, o).unwrap();
            z.write_all(&bytes).unwrap();
        }
        z.finish().unwrap().into_inner()
    };
    let b_kit_path = w.tmp.0.join("b-entries.zip");
    fs::write(&b_kit_path, &b_zip).unwrap();
    let b_kit = kits::Kit {
        row: k.row.clone(),
        path: b_kit_path,
    };
    for (label, repo, expected) in [
        ("0.2.x", w.tmp.0.join("b-zip-to-old"), "dm/games"),
        ("B", w.tmp.0.join("b-zip-to-new"), "games"),
    ] {
        fs::create_dir_all(repo.join(expected)).unwrap();
        w.kits.place(&b_kit, &repo).unwrap();
        assert_eq!(
            fs::read_to_string(repo.join(expected).join(ID).join("shader_map.tsv")).unwrap(),
            "x\ty\n",
            "{label}"
        );
    }

    // Code or another game's path under games/ is still refused
    let bad_py = w.tmp.0.join("bad-py.zip");
    fs::write(
        &bad_py,
        kit(ID, &[(&format!("games/{ID}/patches.py"), b"import os")]),
    )
    .unwrap();
    assert!(matches!(
        kits::check_kit(&bad_py, ID),
        Err(Error::Refused(m)) if m.contains("code")
    ));
    let bad_other = w.tmp.0.join("bad-other.zip");
    fs::write(
        &bad_other,
        kit(ID, &[("games/0100000000010000/game.tsv", b"x")]),
    )
    .unwrap();
    assert!(matches!(
        kits::check_kit(&bad_other, ID),
        Err(Error::Refused(_))
    ));
}

#[test]
fn the_game_index_is_read_only_while_its_signature_checks_out() {
    let w = World::new("index", true);
    assert_eq!(w.kits.index(), None, "nothing fetched yet");
    w.kits.refresh().unwrap();
    assert_eq!(
        w.kits.index().as_deref(),
        Some(format!("# build kit index\tformat 1\tapp {APP}\n{ID}\tA game\t1\t2\t3\n").as_str())
    );
    let kept = w.kits.dir.join(format!("kits-index-{APP}.tsv"));
    fs::write(
        &kept,
        fs::read_to_string(&kept)
            .unwrap()
            .replace("A game", "Another game"),
    )
    .unwrap();
    assert_eq!(w.kits.index(), None, "changed on this PC: not signed");
}

#[test]
fn a_fixed_kit_replaces_the_old_one_and_update_profiles_fetches_it() {
    let w = World::new("fixed", true);
    let old = w.kits.get(ID, &mut go).unwrap();
    // a fix of the game's kit is published: the old one is no longer named
    let file = w.publish(&kit(ID, &[(&format!("dm/games/{ID}/fix.tsv"), b"fixed")]));
    assert_ne!(old.row.file, file);
    w.kits.refresh().unwrap();
    assert_eq!(
        w.kits.list()[0].version,
        "",
        "the kit on the PC is not the manifest's"
    );
    assert_eq!(w.kits.update().unwrap(), 1);
    let listed = w.kits.list();
    assert_eq!(listed.len(), 1, "one kit per game: {listed:?}");
    assert_eq!(
        (listed[0].version.as_str(), listed[0].path.clone()),
        ("1.3.2", w.kits.dir.join(&file))
    );
    assert!(!old.path.exists());
    assert_eq!(w.kits.update().unwrap(), 0, "up to date: nothing fetched");
}

#[test]
fn update_profiles_fetches_no_kit_of_a_game_without_one_on_the_pc() {
    let w = World::new("noupdate", true);
    w.kits.refresh().unwrap();
    assert_eq!(w.kits.update().unwrap(), 0);
    assert!(w.kits.list().is_empty());
}

#[test]
fn a_bad_signature_is_refused_and_nothing_is_kept() {
    let w = World::new("badsig", true);
    let other = SigningKey::from_slice(&[9u8; 32]).unwrap();
    let text = w.files.lock().unwrap()[&format!("kits-{APP}.tsv")].clone();
    w.put(&format!("kits-{APP}.tsv.sig"), &sign(&other, &text));
    assert!(matches!(w.kits.refresh(), Err(Error::Refused(_))));
    assert!(matches!(w.kits.get(ID, &mut go), Err(Error::Refused(_))));
    assert!(w.kits.manifest().is_none());

    // unsigned: no .sig at all
    w.files
        .lock()
        .unwrap()
        .remove(&format!("kits-{APP}.tsv.sig"));
    assert!(w.kits.refresh().is_err());
    assert!(w.kits.manifest().is_none());

    // a kept manifest changed on disk no longer counts
    let w = World::new("badsig2", true);
    w.kits.refresh().unwrap();
    let kept = w.kits.dir.join(format!("kits-{APP}.tsv"));
    fs::write(
        &kept,
        fs::read_to_string(&kept).unwrap().replace("1.3.2", "1.3.3"),
    )
    .unwrap();
    assert!(w.kits.manifest().is_none());
}

#[test]
fn a_wrong_hash_is_refused_and_its_file_deleted() {
    let w = World::new("hash", true);
    let file = w.publish(&kit(ID, &[]));
    let mut bad = w.files.lock().unwrap()[&file].clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    w.put(&file, &bad);
    assert!(matches!(w.kits.get(ID, &mut go), Err(Error::Refused(_))));
    assert!(!w.kits.dir.join(&file).exists());
    assert!(!w.kits.dir.join(format!("{file}.part")).exists());
}

#[test]
fn a_kit_with_code_is_refused_even_when_signed() {
    let w = World::new("py", true);
    let file = w.publish(&kit(
        ID,
        &[(&format!("dm/games/{ID}/patches.py"), b"import os")],
    ));
    assert!(matches!(w.kits.get(ID, &mut go), Err(Error::Refused(m)) if m.contains("code")));
    assert!(!w.kits.dir.join(file).exists());

    // nor anything outside its game
    let w = World::new("other", true);
    w.publish(&kit(ID, &[("dm/games/0100000000010000/game.tsv", b"x")]));
    assert!(matches!(w.kits.get(ID, &mut go), Err(Error::Refused(_))));
}

#[test]
fn a_download_resumes_its_part() {
    let w = World::new("resume", true);
    w.kits.refresh().unwrap();
    let row = w.kits.manifest().unwrap()[ID].clone();
    let whole = w.files.lock().unwrap()[&row.file].clone();
    fs::write(w.kits.dir.join(format!("{}.part", row.file)), &whole[..100]).unwrap();
    w.kits.get(ID, &mut go).unwrap();
    assert!(
        w.requests().contains(&format!("{} 100", row.file)),
        "{:?}",
        w.requests()
    );
    assert_eq!(fs::read(w.kits.dir.join(&row.file)).unwrap(), whole);
}

#[test]
fn offline_a_kit_on_the_pc_builds() {
    let w = World::new("offline", true);
    let k = w.kits.get(ID, &mut go).unwrap();
    // GitHub gone: the manifest and kit in hand do
    w.files.lock().unwrap().clear();
    assert_eq!(w.kits.get(ID, &mut go).unwrap(), k);
    // and with downloads turned off too, without asking anything
    kits::set_allowed(&w.kits.settings, false).unwrap();
    let before = w.requests().len();
    assert_eq!(w.kits.get(ID, &mut go).unwrap(), k);
    assert_eq!(w.requests().len(), before);
}

#[test]
fn nothing_is_fetched_without_the_users_yes() {
    let w = World::new("consent", false);
    assert_eq!(kits::allowed(&w.kits.settings), None);
    assert!(matches!(w.kits.refresh(), Err(Error::NotAllowed)));
    assert!(matches!(w.kits.get(ID, &mut go), Err(Error::NotAllowed)));
    let p = packer(&w);
    let pk = PackerKit {
        name: kn("663e598b"),
        sha256: "0".repeat(64),
        size: 1,
        format: kits::PACKER_FORMAT,
        peanuts: String::new(),
        upstream: String::new(),
    };
    assert!(matches!(
        p.ensure(&pk, "http://127.0.0.1:1/x", &mut on),
        Err(Error::NotAllowed)
    ));
    kits::set_allowed(&w.kits.settings, false).unwrap();
    assert!(matches!(w.kits.get(ID, &mut go), Err(Error::NotAllowed)));
    assert!(w.requests().is_empty(), "{:?}", w.requests());
    // the answer sits in the settings beside the others, which stay
    let s = base::Settings::load(&w.kits.settings);
    assert_eq!(s.file["kits"], "off");
    assert_eq!(s.theme, "System");
}

#[test]
fn a_kit_file_the_user_picked_is_checked_against_the_signed_manifest() {
    let w = World::new("import", true);
    w.kits.refresh().unwrap();
    kits::set_allowed(&w.kits.settings, false).unwrap();
    let row = w.kits.manifest().unwrap()[ID].clone();
    let picked = w.tmp.0.join("picked.zip");
    fs::write(&picked, &w.files.lock().unwrap()[&row.file]).unwrap();
    let before = w.requests().len();
    let k = w.kits.import(&picked).unwrap();
    assert_eq!(k.row, row);
    assert_eq!(w.kits.get(ID, &mut go).unwrap(), k);
    assert_eq!(w.requests().len(), before, "importing needs no network");

    // a file no manifest names is refused
    fs::write(
        &picked,
        kit(ID, &[(&format!("dm/games/{ID}/more.tsv"), b"x")]),
    )
    .unwrap();
    assert!(matches!(w.kits.import(&picked), Err(Error::Refused(_))));
}

#[test]
fn manifests_the_app_would_refuse_are_refused() {
    let h = "f52d2ac95fad2b68801b958522ed7b93733809b1500bf8d225d1935be5b4d996";
    let head = "# build kits\tformat 1\tapp 0.1.11\tcommit 663e598b3c93\n";
    let good = format!("{head}{ID}\t1.3.2\tkit-{ID}-f52d2ac95fad.zip\t318702\t{h}\n");
    assert_eq!(kits::parse_manifest(&good, APP).unwrap()[ID].size, 318702);
    assert!(
        kits::parse_manifest(&good, "0.1.10").is_none(),
        "another version's"
    );
    assert!(
        kits::parse_manifest(
            &good.replace(&format!("kit-{ID}"), "kit-0100000000010000"),
            APP
        )
        .is_none(),
        "another game's kit"
    );
    assert!(
        kits::parse_manifest(&good.replace("318702", "67108865"), APP).is_none(),
        "more than 64 MB"
    );
    assert!(
        kits::parse_manifest(&good.replace(ID, &ID.to_lowercase()), APP).is_none(),
        "not a title ID"
    );
    assert!(
        kits::parse_manifest(&good.replace("1.3.2", "1.3"), APP).is_none(),
        "not a version"
    );
}

#[test]
fn the_releases_key_checks_a_published_signature() {
    // modkits.tsv and its .sig as published on the kits release (a high-S signature, as openssl may write)
    let text = include_bytes!("fixtures/modkits.tsv");
    let sig = hex(
        "30460221008d1b0f712671c26960539a8001f11b3cf1f06a17fd85d581032e0630632afcd7022100f91cb0e7ff1ee9dad5ce4574247619b48d2f42ae2e944f7319c645b61ee08353",
    );
    let k = Kits::with(PathBuf::new(), PathBuf::new(), "", APP, kits::KEY).unwrap();
    assert!(k.signed(text, &sig));
    let mut changed = text.to_vec();
    changed[0] ^= 1;
    assert!(!k.signed(&changed, &sig));
}

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// This system's packer kit of an upstream commit.
fn kn(commit: &str) -> String {
    format!("packer-{commit}{}", kits::packer_suffix())
}

#[test]
fn each_system_has_its_own_packer_kits() {
    assert_eq!(kits::packers_list_for(false), "packers.json");
    assert_eq!(kits::packer_suffix_for(false), ".zip");
    if std::env::consts::ARCH == "x86_64" {
        assert_eq!(kits::packers_list_for(true), "packers-linux-x86_64.json");
        assert_eq!(kits::packer_suffix_for(true), "-linux-x86_64.zip");
    }
    let named = |name: String| PackerKit {
        name,
        sha256: "0".repeat(64),
        size: 1,
        format: kits::PACKER_FORMAT,
        peanuts: APP.into(),
        upstream: "663e598b".into(),
    };
    let windows = named("packer-663e598b.zip".into());
    let linux = named(format!("packer-663e598b{}", kits::packer_suffix_for(true)));
    assert_eq!(windows.commit_for(false), Some("663e598b"));
    assert_eq!(linux.commit_for(true), Some("663e598b"));
    // a kit of the other system is not one
    assert_eq!(windows.commit_for(true), None);
    assert_eq!(linux.commit_for(false), None);
}

fn packer_zip() -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (n, b) in [
        ("env/python.exe", &b"py"[..]),
        ("upstream/dm/games/0100000011D90000/patches.py", b"code"),
    ] {
        w.start_file(n, o).unwrap();
        w.write_all(b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn the_packer_kit_is_fetched_resumed_checked_unpacked_and_old_ones_removed() {
    let w = World::new("packer", true);
    let zip = packer_zip();
    w.put(&kn("663e598b"), &zip);
    let url = format!("{}{}", w.kits.base, kn("663e598b"));
    let p = packer(&w);
    let kit = PackerKit {
        name: kn("663e598b"),
        sha256: sha(&zip),
        size: zip.len() as u64,
        format: kits::PACKER_FORMAT,
        peanuts: APP.into(),
        upstream: "663e598b".into(),
    };
    assert_eq!(kit.commit(), Some("663e598b"));

    // a wrong hash leaves nothing
    let wrong = PackerKit {
        sha256: "0".repeat(64),
        ..kit.clone()
    };
    assert!(matches!(
        p.ensure(&wrong, &url, &mut on),
        Err(Error::Refused(_))
    ));
    assert!(p.path(&kit).is_none());

    // an old kit, and a part of this one's download
    fs::create_dir_all(p.dir.join("11111111/env")).unwrap();
    fs::write(p.dir.join(format!("{}.part", kn("663e598b"))), &zip[..10]).unwrap();
    let dir = p.ensure(&kit, &url, &mut on).unwrap();
    assert!(w.requests().contains(&format!("{} 10", kn("663e598b"))));
    assert_eq!(fs::read(dir.join("env/python.exe")).unwrap(), b"py");
    assert!(
        !p.dir.join(kn("663e598b")).exists(),
        "the zip goes once unpacked"
    );

    // on this PC: no network
    w.files.lock().unwrap().clear();
    assert_eq!(p.ensure(&kit, &url, &mut on).unwrap(), dir);

    assert_eq!(p.remove_old(&kit), 1);
    assert!(!p.dir.join("11111111").exists());
    assert!(dir.is_dir());
    let names: Vec<_> = fs::read_dir(&p.dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, vec!["663e598b"]);

    // only a packer kit's name
    let bad = PackerKit {
        name: "../x.zip".into(),
        ..kit
    };
    assert!(p.ensure(&bad, &url, &mut on).is_err());
}

fn entry(app: &str, commit: &str, zip: &[u8], format: u32) -> PackerKit {
    PackerKit {
        name: kn(commit),
        sha256: sha(zip),
        size: zip.len() as u64,
        format,
        peanuts: app.into(),
        upstream: commit.into(),
    }
}

fn packer(w: &World) -> Packer {
    Packer {
        dir: w.tmp.0.join("packer"),
        settings: w.kits.settings.clone(),
        base: w.kits.base.clone(),
        keys: vec![public(&update_key()), public(&next_key())],
    }
}

#[test]
fn the_packer_kit_says_how_far_its_download_and_its_unpacking_are() {
    let w = World::new("packer-progress", true);
    // many files: the unpacking takes many reads, as the real kit's 7,500 files do
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..200 {
        z.start_file(format!("upstream/f{i}.py"), o).unwrap();
        z.write_all(&[b'#'; 4096]).unwrap();
    }
    let zip = z.finish().unwrap().into_inner();
    let len = zip.len() as u64;
    w.put(&kn("663e598b"), &zip);
    let url = format!("{}{}", w.kits.base, kn("663e598b"));
    let p = packer(&w);
    let kit = PackerKit {
        name: kn("663e598b"),
        sha256: sha(&zip),
        size: len,
        format: kits::PACKER_FORMAT,
        peanuts: APP.into(),
        upstream: "663e598b".into(),
    };

    // stopped while it unpacks: nothing is left half done
    let mut stop_unpacking = |s: Stage, _: u64, _: u64| s == Stage::Download;
    assert!(p.ensure(&kit, &url, &mut stop_unpacking).is_err());
    assert!(p.path(&kit).is_none());
    assert!(!p.dir.join("663e598b.new").exists());

    let mut seen = Vec::new();
    p.ensure(&kit, &url, &mut |s, done, total| {
        seen.push((s, done, total));
        true
    })
    .unwrap();
    let unpack = seen.iter().position(|e| e.0 == Stage::Unpack).unwrap();
    assert_eq!(seen[unpack - 1], (Stage::Download, len, len));
    assert!(seen[..unpack].iter().all(|e| e.0 == Stage::Download));
    assert!(
        seen[unpack..]
            .iter()
            .all(|e| e.0 == Stage::Unpack && e.2 == len)
    );
    assert_eq!(
        (seen[unpack], *seen.last().unwrap()),
        ((Stage::Unpack, 0, len), (Stage::Unpack, len, len))
    );
    // only ever forward; the end comes once more when the reading itself got there
    assert!(seen[unpack..].windows(2).all(|w| w[0].1 <= w[1].1));
    assert!(
        seen.len() - unpack > 10,
        "the unpacking is followed, not only its end: {:?}",
        &seen[unpack..]
    );
}

#[test]
fn the_builder_follows_the_newest_packer_kit_it_drives() {
    let w = World::new("follow", true);
    let zip = packer_zip();
    // 0.1.12 is signed; 0.1.13 needs a newer builder; 0.1.14 has no signed manifest
    w.publish_for("0.1.12", &kit(ID, &[]));
    let floor = entry(APP, "11111111", &zip, kits::PACKER_FORMAT);
    let all = [
        entry(APP, "22222222", &zip, kits::PACKER_FORMAT),
        entry("0.1.12", "33333333", &zip, kits::PACKER_FORMAT),
        entry("0.1.13", "44444444", &zip, kits::PACKER_FORMAT + 1),
        entry("0.1.14", "55555555", &zip, kits::PACKER_FORMAT),
    ];
    w.put_list(&all);
    for k in &all {
        w.put(&k.name, &zip);
    }
    let p = packer(&w);
    let make = |v: &str| {
        Kits::with(
            w.kits.dir.clone(),
            w.kits.settings.clone(),
            &w.kits.base,
            v,
            &w.pem,
        )
        .unwrap()
    };

    let ready = |v: &str| make(v).refresh().is_ok();

    let f = p.follow(floor.clone(), "http://floor/", &ready);
    assert_eq!(f.kit, all[1]);
    assert_eq!(f.url, format!("{}{}", w.kits.base, kn("33333333")));
    assert!(f.update_needed, "0.1.13 needs a newer builder");
    // that version's manifest is the one in hand
    assert_eq!(make("0.1.12").manifest().unwrap()[ID].version, "1.3.2");
    assert!(make("0.1.14").manifest().is_none());

    // a bad SHA-256 is refused
    let bad = PackerKit {
        sha256: "0".repeat(64),
        ..f.kit.clone()
    };
    assert!(matches!(
        p.ensure(&bad, &f.url, &mut on),
        Err(Error::Refused(_))
    ));
    p.ensure(&f.kit, &f.url, &mut on).unwrap();

    // offline, and with downloads turned off: what is on the PC
    w.files.lock().unwrap().clear();
    assert_eq!(p.follow(floor.clone(), "http://floor/", &ready), f);
    kits::set_allowed(&w.kits.settings, false).unwrap();
    let before = w.requests().len();
    assert_eq!(p.follow(floor.clone(), "http://floor/", &ready), f);
    assert_eq!(w.requests().len(), before);

    // the packer kit gone from the PC: the floor
    fs::remove_dir_all(p.path(&f.kit).unwrap()).unwrap();
    assert_eq!(p.follow(floor.clone(), "http://floor/", &ready).kit, floor);
}

#[test]
fn a_hotfix_of_peanuts_native_is_followed_between_its_neighbours() {
    let w = World::new("hotfix", true);
    let zip = packer_zip();
    // 0.2.3 has no signed manifest: 0.2.2.1 is the newest kit that works, above 0.2.2 and 0.2.1
    for v in ["0.2.1", "0.2.2", "0.2.2.1"] {
        w.publish_for(v, &kit(ID, &[]));
    }
    let all = [
        entry("0.2.1", "22222222", &zip, kits::PACKER_FORMAT),
        entry("0.2.2.1", "44444444", &zip, kits::PACKER_FORMAT),
        entry("0.2.2", "33333333", &zip, kits::PACKER_FORMAT),
        entry("0.2.3", "55555555", &zip, kits::PACKER_FORMAT),
    ];
    w.put_list(&all);
    let make = |v: &str| {
        Kits::with(
            w.kits.dir.clone(),
            w.kits.settings.clone(),
            &w.kits.base,
            v,
            &w.pem,
        )
        .unwrap()
    };
    let floor = entry("0.2.2", "11111111", &zip, kits::PACKER_FORMAT);
    let ready = |v: &str| make(v).refresh().is_ok();
    let f = packer(&w).follow(floor, "http://floor/", &ready);
    assert_eq!((f.kit, f.update_needed), (all[1].clone(), false));
}

#[test]
fn a_newer_floor_wins_over_older_published_kits() {
    let w = World::new("floor", true);
    let zip = packer_zip();
    w.put_list(&[entry("0.1.10", "22222222", &zip, 1)]);
    w.publish_for("0.1.10", &kit(ID, &[]));
    let p = packer(&w);
    let make = |v: &str| {
        Kits::with(
            w.kits.dir.clone(),
            w.kits.settings.clone(),
            &w.kits.base,
            v,
            &w.pem,
        )
        .unwrap()
    };
    let floor = entry(APP, "11111111", &zip, kits::PACKER_FORMAT);
    let ready = |v: &str| make(v).refresh().is_ok();
    let f = p.follow(floor.clone(), "http://floor/", &ready);
    assert_eq!(
        (f.kit, f.url.as_str(), f.update_needed),
        (floor, "http://floor/", false)
    );
}

#[test]
fn the_list_of_packers_is_taken_only_signed_with_an_update_key() {
    let w = World::new("listsig", true);
    let zip = packer_zip();
    w.publish_for("0.1.12", &kit(ID, &[]));
    let floor = entry(APP, "11111111", &zip, kits::PACKER_FORMAT);
    let newer = entry("0.1.12", "33333333", &zip, kits::PACKER_FORMAT);
    let p = packer(&w);
    let make = |v: &str| {
        Kits::with(
            w.kits.dir.clone(),
            w.kits.settings.clone(),
            &w.kits.base,
            v,
            &w.pem,
        )
        .unwrap()
    };
    let ready = |v: &str| make(v).refresh().is_ok();
    let follow = || p.follow(floor.clone(), "http://floor/", &ready);
    let refused = |why: &str| {
        let f = follow();
        assert_eq!((&f.kit, f.refused.as_str()), (&floor, why), "{why}");
        assert!(
            !p.dir.join("followed.json").exists(),
            "nothing is kept from a refused list"
        );
    };

    // no signature beside it
    let json = w.put_list(std::slice::from_ref(&newer));
    w.files
        .lock()
        .unwrap()
        .remove(&format!("{}.sig", kits::packers_list()));
    refused(kits::LIST_UNSIGNED);
    // signed with another key: upstream's build kit key is not an update key
    w.put(
        &format!("{}.sig", kits::packers_list()),
        &sign(&w.signer, &json),
    );
    refused(kits::LIST_NOT_OURS);
    // not a signature at all
    w.put(&format!("{}.sig", kits::packers_list()), b"not DER");
    refused(kits::LIST_NOT_OURS);
    // the bytes changed after signing
    w.put(
        &format!("{}.sig", kits::packers_list()),
        &sign(&update_key(), &json),
    );
    let mut changed = json.clone();
    changed.extend_from_slice(b" ");
    w.put(&kits::packers_list(), &changed);
    refused(kits::LIST_NOT_OURS);
    // signed, but not a list
    w.put(
        &format!("{}.sig", kits::packers_list()),
        &sign(&update_key(), b"{}"),
    );
    w.put(&kits::packers_list(), b"{}");
    refused(kits::LIST_UNREADABLE);
    // offline is no refusal
    w.files.lock().unwrap().clear();
    let f = follow();
    assert_eq!((&f.kit, f.refused.as_str()), (&floor, ""));

    // signed with the next key, after a key rotation: taken
    w.publish_for("0.1.12", &kit(ID, &[]));
    w.put(
        &format!("{}.sig", kits::packers_list()),
        &sign(&next_key(), &json),
    );
    w.put(&kits::packers_list(), &json);
    let f = follow();
    assert_eq!((&f.kit, f.refused.as_str()), (&newer, ""));
    // and with the current one
    w.put_list(std::slice::from_ref(&newer));
    assert_eq!(follow().kit, newer);
}

#[test]
fn each_line_of_app_versions_reads_its_own_kits_release() {
    assert_eq!(kits::tag("0.1.11"), "kits");
    assert_eq!(kits::tag("0.1.12-test"), "kits");
    assert_eq!(kits::tag("0.2.0"), "kits-0.2");
    assert_eq!(kits::tag("0.2.3-test"), "kits-0.2");
    assert_eq!(kits::tag("1.0.0"), "kits-1.0");
    assert_eq!(kits::tag(""), "kits");
    assert!(
        Kits::new("0.2.0")
            .base
            .ends_with("/releases/download/kits-0.2/")
    );
}
