use crate::{Error, Result, abi::*, process::Signal, retry};
use std::{
    io::{PipeReader, Read, pipe},
    os::fd::{AsFd, AsRawFd, BorrowedFd, IntoRawFd},
    sync::{
        OnceLock,
        atomic::{AtomicI32, AtomicU32, Ordering::SeqCst},
    },
};

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    fn sigaction(sig: i32, action: *const SigAction, old: *mut SigAction) -> i32;
    fn write(fd: i32, buf: *const u8, len: usize) -> isize;
}
static WRITER: AtomicI32 = AtomicI32::new(-1);
static PENDING: AtomicU32 = AtomicU32::new(0);
static READER: OnceLock<PipeReader> = OnceLock::new();
const ALLOWED: [Signal; 7] = [
    Signal::Chld,
    Signal::Int,
    Signal::Quit,
    Signal::Term,
    Signal::Hup,
    Signal::Usr1,
    Signal::Usr2,
];

fn wake() -> i32 {
    loop {
        if unsafe { write(WRITER.load(SeqCst), &1, 1) } == 1 {
            return 0;
        }
        let e = crate::errno();
        if e != EINTR {
            return e;
        }
    }
}
unsafe extern "C" fn receive(sig: i32) {
    let slot = unsafe { crate::__error() };
    let saved = unsafe { *slot };
    PENDING.fetch_or(1u32.wrapping_shl(sig as u32), SeqCst);
    wake();
    unsafe { *slot = saved }
}
fn signals(bits: u32) -> Vec<Signal> {
    ALLOWED
        .into_iter()
        .filter(|s| bits & (1u32 << *s as i32) != 0)
        .collect()
}
pub struct SignalPipe {
    reader: &'static PipeReader,
    installed: u32,
}
impl SignalPipe {
    pub fn install(requested: &[Signal]) -> Result<&'static Self> {
        let mut installed = 0;
        for &s in requested {
            if !ALLOWED.contains(&s) {
                return Err(Error::Invalid("signal"));
            }
            installed |= 1u32 << s as i32;
        }
        let duplicate = Error::Invalid("signal pipe installed");
        if READER.get().is_some() {
            return Err(duplicate);
        }
        let (read, write) = loop {
            match pipe() {
                Ok(pair) => break pair,
                Err(e) if e.raw_os_error() == Some(EINTR) => continue,
                Err(e) => {
                    return Err(Error::Os {
                        call: "pipe",
                        errno: e.raw_os_error().unwrap_or(0),
                    });
                }
            }
        };
        for fd in [read.as_raw_fd(), write.as_raw_fd()] {
            retry("fcntl", || unsafe { fcntl(fd, F_SETFL, O_NONBLOCK) })?;
            retry("fcntl", || unsafe { fcntl(fd, F_SETFD, FD_CLOEXEC) })?;
        }
        READER.set(read).map_err(|_| duplicate)?;
        let reader = READER.get().ok_or(Error::Invalid("signal pipe"))?;
        WRITER.store(write.into_raw_fd(), SeqCst);
        PENDING.store(0, SeqCst);
        for s in signals(installed) {
            let action = SigAction {
                handler: receive,
                mask: installed >> 1,
                flags: SA_RESTART | if s == Signal::Chld { SA_NOCLDSTOP } else { 0 },
            };
            retry("sigaction", || unsafe {
                sigaction(s as i32, &action, std::ptr::null_mut())
            })?;
        }
        static PIPE: OnceLock<SignalPipe> = OnceLock::new();
        Ok(PIPE.get_or_init(|| Self { reader, installed }))
    }
    pub fn fd(&self) -> BorrowedFd<'static> {
        self.reader.as_fd()
    }
    pub fn clear_wake(&self) -> Result<()> {
        let mut reader = self.reader;
        let mut buf = [0; 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => return Err(Error::Invalid("signal pipe EOF")),
                Ok(_) => (),
                Err(e) => match e.raw_os_error() {
                    Some(EINTR) => (),
                    Some(EAGAIN) => return Ok(()),
                    other => {
                        return Err(Error::Os {
                            call: "read",
                            errno: other.unwrap_or(0),
                        });
                    }
                },
            }
        }
    }
    pub fn pending(&self) -> Vec<Signal> {
        signals(PENDING.load(SeqCst))
    }
    pub fn take(&self, s: Signal) -> bool {
        let bit = 1u32 << s as i32;
        PENDING.fetch_and(!bit, SeqCst) & bit != 0
    }
    pub fn take_all(&self) -> Vec<Signal> {
        signals(PENDING.swap(0, SeqCst))
    }
    pub(crate) fn has_chld(&self) -> bool {
        self.installed & (1u32 << SIGCHLD) != 0
    }
    pub(crate) fn rewake(&self) -> Result<()> {
        if PENDING.load(SeqCst) != 0 {
            match wake() {
                0 | EAGAIN => (),
                errno => {
                    return Err(Error::Os {
                        call: "write",
                        errno,
                    });
                }
            }
        }
        Ok(())
    }
}
