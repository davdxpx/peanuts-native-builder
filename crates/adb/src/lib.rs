// Developed by @davdxpx
//! The adb server's own protocol on 127.0.0.1, without the adb program, and the Peanuts Native app's control interface.
//!
//! The adb program stops a server of another version when it starts, so a user with Android Studio or scrcpy open would lose their
//! devices. This crate only talks to the server that runs (port `ANDROID_ADB_SERVER_PORT`, default 5037), and
//! [`Adb::start_server`] starts the bundled one only when none answers, and [`Adb::stop_server`] stops only the server this client
//! started (leaving an already-running server alone).
//!
//! Protocol as adb's own docs describe it (SERVICES.TXT, SYNC.TXT): a host request is its length as four hex digits and the
//! request; the server answers OKAY or FAIL with a hex-length message. shell,v2 frames are one byte of kind (1 stdout, 2 stderr,
//! 3 exit code) and a little-endian length. sync messages are four letters and a little-endian length or value.

pub mod control;
#[cfg(feature = "fake")]
pub mod fake;
mod sync;
pub mod words;

pub use sync::{Entry, Progress, Stat, Sync};

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What went wrong on the way to a device. Every variant carries words for the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No server, a FAIL from the server or the device, a broken connection or a timeout; the text says which.
    Adb(String),
    /// The package manager refused the APK; the text is its answer (Failure [INSTALL_FAILED_...]).
    InstallFailed(String),
    /// A game runs on the device: the command was not sent.
    GameRunning(String),
    /// The app has no control interface (older than Peanuts Native 0.1.10, or not installed).
    NoControl(String),
    /// A progress callback asked to stop.
    Stopped,
}

impl Error {
    pub fn text(&self) -> &str {
        match self {
            Error::Adb(t)
            | Error::InstallFailed(t)
            | Error::GameRunning(t)
            | Error::NoControl(t) => t,
            Error::Stopped => "Stopped",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

fn broke(e: std::io::Error) -> Error {
    if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) {
        Error::Adb("adb took too long to answer.".into())
    } else if e.kind() == ErrorKind::UnexpectedEof {
        Error::Adb("adb closed the connection.".into())
    } else {
        Error::Adb(format!("The connection to adb broke ({e})."))
    }
}

/// One shell command's output: stdout, stderr and the exit code (None: the shell ended without one).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ShellResult {
    pub out: String,
    pub err: String,
    pub code: Option<u8>,
}

impl ShellResult {
    pub fn new(out: &str, err: &str, code: u8) -> Self {
        Self {
            out: out.into(),
            err: err.into(),
            code: Some(code),
        }
    }

    pub fn ok(&self) -> bool {
        self.code == Some(0)
    }
}

/// One connection the server sees: adb's name for it (the serial, or an address over Wi-Fi), the model's name, whether it may be
/// used (false: USB debugging is not allowed yet, or it is offline) and adb's state (device, unauthorized, offline, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub serial: String,
    pub name: String,
    pub ready: bool,
    pub state: String,
}

/// The devices `adb devices -l` lists.
pub fn parse_devices(text: &str) -> Vec<Connection> {
    text.lines()
        .filter(|line| !line.starts_with("List of") && !line.starts_with('*'))
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 2 {
                return None;
            }
            let name = f
                .iter()
                .find_map(|w| w.strip_prefix("model:"))
                .map(|m| m.replace('_', " "))
                .unwrap_or_else(|| f[0].to_string());
            // Linux without a udev rule for the device: "no permissions (missing udev rules? ...)"
            let state = if f[1] == "no" && f.get(2).is_some_and(|w| w.starts_with("permissions")) {
                "noperm"
            } else {
                f[1]
            };
            Some(Connection {
                serial: f[0].into(),
                name,
                ready: state == "device",
                state: state.into(),
            })
        })
        .collect()
}

/// The adb server on one port. Cheap to clone; what each device offers is asked once per client and its clones.
#[derive(Clone, Debug)]
pub struct Adb {
    port: u16,
    features: Arc<Mutex<HashMap<String, HashSet<String>>>>,
    started: Arc<Mutex<bool>>,
}

impl Default for Adb {
    fn default() -> Self {
        Self::new()
    }
}

