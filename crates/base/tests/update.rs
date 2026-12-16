// Developed by @davdxpx
//! Self-update (docs/specs/self-update.md), as 1.2's tests had it, and the tidying after the move from 1.2: the Python
//! builder's folders go, the data folder and the new builder stay.

use base::signature::{self, Key};
use base::update::*;
use p256::ecdsa::{Signature, SigningKey, signature::Signer};
use p256::pkcs8::{EncodePublicKey, LineEnding};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn put(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"x").unwrap();
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("base-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_python_builder_goes_and_user_data_stays() {
    let base = scratch("tidy");
    // installed: the data folder sits inside the program folder
    let root = base.join("PeanutsNativeBuilder");
    let data = root.join("data");
    for f in [
        "PeanutsBuilder.exe",
        "VERSION",
        "Qt6Core.dll",
        "tools/adb.exe",
        "env/python.exe",
        "env/Lib/site-packages/PySide6/Qt6Core.dll",
        "gui/peanuts_gui_win.py",
        "gui/qml/Main.qml",
        "upstream/.builder_upstream.json",
        "upstream/dm/games/0100000000010000/game.tsv",
        "data/library.json",
        "data/packer/abc12345/env/python.exe",
        "data/update/state.json",
        "data/update/1.2.2-PeanutsBuilder-Setup-1.2.2.exe",
        "data/update/1.3.0-PeanutsBuilder-Setup-1.3.0.exe",
        "data/update/1.3.1-PeanutsBuilder-Setup-1.3.1.exe.part",
    ] {
        put(&root.join(f));
    }
    // the portable swap's old folder, and a folder that only shares the name
    put(&base.join("PeanutsNativeBuilder.old/PeanutsBuilder.exe"));
    put(&base.join("PeanutsNativeBuilder.older/PeanutsBuilder.exe"));

    let gone = tidy(&root, &data, "1.3.0");
    assert_eq!(gone.len(), 6, "{gone:?}");
    for f in [
        "env",
        "gui",
        "upstream",
        "data/update/1.2.2-PeanutsBuilder-Setup-1.2.2.exe",
        "data/update/1.3.0-PeanutsBuilder-Setup-1.3.0.exe",
    ] {
        assert!(!root.join(f).exists(), "{f}");
    }
    assert!(!base.join("PeanutsNativeBuilder.old").exists());
    for f in [
        "PeanutsBuilder.exe",
        "VERSION",
        "Qt6Core.dll",
        "tools/adb.exe",
        "data/library.json",
        "data/packer/abc12345/env/python.exe",
        "data/update/state.json",
        "data/update/1.3.1-PeanutsBuilder-Setup-1.3.1.exe.part",
    ] {
        assert!(root.join(f).is_file(), "{f}");
    }
    assert!(base.join("PeanutsNativeBuilder.older").exists());

    // a second start finds nothing more
    assert!(tidy(&root, &data, "1.3.0").is_empty());
    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn folders_without_their_mark_stay() {
    let base = scratch("tidy-unmarked");
    let root = base.join("Builder");
    // no VERSION: run from source, nothing in the program folder is touched
    put(&root.join("env/python.exe"));
    put(&root.join("gui/peanuts_gui_win.py"));
    assert!(tidy(&root, &base.join("data"), "1.3.0").is_empty());
    // with VERSION, a gui/ or env/ that is not the 1.2 builder's stays too
    fs::remove_dir_all(&root).unwrap();
    put(&root.join("VERSION"));
    put(&root.join("gui/notes.txt"));
    put(&root.join("env/readme.txt"));
    assert!(tidy(&root, &base.join("data"), "1.3.0").is_empty());
    // the data folder pointed inside env/ keeps env/
    put(&root.join("env/python.exe"));
    assert!(tidy(&root, &root.join("env/data"), "1.3.0").is_empty());
    fs::remove_dir_all(&base).unwrap();
}

// ---- release.json, the download, the copy ----

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn good() -> serde_json::Value {
    serde_json::json!({"builder": "1.0.1", "peanuts": "0.1.12", "upstream": "abd711af",
        "files": {"PeanutsBuilder-Setup.exe": SHA, "PeanutsBuilder-Windows-Portable.zip": SHA}})
}

/// As the Windows builder reads it (1.3.0's way, which a Linux CI run checks too).
fn parse(v: &serde_json::Value) -> Option<Release> {
    parse_release_for(v.to_string().as_bytes(), false)
}

fn parse_linux(v: &serde_json::Value) -> Option<Release> {
    parse_release_for(v.to_string().as_bytes(), true)
}

/// A release from 1.4 on: the Windows files and packer as before, the Linux ones under `linux`.
fn with_linux(builder: &str) -> serde_json::Value {
    serde_json::json!({"builder": builder, "peanuts": "0.1.12", "upstream": "abd711af",
        "files": {format!("PeanutsBuilder-Setup-{builder}.exe"): SHA, format!("PeanutsBuilder-Windows-Portable-{builder}.zip"): SHA},
        "packer": {"name": "packer-abd711af.zip", "sha256": SHA, "size": 1},
        "peanuts_apk": {"name": "PeanutsNative-0.1.12.apk", "tag": "v0.1.12", "sha256": SHA},
        "linux": {"files": {appimage_name(builder): SHA},
                  "packer": {"name": "packer-abd711af-linux-x86_64.zip", "sha256": SHA, "size": 2}}})
}

fn body() -> Vec<u8> {
    (0..300_000u32).map(|i| (i * 31 % 251) as u8).collect()
}

/// Test keys: the builder's update keys (current, next) and one it does not carry.
fn signer(n: u8) -> SigningKey {
    SigningKey::from_slice(&[n; 32]).unwrap()
}

fn public(k: &SigningKey) -> Key {
    signature::key(&k.verifying_key().to_public_key_pem(LineEnding::LF).unwrap()).unwrap()
}

fn keys() -> Vec<Key> {
    vec![public(&signer(1)), public(&signer(2))]
}

fn sign(k: &SigningKey, text: &[u8]) -> Vec<u8> {
    let s: Signature = k.sign(text);
    s.to_der().as_bytes().to_vec()
}

/// Serves `release` at any path ending in release.json, else body() with Range like GitHub's download host; on one port.
fn serve(release: Arc<Mutex<Vec<u8>>>) -> String {
    serve_signed(release, Arc::default())
}

/// The same, with `sig` at release.json.sig (404 while empty).
fn serve_signed(release: Arc<Mutex<Vec<u8>>>, sig: Arc<Mutex<Vec<u8>>>) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut path, mut start) = (String::new(), 0usize);
            let mut line = String::new();
            while r.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                if line.starts_with("GET ") {
                    path = line.split(' ').nth(1).unwrap_or("").to_string();
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    start = v.trim().trim_end_matches('-').parse().unwrap_or(0);
                }
                line.clear();
            }
            let data = if path.ends_with("release.json") {
                release.lock().unwrap().clone()
            } else if path.ends_with("release.json.sig") {
                sig.lock().unwrap().clone()
            } else {
                body()
            };
            let mut s = s;
            if path.ends_with(".sig") && data.is_empty() {
                let _ = s.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                continue;
            }
            // /status/<code> answers with that status and nothing else
            if let Some(code) = path.strip_prefix("/status/") {
                let head =
                    format!("HTTP/1.1 {code} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(head.as_bytes());
                continue;
            }
            if start >= data.len() && start > 0 {
                let _ = s.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            let status = if start > 0 {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                data.len() - start
            );
            let _ = s
                .write_all(head.as_bytes())
                .and_then(|_| s.write_all(&data[start..]));
        }
    });
    url
}

