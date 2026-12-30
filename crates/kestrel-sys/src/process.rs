mod native;
#[cfg(test)]
mod tests;

use crate::{
    Error, Result,
    abi::*,
    poll::{PollItem, poll},
    retry,
    signal::SignalPipe,
    time::monotonic_raw,
};
use std::{
    collections::BTreeMap,
    ffi::{CString, OsStr},
    io::{PipeReader, PipeWriter, pipe},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::Path,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Signal {
    Hup = SIGHUP,
    Int = SIGINT,
    Quit = SIGQUIT,
    Kill = SIGKILL,
    Term = SIGTERM,
    Chld = SIGCHLD,
    Usr1 = SIGUSR1,
    Usr2 = SIGUSR2,
}
#[derive(Debug, Default)]
pub enum Io {
    #[default]
    Null,
    Pipe,
    Inherit,
    Fd(OwnedFd),
}

pub struct Spawn {
    program: CString,
    args: Vec<CString>,
    env: BTreeMap<Vec<u8>, CString>,
    bytes: usize,
    cwd: Option<CString>,
    session: bool,
    files: BTreeMap<i32, Io>,
}
fn absolute(path: &Path) -> Result<CString> {
    if !path.is_absolute() {
        return Err(Error::Invalid("absolute path"));
    }
    CString::new(path.as_os_str().as_bytes()).map_err(|_| Error::Invalid("path"))
}
const MAX_BYTES: usize = 512 * 1024;
impl Spawn {
    pub fn new(program: &Path) -> Result<Self> {
        let program = absolute(program)?;
        Ok(Self {
            program,
            args: Vec::new(),
            env: BTreeMap::new(),
            bytes: 0,
            cwd: None,
            session: false,
            files: BTreeMap::from([(0, Io::Null), (1, Io::Null), (2, Io::Null)]),
        })
    }
    pub fn arg(&mut self, arg: &OsStr) -> Result<&mut Self> {
        self.args([arg])
    }
    pub fn args(&mut self, args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Result<&mut Self> {
        let mut pending = Vec::new();
        let mut bytes = self.bytes;
        for arg in args {
            let raw = arg.as_ref().as_bytes();
            if self.args.len() + pending.len() >= 4096 || raw.len() > MAX_BYTES - bytes {
                return Err(Error::Limit("arguments"));
            }
            pending.push(CString::new(raw).map_err(|_| Error::Invalid("argument"))?);
            bytes += raw.len();
        }
        self.bytes = bytes;
        self.args.extend(pending);
        Ok(self)
    }
    pub fn env(&mut self, key: &OsStr, value: &OsStr) -> Result<&mut Self> {
        let key = key.as_bytes();
        let value = value.as_bytes();
        let len = key.len() + 1 + value.len();
        if self.env.len() >= 256 || len > MAX_BYTES - self.bytes {
            return Err(Error::Limit("environment"));
        }
        if key.is_empty() || key.contains(&b'=') || self.env.contains_key(key) {
            return Err(Error::Invalid("environment key"));
        }
        let entry =
            CString::new([key, b"=", value].concat()).map_err(|_| Error::Invalid("environment"))?;
        self.env.insert(key.to_vec(), entry);
        self.bytes += len;
        Ok(self)
    }
    pub fn cwd(&mut self, path: &Path) -> Result<&mut Self> {
        self.cwd = Some(absolute(path)?);
        Ok(self)
    }
    pub fn new_session(&mut self) -> &mut Self {
        self.session = true;
        self
    }
    pub fn stdin(&mut self, io: Io) -> &mut Self {
        self.files.insert(0, io);
        self
    }
    pub fn stdout(&mut self, io: Io) -> &mut Self {
        self.files.insert(1, io);
        self
    }
    pub fn stderr(&mut self, io: Io) -> &mut Self {
        self.files.insert(2, io);
        self
    }
    pub fn keep_fd(&mut self, fd: OwnedFd, target: i32) -> Result<&mut Self> {
        if !(3..=63).contains(&target) || self.files.contains_key(&target) {
            return Err(Error::Invalid("target fd"));
        }
        self.files.insert(target, Io::Fd(fd));
        Ok(self)
    }
    pub fn spawn(self) -> Result<Child> {
        let mut actions = native::Actions::new(self.cwd.as_deref())?;
        let mut stdin = None;
        let mut stdout = None;
        let mut stderr = None;
        let mut sources = Vec::new();
        for (&target, io) in &self.files {
            let fd = match io {
                Io::Null => {
                    actions.null(target)?;
                    continue;
                }
                Io::Inherit => {
                    actions.inherit(target)?;
                    continue;
                }
                Io::Fd(fd) => fd.as_raw_fd(),
                Io::Pipe => {
                    let (reader, writer) = loop {
                        match pipe() {
                            Ok(pair) => break pair,
                            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                            Err(e) => {
                                return Err(Error::Os {
                                    call: "pipe",
                                    errno: e.raw_os_error().ok_or(Error::Invalid("pipe error"))?,
                                });
                            }
                        }
                    };
                    let child: OwnedFd = if target == 0 {
                        stdin = Some(writer);
                        reader.into()
                    } else {
                        if target == 1 {
                            stdout = Some(reader)
                        } else {
                            stderr = Some(reader)
                        }
                        writer.into()
                    };
                    let raw = child.as_raw_fd();
                    sources.push(child);
                    raw
                }
            };
            if fd == target {
                actions.inherit(target)?
            } else if self.files.contains_key(&fd) {
                let copy = native::duplicate(fd)?;
                actions.dup(copy.as_raw_fd(), target)?;
                sources.push(copy);
            } else {
                actions.dup(fd, target)?
            }
        }
        let pid = actions.launch(&self)?;
        Ok(Child {
            pid,
            stdin,
            stdout,
            stderr,
            status: None,
            lost: false,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitStatus {
    Exited(i32),
    Signaled(i32),
}
impl ExitStatus {
    fn decode(status: i32) -> Option<Self> {
        match status & 127 {
            0 => Some(Self::Exited((status >> 8) & 255)),
            127 => None,
            signal => Some(Self::Signaled(signal)),
        }
    }
}
#[derive(Debug)]
pub struct Child {
    pid: i32,
    pub stdin: Option<PipeWriter>,
    pub stdout: Option<PipeReader>,
    pub stderr: Option<PipeReader>,
    status: Option<ExitStatus>,
    lost: bool,
}
pub fn terminate(pid: i32) -> Result<()> {
    if pid <= 1 {
        return Err(Error::Invalid("pid"));
    }
    retry("kill", || native::kill(pid, SIGTERM)).map(drop)
}
impl Child {
    pub fn pid(&self) -> i32 {
        self.pid
    }
    fn collect(&mut self, options: i32) -> Result<Option<ExitStatus>> {
        if self.lost {
            return Err(Error::Invalid("lost child"));
        }
        if self.status.is_some() {
            return Ok(self.status);
        }
        loop {
            match native::wait(self.pid, options) {
                Ok(None) => return Ok(None),
                Ok(Some(status)) => {
                    if let Some(exit) = ExitStatus::decode(status) {
                        self.status = Some(exit);
                        return Ok(self.status);
                    }
                }
                Err(e) => {
                    if matches!(e, Error::Os { errno: ECHILD, .. }) {
                        self.lost = true
                    }
                    return Err(e);
                }
            }
        }
    }
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        self.collect(WNOHANG)
    }
    pub fn wait(&mut self) -> Result<ExitStatus> {
        self.collect(0)?.ok_or(Error::Invalid("wait status"))
    }
    pub fn has_ended(&self) -> Result<bool> {
        match self.active() {
            Ok(pid) => native::has_ended(pid),
            Err(_) if self.status.is_some() => Ok(true),
            Err(error) => Err(error),
        }
    }
    pub fn has_company(&self) -> bool {
        let group = self.active().ok();
        group.is_some_and(|group| retry("killpg", || native::killpg(group, 0)).is_ok())
    }
    pub fn wait_timeout(
        &mut self,
        pipe: &SignalPipe,
        timeout: Duration,
    ) -> Result<Option<ExitStatus>> {
        if !pipe.has_chld() {
            return Err(Error::Invalid("SIGCHLD"));
        }
        let start = monotonic_raw();
        let mut items = [PollItem::new(pipe.fd(), true, false)];
        let result = (|| loop {
            if let Some(status) = self.try_wait()? {
                return Ok(Some(status));
            }
            let remaining = timeout.saturating_sub(monotonic_raw().saturating_sub(start));
            if remaining.is_zero() {
                return Ok(None);
            }
            if poll(
                &mut items,
                Some(remaining.min(Duration::from_millis(i32::MAX as u64))),
            )? != 0
            {
                pipe.clear_wake()?;
            }
        })();
        pipe.rewake()?;
        result
    }
    fn active(&self) -> Result<i32> {
        if self.lost || self.status.is_some() {
            Err(Error::Invalid("reaped child"))
        } else {
            Ok(self.pid)
        }
    }
    pub fn signal(&self, signal: Signal) -> Result<()> {
        let pid = self.active()?;
        retry("kill", || native::kill(pid, signal as i32)).map(|_| ())
    }
    pub fn signal_group(&self, signal: Signal) -> Result<()> {
        let pid = self.active()?;
        retry("killpg", || native::killpg(pid, signal as i32)).map(|_| ())
    }
}
