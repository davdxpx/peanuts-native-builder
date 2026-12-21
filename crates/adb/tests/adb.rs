// Developed by @davdxpx
//! The adb client against the stand-in server (tests/test_adb.py of the Python builder).

use adb::fake::{self, FEATURES, FakeAdb, Reply, THOR};
use adb::{Adb, Error, ShellResult};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SERIAL: &str = "7f4b4626";

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("adb-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("sdcard")).unwrap();
    dir
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

#[test]
fn host_requests_and_devices() {
    let tmp = scratch("host");
    let fake = FakeAdb::start(
        &tmp,
        &format!("{THOR}R5CT\tunauthorized transport_id:2\n"),
        None,
    );
    let adb = fake.adb();
    assert!(adb.running());
    let found: Vec<_> = adb
        .devices()
        .unwrap()
        .into_iter()
        .map(|d| (d.serial, d.name, d.ready))
        .collect();
    assert_eq!(
        found,
        [
            (SERIAL.into(), "AYN Thor".into(), true),
            ("R5CT".into(), "R5CT".into(), false)
        ]
    );
}

#[test]
fn no_server() {
    let adb = Adb::at(free_port());
    assert!(!adb.running());
    assert!(matches!(adb.devices(), Err(Error::Adb(_))));
    assert!(!adb.start_server(None));
}

#[test]
fn a_running_server_is_never_started_again() {
    let tmp = scratch("running");
    let fake = FakeAdb::start(&tmp, THOR, None);
    let exe = std::env::current_exe().unwrap();
    let launched = AtomicBool::new(false);
    assert!(
        fake.adb()
            .start_server_with(Some(&exe), Duration::from_secs(1), |_, _, _| {
                launched.store(true, Ordering::SeqCst);
                true
            })
    );
    assert!(!launched.load(Ordering::SeqCst));
}

#[test]
fn the_bundled_server_starts_only_when_none_answers() {
    let tmp = scratch("bundled");
    let port = free_port();
    let exe = std::env::current_exe().unwrap();
    let mut server = None;
    let mut asked = None;
    let up = Adb::at(port).start_server_with(Some(&exe), Duration::from_secs(5), |path, p, _| {
        asked = Some((path.to_path_buf(), p));
        server = Some(FakeAdb::start_on(p, &tmp, THOR, None)); // the program's server, now answering
        true
    });
    assert!(up);
    assert_eq!(asked, Some((exe, port)));
    drop(server);
}

#[test]
fn stop_server_stops_only_one_it_started() {
    let tmp = scratch("stop-own");
    let exe = std::env::current_exe().unwrap();

    // An already-running server must be left alone.
    let existing = FakeAdb::start(&tmp, THOR, None);
    let client = existing.adb();
    assert!(client.start_server_with(Some(&exe), Duration::from_secs(1), |_, _, _| true));
    assert!(!client.stop_server());
    assert!(client.running());
    drop(existing);

    // A server launched by this client is killed by stop_server.
    let port = free_port();
    let mut server = None;
    let client = Adb::at(port);
    assert!(
        client.start_server_with(Some(&exe), Duration::from_secs(5), |_, p, _| {
            server = Some(FakeAdb::start_on(p, &tmp, THOR, None));
            true
        })
    );
    assert!(client.running());
    assert!(client.stop_server());
    assert!(!client.running());
    assert!(
        server
            .as_ref()
            .unwrap()
            .requests()
            .contains(&"host:kill".to_string())
    );
    assert!(!client.stop_server());
}

#[test]
fn server_gone_clears_features_and_started_flag() {
    let tmp = scratch("server-gone");
    let port = free_port();
    let exe = std::env::current_exe().unwrap();
    let mut server = None;
    let client = Adb::at(port);
    assert!(
        client.start_server_with(Some(&exe), Duration::from_secs(5), |_, p, _| {
            let fake = FakeAdb::start_on(p, &tmp, THOR, None);
            fake.set_features("");
            server = Some(fake);
            true
        })
    );
    assert!(client.features(SERIAL).unwrap().is_empty());

    client.server_gone();
    drop(server);

    // Another tool starts a server with full features on the same port.
    let external = FakeAdb::start_on(port, &tmp, THOR, None);
    assert!(client.features(SERIAL).unwrap().contains("stat_v2"));
    assert!(!client.stop_server());
    assert!(client.running());
    drop(external);
}

#[test]
fn shell_gives_output_and_exit_code() {
    let tmp = scratch("shell");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(fake::shell(|_, command| {
            if command == "getprop ro.build.version.release" {
                Reply::out("13\n")
            } else {
                Reply::new("", "sh: nope: not found\n", 127)
            }
        })),
    );
    let adb = fake.adb();
    let t = Duration::from_secs(30);
    assert_eq!(
        adb.shell(SERIAL, "getprop ro.build.version.release", t)
            .unwrap(),
        ShellResult::new("13\n", "", 0)
    );
    assert_eq!(
        adb.shell(SERIAL, "nope", t).unwrap(),
        ShellResult::new("", "sh: nope: not found\n", 127)
    );
    let e = adb.shell("unknown", "true", t).unwrap_err();
    assert!(e.text().contains("not found"), "{e}");
    assert!(
        fake.requests()
            .contains(&"shell:getprop ro.build.version.release".to_string())
    );
}

