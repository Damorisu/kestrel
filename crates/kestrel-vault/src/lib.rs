mod address;
mod attach;
mod daily;
mod index;
mod links;
mod meta;
mod path;
mod place;
mod scan;
mod watch;

use kestrel_sys::fs::{Dir, Kind as FsKind};
use kestrel_text::hangul::to_nfc;
use std::{fmt, io::Read, path::Path};

pub const MAX_NOTE_BYTES: usize = 4 << 20;
pub const MAX_ENTRIES: usize = 50_000;
pub const MAX_VISITED: usize = 1_000_000;
pub const MAX_DEPTH: usize = 32;
const MAX_SAME_NAMES: u16 = 999;
const MAX_PICTURE: u64 = 20_000_000;

pub use address::local;
pub use attach::{MAX_ATTACHMENT, linked};
pub use daily::{day_folder, day_template, fill, templates};
pub use index::{Index, MAX_LISTED_TAGS};
pub use kestrel_md::{Property, Value};
pub use links::{Change, Links, Move};
pub use meta::{Link, Meta, Target, Task, body, excerpt, fold, tags_of};
pub use path::{clean_title, join, split, stem, title_from};
pub use place::Moved;
pub use scan::listing;
pub use watch::{MAX_INDEX_BYTES, MAX_INDEXED_NOTE_BYTES, Seen, Watch};

