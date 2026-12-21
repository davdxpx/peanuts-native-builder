// Developed by @davdxpx
//! A stand-in adb server for tests: it speaks the server's protocol on a free port of 127.0.0.1, with no device and no adb
//! (`tests/fake_adb.py` of the Python builder).
//!
//! ```ignore
//! let fake = FakeAdb::start(&tmp, THOR, Some(handler));
//! fake.adb().devices()?;                                  // the devices of fake.set_devices()
//! fake.adb().push("serial", &local, "/sdcard/x", 0o644, None)?;   // lands in tmp/sdcard/x: the folder stands for every device's storage
//! ```
//!
//! - host:version, host:devices-l and host:track-devices-l ([`State::set_devices`] sends the new list to every tracker);
//! - host:transport:<serial>, then shell,v2,raw:<command>: the answer is the shell handler's [`Reply`]; a reply may carry pieces for
//!   a command that goes on (logcat): each is sent as it comes, and a client that closes ends it;
//! - exec:cmd package install -r -S <size>: the APK lands in [`State::installs`], and the install handler gives the package
//!   manager's answer ("Success\n" unless a test sets another);
//! - host-serial:<serial>:features and host:host-features ([`State::set_features`]; "" for a server without sendrecv_v2);
//! - sync: STAT, LST2, STA2, LIST, LIS2, SEND and SND2 (with the file's time; zstd when asked; the mode each path was sent with is kept), RECV and
//!   RCV2, QUIT on the folder;
//! - a SEND into a folder [`State::adb_made`] names fails as on a device where adb's shell made that folder (no setgid): "remote
//!   fchown failed"; /data/local/tmp is always there;
//! - [`files`] is a shell handler for the commands transfers and saves run on the folder (cp -a, cp, sha256sum, rm, mv, df,
//!   mkdir -p, test -d, chmod, dumpsys battery, date +%s with [`State::set_clock`]);
//! - [`FolderShell`] answers from the folder as a device's toybox would, with the app's side of the control interface;
//! - [`FakeApp`] is the app's side of the control interface alone.
//!
//! [`State::requests`] lists every request in order (host requests, shell commands as "shell:<command>", sync as
//! "sync:<WORD> <path>").

use crate::{Adb, words};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const FEATURES: &str =
    "shell_v2,cmd,stat_v2,ls_v2,sendrecv_v2,sendrecv_v2_brotli,sendrecv_v2_lz4,sendrecv_v2_zstd";
pub const THOR: &str =
    "7f4b4626\tdevice product:kalama model:AYN_Thor device:kalama transport_id:1\n";

/// A shell command's answer.
pub struct Reply {
    pub out: String,
    pub err: String,
    pub code: u8,
    /// stdout of a command that goes on: each piece is sent as it comes, before `out`.
    pub pieces: Option<Box<dyn Iterator<Item = String> + Send>>,
}

impl Reply {
    pub fn new(out: impl Into<String>, err: impl Into<String>, code: u8) -> Self {
        Self {
            out: out.into(),
            err: err.into(),
            code,
            pieces: None,
        }
    }

    pub fn out(out: impl Into<String>) -> Self {
        Self::new(out, "", 0)
    }

    pub fn stream(pieces: impl Iterator<Item = String> + Send + 'static) -> Self {
        Self {
            pieces: Some(Box::new(pieces)),
            ..Self::new("", "", 0)
        }
    }
}

pub type Shell = Arc<dyn Fn(&str, &str) -> Reply + Send + Sync>;
pub type Install = Arc<dyn Fn(&str, &[u8]) -> String + Send + Sync>;
/// (serial, the install command's words, the APK).
pub type Installed = (String, Vec<String>, Vec<u8>);

/// Wraps a closure as a shell handler.
pub fn shell(f: impl Fn(&str, &str) -> Reply + Send + Sync + 'static) -> Shell {
    Arc::new(f)
}

/// What the fake server knows and has seen; shared with the handlers.
pub struct State {
    pub root: PathBuf,
    port: u16,
    devices_text: Mutex<String>,
    shell: Mutex<Shell>,
    requests: Mutex<Vec<String>>,
    features: Mutex<String>,
    fake_sizes: Mutex<HashMap<String, u64>>,
    ignore_mtime: AtomicBool,
    compressed: AtomicUsize,
    modes: Mutex<HashMap<String, u32>>,
    denied: Mutex<HashSet<String>>,
    adb_made: Mutex<HashSet<String>>,
    clock: Mutex<i64>,
    free: AtomicU64,
    battery: Mutex<(u32, u32)>,
    installs: Mutex<Vec<Installed>>,
    install: Mutex<Install>,
    trackers: Mutex<Vec<TcpStream>>,
    open: AtomicBool,
}

impl State {
    /// The PC path that stands for a device path.
    pub fn path(&self, device_path: &str) -> PathBuf {
        self.root.join(device_path.trim_start_matches('/'))
    }

    pub fn serials(&self) -> Vec<String> {
        self.devices_text
            .lock()
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .filter_map(|l| l.split_whitespace().next().map(str::to_string))
            .collect()
    }

    /// The device list from now on; every tracker gets it.
    pub fn set_devices(&self, text: &str) {
        *self.devices_text.lock().unwrap() = text.to_string();
        self.trackers
            .lock()
            .unwrap()
            .retain_mut(|t| block(t, text).is_ok());
    }

