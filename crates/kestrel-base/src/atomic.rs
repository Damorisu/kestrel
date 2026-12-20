use crate::{Error, Result, hex};
use kestrel_sys::fs::Dir;
use std::{
    ffi::OsStr,
    io::Write,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

pub fn write(dir: &Dir, rel: &Path, data: &[u8]) -> Result<()> {
    store(dir, rel, data, false)
}
pub fn write_new(dir: &Dir, rel: &Path, data: &[u8]) -> Result<()> {
    store(dir, rel, data, true)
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

fn store(dir: &Dir, rel: &Path, data: &[u8], exclusive: bool) -> Result<()> {
    let bytes = rel.as_os_str().as_bytes();
    if bytes.len() > 1023
        || bytes.split(|b| *b == b'/').enumerate().any(|(i, c)| {
            i >= 64 || c.len() > 255 || matches!(c, b"" | b"." | b"..") || c.contains(&0)
        })
    {
        return Err(Error::Invalid("path"));
    }
    let name = rel.file_name().ok_or(Error::Invalid("name"))?;
    let parent;
    let dir = match rel.parent() {
        Some(path) if !path.as_os_str().is_empty() => {
            parent = dir.open_dir(path).map_err(Error::Sys)?;
            &parent
        }
        _ => dir,
    };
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
}

#[cfg(test)]
mod tests;