#[derive(Debug)]
pub enum Error {
    Limit(&'static str),
    Invalid(&'static str),
    NotText,
    Changed,
    Missing,
    ReadOnly,
    Taken,
    Stuck(String),
    Torn(String),
    File(kestrel_base::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(kind) => write!(f, "{kind} limit exceeded"),
            Self::Invalid(kind) => write!(f, "invalid {kind}"),
            Self::NotText => f.write_str("note is not valid UTF-8"),
            Self::Changed => f.write_str("note changed on disk"),
            Self::Missing => f.write_str("note not found"),
            Self::ReadOnly => f.write_str("note is read-only"),
            Self::Taken => f.write_str("note name is taken"),
            Self::Stuck(_) => f.write_str("a note's links cannot be changed"),
            Self::Torn(_) => f.write_str("some links could not be put back"),
            Self::File(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(err) => Some(err),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Folder,
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub title: String,
    pub depth: usize,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    ino: u64,
    len: u64,
    modified: (i64, u32),
}

impl Stamp {
    pub const fn modified(&self) -> i64 {
        self.modified.0
    }
}

#[derive(Debug)]
pub struct Vault {
    dir: Dir,
    name: String,
}

fn sys_err(err: kestrel_sys::Error) -> Error {
    Error::File(kestrel_base::Error::Sys(err))
}
fn io_err(err: std::io::Error) -> Error {
    Error::File(kestrel_base::Error::Io(err))
}
fn read_sys(err: kestrel_sys::Error) -> Error {
    match err {
        kestrel_sys::Error::Os { errno: 2, .. } => Error::Missing,
        other => sys_err(other),
    }
}
fn write_sys(err: kestrel_sys::Error) -> Error {
    match err {
        kestrel_sys::Error::Os { errno: 2, .. } => Error::Missing,
        kestrel_sys::Error::Os {
            errno: 1 | 13 | 30, ..
        } => Error::ReadOnly,
        other => sys_err(other),
    }
}

fn read_limited(reader: impl Read, hint: usize) -> Result<String> {
    let mut buf = Vec::with_capacity(hint.min(MAX_NOTE_BYTES));
    reader
        .take((MAX_NOTE_BYTES as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(io_err)?;
    if buf.len() > MAX_NOTE_BYTES {
        return Err(Error::Limit("note bytes"));
    }
    String::from_utf8(buf).map_err(|_| Error::NotText)
}

fn vault_name(folder: &Path) -> String {
    folder
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| to_nfc(s).into_owned())
        .unwrap_or_else(|| "볼트".to_owned())
}

impl Vault {
    pub fn open(folder: &Path) -> Result<Vault> {
        if !folder.is_absolute() {
            return Err(Error::Invalid("path"));
        }
        Ok(Vault {
            dir: Dir::open(folder).map_err(sys_err)?,
            name: vault_name(folder),
        })
    }

    pub fn try_clone(&self) -> Result<Vault> {
        Ok(Vault {
            dir: self.dir.try_clone().map_err(sys_err)?,
            name: self.name.clone(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn scan(&self) -> Result<Vec<Entry>> {
        scan::scan(&self.dir, MAX_ENTRIES, MAX_VISITED, MAX_DEPTH)
    }

    pub fn pictures(&self) -> Result<Vec<String>> {
        scan::pictures(&self.dir)
    }

    pub fn picture(
        &self,
        paths: &[String],
        from: &str,
        target: &str,
        wiki: bool,
    ) -> Result<Vec<u8>> {
        const BAD: Error = Error::Invalid("picture");
        let path = if wiki {
            address::decoded(target).unwrap_or_else(|| target.to_owned())
        } else {
            let path = address::decoded(address::divide(target).0).ok_or(BAD)?;
            let reached = address::Reached::from(from, &path).ok_or(BAD)?;
            reached.inside().ok_or(BAD)?
        };
        if path.contains([':', '\\']) {
            return Err(BAD);
        }
        path::check_entry(&path)?;
        let key = fold(&path);
        let same = paths.iter().find(|one| fold(one) == key);
        let open = |path: &str| self.dir.open_file(Path::new(path)).map_err(read_sys);
        let file = match open(same.unwrap_or(&path)) {
            Err(Error::Missing) if wiki => {
                let name = split(&key).1;
                let mut named = paths.iter().filter(|one| fold(split(one).1) == name);
                open(named.next().ok_or(Error::Missing)?)?
            }
            file => file?,
        };
        let mut bytes = Vec::new();
        let mut file = file.take(MAX_PICTURE + 1);
        file.read_to_end(&mut bytes).map_err(io_err)?;
        if bytes.len() as u64 > MAX_PICTURE {
            return Err(Error::Limit("picture"));
        }
        Ok(bytes)
    }

    pub fn read(&self, path: &str) -> Result<String> {
        path::check_path(path, true)?;
        let file = self.dir.open_file(Path::new(path)).map_err(read_sys)?;
        let meta = file.metadata().map_err(io_err)?;
        if meta.len() > MAX_NOTE_BYTES as u64 {
            return Err(Error::Limit("note bytes"));
        }
        read_limited(file, meta.len() as usize)
    }

    pub fn stamp(&self, path: &str) -> Result<Stamp> {
        path::check_path(path, true)?;
        let meta = self.dir.metadata(Path::new(path)).map_err(read_sys)?;
        if meta.kind != FsKind::File {
            return Err(sys_err(kestrel_sys::Error::Invalid("regular file")));
        }
        Ok(Stamp {
            ino: meta.ino,
            len: meta.len,
            modified: meta.modified,
        })
    }

    pub fn save(&self, path: &str, seen: &str, text: &str) -> Result<()> {
        path::check_path(path, true)?;
        if text.len() > MAX_NOTE_BYTES {
            return Err(Error::Limit("note bytes"));
        }
        if seen == text {
            let file = self.dir.open_writable(Path::new(path)).map_err(write_sys)?;
            let meta = file.metadata().map_err(io_err)?;
            if meta.len() != seen.len() as u64 {
                return Err(Error::Changed);
            }
            return match read_limited(file, seen.len()) {
                Ok(disk) if disk == seen => Ok(()),
                Ok(_) | Err(Error::NotText | Error::Limit(_)) => Err(Error::Changed),
                Err(err) => Err(err),
            };
        }
        let replaced = kestrel_base::atomic::replace(
            &self.dir,
            Path::new(path),
            seen.as_bytes(),
            text.as_bytes(),
        )
        .map_err(|err| match err {
            kestrel_base::Error::Sys(sys) => write_sys(sys),
            other => Error::File(other),
        })?;
        if replaced {
            Ok(())
        } else {
            Err(Error::Changed)
        }
    }

    pub fn create(&self, folder: &str, title: &str) -> Result<String> {
        self.create_free(folder, title, MAX_SAME_NAMES)
    }

    pub fn create_only(&self, folder: &str, title: &str) -> Result<String> {
        self.create_free(folder, title, 1)
    }

    fn create_free(&self, folder: &str, title: &str, tries: u16) -> Result<String> {
        path::check_path(folder, false)?;
        let clean = path::clean_title(title)?;
        let sub;
        let target = if folder.is_empty() {
            &self.dir
        } else {
            sub = self.dir.open_dir(Path::new(folder)).map_err(write_sys)?;
            &sub
        };
        for n in 1..=tries {
            let filename = if n == 1 {
                format!("{clean}.md")
            } else {
                format!("{clean} {n}.md")
            };
            let full = path::join(folder, &filename);
            if full.len() > 1023 {
                return Err(Error::Invalid("path"));
            }
            match target.create_file(Path::new(&filename)) {
                Ok(file) => {
                    file.sync_all().map_err(io_err)?;
                    target.sync().map_err(sys_err)?;
                    return Ok(full);
                }
                Err(kestrel_sys::Error::Os { errno: 17, .. }) => continue,
                Err(err) => return Err(write_sys(err)),
            }
        }
        Err(Error::Taken)
    }
}

#[cfg(test)]
mod tests;