    /// The device list for the next request, without telling the trackers.
    pub fn set_devices_quietly(&self, text: &str) {
        *self.devices_text.lock().unwrap() = text.to_string();
    }

    pub fn set_shell(&self, shell: Shell) {
        *self.shell.lock().unwrap() = shell;
    }

    pub fn shell(&self) -> Shell {
        self.shell.lock().unwrap().clone()
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    pub fn clear_requests(&self) {
        self.requests.lock().unwrap().clear();
    }

    fn note(&self, request: String) {
        self.requests.lock().unwrap().push(request);
    }

    pub fn set_features(&self, features: &str) {
        *self.features.lock().unwrap() = features.to_string();
    }

    /// Reports a fake file size for `device_path` (e.g. >4 GiB) without writing that many bytes on disk.
    pub fn set_size(&self, device_path: &str, size: u64) {
        self.fake_sizes
            .lock()
            .unwrap()
            .insert(device_path.to_string(), size);
    }

    /// Ignores the mtime sent with SEND/SND2 (simulating FUSE/exFAT storage where utime fails silently).
    pub fn set_ignore_mtime(&self, ignore: bool) {
        self.ignore_mtime.store(ignore, Ordering::SeqCst);
    }

    /// Files sent or fetched with zstd.
    pub fn compressed(&self) -> usize {
        self.compressed.load(Ordering::SeqCst)
    }

    /// The mode SEND or chmod gave each device path.
    pub fn modes(&self) -> HashMap<String, u32> {
        self.modes.lock().unwrap().clone()
    }

    /// A device path adb's shell may not read: sha256sum says Permission denied.
    pub fn deny(&self, device_path: &str) {
        self.denied.lock().unwrap().insert(device_path.to_string());
    }

    /// A device folder adb's shell made: a push into it fails as SEND's fchown does on a device, cp in the shell still works.
    pub fn adb_made(&self, device_folder: &str) {
        self.adb_made
            .lock()
            .unwrap()
            .insert(device_folder.trim_end_matches('/').to_string());
    }

    /// The device's clock from now on: this many seconds ahead of the PC's (behind when negative), as `date +%s` says.
    pub fn set_clock(&self, ahead: i64) {
        *self.clock.lock().unwrap() = ahead;
    }

    pub fn free(&self) -> u64 {
        self.free.load(Ordering::SeqCst)
    }

    /// The bytes df gives as available.
    pub fn set_free(&self, bytes: u64) {
        self.free.store(bytes, Ordering::SeqCst);
    }

    /// What dumpsys battery says: level, status (2 charging, 3 discharging).
    pub fn set_battery(&self, level: u32, status: u32) {
        *self.battery.lock().unwrap() = (level, status);
    }

    /// (serial, the command's words, the APK) of every install.
    pub fn installs(&self) -> Vec<Installed> {
        self.installs.lock().unwrap().clone()
    }

    /// The package manager's answer to an install.
    pub fn set_install(&self, answer: Install) {
        *self.install.lock().unwrap() = answer;
    }
}

/// The server. It stops when dropped.
pub struct FakeAdb {
    pub state: Arc<State>,
    pub port: u16,
}

impl std::ops::Deref for FakeAdb {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}

impl FakeAdb {
    /// A server on a free port; `root` stands for the device's storage. Without a shell handler every command answers nothing.
    pub fn start(root: &Path, devices: &str, shell: Option<Shell>) -> Self {
        Self::start_on(0, root, devices, shell)
    }

    /// [`FakeAdb::start`] on a given port (0: a free one).
    pub fn start_on(port: u16, root: &Path, devices: &str, shell: Option<Shell>) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", port)).expect("the port");
        let port = listener.local_addr().expect("its address").port();
        let state = Arc::new(State {
            root: root.to_path_buf(),
            port,
            devices_text: Mutex::new(devices.to_string()),
            shell: Mutex::new(shell.unwrap_or_else(|| Arc::new(|_: &str, _: &str| Reply::out("")))),
            requests: Mutex::default(),
            features: Mutex::new(FEATURES.to_string()),
            fake_sizes: Mutex::default(),
            ignore_mtime: AtomicBool::new(false),
            compressed: AtomicUsize::new(0),
            modes: Mutex::default(),
            denied: Mutex::default(),
            adb_made: Mutex::default(),
            clock: Mutex::new(0),
            free: AtomicU64::new(64 << 30),
            battery: Mutex::new((100, 2)),
            installs: Mutex::default(),
            install: Mutex::new(Arc::new(|_: &str, _: &[u8]| "Success\n".to_string())),
            trackers: Mutex::default(),
            open: AtomicBool::new(true),
        });
        let st = state.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if !st.open.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(conn) = conn {
                    let st = st.clone();
                    std::thread::spawn(move || serve(&st, conn));
                }
            }
        });
        Self { state, port }
    }

    /// A client of this server.
    pub fn adb(&self) -> Adb {
        Adb::at(self.port)
    }
}

impl Drop for FakeAdb {
    fn drop(&mut self) {
        self.state.open.store(false, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port)); // wakes the accept
        for t in self.state.trackers.lock().unwrap().drain(..) {
            let _ = t.shutdown(std::net::Shutdown::Both);
        }
    }
}

