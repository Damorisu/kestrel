#[cfg(not(all(target_os = "macos", target_arch = "aarch64", target_abi = "")))]
compile_error!("requires arm64 macOS 14.2+");

mod abi;
pub mod apple;
pub mod fs;
pub mod lineage;
pub mod lock;
pub mod memory;
pub mod peer;
pub mod poll;
pub mod process;
pub mod random;
pub mod signal;
pub mod terminal;
#[cfg(test)]
mod tests;
pub mod time;

use abi::EINTR;
use std::fmt;
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Os { call: &'static str, errno: i32 },
    Invalid(&'static str),
    Limit(&'static str),
    Unsupported(&'static str),
    Framework(&'static str),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Os { call, errno } => write!(f, "{call}: errno {errno}"),
            Self::Invalid(s) => write!(f, "invalid {s}"),
            Self::Limit(s) => write!(f, "limit exceeded for {s}"),
            Self::Unsupported(s) => write!(f, "unsupported {s}"),
            Self::Framework(s) => write!(f, "framework call failed in {s}"),
        }
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

unsafe extern "C" {
    fn __error() -> *mut i32;
}
fn errno() -> i32 {
    let p = unsafe { __error() };
    unsafe { *p }
}
fn clear_errno() {
    let p = unsafe { __error() };
    unsafe { *p = 0 }
}
fn retry(call: &'static str, mut op: impl FnMut() -> i32) -> Result<i32> {
    loop {
        let value = op();
        if value != -1 {
            return Ok(value);
        }
        let e = errno();
        if e != EINTR {
            return Err(Error::Os { call, errno: e });
        }
    }
}
