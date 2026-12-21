// Developed by @davdxpx
//! sync: files. sendrecv_v2 (SYNC.TXT, file_sync_protocol.h): SND2 + path, then SND2 + mode + flags; RCV2 + path, then RCV2 + flags.
//! The DATA blocks then carry one compressed stream (flag 4: zstd), still at most 64 KiB each. Used only when the server and the
//! device both list the feature; otherwise SEND "path,mode" and RECV as before.

use crate::{Adb, Error, Result, ask, exact, exact_vec};
use std::fs::File;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// sync DATA may carry at most 64 KiB.
pub const CHUNK: usize = 64 * 1024;
/// DATA blocks go out in one write of about this size: far fewer system calls than one per block.
pub const BATCH: usize = 1024 * 1024;
const ZSTD: u32 = 4;
const S_IFMT: u32 = 0o170000;

/// Gets the bytes of the file done so far; an error stops the copy.
pub type Progress<'a> = Option<&'a mut dyn FnMut(u64) -> Result<()>>;

/// A device path as sync's STAT / LST2 sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub mode: u32,
    pub size: u64,
    pub mtime: u64,
}

impl Stat {
    pub fn is_dir(&self) -> bool {
        self.mode & S_IFMT == 0o040000
    }

    pub fn is_file(&self) -> bool {
        self.mode & S_IFMT == 0o100000
    }
}

/// One entry of a device folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub stat: Stat,
}

/// One sync: connection for many files in a row (no new connection per file). Closed with QUIT when dropped.
pub struct Sync {
    s: TcpStream,
    v2: bool,
    stat_v2: bool,
    ls_v2: bool,
    zstd: bool,
}

fn put_u32(out: &mut Vec<u8>, v: u32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes([
        b[at],
        b[at + 1],
        b[at + 2],
        b[at + 3],
        b[at + 4],
        b[at + 5],
        b[at + 6],
        b[at + 7],
    ])
}

fn i64_at(b: &[u8], at: usize) -> i64 {
    i64::from_le_bytes([
        b[at],
        b[at + 1],
        b[at + 2],
        b[at + 3],
        b[at + 4],
        b[at + 5],
        b[at + 6],
        b[at + 7],
    ])
}

fn word(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..4]).into_owned()
}

fn io(e: std::io::Error) -> Error {
    Error::Adb(format!("The copy to the device broke ({e})."))
}

impl Sync {
    pub(crate) fn open(adb: &Adb, serial: &str, timeout: Duration, compress: bool) -> Result<Self> {
        let offered = adb.features(serial)?;
        let v2 = offered.contains("sendrecv_v2");
        let stat_v2 = offered.contains("stat_v2");
        let ls_v2 = offered.contains("ls_v2");
        let zstd = v2 && compress && offered.contains("sendrecv_v2_zstd");
        let mut s = adb.connect(timeout)?;
        ask(&mut s, &format!("host:transport:{serial}"))?;
        ask(&mut s, "sync:")?;
        Ok(Self {
            s,
            v2,
            stat_v2,
            ls_v2,
            zstd,
        })
    }

    /// Whether files go with zstd on this connection.
    pub fn compressed(&self) -> bool {
        self.zstd
    }

    fn say(&mut self, w: &[u8; 4], payload: &[u8]) -> Result<()> {
        let mut msg = w.to_vec();
        put_u32(&mut msg, payload.len() as u32);
        msg.extend_from_slice(payload);
        self.s.write_all(&msg).map_err(io)
    }

    fn fail(&mut self, length: u32) -> Error {
        match exact_vec(&mut self.s, length as usize) {
            Ok(why) => Error::Adb(String::from_utf8_lossy(&why).into_owned()),
            Err(e) => e,
        }
    }

    /// (mode, size, mtime) of a device path, None when it is not there.
    pub fn stat(&mut self, path: &str) -> Result<Option<Stat>> {
        if self.stat_v2 {
            self.say(b"LST2", path.as_bytes())?;
            let mut answer = [0u8; 72];
            exact(&mut self.s, &mut answer)?;
            if &answer[..4] != b"LST2" {
                return Err(Error::Adb(format!(
                    "adb answered {:?} to LST2.",
                    word(&answer)
                )));
            }
            let err = u32_at(&answer, 4);
            let mode = u32_at(&answer, 24);
            if err != 0 || mode == 0 {
                return Ok(None);
            }
            return Ok(Some(Stat {
                mode,
                size: u64_at(&answer, 40),
                mtime: i64_at(&answer, 56).max(0) as u64,
            }));
        }
        self.say(b"STAT", path.as_bytes())?;
        let mut answer = [0u8; 16];
        exact(&mut self.s, &mut answer)?;
        if &answer[..4] != b"STAT" {
            return Err(Error::Adb(format!(
                "adb answered {:?} to STAT.",
                word(&answer)
            )));
        }
        let st = Stat {
            mode: u32_at(&answer, 4),
            size: u32_at(&answer, 8) as u64,
            mtime: u32_at(&answer, 12) as u64,
        };
        Ok((st.mode != 0).then_some(st))
    }

