use crate::{Error, Result, abi::*, fs::Dir, retry};
use std::{fs::File, os::fd::AsRawFd, path::Path};

unsafe extern "C" {
    safe fn flock(fd: i32, operation: i32) -> i32;
}

#[derive(Debug)]
pub struct LockFile {
    _file: File,
}

impl LockFile {
    fn acquire(dir: &Dir, rel: &Path, operation: i32) -> Result<Self> {
        let file = dir.open_or_create(rel)?;
        retry("flock", || flock(file.as_raw_fd(), operation))?;
        Ok(Self { _file: file })
    }
    fn try_acquire(dir: &Dir, rel: &Path, operation: i32) -> Result<Option<Self>> {
        match Self::acquire(dir, rel, operation | LOCK_NB) {
            Err(Error::Os {
                call: "flock",
                errno: EWOULDBLOCK,
            }) => Ok(None),
            result => result.map(Some),
        }
    }
    pub fn try_exclusive(dir: &Dir, rel: &Path) -> Result<Option<Self>> {
        Self::try_acquire(dir, rel, LOCK_EX)
    }
    pub fn try_shared(dir: &Dir, rel: &Path) -> Result<Option<Self>> {
        Self::try_acquire(dir, rel, LOCK_SH)
    }
    pub fn exclusive(dir: &Dir, rel: &Path) -> Result<Self> {
        Self::acquire(dir, rel, LOCK_EX)
    }
}