#[test]
fn versioned_file_names_from_1_3() {
    let mut new = good();
    new["builder"] = "1.3.0".into();
    new["files"] = serde_json::json!({"PeanutsBuilder-Setup-1.3.0.exe": SHA, "PeanutsBuilder-Windows-Portable-1.3.0.zip": SHA});
    new["packer"] = serde_json::json!({"name": "packer-abd711af.zip", "sha256": SHA, "size": 1});
    let r = parse(&new).unwrap();
    assert_eq!(r.files.len(), 2);
    assert_eq!(
        pick(&r, Kind::Installed),
        ("PeanutsBuilder-Setup-1.3.0.exe".into(), SHA.into())
    );
    assert_eq!(
        pick(&r, Kind::Portable).0,
        "PeanutsBuilder-Windows-Portable-1.3.0.zip"
    );
    new["files"] = serde_json::json!({"PeanutsBuilder-Setup-1.2.9.exe": SHA, "PeanutsBuilder-Windows-Portable-1.3.0.zip": SHA});
    assert_eq!(parse(&new), None); // another version's file
    assert_eq!(pick(&parse(&good()).unwrap(), Kind::Installed).0, SETUP);
}

#[test]
fn the_linux_key_leaves_windows_as_it_was() {
    // 1.3.0 reads `files` and nothing else: the Windows builder still takes its setup and zip
    let r = parse(&with_linux("1.4.0")).unwrap();
    assert_eq!(
        r.files.keys().collect::<Vec<_>>(),
        [
            "PeanutsBuilder-Setup-1.4.0.exe",
            "PeanutsBuilder-Windows-Portable-1.4.0.zip"
        ]
    );
    assert_eq!(
        pick(&r, Kind::Installed).0,
        "PeanutsBuilder-Setup-1.4.0.exe"
    );
    assert_eq!(
        pick(&r, Kind::Portable).0,
        "PeanutsBuilder-Windows-Portable-1.4.0.zip"
    );
}

#[test]
fn the_linux_builder_reads_only_its_appimage() {
    let r = parse_linux(&with_linux("1.4.0")).unwrap();
    assert_eq!(r.builder, "1.4.0");
    assert_eq!(
        r.files.keys().collect::<Vec<_>>(),
        [&appimage_name("1.4.0")]
    );
    assert_eq!(
        pick(&r, Kind::AppImage),
        (appimage_name("1.4.0"), SHA.into())
    );
    if std::env::consts::ARCH == "x86_64" {
        assert_eq!(
            appimage_name("1.4.0"),
            "PeanutsBuilder-Linux-x86_64-1.4.0.AppImage"
        );
    }
    // a release before Linux has nothing for it
    assert_eq!(parse_linux(&good()), None);
    let mut v = with_linux("1.3.0");
    assert!(parse(&v).is_some());
    for bad in [
        serde_json::json!({}),
        serde_json::json!({"files": {}}),
        serde_json::json!({"files": {appimage_name("1.2.9"): SHA}}),
        serde_json::json!({"files": {appimage_name("1.3.0"): SHA, "other.AppImage": SHA}}),
        serde_json::json!({"files": {appimage_name("1.3.0"): &SHA[1..]}}),
        serde_json::json!("PeanutsBuilder.AppImage"),
    ] {
        v["linux"] = bad.clone();
        assert_eq!(parse_linux(&v), None, "{bad}");
        assert!(parse(&v).is_some(), "Windows is not bothered by {bad}");
    }
}

#[test]
fn a_hotfix_of_peanuts_native_reads_from_peanuts_full() {
    let mut v = good();
    (v["peanuts"], v["peanuts_full"]) = ("0.2.2".into(), "0.2.2.1".into());
    assert_eq!(parse(&v).unwrap().peanuts, "0.2.2.1");
    v["peanuts"] = "0.2.2.1".into();
    assert_eq!(parse(&v).unwrap().peanuts, "0.2.2.1");
}