/// The server's port from `ANDROID_ADB_SERVER_PORT`, 5037 without it.
pub fn port_from_env() -> u16 {
    std::env::var("ANDROID_ADB_SERVER_PORT")
        .ok()
        .and_then(|p| p.trim().parse().ok())
        .filter(|p| *p != 0)
        .unwrap_or(5037)
}

impl Adb {
    /// The server `ANDROID_ADB_SERVER_PORT` names, or 5037.
    pub fn new() -> Self {
        Self::at(port_from_env())
    }

    /// The server on this port.
    pub fn at(port: u16) -> Self {
        Self {
            port,
            features: Arc::default(),
            started: Arc::new(Mutex::new(false)),
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub(crate) fn connect(&self, timeout: Duration) -> Result<TcpStream> {
        let timeout = timeout.max(Duration::from_millis(1));
        let addr = SocketAddr::from(([127, 0, 0, 1], self.port));
        let s = TcpStream::connect_timeout(&addr, timeout).map_err(|e| {
            Error::Adb(format!(
                "No adb server answers on port {} ({e}).",
                self.port
            ))
        })?;
        let _ = s.set_nodelay(true);
        s.set_read_timeout(Some(timeout)).map_err(broke)?;
        s.set_write_timeout(Some(timeout)).map_err(broke)?;
        Ok(s)
    }

    /// A host request that answers with one block of text (host:version, host:devices-l, ...).
    pub fn host(&self, request: &str, timeout: Duration) -> Result<String> {
        let mut s = self.connect(timeout)?;
        ask(&mut s, request)?;
        hex_block(&mut s)
    }

    /// True when a server answers.
    pub fn running(&self) -> bool {
        self.host("host:version", Duration::from_secs(2)).is_ok()
    }

    /// True when a server answers. Starts the bundled adb's server only when none does; never stops or restarts an existing one.
    pub fn start_server(&self, adb_exe: Option<&Path>) -> bool {
        self.start_server_with(adb_exe, Duration::from_secs(10), run_start_server)
    }

    /// [`Adb::start_server`] with the way the program is run given: `launch(adb_exe, port, wait)` runs `adb -P <port> start-server`.
    pub fn start_server_with(
        &self,
        adb_exe: Option<&Path>,
        wait: Duration,
        launch: impl FnOnce(&Path, u16, Duration) -> bool,
    ) -> bool {
        let mut started = self.started.lock().expect("started");
        if self.running() {
            return true;
        }
        let Some(exe) = adb_exe.filter(|p| p.is_file()) else {
            return false;
        };
        if !launch(exe, self.port, wait) {
            return false;
        }
        let end = Instant::now() + wait;
        while Instant::now() < end {
            if self.running() {
                *started = true;
                return true;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        false
    }

    /// Stops the adb server if this client started it (via [`Adb::start_server`]). Never touches a server that was already running.
    /// Returns true if a stop was attempted on a server we started.
    pub fn stop_server(&self) -> bool {
        let mut started = self.started.lock().expect("started");
        if !*started {
            return false;
        }
        if let Ok(mut s) = self.connect(Duration::from_secs(2))
            && ask(&mut s, "host:kill").is_ok()
        {
            let mut drain = Vec::new();
            let _ = s.read_to_end(&mut drain);
            let end = Instant::now() + Duration::from_secs(2);
            while Instant::now() < end && self.running() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        *started = false;
        true
    }

    /// Drops cached device features and forgets whether this client started the server,
    /// so a server started later by another tool is left alone on exit.
    pub fn server_gone(&self) {
        self.features.lock().expect("features").clear();
        *self.started.lock().expect("started") = false;
    }

    /// The devices the server sees.
    pub fn devices(&self) -> Result<Vec<Connection>> {
        Ok(parse_devices(
            &self.host("host:devices-l", Duration::from_secs(10))?,
        ))
    }

    /// Calls `on_change` with the whole device list at once and after every change, until `stop()` is true. Runs until then: call it
    /// on a thread. Fails when the server goes away (the caller waits and tries again).
    pub fn track(
        &self,
        mut on_change: impl FnMut(Vec<Connection>),
        stop: impl Fn() -> bool,
    ) -> Result<()> {
        let mut s = self.connect(Duration::from_secs(10))?;
        ask(&mut s, "host:track-devices-l")?;
        while !stop() {
            if wait_readable(&s, Duration::from_millis(500))? {
                s.set_read_timeout(Some(Duration::from_secs(10)))
                    .map_err(broke)?;
                on_change(parse_devices(&hex_block(&mut s)?));
            }
        }
        Ok(())
    }

    /// One shell command on the device (shell,v2: stdout, stderr and the exit code apart). Fails after `timeout`.
    pub fn shell(&self, serial: &str, command: &str, timeout: Duration) -> Result<ShellResult> {
        let deadline = Instant::now() + timeout;
        let mut s = self.connect(timeout)?;
        ask(&mut s, &format!("host:transport:{serial}"))?;
        ask(&mut s, &format!("shell,v2,raw:{command}"))?;
        let (mut out, mut err, mut code) = (Vec::new(), Vec::new(), None);
        loop {
            let now = Instant::now();
            if now >= deadline {
                let cut: String = command.chars().take(80).collect();
                return Err(Error::Adb(format!(
                    "The device took longer than {:.0} s: {cut}",
                    timeout.as_secs_f64()
                )));
            }
            let left = deadline - now;
            s.set_read_timeout(Some(left)).map_err(broke)?;
            let mut head = [0u8; 5];
            match s.peek(&mut head) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => {
                    let cut: String = command.chars().take(80).collect();
                    return Err(Error::Adb(format!(
                        "The device took longer than {:.0} s: {cut}",
                        timeout.as_secs_f64()
                    )));
                }
                Err(e) => return Err(broke(e)),
            }
            exact(&mut s, &mut head)?;
            let body = exact_vec(
                &mut s,
                u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize,
            )?;
            match head[0] {
                1 => out.extend_from_slice(&body),
                2 => err.extend_from_slice(&body),
                3 => {
                    code = body.first().copied();
                    break;
                }
                _ => {}
            }
        }
        Ok(ShellResult {
            out: String::from_utf8_lossy(&out).into_owned(),
            err: String::from_utf8_lossy(&err).into_owned(),
            code,
        })
    }

    /// Installs an APK, or updates the app in place keeping its data, as adb install does: the package manager reads the file from
    /// this connection (exec:cmd package install -r -S <size>). Returns its answer ("Success"); [`Error::InstallFailed`] with its
    /// words otherwise. Nothing here uninstalls or downgrades: an app signed with another key stays as it is
    /// (INSTALL_FAILED_UPDATE_INCOMPATIBLE).
    pub fn install(&self, serial: &str, apk: &Path, timeout: Duration) -> Result<String> {
        let size = std::fs::metadata(apk)
            .map_err(|e| Error::Adb(format!("{} cannot be read ({e}).", apk.display())))?
            .len();
        let mut s = self.connect(timeout)?;
        ask(&mut s, &format!("host:transport:{serial}"))?;
        ask(&mut s, &format!("exec:cmd package install -r -S {size}"))?;
        let mut answer = Vec::new();
        let sent = (|| -> std::io::Result<()> {
            let mut f = std::fs::File::open(apk)?;
            std::io::copy(&mut f, &mut s)?;
            s.read_to_end(&mut answer)?; // the answer, until the device closes the connection
            Ok(())
        })();
        if let Err(e) = sent {
            return Err(
                if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) {
                    Error::Adb("The device took too long to install the app.".into())
                } else {
                    Error::Adb(format!("The connection to adb broke ({e})."))
                },
            );
        }
        let text = String::from_utf8_lossy(&answer).trim().to_string();
        if text.lines().last().unwrap_or("").trim() != "Success" {
            return Err(Error::InstallFailed(if text.is_empty() {
                "The device gave no answer to the install.".into()
            } else {
                text
            }));
        }
        Ok(text)
    }

    /// A shell command that goes on (logcat): `on_out` gets its stdout as it comes, until it ends or `stop()` is true. Closing the
    /// connection ends the command on the device. Returns its exit code, None when it was stopped. Call it on a thread.
    pub fn stream(
        &self,
        serial: &str,
        command: &str,
        mut on_out: impl FnMut(&str),
        stop: impl Fn() -> bool,
        timeout: Duration,
    ) -> Result<Option<u8>> {
        let mut s = self.connect(timeout)?;
        ask(&mut s, &format!("host:transport:{serial}"))?;
        ask(&mut s, &format!("shell,v2,raw:{command}"))?;
        let mut cut = Vec::new(); // a character may be cut between two frames
        let result = (|| {
            while !stop() {
                if !wait_readable(&s, Duration::from_millis(250))? {
                    continue;
                }
                let mut head = [0u8; 5];
                match s.peek(&mut head) {
                    Ok(0) => return Ok(None), // closed without an exit code
                    Ok(_) => {}
                    Err(e) => return Err(broke(e)),
                }
                s.set_read_timeout(Some(timeout)).map_err(broke)?;
                exact(&mut s, &mut head)?;
                let body = exact_vec(
                    &mut s,
                    u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize,
                )?;
                match head[0] {
                    1 => {
                        cut.extend_from_slice(&body);
                        let text = take_utf8(&mut cut);
                        if !text.is_empty() {
                            on_out(&text);
                        }
                    }
                    3 => return Ok(body.first().copied()),
                    _ => {}
                }
            }
            Ok(None)
        })();
        let _ = s.shutdown(Shutdown::Both);
        result
    }

    /// What the server and the device both offer (sendrecv_v2, sendrecv_v2_zstd, shell_v2, ...), asked once per device.
    pub fn features(&self, serial: &str) -> Result<HashSet<String>> {
        if let Some(found) = self.features.lock().expect("features").get(serial) {
            return Ok(found.clone());
        }
        let t = Duration::from_secs(10);
        let split = |s: String| s.split(',').map(str::to_string).collect::<HashSet<_>>();
        let device = split(self.host(&format!("host-serial:{serial}:features"), t)?);
        let both = match self.host("host:host-features", t) {
            Ok(host) => device.intersection(&split(host)).cloned().collect(),
            Err(_) => HashSet::new(), // a server too old to say what it offers: the first protocol only
        };
        self.features
            .lock()
            .expect("features")
            .insert(serial.to_string(), both.clone());
        Ok(both)
    }

    /// One sync: connection for many files in a row. `compress: false` sends and fetches without zstd even where the device
    /// offers it.
    pub fn sync(&self, serial: &str, timeout: Duration, compress: bool) -> Result<Sync> {
        Sync::open(self, serial, timeout, compress)
    }

    /// (mode, size, mtime) of a device path, None when it is not there.
    pub fn stat(&self, serial: &str, path: &str) -> Result<Option<Stat>> {
        self.sync(serial, Duration::from_secs(10), true)?.stat(path)
    }

    /// Each entry in a device folder, without . and ..
    pub fn listdir(&self, serial: &str, path: &str) -> Result<Vec<Entry>> {
        self.sync(serial, Duration::from_secs(30), true)?
            .listdir(path)
    }

    /// One file; see [`Sync::push`]. Many files go faster through one Sync.
    pub fn push(
        &self,
        serial: &str,
        local: &Path,
        remote: &str,
        mode: u32,
        progress: Progress<'_>,
    ) -> Result<()> {
        self.sync(serial, Duration::from_secs(60), true)?
            .push(local, remote, mode, progress)
    }

    /// One file; see [`Sync::pull`].
    pub fn pull(
        &self,
        serial: &str,
        remote: &str,
        local: &Path,
        progress: Progress<'_>,
    ) -> Result<()> {
        self.sync(serial, Duration::from_secs(60), true)?
            .pull(remote, local, progress)
    }
}

fn run_start_server(exe: &Path, port: u16, wait: Duration) -> bool {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["-P", &port.to_string(), "start-server"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let end = Instant::now() + wait + Duration::from_secs(20);
    while Instant::now() < end {
        if let Ok(Some(status)) = child.try_wait() {
            return status.success();
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    false
}

/// The whole UTF-8 characters at the front of `bytes`, taken out; a cut character stays for the next frame. Bytes that can never
/// be UTF-8 become U+FFFD.
fn take_utf8(bytes: &mut Vec<u8>) -> String {
    let mut text = String::new();
    loop {
        match std::str::from_utf8(bytes) {
            Ok(s) => {
                text.push_str(s);
                bytes.clear();
                return text;
            }
            Err(e) => {
                let good = e.valid_up_to();
                text.push_str(std::str::from_utf8(&bytes[..good]).expect("checked"));
                match e.error_len() {
                    Some(bad) => {
                        text.push('\u{FFFD}');
                        bytes.drain(..good + bad);
                    }
                    None => {
                        bytes.drain(..good);
                        return text;
                    }
                }
            }
        }
    }
}

/// True when data (or the end) can be read within `wait`.
fn wait_readable(s: &TcpStream, wait: Duration) -> Result<bool> {
    s.set_read_timeout(Some(wait)).map_err(broke)?;
    let mut one = [0u8; 1];
    match s.peek(&mut one) {
        Ok(_) => Ok(true),
        Err(e) if matches!(e.kind(), ErrorKind::TimedOut | ErrorKind::WouldBlock) => Ok(false),
        Err(e) => Err(broke(e)),
    }
}

pub(crate) fn exact(s: &mut impl Read, buf: &mut [u8]) -> Result<()> {
    s.read_exact(buf).map_err(broke)
}

const MAX_FRAME: usize = 64 * 1024 * 1024;

pub(crate) fn exact_vec(s: &mut impl Read, n: usize) -> Result<Vec<u8>> {
    if n > MAX_FRAME {
        return Err(Error::Adb(format!(
            "adb sent an oversized frame ({n} bytes)."
        )));
    }
    let mut buf = vec![0u8; n];
    exact(s, &mut buf)?;
    Ok(buf)
}

fn hex_block(s: &mut impl Read) -> Result<String> {
    let mut head = [0u8; 4];
    exact(s, &mut head)?;
    let n = std::str::from_utf8(&head)
        .ok()
        .and_then(|h| usize::from_str_radix(h, 16).ok())
        .ok_or_else(|| {
            Error::Adb(format!(
                "adb answered {:?}.",
                String::from_utf8_lossy(&head)
            ))
        })?;
    Ok(String::from_utf8_lossy(&exact_vec(s, n)?).into_owned())
}

/// Sends one request and takes the server's OKAY; a FAIL becomes an error with the server's words.
pub(crate) fn ask(s: &mut TcpStream, request: &str) -> Result<()> {
    let body = request.as_bytes();
    let mut msg = format!("{:04x}", body.len()).into_bytes();
    msg.extend_from_slice(body);
    s.write_all(&msg)
        .map_err(|e| Error::Adb(format!("The connection to adb broke ({e}).")))?;
    let mut status = [0u8; 4];
    exact(s, &mut status)?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => Err(Error::Adb(hex_block(s)?)),
        other => {
            let what = request.split(':').nth(1).unwrap_or(request);
            Err(Error::Adb(format!(
                "adb answered {:?} to {what}.",
                String::from_utf8_lossy(other)
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_lines() {
        let found = parse_devices(
            "List of devices attached\n7f4b4626\tdevice product:kalama model:AYN_Thor device:kalama transport_id:1\n\
             R5CT\tunauthorized transport_id:2\n\
             0123456789ABCDEF\tno permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html] usb:1-1 transport_id:3\n\
             * daemon started\n\n",
        );
        let got: Vec<_> = found
            .iter()
            .map(|d| {
                (
                    d.serial.as_str(),
                    d.name.as_str(),
                    d.ready,
                    d.state.as_str(),
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("7f4b4626", "AYN Thor", true, "device"),
                ("R5CT", "R5CT", false, "unauthorized"),
                ("0123456789ABCDEF", "0123456789ABCDEF", false, "noperm")
            ]
        );
    }

    #[test]
    fn utf8_cut_between_frames() {
        let mut cut = "é".as_bytes()[..1].to_vec();
        assert_eq!(take_utf8(&mut cut), "");
        cut.extend_from_slice(&"é".as_bytes()[1..]);
        cut.push(b'x');
        assert_eq!(take_utf8(&mut cut), "éx");
        let mut bad = vec![0xff, b'a'];
        assert_eq!(take_utf8(&mut bad), "\u{FFFD}a");
    }
}