#[test]
fn track_sees_changes() {
    let tmp = scratch("track");
    let fake = FakeAdb::start(&tmp, "", None);
    let adb = fake.adb();
    let seen: Arc<Mutex<Vec<Vec<String>>>> = Arc::default();
    let done = Arc::new(AtomicBool::new(false));
    let (s2, d2) = (seen.clone(), done.clone());
    let t = std::thread::spawn(move || {
        let d3 = d2.clone();
        adb.track(
            move |found| {
                let mut s = s2.lock().unwrap();
                s.push(found.into_iter().map(|d| d.serial).collect());
                if s.len() == 2 {
                    d2.store(true, Ordering::SeqCst);
                }
            },
            move || d3.load(Ordering::SeqCst),
        )
    });
    for _ in 0..100 {
        if !seen.lock().unwrap().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    fake.set_devices(THOR);
    t.join().unwrap().unwrap();
    assert_eq!(*seen.lock().unwrap(), [vec![], vec![SERIAL.to_string()]]);
}

fn files_both_ways(tmp: &Path, features: &str) -> FakeAdb {
    let local = tmp.join("pc").join("pack.tsv");
    fs::create_dir_all(local.parent().unwrap()).unwrap();
    fs::write(&local, b"format\t1\n".repeat(20000)).unwrap(); // more than one 64 KiB block
    fake::set_mtime(&local, 1_700_000_000);
    let mut steps = Vec::new();
    let fake = FakeAdb::start(&tmp.join("device"), THOR, None);
    fake.set_features(features);
    fs::create_dir_all(fake.path("/sdcard/Peanut Roms")).unwrap();
    let adb = fake.adb();
    let mut note = |n: u64| {
        steps.push(n);
        Ok(())
    };
    adb.push(
        SERIAL,
        &local,
        "/sdcard/Peanut Roms/pack.tsv",
        0o644,
        Some(&mut note),
    )
    .unwrap();
    assert_eq!(
        fs::read(fake.path("/sdcard/Peanut Roms/pack.tsv")).unwrap(),
        fs::read(&local).unwrap()
    );
    let st = adb
        .stat(SERIAL, "/sdcard/Peanut Roms/pack.tsv")
        .unwrap()
        .unwrap();
    assert_eq!(
        (st.size, st.mtime),
        (fs::metadata(&local).unwrap().len(), 1_700_000_000)
    );
    assert!(adb.stat(SERIAL, "/sdcard/nothing").unwrap().is_none());
    let names: Vec<_> = adb
        .listdir(SERIAL, "/sdcard/Peanut Roms")
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(names, ["pack.tsv"]);
    let back = tmp.join("pc").join("back.tsv");
    adb.pull(SERIAL, "/sdcard/Peanut Roms/pack.tsv", &back, None)
        .unwrap();
    assert_eq!(fs::read(&back).unwrap(), fs::read(&local).unwrap());
    let e = adb
        .pull(
            SERIAL,
            "/sdcard/nothing",
            &tmp.join("pc").join("nothing"),
            None,
        )
        .unwrap_err();
    assert!(e.text().contains("does not exist"), "{e}");
    let e = adb
        .push(SERIAL, &local, "/sdcard/missing/pack.tsv", 0o644, None)
        .unwrap_err();
    assert!(e.text().contains("no such folder"), "{e}");
    assert_eq!(*steps.last().unwrap(), fs::metadata(&local).unwrap().len());
    assert!(steps.len() > 1);
    assert!(!tmp.join("pc").join("nothing").exists());
    assert!(!tmp.join("pc").join("nothing.part").exists());
    fake
}

#[test]
fn files_go_both_ways_with_their_time() {
    for (i, (features, words)) in [
        ("", ("SEND", "RECV")),
        ("shell_v2,sendrecv_v2", ("SND2", "RCV2")),
        (FEATURES, ("SND2", "RCV2")),
    ]
    .into_iter()
    .enumerate()
    {
        let tmp = scratch(&format!("both-{i}"));
        let fake = files_both_ways(&tmp, features);
        let requests = fake.requests();
        assert!(
            requests
                .iter()
                .any(|r| r.starts_with(&format!("sync:{} ", words.0))),
            "{features}"
        );
        assert!(
            requests
                .iter()
                .any(|r| r.starts_with(&format!("sync:{} ", words.1))),
            "{features}"
        );
        assert_eq!(
            fake.compressed() > 0,
            features.contains("zstd"),
            "{features}"
        );
    }
}

#[test]
fn stat_and_listdir_keep_sizes_over_4_gib_with_v2() {
    let tmp = scratch("big-v2");
    let fake = FakeAdb::start(&tmp, THOR, None);
    let remote = "/sdcard/Peanut Roms/big.nup";
    let local = fake.path(remote);
    fs::create_dir_all(local.parent().unwrap()).unwrap();
    fs::write(&local, b"placeholder").unwrap();
    fake::set_mtime(&local, 1_700_000_000);
    let big: u64 = 5_780_000_000;
    fake.set_size(remote, big);

    let adb = fake.adb();
    let st = adb.stat(SERIAL, remote).unwrap().unwrap();
    assert_eq!((st.size, st.mtime), (big, 1_700_000_000));
    assert!(adb.stat(SERIAL, "/sdcard/missing.nup").unwrap().is_none());

    let entries = adb.listdir(SERIAL, "/sdcard/Peanut Roms").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "big.nup");
    assert_eq!(
        (entries[0].stat.size, entries[0].stat.mtime),
        (big, 1_700_000_000)
    );

    let reqs = fake.requests();
    assert!(reqs.iter().any(|r| r.starts_with("sync:LST2 ")), "{reqs:?}");
    assert!(reqs.iter().any(|r| r.starts_with("sync:LIS2 ")), "{reqs:?}");
}