#[test]
fn a_release_json_that_fails_any_check_is_ignored() {
    let r = parse(&good()).unwrap();
    assert_eq!(
        (r.builder.as_str(), r.peanuts.as_str(), r.upstream.as_str()),
        ("1.0.1", "0.1.12", "abd711af")
    );
    for raw in [&b"not json"[..], b"\xff\xfe", b"[]"] {
        assert_eq!(parse_release(raw), None);
    }
    let changes: Vec<(&str, serde_json::Value)> = vec![
        ("builder", "1.0".into()),
        ("builder", 101.into()),
        ("peanuts", "0.1.12-1".into()),
        ("upstream", "../x".into()),
        (
            "files",
            serde_json::json!({"PeanutsBuilder-Setup.exe": SHA, "PeanutsBuilder-Windows-Portable.zip": SHA, "other.exe": SHA}),
        ),
        (
            "files",
            serde_json::json!({"PeanutsBuilder-Setup.exe": SHA}),
        ),
        (
            "files",
            serde_json::json!({"PeanutsBuilder-Setup.exe": SHA.to_uppercase(), "PeanutsBuilder-Windows-Portable.zip": SHA}),
        ),
        (
            "files",
            serde_json::json!({"PeanutsBuilder-Setup.exe": &SHA[1..], "PeanutsBuilder-Windows-Portable.zip": SHA}),
        ),
        ("peanuts", serde_json::Value::Null),
        ("peanuts_full", "0.2.2.1-1".into()),
        ("peanuts_full", 0.into()),
    ];
    for (key, value) in changes {
        let mut bad = good();
        bad[key] = value.clone();
        assert_eq!(parse(&bad), None, "{key}: {value}");
    }
}

#[test]
fn get_tells_not_found_another_status_and_offline_apart() {
    let url = serve(Arc::default());
    assert_eq!(get(&format!("{url}/f")), Ok(body()));
    assert_eq!(get(&format!("{url}/status/404")), Err(GetError::NotFound));
    assert_eq!(
        get(&format!("{url}/status/503")),
        Err(GetError::Status(503))
    );
    assert_eq!(
        fetch_release(&format!("{url}/status/404"), &keys()),
        Err(Error::Words(NOT_FOUND))
    );
    assert_eq!(get("http://127.0.0.1:9/f"), Err(GetError::Offline));
}

#[test]
fn fetch_says_what_went_wrong() {
    // a release with Windows and Linux files: either system's builder takes it
    let text = with_linux("1.0.1").to_string().into_bytes();
    let release = Arc::new(Mutex::new(text.clone()));
    let sig = Arc::new(Mutex::new(sign(&signer(1), &text)));
    let url = serve_signed(release.clone(), sig.clone());
    let fetch = || fetch_release(&format!("{url}/release.json"), &keys());
    assert_eq!(fetch().unwrap().builder, "1.0.1");
    // signed, but not a release.json
    *release.lock().unwrap() = b"{}".to_vec();
    *sig.lock().unwrap() = sign(&signer(1), b"{}");
    assert_eq!(fetch(), Err(Error::Words(UNREADABLE)));
    assert_eq!(
        fetch_release("http://127.0.0.1:9/release.json", &keys()),
        Err(Error::Words(OFFLINE))
    );
}

#[test]
fn a_release_is_taken_only_signed_with_an_update_key() {
    let text = with_linux("1.0.1").to_string().into_bytes();
    let release = Arc::new(Mutex::new(text.clone()));
    let sig = Arc::new(Mutex::new(Vec::new()));
    let url = serve_signed(release.clone(), sig.clone());
    let fetch = || fetch_release(&format!("{url}/release.json"), &keys());

    // no release.json.sig beside it
    assert_eq!(fetch(), Err(Error::Words(UNSIGNED)));
    // signed with a key the builder does not carry
    *sig.lock().unwrap() = sign(&signer(3), &text);
    assert_eq!(fetch(), Err(Error::Words(NOT_OURS)));
    // not a signature at all
    *sig.lock().unwrap() = b"not DER".to_vec();
    assert_eq!(fetch(), Err(Error::Words(NOT_OURS)));
    // the bytes changed after signing: another file name's SHA-256
    *sig.lock().unwrap() = sign(&signer(1), &text);
    let mut changed = with_linux("1.0.1");
    changed["files"]["PeanutsBuilder-Setup.exe"] = "b".repeat(64).into();
    *release.lock().unwrap() = changed.to_string().into_bytes();
    assert_eq!(fetch(), Err(Error::Words(NOT_OURS)));
    // signed, but larger than any release.json
    let big = vec![b' '; MAX_RELEASE + 1];
    *sig.lock().unwrap() = sign(&signer(1), &big);
    *release.lock().unwrap() = big;
    assert_eq!(fetch(), Err(Error::Words(UNREADABLE)));

    // the current key, and the next one after a key rotation
    *release.lock().unwrap() = text.clone();
    for k in [1, 2] {
        *sig.lock().unwrap() = sign(&signer(k), &text);
        assert_eq!(fetch().unwrap().builder, "1.0.1", "key {k}");
    }
    // a builder that dropped a key no longer takes it
    *sig.lock().unwrap() = sign(&signer(1), &text);
    assert_eq!(
        fetch_release(&format!("{url}/release.json"), &[public(&signer(2))]),
        Err(Error::Words(NOT_OURS))
    );
    // the signature fetched from the same place as the file
    assert_eq!(
        get_signed(&format!("{url}/release.json"), MAX_RELEASE, &keys()),
        Ok(text)
    );
}

