use crate::address::{Reached, decoded, divide as divide_address};
use crate::path::{check_entry, clean_title, is_md, join, split, title_from};
use crate::place::{enter, is_taken, unmake};
use crate::scan::named;
use crate::{Error, MAX_SAME_NAMES, Result, Vault, fold, io_err, read_sys, sys_err, write_sys};
use kestrel_sys::fs::{Dir, Kind, copy_metadata};
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

pub const MAX_ATTACHMENT: u64 = 200_000_000;
const FOLDERS: [&str; 3] = ["첨부", "attachments", "assets"];
const MAX_ENDING: usize = 16;
const PICTURES: [&str; 3] = ["jpeg", "jpg", "png"];

fn divide(name: &str) -> (&str, &str) {
    let parts = name.rsplit_once('.').filter(|(title, ending)| {
        let plain = ending.bytes().all(|byte| byte.is_ascii_alphanumeric());
        !title.is_empty() && plain && (1..=MAX_ENDING).contains(&ending.len())
    });
    parts.unwrap_or((name, ""))
}

fn open(from: &Path) -> Result<(File, String)> {
    const BAD: Error = Error::Invalid("attachment");
    let (folder, name) = from.parent().zip(from.file_name()).ok_or(BAD)?;
    let text = name.to_str().ok_or(BAD)?.to_owned();
    let folder = Dir::open(folder).map_err(read_sys)?;
    let file = folder.open_file(Path::new(name)).map_err(|e| match e {
        kestrel_sys::Error::Invalid(_) | kestrel_sys::Error::Os { errno: 62, .. } => BAD,
        other => read_sys(other),
    })?;
    Ok((file, text))
}

fn fill(source: &mut File, target: &mut File) -> Result<()> {
    let length = io::copy(&mut source.take(MAX_ATTACHMENT + 1), target).map_err(io_err)?;
    if length > MAX_ATTACHMENT {
        return Err(Error::Limit("attachment"));
    }
    copy_metadata(source, target).map_err(write_sys)?;
    target.sync_all().map_err(io_err)
}

pub fn linked(path: &str) -> String {
    let (title, ending) = divide(path);
    let ending = ending.to_ascii_lowercase();
    let shown = if PICTURES.contains(&ending.as_str()) {
        "!"
    } else {
        ""
    };
    let path = if is_md(path) { title } else { path };
    format!("{shown}[[{path}]]")
}

fn plain(name: &str) -> String {
    let mut name = name.to_owned();
    while let Some(plain) = decoded(&name).filter(|plain| *plain != name) {
        name = plain;
    }
    name
}

impl Vault {
    pub fn holds(&self, path: &str) -> bool {
        check_entry(path).is_ok() && self.dir.open_file(Path::new(path)).is_ok()
    }

    pub fn locate(&self, from: &str, target: &str, wiki: bool) -> Result<String> {
        const BAD: Error = Error::Invalid("attachment");
        let path = if wiki {
            decoded(target).unwrap_or_else(|| target.to_owned())
        } else {
            let path = decoded(divide_address(target).0).ok_or(BAD)?;
            Reached::from(from, &path).ok_or(BAD)?.inside().ok_or(BAD)?
        };
        check_entry(&path)?;
        match self.dir.open_file(Path::new(&path)) {
            Ok(_) => Ok(path),
            Err(_) if wiki => named(&self.dir, split(&path).1)?
                .into_iter()
                .next()
                .ok_or(Error::Missing),
            Err(error) => Err(read_sys(error)),
        }
    }

    fn attachments(&self) -> Result<String> {
        let entries = self.dir.entries().map_err(sys_err)?;
        let folders = entries.into_iter().filter(|entry| entry.kind == Kind::Dir);
        let names: Vec<String> = folders.filter_map(|e| e.name.into_string().ok()).collect();
        let named = |wanted: &&str| names.iter().find(|name| fold(name) == fold(wanted));
        let known = FOLDERS.iter().find_map(named);
        Ok(known.map_or_else(|| FOLDERS[0].to_owned(), String::clone))
    }

    pub fn attach(&self, from: &Path) -> Result<String> {
        let (mut source, name) = open(from)?;
        let folder = enter(&self.dir, &self.attachments()?, clean_title)?;
        let placed = self.place_new(&mut source, &name, &folder.dir, &folder.path);
        if placed.is_err() {
            unmake(&self.dir, &folder.made);
        }
        placed
    }

    fn place_new(&self, source: &mut File, name: &str, dir: &Dir, at: &str) -> Result<String> {
        let name = plain(name);
        let (title, ending) = divide(&name);
        let ending = match ending {
            "" => String::new(),
            ending => format!(".{ending}"),
        };
        for n in 1..=MAX_SAME_NAMES {
            let name = match n {
                1 => title_from(title, &ending),
                n => title_from(title, &format!(" {n}{ending}")),
            };
            let path = join(at, &name);
            check_entry(&path)?;
            let mut file = match dir.create_file(Path::new(&name)) {
                Ok(file) => file,
                Err(error) if is_taken(&error) => continue,
                Err(error) => return Err(write_sys(error)),
            };
            let filled = fill(source, &mut file);
            let filled = filled.and_then(|()| dir.sync().map_err(sys_err));
            if let Err(error) = filled {
                let _ = dir.remove_file(Path::new(&name));
                return Err(error);
            }
            return Ok(path);
        }
        Err(Error::Taken)
    }
}