    /// Each entry in a device folder, without . and ..
    pub fn listdir(&mut self, path: &str) -> Result<Vec<Entry>> {
        let mut found = Vec::new();
        if self.ls_v2 {
            self.say(b"LIS2", path.as_bytes())?;
            loop {
                let mut head = [0u8; 8];
                exact(&mut self.s, &mut head)?;
                match &head[..4] {
                    b"FAIL" => return Err(self.fail(u32_at(&head, 4))),
                    b"DONE" => {
                        let mut rest = [0u8; 68];
                        exact(&mut self.s, &mut rest)?;
                        return Ok(found);
                    }
                    b"DNT2" => {}
                    _ => {
                        return Err(Error::Adb(format!(
                            "adb answered {:?} to LIS2.",
                            word(&head)
                        )));
                    }
                }
                let mut full = [0u8; 76];
                full[..8].copy_from_slice(&head);
                exact(&mut self.s, &mut full[8..])?;
                let err = u32_at(&full, 4);
                let mode = u32_at(&full, 24);
                let size = u64_at(&full, 40);
                let mtime = i64_at(&full, 56).max(0) as u64;
                let namelen = u32_at(&full, 72) as usize;
                let name = String::from_utf8_lossy(&exact_vec(&mut self.s, namelen)?).into_owned();
                if err == 0 && mode != 0 && name != "." && name != ".." {
                    found.push(Entry {
                        name,
                        stat: Stat { mode, size, mtime },
                    });
                }
            }
        }
        self.say(b"LIST", path.as_bytes())?;
        loop {
            let mut head = [0u8; 8];
            exact(&mut self.s, &mut head)?;
            match &head[..4] {
                b"FAIL" => return Err(self.fail(u32_at(&head, 4))),
                b"DONE" => {
                    let mut rest = [0u8; 12];
                    exact(&mut self.s, &mut rest)?;
                    return Ok(found);
                }
                b"DENT" => {}
                _ => {
                    return Err(Error::Adb(format!(
                        "adb answered {:?} to LIST.",
                        word(&head)
                    )));
                }
            }
            let mut full = [0u8; 20];
            full[..8].copy_from_slice(&head);
            exact(&mut self.s, &mut full[8..])?;
            let st = Stat {
                mode: u32_at(&full, 4),
                size: u32_at(&full, 8) as u64,
                mtime: u32_at(&full, 12) as u64,
            };
            let name =
                String::from_utf8_lossy(&exact_vec(&mut self.s, u32_at(&full, 16) as usize)?)
                    .into_owned();
            if name != "." && name != ".." {
                found.push(Entry { name, stat: st });
            }
        }
    }

