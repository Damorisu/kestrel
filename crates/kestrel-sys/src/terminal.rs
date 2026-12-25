use crate::{Error, Result, retry};
use std::os::fd::{AsRawFd, BorrowedFd};

pub(crate) const SIGTTOU: u32 = 22;
pub(crate) const SIG_BLOCK: i32 = 1;
pub(crate) const SIG_SETMASK: i32 = 3;

unsafe extern "C" {
    safe fn getpgrp() -> i32;
    safe fn tcsetpgrp(terminal: i32, group: i32) -> i32;
    fn pthread_sigmask(how: i32, set: *const u32, old: *mut u32) -> i32;
}

fn mask(how: i32, set: u32) -> Result<u32> {
    let mut old = 0;
    match unsafe { pthread_sigmask(how, &set, &mut old) } {
        0 => Ok(old),
        errno => Err(Error::Os {
            call: "pthread_sigmask",
            errno,
        }),
    }
}

pub fn take_terminal(terminal: BorrowedFd<'_>) -> Result<()> {
    let old = mask(SIG_BLOCK, 1 << (SIGTTOU - 1))?;
    let taken = retry("tcsetpgrp", || tcsetpgrp(terminal.as_raw_fd(), getpgrp()));
    mask(SIG_SETMASK, old)?;
    taken.map(drop)
}