// -- protocol ----------------------------------------------------------------------------------------------------------------

fn exact(conn: &mut TcpStream, n: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    conn.read_exact(&mut buf)?;
    Ok(buf)
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn read_u32(conn: &mut TcpStream) -> std::io::Result<u32> {
    Ok(u32_at(&exact(conn, 4)?, 0))
}

fn block(conn: &mut TcpStream, text: &str) -> std::io::Result<()> {
    let mut msg = format!("{:04x}", text.len()).into_bytes();
    msg.extend_from_slice(text.as_bytes());
    conn.write_all(&msg)
}

fn fail(conn: &mut TcpStream, why: &str) -> std::io::Result<()> {
    conn.write_all(b"FAIL")?;
    block(conn, why)
}

fn frame(conn: &mut TcpStream, kind: u8, body: &[u8]) -> std::io::Result<()> {
    let mut msg = vec![kind];
    msg.extend_from_slice(&(body.len() as u32).to_le_bytes());
    msg.extend_from_slice(body);
    conn.write_all(&msg)
}

fn serve(st: &Arc<State>, mut conn: TcpStream) {
    let _ = serve_one(st, &mut conn);
}

fn serve_one(st: &Arc<State>, conn: &mut TcpStream) -> std::io::Result<()> {
    let mut serial: Option<String> = None;
    loop {
        let n = usize::from_str_radix(&String::from_utf8_lossy(&exact(conn, 4)?), 16).unwrap_or(0);
        let request = String::from_utf8_lossy(&exact(conn, n)?).into_owned();
        st.note(match request.split_once(':') {
            Some((head, rest)) if head.starts_with("shell") => format!("shell:{rest}"),
            _ => request.clone(),
        });
        if request == "host:version" {
            conn.write_all(b"OKAY")?;
            return block(conn, &format!("{:04x}", 41));
        }
        if request == "host:kill" {
            conn.write_all(b"OKAY")?;
            st.open.store(false, Ordering::SeqCst);
            for t in st.trackers.lock().unwrap().drain(..) {
                let _ = t.shutdown(std::net::Shutdown::Both);
            }
            let _ = TcpStream::connect(("127.0.0.1", st.port)); // wakes the accept
            return Ok(());
        }
        if request == "host:devices-l" {
            conn.write_all(b"OKAY")?;
            let text = st.devices_text.lock().unwrap().clone();
            return block(conn, &text);
        }
        if request == "host:track-devices-l" {
            conn.write_all(b"OKAY")?;
            let text = st.devices_text.lock().unwrap().clone();
            block(conn, &text)?;
            st.trackers.lock().unwrap().push(conn.try_clone()?);
            return Ok(());
        }
        if request == "host:host-features"
            || (request.starts_with("host-serial:") && request.ends_with(":features"))
        {
            conn.write_all(b"OKAY")?;
            let text = st.features.lock().unwrap().clone();
            return block(conn, &text);
        }
        if let Some(s) = request.strip_prefix("host:transport:") {
            if !st.serials().iter().any(|known| known == s) {
                return fail(conn, &format!("device '{s}' not found"));
            }
            conn.write_all(b"OKAY")?;
            serial = Some(s.to_string());
            continue;
        }
        if let (Some(serial), Some(command)) = (&serial, request.strip_prefix("shell,v2,raw:")) {
            conn.write_all(b"OKAY")?;
            let handler = st.shell();
            let reply = handler(serial, command);
            if let Some(pieces) = reply.pieces {
                for piece in pieces {
                    frame(conn, 1, piece.as_bytes())?; // a client that closed ends the command here
                }
            }
            for (kind, text) in [(1, &reply.out), (2, &reply.err)] {
                if !text.is_empty() {
                    frame(conn, kind, text.as_bytes())?;
                }
            }
            return frame(conn, 3, &[reply.code]);
        }
        if let (Some(serial), Some(rest)) = (&serial, request.strip_prefix("exec:"))
            && rest.starts_with("cmd package install ")
        {
            conn.write_all(b"OKAY")?;
            let w: Vec<String> = rest.split_whitespace().map(str::to_string).collect();
            let size = w
                .iter()
                .position(|x| x == "-S")
                .and_then(|i| w.get(i + 1))
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let data = exact(conn, size)?;
            let answer = (st.install.lock().unwrap().clone())(serial, &data);
            st.installs.lock().unwrap().push((serial.clone(), w, data));
            return conn.write_all(answer.as_bytes());
        }
        if serial.is_some() && request == "sync:" {
            conn.write_all(b"OKAY")?;
            return sync(st, conn);
        }
        return fail(conn, &format!("unknown request {request}"));
    }
}

fn mtime(p: &Path) -> u32 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as u32)
}

fn stat_of(st: &State, device_path: &str, p: &Path) -> (u32, u64, u64) {
    if p.is_dir() {
        (0o040000 | 0o771, 4096, mtime(p) as u64)
    } else {
        let size = st
            .fake_sizes
            .lock()
            .unwrap()
            .get(device_path)
            .copied()
            .unwrap_or_else(|| std::fs::metadata(p).map_or(0, |m| m.len()));
        (0o100000 | 0o660, size, mtime(p) as u64)
    }
}