#[test]
fn the_builder_carries_two_update_keys() {
    let keys = signature::update_keys();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1], "the next key is not the current one");
}

#[test]
fn a_refused_release_says_why_when_looked_for_by_hand() {
    let w = Window::new("ui-unsigned");
    w.fake
        .fetch
        .lock()
        .unwrap()
        .push(Err(Error::Words(NOT_OURS)));
    let up = w.updates();
    up.startup();
    assert_eq!((up.state().as_str(), up.message().as_str()), ("", ""));
    up.check();
    assert_eq!(
        (up.state().as_str(), up.message().as_str(), up.shown()),
        ("", NOT_OURS, false)
    );
    assert!(up.release().is_none() && w.fake.downloads.lock().unwrap().is_empty());
}

#[test]
fn installed_and_portable_copies() {
    let root = scratch("kind");
    put(&root.join("PeanutsBuilder.exe"));
    assert_eq!(copy_kind_in(&root, None, false), Kind::Portable);
    put(&root.join("unins000.exe"));
    assert_eq!(copy_kind_in(&root, None, false), Kind::Installed);
    // Linux: the AppImage, else a copy that cannot update itself
    let image = root.join("PeanutsBuilder.AppImage");
    assert_eq!(copy_kind_in(&root, Some(&image), true), Kind::AppImage);
    assert_eq!(copy_kind_in(&root, None, true), Kind::ByHand);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn the_appimage_is_renamed_over_the_running_one() {
    let dir = scratch("appimage");
    let (download, image) = (
        dir.join("update/1.4.1-new"),
        dir.join("apps/PeanutsBuilder.AppImage"),
    );
    put(&download);
    fs::write(&download, b"new").unwrap();
    put(&image);
    fs::write(&image, b"old").unwrap();
    #[cfg(unix)]
    let running = {
        use std::io::Read;
        let mut held = fs::File::open(&image).unwrap(); // the running builder's own file
        move || {
            let mut s = String::new();
            held.read_to_string(&mut s).unwrap();
            s
        }
    };
    replace_appimage(&download, &image).unwrap();
    assert_eq!(fs::read(&image).unwrap(), b"new");
    assert!(!dir.join("apps/PeanutsBuilder.AppImage.new").exists());
    assert!(download.is_file(), "the download is the caller's to remove");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut running = running;
        assert_eq!(
            running(),
            "old",
            "the running file is untouched until it closes"
        );
        assert_eq!(
            fs::metadata(&image).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn an_unwritable_folder_changes_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("appimage-ro");
    let (download, image) = (dir.join("new"), dir.join("opt/PeanutsBuilder.AppImage"));
    put(&download);
    put(&image);
    fs::write(&image, b"old").unwrap();
    fs::set_permissions(dir.join("opt"), fs::Permissions::from_mode(0o555)).unwrap();
    let writable = fs::write(dir.join("opt/probe"), b"").is_ok(); // root writes anyway
    if !writable {
        assert_eq!(
            replace_appimage(&download, &image),
            Err(Error::Words(NOT_WRITABLE))
        );
        assert_eq!(fs::read(&image).unwrap(), b"old");
        assert!(!dir.join("opt/PeanutsBuilder.AppImage.new").exists());
    }
    fs::set_permissions(dir.join("opt"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_new_appimage_starts_once_this_one_ended() {
    let cmd = relaunch_command(4242, Path::new("/home/a b/PeanutsBuilder.AppImage"));
    assert_eq!(cmd[..2], ["sh", "-c"]);
    assert_eq!(
        cmd[3..],
        ["sh", "4242", "/home/a b/PeanutsBuilder.AppImage"]
    );
    assert!(cmd[2].contains("kill -0 \"$1\"") && cmd[2].ends_with("exec \"$2\""));
}

fn sha_of(bytes: &[u8]) -> String {
    let dir = scratch("sha");
    put(&dir.join("f"));
    fs::write(dir.join("f"), bytes).unwrap();
    let s = sha256(&dir.join("f")).unwrap();
    fs::remove_dir_all(&dir).unwrap();
    s
}

#[test]
fn download_checks_and_resumes() {
    let url = serve(Arc::default()) + "/f";
    let (data, sha) = (body(), sha_of(&body()));
    let dir = scratch("download");
    let dest = dir.join("update").join("1.0.1-PeanutsBuilder-Setup.exe");
    let mut seen = vec![];
    assert_eq!(
        download(&url, &dest, &sha, &mut |d, t| {
            seen.push((d, t));
            true
        }),
        Ok(dest.clone())
    );
    assert_eq!(fs::read(&dest).unwrap(), data);
    assert_eq!(seen.last(), Some(&(data.len() as u64, data.len() as u64)));
    fs::remove_file(&dest).unwrap();
    // a cancelled download keeps its part, and the next one goes on from there
    assert_eq!(
        download(&url, &dest, &sha, &mut |_, _| false),
        Err(Error::Cancelled)
    );
    let part = dir
        .join("update")
        .join("1.0.1-PeanutsBuilder-Setup.exe.part");
    fs::write(&part, &data[..100_000]).unwrap();
    seen.clear();
    download(&url, &dest, &sha, &mut |d, t| {
        seen.push((d, t));
        true
    })
    .unwrap();
    assert_eq!(fs::read(&dest).unwrap(), data);
    assert_eq!(seen[0], (100_000, data.len() as u64));
    assert!(!part.exists());
    // a part that is already whole
    fs::rename(&dest, &part).unwrap();
    assert_eq!(
        download(&url, &dest, &sha, &mut |_, _| true),
        Ok(dest.clone())
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_download_that_does_not_match_is_thrown_away() {
    let url = serve(Arc::default()) + "/f";
    let dir = scratch("mismatch");
    let dest = dir.join("update").join("1.0.1-PeanutsBuilder-Setup.exe");
    assert_eq!(
        download(&url, &dest, &"0".repeat(64), &mut |_, _| true),
        Err(Error::Words(MISMATCH))
    );
    assert_eq!(fs::read_dir(dir.join("update")).unwrap().count(), 0);
    fs::remove_dir_all(&dir).unwrap();
}

fn zip_of(path: &Path, names: &[&str]) {
    let mut z = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for n in names {
        z.start_file(*n, zip::write::SimpleFileOptions::default())
            .unwrap();
        z.write_all(b"new").unwrap();
    }
    z.finish().unwrap();
}

#[test]
fn unpack_beside_the_program_folder() {
    let dir = scratch("unpack");
    fs::create_dir_all(&dir).unwrap();
    let root = dir.join("PeanutsBuilder");
    zip_of(
        &dir.join("good.zip"),
        &["PeanutsBuilder.exe", "qml/QtQuick/qmldir"],
    );
    zip_of(&dir.join("bad.zip"), &["other.txt"]);
    let new = unpack(&dir.join("good.zip"), &root).unwrap();
    assert_eq!(new, dir.join("PeanutsBuilder.new"));
    assert!(new.join("qml/QtQuick/qmldir").is_file());
    assert_eq!(
        unpack(&dir.join("bad.zip"), &root),
        Err(Error::Words(UNREADABLE))
    );
    assert!(!new.exists());
    // a zip whose paths leave the folder is refused whole
    zip_of(
        &dir.join("escape.zip"),
        &["PeanutsBuilder.exe", "../escape.txt"],
    );
    assert_eq!(
        unpack(&dir.join("escape.zip"), &root),
        Err(Error::Words(UNPACK))
    );
    assert!(!dir.join("escape.txt").exists() && !new.exists());
    fs::write(dir.join("broken.zip"), b"PK no zip").unwrap();
    assert_eq!(
        unpack(&dir.join("broken.zip"), &root),
        Err(Error::Words(UNPACK))
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(windows)]
#[test]
fn the_portable_swap() {
    let dir = scratch("swap");
    let (root, new) = (dir.join("PeanutsBuilder"), dir.join("PeanutsBuilder.new"));
    for (folder, words) in [(&root, "old"), (&new, "new")] {
        put(&folder.join("qml/file.txt"));
        fs::write(folder.join("qml/file.txt"), words).unwrap();
    }
    let script = dir.join("update_swap.ps1");
    fs::write(&script, SWAP).unwrap();
    // the closing builder and the swap it starts both work in the program folder, as when Explorer or 1.2's launcher started it
    let mut closing = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", "Start-Sleep -Milliseconds 800"])
        .current_dir(&root)
        .spawn()
        .unwrap();
    let cmd = swap_command(&root, &new, closing.id(), &script);
    assert_eq!(swap_in(&cmd, &root), Some(0));
    closing.wait().unwrap();
    assert_eq!(
        fs::read_to_string(root.join("qml/file.txt")).unwrap(),
        "new"
    );
    assert_eq!(
        fs::read_to_string(dir.join("PeanutsBuilder.old/qml/file.txt")).unwrap(),
        "old"
    );
    assert!(!new.exists());

    // a folder that stays locked changes nothing
    fs::create_dir_all(new.join("qml")).unwrap();
    let held = fs::File::open(root.join("qml/file.txt")).unwrap();
    let mut cmd = swap_command(&root, &new, 0, &script);
    cmd.extend(["-Tries".to_string(), "2".to_string()]);
    assert_eq!(run_hidden(&cmd).unwrap(), 1);
    drop(held);
    assert_eq!(
        fs::read_to_string(root.join("qml/file.txt")).unwrap(),
        "new"
    );
    assert!(new.is_dir());
    fs::remove_dir_all(&dir).unwrap();
}

/// Runs the swap without a window, working in `dir`, as the builder starts it; its exit code.
#[cfg(windows)]
fn swap_in(cmd: &[String], dir: &Path) -> Option<i32> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(dir)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .unwrap()
        .code()
}

#[cfg(windows)]
#[test]
fn the_helper_runs_when_started_apart_from_the_builder() {
    // started as start_swap starts it; PowerShell started without any console (DETACHED_PROCESS) ran nothing
    let dir = scratch("apart");
    fs::create_dir_all(&dir).unwrap();
    let ran = dir.join("ran.txt");
    let cmd = [
        "powershell.exe".to_string(),
        "-NoProfile".into(),
        "-NonInteractive".into(),
        "-Command".into(),
        format!("Set-Content -LiteralPath '{}' -Value ran", ran.display()),
    ];
    spawn_apart(&cmd).unwrap();
    let start = std::time::Instant::now();
    while !ran.is_file() && start.elapsed() < std::time::Duration::from_secs(60) {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(ran.is_file(), "the helper did not run");
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(windows)]
#[test]
fn the_swap_works_beside_the_folder_also_when_it_sits_inside_it() {
    let dir = scratch("swap-inside");
    let (root, new) = (dir.join("PeanutsBuilder"), dir.join("PeanutsBuilder.new"));
    for (folder, words) in [(&root, "old"), (&new, "new")] {
        put(&folder.join("qml/file.txt"));
        fs::write(folder.join("qml/file.txt"), words).unwrap();
    }
    // a data folder inside the program folder holds update/ and so the script
    let script = root.join("data/update/update_swap.ps1");
    put(&script);
    fs::write(&script, SWAP).unwrap();
    let cmd = swap_command(&root, &new, 0, &script);
    assert_eq!(swap_in(&cmd, &root), Some(0));
    assert_eq!(
        fs::read_to_string(root.join("qml/file.txt")).unwrap(),
        "new"
    );
    assert!(
        dir.join("PeanutsBuilder.old/data/update/update_swap.ps1")
            .is_file()
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_is_within_another_as_windows_compares_them() {
    let root = Path::new("C:/Users/Me/PeanutsNativeBuilder");
    assert!(within(
        Path::new("c:/users/me/peanutsnativebuilder/data"),
        root
    ));
    assert!(within(root, root));
    assert!(!within(
        Path::new("C:/Users/Me/PeanutsNativeBuilder.old"),
        root
    ));
    assert!(!within(Path::new("C:/Users/Me/AppData"), root));
}

// ---- What the window shows ----

#[derive(Default)]
struct Fake {
    fetch: Mutex<Vec<Result<Release, Error>>>,
    fetched: Mutex<u32>,
    download: Mutex<Option<Error>>,
    downloads: Mutex<Vec<(String, PathBuf)>>,
    setups: Mutex<Vec<PathBuf>>,
    swaps: Mutex<Vec<(PathBuf, PathBuf, PathBuf)>>,
    start_fails: Mutex<bool>,
    /// The copy's kind; None reads the folder as Windows does.
    kind: Mutex<Option<Kind>>,
    images: Mutex<Vec<PathBuf>>,
    image_fails: Mutex<Option<Error>>,
}

struct Steps(Arc<Fake>);

impl Ops for Steps {
    fn fetch(&self) -> Result<Release, Error> {
        *self.0.fetched.lock().unwrap() += 1;
        let f = self.0.fetch.lock().unwrap();
        f.last()
            .cloned()
            .unwrap_or_else(|| Ok(parse(&good()).unwrap()))
    }
    fn download(
        &self,
        url: &str,
        dest: &Path,
        _sha: &str,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<PathBuf, Error> {
        self.0
            .downloads
            .lock()
            .unwrap()
            .push((url.into(), dest.into()));
        progress(5, 10);
        match self.0.download.lock().unwrap().clone() {
            Some(e) => Err(e),
            None => Ok(dest.into()),
        }
    }
    fn unpack(&self, _archive: &Path, root: &Path) -> Result<PathBuf, Error> {
        Ok(root.with_file_name("PeanutsBuilder.new"))
    }
    fn start_installer(&self, setup: &Path) -> std::io::Result<()> {
        if *self.0.start_fails.lock().unwrap() {
            return Err(std::io::Error::other("blocked"));
        }
        self.0.setups.lock().unwrap().push(setup.into());
        Ok(())
    }
    fn start_swap(&self, root: &Path, new: &Path, folder: &Path) -> std::io::Result<()> {
        self.0
            .swaps
            .lock()
            .unwrap()
            .push((root.into(), new.into(), folder.into()));
        Ok(())
    }
    fn kind(&self, root: &Path) -> Kind {
        self.0
            .kind
            .lock()
            .unwrap()
            .unwrap_or_else(|| copy_kind_in(root, None, false))
    }
    fn swap_appimage(&self, new: &Path) -> Result<(), Error> {
        if let Some(e) = self.0.image_fails.lock().unwrap().clone() {
            return Err(e);
        }
        self.0.images.lock().unwrap().push(new.into());
        Ok(())
    }
}

struct Window {
    dir: PathBuf,
    root: PathBuf,
    fake: Arc<Fake>,
    busy: Arc<Mutex<bool>>,
    left: Arc<Mutex<u32>>,
}

impl Window {
    fn new(name: &str) -> Self {
        let dir = scratch(name);
        let root = dir.join("PeanutsBuilder");
        put(&root.join("PeanutsBuilder.exe"));
        fs::write(root.join("VERSION"), "1.0.0").unwrap();
        Self {
            dir,
            root,
            fake: Arc::default(),
            busy: Arc::default(),
            left: Arc::default(),
        }
    }

    /// Updates as the window holds it, with the work done at once instead of on a thread.
    fn updates(&self) -> Updates {
        self.updates_with(&self.dir.join("data"))
    }

    /// The same, with the data folder elsewhere.
    fn updates_with(&self, data: &Path) -> Updates {
        let (busy, left) = (self.busy.clone(), self.left.clone());
        let hooks = Hooks {
            busy: Box::new(move || *busy.lock().unwrap()),
            leave: Box::new(move || *left.lock().unwrap() += 1),
            run: Box::new(|work| work()),
            ..Hooks::new()
        };
        Updates::new(&self.root, data, Box::new(Steps(self.fake.clone())), hooks)
    }

    fn state_file(&self) -> PathBuf {
        self.dir.join("data/update/state.json")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn a_newer_release_is_shown_and_can_be_put_away() {
    let w = Window::new("ui-shown");
    let up = w.updates();
    up.check();
    assert_eq!(
        (
            up.state().as_str(),
            up.shown(),
            up.release().unwrap().builder.as_str()
        ),
        ("ready", true, "1.0.1")
    );
    assert_eq!(up.whats_new_url(), format!("{RELEASES}/tag/v1.0.1"));
    up.dismiss();
    assert!(!up.shown());
    let saved: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(w.state_file()).unwrap()).unwrap();
    assert_eq!(saved["skipped"], "1.0.1");
    let again = w.updates();
    again.check();
    assert!(again.shown()); // looking by hand shows it again
}

#[test]
fn the_newest_version_says_so() {
    let w = Window::new("ui-latest");
    fs::write(w.root.join("VERSION"), "1.0.1").unwrap();
    let up = w.updates();
    up.check();
    assert_eq!(
        (up.state().as_str(), up.message().as_str(), up.shown()),
        ("latest", NEWEST, false)
    );
    assert!(
        up.last().starts_with("Last looked today at "),
        "{}",
        up.last()
    );
}

#[test]
fn a_quiet_check_shows_nothing_when_offline() {
    let w = Window::new("ui-offline");
    w.fake
        .fetch
        .lock()
        .unwrap()
        .push(Err(Error::Words(OFFLINE)));
    let up = w.updates();
    assert_eq!(up.last(), "Not looked yet");
    up.startup();
    assert_eq!(
        (up.state().as_str(), up.message().as_str(), up.shown()),
        ("", "", false)
    );
    up.check();
    assert_eq!(up.message(), OFFLINE);
}

#[test]
fn on_start_at_most_once_a_day() {
    let w = Window::new("ui-daily");
    w.updates().startup();
    w.updates().startup();
    assert_eq!(*w.fake.fetched.lock().unwrap(), 1);
    fs::write(
        w.state_file(),
        r#"{"onStart": true, "last": "2020-01-01T00:00:00"}"#,
    )
    .unwrap();
    w.updates().startup();
    assert_eq!(*w.fake.fetched.lock().unwrap(), 2);
    let up = w.updates();
    up.set_on_start(false);
    assert!(!up.on_start());
    fs::write(
        w.state_file(),
        r#"{"onStart": false, "last": "2020-01-01T00:00:00"}"#,
    )
    .unwrap();
    w.updates().startup();
    assert_eq!(*w.fake.fetched.lock().unwrap(), 2);
}

#[test]
fn a_broken_state_file_is_set_aside() {
    let w = Window::new("ui-broken");
    put(&w.state_file());
    fs::write(w.state_file(), "{nope").unwrap();
    assert!(w.updates().on_start());
    assert!(w.dir.join("data/update/state.json.broken").is_file());
}

#[test]
fn no_update_starts_while_a_build_runs() {
    let w = Window::new("ui-busy");
    let up = w.updates();
    up.check();
    *w.busy.lock().unwrap() = true;
    up.update();
    assert_eq!(up.state(), "waiting");
    up.builds_changed(); // one game of the list is done, the next one follows
    assert_eq!(up.state(), "waiting");
    assert!(w.fake.downloads.lock().unwrap().is_empty());
    *w.busy.lock().unwrap() = false; // the list is done
    up.builds_changed();
    assert_eq!(w.fake.downloads.lock().unwrap().len(), 1);
    assert_eq!(w.fake.swaps.lock().unwrap().len(), 1);
    assert_eq!(*w.left.lock().unwrap(), 1);
}

#[test]
fn cancel_while_waiting() {
    let w = Window::new("ui-cancel");
    let up = w.updates();
    up.check();
    *w.busy.lock().unwrap() = true;
    up.update();
    up.cancel();
    assert_eq!(up.state(), "ready");
    w.fake.download.lock().unwrap().replace(Error::Cancelled);
    *w.busy.lock().unwrap() = false;
    up.update();
    assert_eq!(up.state(), "ready");
    assert_eq!(up.progress(), (0.5, "0 MB of 0 MB".into()));
}

#[test]
fn the_installed_copy_runs_the_setup() {
    let w = Window::new("ui-installed");
    put(&w.root.join("unins000.exe"));
    let up = w.updates();
    up.check();
    up.update();
    let (url, dest) = w.fake.downloads.lock().unwrap()[0].clone();
    assert!(url.ends_with("/v1.0.1/PeanutsBuilder-Setup.exe"), "{url}");
    assert_eq!(
        dest,
        w.dir.join("data/update/1.0.1-PeanutsBuilder-Setup.exe")
    );
    assert_eq!(*w.fake.setups.lock().unwrap(), vec![dest]);
    assert!(w.fake.swaps.lock().unwrap().is_empty());
    assert_eq!(*w.left.lock().unwrap(), 1);
}

#[test]
fn the_portable_copy_swaps_its_folder() {
    let w = Window::new("ui-portable");
    let mut r = good();
    r["builder"] = "1.3.0".into();
    r["files"] = serde_json::json!({"PeanutsBuilder-Setup-1.3.0.exe": SHA, "PeanutsBuilder-Windows-Portable-1.3.0.zip": SHA});
    w.fake.fetch.lock().unwrap().push(Ok(parse(&r).unwrap()));
    let up = w.updates();
    up.check();
    up.update();
    assert!(
        w.fake.downloads.lock().unwrap()[0]
            .0
            .ends_with("/v1.3.0/PeanutsBuilder-Windows-Portable-1.3.0.zip")
    );
    assert_eq!(
        *w.fake.swaps.lock().unwrap(),
        vec![(
            w.root.clone(),
            w.dir.join("PeanutsBuilder.new"),
            w.dir.join("data/update")
        )]
    );
    assert!(w.fake.setups.lock().unwrap().is_empty());
}

#[test]
fn a_portable_copy_with_its_data_inside_is_not_swapped() {
    let w = Window::new("ui-data-inside");
    let mut r = good();
    r["builder"] = "1.3.0".into();
    r["files"] = serde_json::json!({"PeanutsBuilder-Setup-1.3.0.exe": SHA, "PeanutsBuilder-Windows-Portable-1.3.0.zip": SHA});
    w.fake.fetch.lock().unwrap().push(Ok(parse(&r).unwrap()));
    // on Windows, as the folder may be spelled in another case there
    let root = if cfg!(windows) {
        PathBuf::from(w.root.to_string_lossy().to_uppercase())
    } else {
        w.root.clone()
    };
    let up = w.updates_with(&root.join("data"));
    up.check();
    up.update();
    assert_eq!(
        (up.state().as_str(), up.message().as_str()),
        ("failed", DATA_INSIDE)
    );
    assert!(w.fake.downloads.lock().unwrap().is_empty() && w.fake.swaps.lock().unwrap().is_empty());
    assert_eq!(*w.left.lock().unwrap(), 0);
}

#[test]
fn a_failed_check_changes_nothing() {
    let w = Window::new("ui-failed");
    w.fake
        .download
        .lock()
        .unwrap()
        .replace(Error::Words(MISMATCH));
    let up = w.updates();
    up.check();
    up.update();
    assert_eq!(
        (up.state().as_str(), up.message().as_str()),
        ("failed", MISMATCH)
    );
    assert!(w.fake.setups.lock().unwrap().is_empty() && w.fake.swaps.lock().unwrap().is_empty());
    assert_eq!(*w.left.lock().unwrap(), 0);
}

#[test]
fn a_failed_start_changes_nothing() {
    let w = Window::new("ui-start");
    put(&w.root.join("unins000.exe"));
    *w.fake.start_fails.lock().unwrap() = true;
    let up = w.updates();
    up.check();
    up.update();
    assert_eq!(
        (up.state().as_str(), up.message().as_str()),
        ("failed", NOT_STARTED)
    );
    assert_eq!(*w.left.lock().unwrap(), 0);
}

#[test]
fn the_appimage_downloads_its_own_file_and_swaps() {
    let w = Window::new("ui-appimage");
    *w.fake.kind.lock().unwrap() = Some(Kind::AppImage);
    w.fake
        .fetch
        .lock()
        .unwrap()
        .push(Ok(parse_linux(&with_linux("1.4.0")).unwrap()));
    let up = w.updates();
    up.check();
    up.update();
    let (url, dest) = w.fake.downloads.lock().unwrap()[0].clone();
    assert!(
        url.ends_with(&format!("/v1.4.0/{}", appimage_name("1.4.0"))),
        "{url}"
    );
    assert_eq!(
        dest,
        w.dir
            .join(format!("data/update/1.4.0-{}", appimage_name("1.4.0")))
    );
    assert_eq!(*w.fake.images.lock().unwrap(), vec![dest]);
    assert!(w.fake.setups.lock().unwrap().is_empty() && w.fake.swaps.lock().unwrap().is_empty());
    assert_eq!(*w.left.lock().unwrap(), 1);
}

#[test]
fn an_appimage_that_cannot_be_replaced_stays() {
    let w = Window::new("ui-appimage-ro");
    *w.fake.kind.lock().unwrap() = Some(Kind::AppImage);
    *w.fake.image_fails.lock().unwrap() = Some(Error::Words(NOT_WRITABLE));
    w.fake
        .fetch
        .lock()
        .unwrap()
        .push(Ok(parse_linux(&with_linux("1.4.0")).unwrap()));
    let up = w.updates();
    up.check();
    up.update();
    assert_eq!(
        (up.state().as_str(), up.message().as_str()),
        ("failed", NOT_WRITABLE)
    );
    assert_eq!(*w.left.lock().unwrap(), 0);
}

#[test]
fn a_copy_not_started_from_its_appimage_says_to_download_by_hand() {
    let w = Window::new("ui-byhand");
    *w.fake.kind.lock().unwrap() = Some(Kind::ByHand);
    w.fake
        .fetch
        .lock()
        .unwrap()
        .push(Ok(parse_linux(&with_linux("1.4.0")).unwrap()));
    let up = w.updates();
    up.check();
    assert!(up.shown(), "a new release is still told");
    up.update();
    assert_eq!(
        (up.state().as_str(), up.message().as_str()),
        ("failed", BY_HAND)
    );
    assert!(w.fake.downloads.lock().unwrap().is_empty());
    assert_eq!(*w.left.lock().unwrap(), 0);
}

#[test]
fn appimage_set_on_windows_does_not_change_the_kind() {
    let root = scratch("kind-windows-appimage");
    put(&root.join("PeanutsBuilder.exe"));
    let image = root.join("PeanutsBuilder.AppImage");
    assert_eq!(copy_kind_in(&root, Some(&image), false), Kind::Portable);
    put(&root.join("unins000.exe"));
    assert_eq!(copy_kind_in(&root, Some(&image), false), Kind::Installed);
    fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_windows_only_release_is_no_update_for_linux() {
    // a hotfix for Windows: its release.json has no `linux`
    let text = good().to_string().into_bytes();
    let sig = sign(&signer(1), &text);
    let url = format!(
        "{}/release.json",
        serve_signed(Arc::new(Mutex::new(text)), Arc::new(Mutex::new(sig)))
    );
    assert_eq!(
        fetch_release_for(&url, &keys(), true),
        Err(Error::Words(NEWEST))
    );
    assert_eq!(
        fetch_release_for(&url, &keys(), false).unwrap().builder,
        "1.0.1"
    );

    let w = Window::new("ui-no-linux");
    w.fake.fetch.lock().unwrap().push(Err(Error::Words(NEWEST)));
    let up = w.updates();
    up.check();
    assert_eq!(
        (up.state().as_str(), up.message().as_str(), up.shown()),
        ("latest", NEWEST, false)
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_appimage_keeps_its_link() {
    let dir = scratch("appimage-link");
    let (download, real, link) = (
        dir.join("update/new"),
        dir.join("apps/PeanutsBuilder-1.4.0.AppImage"),
        dir.join("bin/peanuts-builder"),
    );
    put(&download);
    fs::write(&download, b"new").unwrap();
    put(&real);
    fs::write(&real, b"old").unwrap();
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    replace_appimage(&download, &link).unwrap();
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_link(&link).unwrap(), real);
    assert_eq!(fs::read(&real).unwrap(), b"new");
    assert!(
        !dir.join("bin/peanuts-builder.new").exists()
            && !dir.join("apps/PeanutsBuilder-1.4.0.AppImage.new").exists()
    );
    fs::remove_dir_all(&dir).unwrap();
}