    /// A PC file to a device path, with the file's own time. `progress` gets the bytes of the file read so far; an error from it
    /// stops the copy. A stopped or failed copy leaves the device file as adb leaves it: callers copy to a .tmp name and swap.
    pub fn push(
        &mut self,
        local: &Path,
        remote: &str,
        mode: u32,
        mut progress: Progress<'_>,
    ) -> Result<()> {
        let meta = std::fs::metadata(local).map_err(io)?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as u32);
        if self.v2 {
            self.say(b"SND2", remote.as_bytes())?;
            let mut second = b"SND2".to_vec();
            put_u32(&mut second, mode);
            put_u32(&mut second, if self.zstd { ZSTD } else { 0 });
            self.s.write_all(&second).map_err(io)?;
        } else {
            self.say(b"SEND", format!("{remote},{mode}").as_bytes())?;
        }
        let mut packer = if self.zstd {
            Some(zstd::stream::write::Encoder::new(Vec::new(), 1).map_err(io)?)
        } else {
            None
        };
        let mut out: Vec<u8> = Vec::with_capacity(BATCH + CHUNK + 16);
        let put = |s: &mut TcpStream, out: &mut Vec<u8>, data: &[u8]| -> Result<()> {
            for part in data.chunks(CHUNK) {
                out.extend_from_slice(b"DATA");
                put_u32(out, part.len() as u32);
                out.extend_from_slice(part);
            }
            if out.len() >= BATCH {
                s.write_all(out).map_err(io)?;
                out.clear();
            }
            Ok(())
        };
        let mut f = File::open(local).map_err(io)?;
        let mut chunk = vec![0u8; CHUNK];
        let mut read = 0u64;
        loop {
            let n = f.read(&mut chunk).map_err(io)?;
            if n == 0 {
                break;
            }
            match packer.as_mut() {
                Some(p) => {
                    p.write_all(&chunk[..n]).map_err(io)?;
                    let packed = std::mem::take(p.get_mut());
                    put(&mut self.s, &mut out, &packed)?;
                }
                None => put(&mut self.s, &mut out, &chunk[..n])?,
            }
            read += n as u64;
            if let Some(p) = progress.as_mut() {
                p(read)?;
            }
        }
        if let Some(p) = packer {
            let rest = p.finish().map_err(io)?;
            put(&mut self.s, &mut out, &rest)?;
        }
        out.extend_from_slice(b"DONE");
        put_u32(&mut out, mtime);
        self.s.write_all(&out).map_err(io)?;
        let prev_timeout = self.s.read_timeout().ok().flatten();
        let finish_timeout = Duration::from_secs(120);
        if prev_timeout.is_some_and(|t| t < finish_timeout) {
            let _ = self.s.set_read_timeout(Some(finish_timeout));
        }
        let mut answer = [0u8; 8];
        let read_res = exact(&mut self.s, &mut answer);
        let _ = self.s.set_read_timeout(prev_timeout);
        read_res?;
        match &answer[..4] {
            b"OKAY" => Ok(()),
            b"FAIL" => Err(self.fail(u32_at(&answer, 4))),
            _ => Err(Error::Adb(format!(
                "adb answered {:?} to SEND.",
                word(&answer)
            ))),
        }
    }

    /// A device file to the PC. It is written to `<local>.part` and takes the name only when it is whole. `progress` gets the bytes
    /// written so far; an error from it stops the copy.
    pub fn pull(&mut self, remote: &str, local: &Path, progress: Progress<'_>) -> Result<()> {
        let mut name = local.as_os_str().to_owned();
        name.push(".part");
        let part = PathBuf::from(name);
        let got = self.pull_to(remote, &part, progress);
        let got = got.and_then(|()| std::fs::rename(&part, local).map_err(io));
        let _ = std::fs::remove_file(&part);
        got
    }

    fn pull_to(&mut self, remote: &str, part: &Path, mut progress: Progress<'_>) -> Result<()> {
        if self.v2 {
            self.say(b"RCV2", remote.as_bytes())?;
            let mut second = b"RCV2".to_vec();
            put_u32(&mut second, if self.zstd { ZSTD } else { 0 });
            self.s.write_all(&second).map_err(io)?;
        } else {
            self.say(b"RECV", remote.as_bytes())?;
        }
        let file = Counting {
            f: File::create(part).map_err(io)?,
            n: 0,
        };
        let mut unpacker = None;
        let mut plain = None;
        if self.zstd {
            unpacker = Some(zstd::stream::write::Decoder::new(file).map_err(io)?);
        } else {
            plain = Some(file);
        }
        loop {
            let mut head = [0u8; 8];
            exact(&mut self.s, &mut head)?;
            let n = u32_at(&head, 4);
            match &head[..4] {
                b"DONE" => break,
                b"FAIL" => return Err(self.fail(n)),
                b"DATA" => {}
                _ => {
                    return Err(Error::Adb(format!(
                        "adb answered {:?} to RECV.",
                        word(&head)
                    )));
                }
            }
            let data = exact_vec(&mut self.s, n as usize)?;
            let done = match (unpacker.as_mut(), plain.as_mut()) {
                (Some(u), _) => {
                    u.write_all(&data).map_err(io)?;
                    u.flush().map_err(io)?;
                    u.get_ref().n
                }
                (None, Some(f)) => {
                    f.write_all(&data).map_err(io)?;
                    f.n
                }
                (None, None) => unreachable!("one writer"),
            };
            if let Some(p) = progress.as_mut() {
                p(done)?;
            }
        }
        match (unpacker, plain) {
            (Some(mut u), _) => {
                u.flush().map_err(io)?;
                u.into_inner().f.sync_all().map_err(io)
            }
            (None, Some(f)) => f.f.sync_all().map_err(io),
            (None, None) => Ok(()),
        }
    }
}

struct Counting {
    f: File,
    n: u64,
}

impl Write for Counting {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.f.write(buf)?;
        self.n += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.f.flush()
    }
}

impl Drop for Sync {
    fn drop(&mut self) {
        let _ = self.s.write_all(b"QUIT\0\0\0\0");
    }
}