#[test]
fn stat_and_listdir_fall_back_to_v1_without_features() {
    let tmp = scratch("v1-fallback");
    let fake = FakeAdb::start(&tmp, THOR, None);
    fake.set_features("");
    let remote = "/sdcard/Peanut Roms/small.nup";
    let local = fake.path(remote);
    fs::create_dir_all(local.parent().unwrap()).unwrap();
    fs::write(&local, b"hello").unwrap();

    let adb = fake.adb();
    let st = adb.stat(SERIAL, remote).unwrap().unwrap();
    assert_eq!(st.size, 5);
    let entries = adb.listdir(SERIAL, "/sdcard/Peanut Roms").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].stat.size, 5);

    let reqs = fake.requests();
    assert!(reqs.iter().any(|r| r.starts_with("sync:STAT ")), "{reqs:?}");
    assert!(reqs.iter().any(|r| r.starts_with("sync:LIST ")), "{reqs:?}");
}

#[test]
fn many_files_through_one_connection() {
    let tmp = scratch("many");
    let pc = tmp.join("pc");
    fs::create_dir_all(&pc).unwrap();
    for i in 0..5u8 {
        let data: Vec<u8> = (0..70_000 + i as usize)
            .map(|n| (n * 7 + i as usize) as u8)
            .collect();
        fs::write(pc.join(format!("{i}.bin")), data).unwrap();
    }
    let fake = FakeAdb::start(&tmp.join("device"), THOR, None);
    fs::create_dir_all(fake.path("/sdcard/x")).unwrap();
    {
        let mut s = fake
            .adb()
            .sync(SERIAL, Duration::from_secs(60), true)
            .unwrap();
        for i in 0..5 {
            s.push(
                &pc.join(format!("{i}.bin")),
                &format!("/sdcard/x/{i}.bin"),
                0o644,
                None,
            )
            .unwrap();
        }
        let mut names: Vec<_> = s
            .listdir("/sdcard/x")
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        names.sort();
        assert_eq!(
            names,
            (0..5).map(|i| format!("{i}.bin")).collect::<Vec<_>>()
        );
        s.pull("/sdcard/x/3.bin", &pc.join("back.bin"), None)
            .unwrap();
    }
    assert_eq!(
        fs::read(pc.join("back.bin")).unwrap(),
        fs::read(pc.join("3.bin")).unwrap()
    );
    for i in 0..5 {
        assert_eq!(
            fs::read(fake.path(&format!("/sdcard/x/{i}.bin"))).unwrap(),
            fs::read(pc.join(format!("{i}.bin"))).unwrap()
        );
    }
    assert_eq!(fake.requests().iter().filter(|r| *r == "sync:").count(), 1);
}