fn push_stat_v2(msg: &mut Vec<u8>, id: &[u8; 4], err: u32, mode: u32, size: u64, t: u64) {
    msg.extend_from_slice(id);
    msg.extend_from_slice(&err.to_le_bytes());
    msg.extend_from_slice(&0u64.to_le_bytes()); // dev
    msg.extend_from_slice(&0u64.to_le_bytes()); // ino
    msg.extend_from_slice(&mode.to_le_bytes());
    msg.extend_from_slice(&0u32.to_le_bytes()); // nlink
    msg.extend_from_slice(&0u32.to_le_bytes()); // uid
    msg.extend_from_slice(&0u32.to_le_bytes()); // gid
    msg.extend_from_slice(&size.to_le_bytes());
    msg.extend_from_slice(&(t as i64).to_le_bytes()); // atime
    msg.extend_from_slice(&(t as i64).to_le_bytes()); // mtime
    msg.extend_from_slice(&(t as i64).to_le_bytes()); // ctime
}

/// Gives a PC file the time a device file would have.
pub fn set_mtime(p: &Path, secs: u64) {
    if let Ok(f) = std::fs::File::options().write(true).open(p) {
        let _ = f.set_modified(UNIX_EPOCH + Duration::from_secs(secs));
    }
}

fn sync(st: &Arc<State>, conn: &mut TcpStream) -> std::io::Result<()> {
    loop {
        let word = exact(conn, 4)?;
        let n = read_u32(conn)? as usize;
        if word == b"QUIT" {
            return Ok(());
        }
        let arg = String::from_utf8_lossy(&exact(conn, n)?).into_owned();
        st.note(format!("sync:{} {arg}", String::from_utf8_lossy(&word)));
        match &word[..] {
            b"STAT" => {
                let p = st.path(&arg);
                let (mode, size, t) = if p.exists() {
                    stat_of(st, &arg, &p)
                } else {
                    (0, 0, 0)
                };
                let mut msg = b"STAT".to_vec();
                for v in [mode, size as u32, t as u32] {
                    msg.extend_from_slice(&v.to_le_bytes());
                }
                conn.write_all(&msg)?;
            }
            b"LST2" | b"STA2" => {
                let id: [u8; 4] = [word[0], word[1], word[2], word[3]];
                let p = st.path(&arg);
                let mut msg = Vec::with_capacity(72);
                if p.exists() {
                    let (mode, size, t) = stat_of(st, &arg, &p);
                    push_stat_v2(&mut msg, &id, 0, mode, size, t);
                } else {
                    push_stat_v2(&mut msg, &id, 2, 0, 0, 0); // ENOENT
                }
                conn.write_all(&msg)?;
            }
            b"LIST" => {
                let p = st.path(&arg);
                if p.is_dir() {
                    let mut children: Vec<_> =
                        std::fs::read_dir(&p)?.flatten().map(|e| e.path()).collect();
                    children.sort();
                    for child in children {
                        let name = child.file_name().unwrap().to_string_lossy().into_owned();
                        let child_arg = format!("{}/{}", arg.trim_end_matches('/'), name);
                        let (mode, size, t) = stat_of(st, &child_arg, &child);
                        let mut msg = b"DENT".to_vec();
                        for v in [mode, size as u32, t as u32, name.len() as u32] {
                            msg.extend_from_slice(&v.to_le_bytes());
                        }
                        msg.extend_from_slice(name.as_bytes());
                        conn.write_all(&msg)?;
                    }
                }
                conn.write_all(b"DONE\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0")?;
            }
            b"LIS2" => {
                let p = st.path(&arg);
                if p.is_dir() {
                    let mut children: Vec<_> =
                        std::fs::read_dir(&p)?.flatten().map(|e| e.path()).collect();
                    children.sort();
                    for child in children {
                        let name = child.file_name().unwrap().to_string_lossy().into_owned();
                        let child_arg = format!("{}/{}", arg.trim_end_matches('/'), name);
                        let (mode, size, t) = stat_of(st, &child_arg, &child);
                        let mut msg = Vec::with_capacity(76 + name.len());
                        push_stat_v2(&mut msg, b"DNT2", 0, mode, size, t);
                        msg.extend_from_slice(&(name.len() as u32).to_le_bytes());
                        msg.extend_from_slice(name.as_bytes());
                        conn.write_all(&msg)?;
                    }
                }
                let mut done = [0u8; 76];
                done[..4].copy_from_slice(b"DONE");
                conn.write_all(&done)?;
            }
            b"SEND" | b"SND2" => {
                let (path, mode, flags) = if word == b"SND2" {
                    let more = exact(conn, 12)?;
                    (arg.clone(), u32_at(&more, 4), u32_at(&more, 8))
                } else {
                    let (path, mode) = arg.rsplit_once(',').unwrap_or((&arg, "0"));
                    (path.to_string(), mode.parse().unwrap_or(0), 0)
                };
                st.modes.lock().unwrap().insert(path.clone(), mode & 0o7777);
                let mut data = Vec::new();
                loop {
                    let w = exact(conn, 4)?;
                    let m = read_u32(conn)?;
                    if w == b"DATA" {
                        data.extend(exact(conn, m as usize)?);
                    } else if w == b"DONE" {
                        let target = st.path(&path);
                        if path.starts_with("/data/local/tmp/") {
                            std::fs::create_dir_all(target.parent().unwrap_or(&st.root))?; // every device has it
                        }
                        let folder = path.rsplit_once('/').map_or("", |(f, _)| f);
                        if st.adb_made.lock().unwrap().contains(folder) {
                            let why = "remote fchown failed: Operation not permitted";
                            let mut msg = b"FAIL".to_vec();
                            msg.extend_from_slice(&(why.len() as u32).to_le_bytes());
                            msg.extend_from_slice(why.as_bytes());
                            conn.write_all(&msg)?;
                            break;
                        }
                        if !target.parent().is_some_and(Path::is_dir) {
                            let why = format!("{path}: no such folder");
                            let mut msg = b"FAIL".to_vec();
                            msg.extend_from_slice(&(why.len() as u32).to_le_bytes());
                            msg.extend_from_slice(why.as_bytes());
                            conn.write_all(&msg)?;
                            break;
                        }
                        if flags & 4 != 0 {
                            st.compressed.fetch_add(1, Ordering::SeqCst);
                        }
                        let body = if flags & 4 != 0 && !data.is_empty() {
                            zstd::decode_all(&data[..])?
                        } else {
                            data
                        };
                        std::fs::write(&target, body)?;
                        if !st.ignore_mtime.load(Ordering::SeqCst) {
                            set_mtime(&target, m as u64);
                        }
                        conn.write_all(b"OKAY\0\0\0\0")?;
                        break;
                    }
                }
            }
            b"RECV" | b"RCV2" => {
                let flags = if word == b"RCV2" {
                    u32_at(&exact(conn, 8)?, 4)
                } else {
                    0
                };
                let p = st.path(&arg);
                if !p.is_file() {
                    let why = format!("remote object '{arg}' does not exist");
                    let mut msg = b"FAIL".to_vec();
                    msg.extend_from_slice(&(why.len() as u32).to_le_bytes());
                    msg.extend_from_slice(why.as_bytes());
                    conn.write_all(&msg)?;
                    continue;
                }
                let mut data = std::fs::read(&p)?;
                if flags & 4 != 0 {
                    st.compressed.fetch_add(1, Ordering::SeqCst);
                    data = zstd::encode_all(&data[..], 3)?;
                }
                for chunk in data.chunks(64 * 1024) {
                    let mut msg = b"DATA".to_vec();
                    msg.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
                    msg.extend_from_slice(chunk);
                    conn.write_all(&msg)?;
                }
                conn.write_all(b"DONE\0\0\0\0")?;
            }
            _ => return Ok(()),
        }
    }
}

