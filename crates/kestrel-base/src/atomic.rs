use crate::{Error, Result, hex};
use kestrel_sys::fs::{Dir, Kind, Metadata, copy_metadata};
use std::{
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
};

pub fn write(dir: &Dir, rel: &Path, data: &[u8]) -> Result<()> {
    store(dir, rel, data, false)
}
pub fn write_new(dir: &Dir, rel: &Path, data: &[u8]) -> Result<()> {
    store(dir, rel, data, true)
}
pub fn replace(dir: &Dir, rel: &Path, seen: &[u8], data: &[u8]) -> Result<bool> {
    replace_with(dir, rel, seen, data, || {})
}

fn temporary(name: &OsStr) -> Result<PathBuf> {
    let mut random = [0; 8];
    kestrel_sys::random::fill(&mut random).map_err(Error::Sys)?;
    let suffix = format!(".{}.tmp", hex::encode(&random));
    let mut prefix = name.as_bytes();
    if prefix.len() > 254 - suffix.len() {
        prefix = prefix.split_at(254 - suffix.len()).0;
        if name.to_str().is_some() {
            while std::str::from_utf8(prefix).is_err() {
                prefix = prefix.split_last().map_or(&[], |(_, rest)| rest);
            }
        }
    }
    let mut temp = OsStr::new(".").to_owned();
    temp.push(OsStr::from_bytes(prefix));
    temp.push(suffix);
    Ok(temp.into())
}

fn with_parent<T>(dir: &Dir, rel: &Path, op: impl FnOnce(&Dir, &OsStr) -> Result<T>) -> Result<T> {
    let bytes = rel.as_os_str().as_bytes();
    if bytes.len() > 1023
        || bytes
            .split(|b| *b == b'/')
            .enumerate()
            .any(|(i, c)| i >= 64 || matches!(c, b"" | b"." | b"..") || c.contains(&0))
    {
        return Err(Error::Invalid("path"));
    }
    let name = rel.file_name().ok_or(Error::Invalid("name"))?;
    match rel.parent() {
        Some(path) if !path.as_os_str().is_empty() => {
            let parent = dir.open_dir(path).map_err(Error::Sys)?;
            op(&parent, name)
        }
        _ => op(dir, name),
    }
}

fn store(dir: &Dir, rel: &Path, data: &[u8], exclusive: bool) -> Result<()> {
    with_parent(dir, rel, |dir, name| {
        let temp = temporary(name)?;
        let mut file = dir.create_file(&temp).map_err(Error::Sys)?;
        let result = (|| {
            file.write_all(data).map_err(Error::Io)?;
            file.sync_all().map_err(Error::Io)?;
            let rename = if exclusive {
                Dir::rename_new
            } else {
                Dir::rename
            };
            rename(dir, &temp, dir, Path::new(name)).map_err(Error::Sys)
        })();
        if result.is_err() {
            let _ = dir.remove_file(&temp);
        }
        result?;
        dir.sync().map_err(Error::Sys)
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Identity {
    ino: u64,
    len: u64,
    modified: (i64, u32),
}

fn file_identity(file: &File) -> Result<Identity> {
    let meta = file.metadata().map_err(Error::Io)?;
    let nsec = meta.mtime_nsec();
    if !(0..1_000_000_000).contains(&nsec) {
        return Err(Error::Invalid("mtime"));
    }
    Ok(Identity {
        ino: meta.ino(),
        len: meta.len(),
        modified: (meta.mtime(), nsec as u32),
    })
}

fn same_target(before: Identity, current: &Metadata) -> bool {
    current.kind == Kind::File
        && current.ino == before.ino
        && current.len == before.len
        && current.modified == before.modified
}

fn matches_content(file: &mut File, expected: &[u8]) -> Result<bool> {
    let mut buf = [0u8; 8192];
    let mut rest = expected;
    loop {
        let n = match file.read(&mut buf) {
            Ok(0) => return Ok(rest.is_empty()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Error::Io(e)),
        };
        match buf.get(..n).and_then(|chunk| rest.strip_prefix(chunk)) {
            Some(tail) => rest = tail,
            None => return Ok(false),
        }
    }
}

fn replace_with(
    dir: &Dir,
    rel: &Path,
    seen: &[u8],
    data: &[u8],
    before_recheck: impl FnOnce(),
) -> Result<bool> {
    with_parent(dir, rel, |parent, name| {
        let target = Path::new(name);
        let mut existing = parent.open_writable(target).map_err(Error::Sys)?;
        let before = file_identity(&existing)?;
        if before.len != seen.len() as u64 || !matches_content(&mut existing, seen)? {
            return Ok(false);
        }
        let temp = temporary(name)?;
        let mut file = parent.create_file(&temp).map_err(Error::Sys)?;
        let result = (|| {
            copy_metadata(&existing, &file).map_err(Error::Sys)?;
            file.write_all(data).map_err(Error::Io)?;
            file.sync_all().map_err(Error::Io)?;
            before_recheck();
            let current = parent.metadata(target).map_err(Error::Sys)?;
            if !same_target(before, &current) {
                return Ok(false);
            }
            parent.rename(&temp, parent, target).map_err(Error::Sys)?;
            Ok(true)
        })();
        if !matches!(result, Ok(true)) {
            let _ = parent.remove_file(&temp);
        }
        let ok = result?;
        if ok {
            parent.sync().map_err(Error::Sys)?;
        }
        Ok(ok)
    })
}

#[cfg(test)]
mod tests;