#[test]
fn install_and_its_refusal() {
    let tmp = scratch("install");
    let fake = FakeAdb::start(&tmp, THOR, None);
    let apk = tmp.join("PeanutsNative-0.1.12.apk");
    fs::write(&apk, b"PK apk bytes").unwrap();
    let adb = fake.adb();
    assert_eq!(
        adb.install(SERIAL, &apk, Duration::from_secs(30)).unwrap(),
        "Success"
    );
    let installs = fake.installs();
    assert_eq!(installs[0].0, SERIAL);
    assert_eq!(installs[0].2, b"PK apk bytes");
    assert_eq!(installs[0].1.join(" "), "cmd package install -r -S 12");
    fake.set_install(Arc::new(|_, _| {
        "Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: other key]\n".into()
    }));
    assert_eq!(
        adb.install(SERIAL, &apk, Duration::from_secs(30))
            .unwrap_err(),
        Error::InstallFailed("Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: other key]".into())
    );
}

#[test]
fn a_stream_until_it_is_stopped() {
    let tmp = scratch("stream");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(fake::shell(|_, _| {
            Reply::stream((0..).map(|i| {
                std::thread::sleep(Duration::from_millis(20));
                format!("line {i}\n")
            }))
        })),
    );
    let mut seen = String::new();
    let stop = AtomicBool::new(false);
    let code = fake
        .adb()
        .stream(
            SERIAL,
            "logcat",
            |t| {
                seen.push_str(t);
                if seen.matches('\n').count() >= 3 {
                    stop.store(true, Ordering::SeqCst);
                }
            },
            || stop.load(Ordering::SeqCst),
            Duration::from_secs(10),
        )
        .unwrap();
    assert_eq!(code, None);
    assert!(seen.starts_with("line 0\nline 1\nline 2\n"), "{seen}");
    let fake = FakeAdb::start(
        &tmp,
        THOR,
        Some(fake::shell(|_, _| Reply::new("done\n", "", 3))),
    );
    let mut all = String::new();
    let code = fake
        .adb()
        .stream(
            SERIAL,
            "true",
            |t| all.push_str(t),
            || false,
            Duration::from_secs(10),
        )
        .unwrap();
    assert_eq!((code, all.as_str()), (Some(3), "done\n"));
}