// -- the device's file commands ----------------------------------------------------------------------------------------------

fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    if src.is_dir() {
        std::fs::create_dir(dst)?;
        for e in std::fs::read_dir(src)?.flatten() {
            copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
    } else {
        std::fs::copy(src, dst)?;
        set_mtime(dst, mtime(src) as u64);
    }
    Ok(())
}

fn hex_sha(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A shell handler for the file commands transfers and saves run on the fake's folder; other commands go to `other`. Commands
/// joined with && run one after another while each succeeds.
pub fn files(fake: &Arc<State>, other: Option<Shell>) -> Shell {
    let st = fake.clone();
    let one = move |serial: &str, w: &[String]| -> Reply {
        let (cmd, args) = (w[0].as_str(), &w[1..]);
        let p = |a: &str| st.path(a);
        match cmd {
            "mkdir" if args.first().map(String::as_str) == Some("-p") => {
                for a in &args[1..] {
                    let _ = std::fs::create_dir_all(p(a));
                }
                Reply::out("")
            }
            "test" if args.len() == 2 && args[0] == "-d" => {
                Reply::new("", "", u8::from(!p(&args[1]).is_dir()))
            }
            "cp" if args.first().map(String::as_str) == Some("-a") => {
                match copy_tree(&p(&args[1]), &p(&args[2])) {
                    Ok(()) => Reply::out(""),
                    Err(e) => Reply::new("", format!("cp: {e}\n"), 1),
                }
            }
            "cp" if args.len() == 2 => {
                let missing = if p(&args[0]).is_file() {
                    &args[1]
                } else {
                    &args[0]
                };
                match std::fs::copy(p(&args[0]), p(&args[1])) {
                    Ok(_) => Reply::out(""),
                    Err(_) => {
                        Reply::new("", format!("cp: {missing}: No such file or directory\n"), 1)
                    }
                }
            }
            "date" if args.first().map(String::as_str) == Some("+%s") => {
                Reply::out(format!("{}\n", now() as i64 + *st.clock.lock().unwrap()))
            }
            "rm" => {
                for a in args.iter().filter(|a| !a.starts_with('-')) {
                    let t = p(a);
                    let _ = if t.is_dir() {
                        std::fs::remove_dir_all(&t)
                    } else {
                        std::fs::remove_file(&t)
                    };
                }
                Reply::out("")
            }
            "chmod" => {
                for a in &args[1..] {
                    if !p(a).exists() {
                        return Reply::new(
                            "",
                            format!("chmod: {a}: No such file or directory\n"),
                            1,
                        );
                    }
                    st.modes
                        .lock()
                        .unwrap()
                        .insert(a.clone(), u32::from_str_radix(&args[0], 8).unwrap_or(0));
                }
                Reply::out("")
            }
            "mv" => {
                let a: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
                match std::fs::rename(p(a[0]), p(a[1])) {
                    Ok(()) => Reply::out(""),
                    Err(e) => Reply::new("", format!("mv: {e}\n"), 1),
                }
            }
            "sha256sum" => {
                let (mut out, mut err) = (String::new(), String::new());
                let denied = st.denied.lock().unwrap().clone();
                for a in args {
                    let t = p(a);
                    if denied.contains(a) {
                        err += &format!("sha256sum: {a}: Permission denied\n");
                    } else if t.is_file() {
                        out +=
                            &format!("{}  {a}\n", hex_sha(&std::fs::read(&t).unwrap_or_default()));
                    } else {
                        err += &format!("sha256sum: {a}: No such file or directory\n");
                    }
                }
                let code = u8::from(!err.is_empty());
                Reply::new(out, err, code)
            }
            "df" => {
                let k = st.free() / 1024;
                Reply::out(format!(
                    "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/fuse {} {k} {k} 50% /storage/emulated\n",
                    k * 2
                ))
            }
            "dumpsys" if args.first().map(String::as_str) == Some("battery") => {
                let (level, status) = *st.battery.lock().unwrap();
                Reply::out(format!(
                    "Current Battery Service state:\n  USB powered: true\n  status: {status}\n  level: {level}\n"
                ))
            }
            _ => match &other {
                Some(o) => o(serial, &words::join(w)),
                None => Reply::new("", format!("{cmd}: not known\n"), 127),
            },
        }
    };
    Arc::new(move |serial: &str, command: &str| {
        let mut result = Reply::out("");
        for part in command.split(" && ") {
            let w = words::split(part).unwrap_or_default();
            if w.is_empty() {
                continue;
            }
            result = one(serial, &w);
            if result.code != 0 {
                break;
            }
        }
        result
    })
}

// -- a device's toybox, answered from the folder -----------------------------------------------------------------------------

/// `fnmatch.fnmatchcase`: `*`, `?` and `[...]`.
pub fn fnmatch(name: &str, pattern: &str) -> bool {
    fn go(n: &[char], p: &[char]) -> bool {
        match p.first() {
            None => n.is_empty(),
            Some('*') => (0..=n.len()).any(|i| go(&n[i..], &p[1..])),
            Some('?') => !n.is_empty() && go(&n[1..], &p[1..]),
            Some('[') => {
                let Some(end) = p.iter().skip(1).position(|c| *c == ']').map(|i| i + 1) else {
                    return n.first() == Some(&'[') && go(&n[1..], &p[1..]);
                };
                let Some(c) = n.first() else { return false };
                let (neg, set) = match p[1] {
                    '!' => (true, &p[2..end]),
                    _ => (false, &p[1..end]),
                };
                let mut hit = false;
                let mut i = 0;
                while i < set.len() {
                    if i + 2 < set.len() && set[i + 1] == '-' {
                        hit |= set[i] <= *c && *c <= set[i + 2];
                        i += 3;
                    } else {
                        hit |= set[i] == *c;
                        i += 1;
                    }
                }
                hit != neg && go(&n[1..], &p[end + 1..])
            }
            Some(x) => n.first() == Some(x) && go(&n[1..], &p[1..]),
        }
    }
    go(
        &name.chars().collect::<Vec<_>>(),
        &pattern.chars().collect::<Vec<_>>(),
    )
}

fn tree_size(p: &Path) -> u64 {
    if p.is_file() {
        return std::fs::metadata(p).map_or(0, |m| m.len());
    }
    std::fs::read_dir(p)
        .map(|r| r.flatten().map(|e| tree_size(&e.path())).sum())
        .unwrap_or(0)
}

fn walk_files(base: &Path, rel: &str, out: &mut Vec<(String, PathBuf)>) {
    let mut children: Vec<_> = std::fs::read_dir(base.join(rel))
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    children.sort();
    for name in children {
        let sub = if rel.is_empty() {
            name
        } else {
            format!("{rel}/{name}")
        };
        let p = base.join(&sub);
        if p.is_dir() {
            walk_files(base, &sub, out);
        } else {
            out.push((sub, p));
        }
    }
}

/// Shell commands answered from the folder that stands for the device's storage: cat, find (names, -path and hidden-folder prunes,
/// -maxdepth, -type f -exec stat), grep -H '', du -sk, df -k, stat -c and dumpsys battery, and the app's side of the control
/// interface (pidof <package>:game, am start writes status.json with last_result as the app does).
pub struct FolderShell {
    pub root: PathBuf,
    /// What the app writes into status.json at each command; None: an app that never answers.
    pub status: Mutex<Option<Value>>,
    pub package: String,
    pub game: AtomicBool,
    pub free: u64,
    pub size: u64,
    pub battery: Mutex<Vec<(String, String)>>,
}

impl FolderShell {
    pub fn new(root: &Path, status: Option<Value>, package: &str, game: bool) -> Arc<Self> {
        Arc::new(Self {
            root: root.to_path_buf(),
            status: Mutex::new(status),
            package: package.to_string(),
            game: AtomicBool::new(game),
            free: 20 << 30,
            size: 64 << 30,
            battery: Mutex::new(vec![
                ("level".into(), "80".into()),
                ("status".into(), "2".into()),
                ("USB powered".into(), "true".into()),
            ]),
        })
    }

    pub fn path(&self, device_path: &str) -> PathBuf {
        self.root.join(device_path.trim_start_matches('/'))
    }

    /// As a shell handler.
    pub fn shell(self: &Arc<Self>) -> Shell {
        let me = self.clone();
        Arc::new(move |serial: &str, command: &str| me.call(serial, command))
    }

    pub fn call(&self, _serial: &str, command: &str) -> Reply {
        let w = words::split(&command.replace(" 2>/dev/null", "")).unwrap_or_default();
        let Some(first) = w.first() else {
            return Reply::out("");
        };
        match first.as_str() {
            "pidof" => {
                if self.game.load(Ordering::SeqCst) && w[1] == format!("{}:game", self.package) {
                    Reply::out("1635\n")
                } else {
                    Reply::new("", "", 1)
                }
            }
            "am" => {
                let extras: Map<String, Value> = w[5..]
                    .chunks(3)
                    .filter(|c| c.len() >= 2)
                    .map(|c| (c[0].clone(), Value::String(c[1].clone())))
                    .collect();
                if let Some(Value::Object(status)) = self.status.lock().unwrap().clone() {
                    let f = self.path(&format!(
                        "/storage/emulated/0/Android/data/{}/files/ctl/status.json",
                        self.package
                    ));
                    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
                    let mut doc = status;
                    doc.insert(
                        "last_result".into(),
                        json!({"id": extras.get("id"), "cmd": extras.get("cmd"), "ok": true, "pending": false}),
                    );
                    std::fs::write(f, serde_json::to_string(&doc).unwrap()).unwrap();
                }
                Reply::out("Starting: Intent { cmp=... }\n")
            }
            "cat" => {
                let p = self.path(&w[1]);
                match std::fs::read_to_string(&p) {
                    Ok(text) if p.is_file() => Reply::out(text),
                    _ => Reply::new("", format!("cat: {}: No such file or directory\n", w[1]), 1),
                }
            }
            "grep" => {
                let mut out = String::new();
                for name in &w[3..] {
                    if let Ok(text) = std::fs::read_to_string(self.path(name)) {
                        for line in text.lines() {
                            out += &format!("{name}:{line}\n");
                        }
                    }
                }
                let code = u8::from(out.is_empty());
                Reply::new(out, "", code)
            }
            "du" => {
                let mut out = String::new();
                for name in &w[2..] {
                    let p = self.path(name);
                    if p.exists() {
                        out += &format!("{}\t{name}\n", tree_size(&p).div_ceil(1024));
                    }
                }
                Reply::out(out)
            }
            "df" => {
                let mut out = "Filesystem 1K-blocks Used Available Use% Mounted on\n".to_string();
                for name in &w[2..] {
                    out += &format!(
                        "/dev/fuse {} {} {} 69% {name}\n",
                        self.size >> 10,
                        (self.size - self.free) >> 10,
                        self.free >> 10
                    );
                }
                Reply::out(out)
            }
            "stat" => {
                let mut out = String::new();
                for name in &w[3..] {
                    let p = self.path(name);
                    if p.exists() {
                        let size = if p.is_file() { tree_size(&p) } else { 4096 };
                        out += &format!("{size} {} {name}\n", mtime(&p));
                    }
                }
                Reply::out(out)
            }
            "dumpsys" => {
                let mut out = "Current Battery Service state:\n".to_string();
                for (k, v) in self.battery.lock().unwrap().iter() {
                    out += &format!("  {k}: {v}\n");
                }
                Reply::out(out)
            }
            "find" => Reply::out(self.find(&w)),
            other => Reply::new("", format!("{other}: not found\n"), 127),
        }
    }

    fn find(&self, w: &[String]) -> String {
        let i = w
            .iter()
            .skip(1)
            .position(|x| x.starts_with('-'))
            .map_or(w.len(), |i| i + 1);
        let (roots, rest) = (&w[1..i], &w[i..]);
        let mut out = String::new();
        if rest.len() >= 2 && rest[0] == "-type" && rest[1] == "f" {
            for root in roots {
                let base = self.path(root);
                let mut found = Vec::new();
                if base.is_dir() {
                    walk_files(&base, "", &mut found);
                }
                for (rel, p) in found {
                    out += &format!("{} {} {root}/{rel}\n", mtime(&p), tree_size(&p));
                }
            }
            return out;
        }
        let at = |word: &str| rest.iter().position(|x| x == word);
        let depth: usize = at("-maxdepth")
            .and_then(|j| rest[j + 1].parse().ok())
            .unwrap_or(1);
        let split = at("-prune").unwrap_or(rest.len());
        let after = |j: usize, word: &str| (rest[j] == word).then(|| rest[j + 1].clone());
        let prune_paths: Vec<String> = (0..split).filter_map(|j| after(j, "-path")).collect();
        let prune_names: Vec<String> = (0..split).filter_map(|j| after(j, "-name")).collect();
        let names: Vec<(bool, String)> = (split..rest.len().saturating_sub(1))
            .filter(|j| rest[*j] == "-name" || rest[*j] == "-iname")
            .map(|j| (rest[j] == "-iname", rest[j + 1].clone()))
            .collect();
        fn walk(
            me: &FolderShell,
            device: &str,
            level: usize,
            depth: usize,
            (prune_paths, prune_names, names): (&[String], &[String], &[(bool, String)]),
            out: &mut String,
        ) {
            let folder = me.path(device);
            let mut children: Vec<String> = std::fs::read_dir(&folder)
                .map(|r| {
                    r.flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            children.sort();
            for name in children {
                let path = format!("{device}/{name}");
                if prune_paths.contains(&path) || prune_names.iter().any(|n| fnmatch(&name, n)) {
                    continue;
                }
                if names.iter().any(|(ci, n)| {
                    fnmatch(
                        &if *ci {
                            name.to_lowercase()
                        } else {
                            name.clone()
                        },
                        n,
                    )
                }) {
                    *out += &format!("{path}\n");
                }
                if me.path(&path).is_dir() && level < depth {
                    walk(
                        me,
                        &path,
                        level + 1,
                        depth,
                        (prune_paths, prune_names, names),
                        out,
                    );
                }
            }
        }
        for root in roots {
            walk(
                self,
                root.trim_end_matches('/'),
                1,
                depth,
                (&prune_paths, &prune_names, &names),
                &mut out,
            );
        }
        out
    }
}

// -- the app's side of the control interface ---------------------------------------------------------------------------------

/// What [`FakeApp`] is like; tests change it while it runs.
pub struct AppState {
    pub game: bool,
    pub has_control: bool,
    pub front: String,
    /// What else the app writes into every status.json (folders, library).
    pub knows: Map<String, Value>,
}

/// The app's side of the control interface: am start writes status.json the way the app does.
pub struct FakeApp {
    pub root: PathBuf,
    pub package: String,
    pub status: PathBuf,
    pub app: Mutex<AppState>,
}

impl FakeApp {
    pub fn new(root: &Path, package: &str) -> Arc<Self> {
        let status = root
            .join(crate::control::app_dir(package).trim_start_matches('/'))
            .join("ctl")
            .join("status.json");
        Arc::new(Self {
            root: root.to_path_buf(),
            package: package.to_string(),
            status,
            app: Mutex::new(AppState {
                game: false,
                has_control: true,
                front: format!("{package}/dev.nxnative.android.MainActivity"),
                knows: Map::new(),
            }),
        })
    }

    pub fn set(&self, f: impl FnOnce(&mut AppState)) {
        f(&mut self.app.lock().unwrap());
    }

    /// As a shell handler.
    pub fn shell(self: &Arc<Self>) -> Shell {
        let me = self.clone();
        Arc::new(move |serial: &str, command: &str| me.call(serial, command))
    }

    pub fn call(&self, _serial: &str, command: &str) -> Reply {
        let w = words::split(command).unwrap_or_default();
        let app = self.app.lock().unwrap();
        let first = w.first().map(String::as_str).unwrap_or("");
        if w.len() >= 3 && w[..3] == ["pm", "list", "packages"] {
            return Reply::out(
                "package:dev.nxnative.android.test.peanuts\npackage:dev.nxnative.android.peanuts\npackage:com.other\n",
            );
        }
        if first == "dumpsys" {
            return Reply::out(format!(
                "    topResumedActivity=ActivityRecord{{428d399 u0 {} t16343}}\n",
                app.front
            ));
        }
        if first == "pidof" {
            return if app.game {
                Reply::out("1635\n")
            } else {
                Reply::new("", "", 1)
            };
        }
        if first == "cat" {
            let p = self.root.join(w[1].trim_start_matches('/'));
            return match std::fs::read_to_string(&p) {
                Ok(text) if p.is_file() => Reply::out(text),
                _ => Reply::new("", format!("cat: {}: No such file or directory\n", w[1]), 1),
            };
        }
        if w.len() >= 2 && w[..2] == ["am", "start"] {
            if !app.has_control {
                return Reply::new(
                    "",
                    format!(
                        "Error type 3\nError: Activity class {{{}}} does not exist.\n",
                        w[3]
                    ),
                    0,
                );
            }
            let extras: Vec<(String, String)> = w[5..]
                .chunks(3)
                .filter(|c| c.len() >= 2)
                .map(|c| (c[0].clone(), c[1].clone()))
                .collect();
            let get = |k: &str| {
                extras
                    .iter()
                    .find(|(key, _)| key == k)
                    .map(|(_, v)| v.clone())
            };
            let data: Map<String, Value> = extras
                .iter()
                .filter(|(k, _)| k != "id" && k != "cmd")
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect();
            let mut doc = Map::new();
            doc.insert("schema".into(), json!(1));
            doc.insert("app".into(), json!({"package": self.package}));
            for (k, v) in &app.knows {
                doc.insert(k.clone(), v.clone());
            }
            doc.insert(
                "last_result".into(),
                json!({"id": get("id"), "cmd": get("cmd"), "ok": true, "pending": false, "data": data}),
            );
            std::fs::create_dir_all(self.status.parent().unwrap()).unwrap();
            std::fs::write(&self.status, serde_json::to_string(&doc).unwrap()).unwrap();
            return Reply::out("Starting: Intent { cmp=... }\n");
        }
        Reply::new("", "unknown\n", 127)
    }
}

/// A file's time now, in seconds, for tests that move times.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
