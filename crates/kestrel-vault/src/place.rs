use crate::links::{Change, Links, Move};
use crate::meta::fold;
use crate::path::{check_entry, clean_title, join, split, stem};
use crate::{
    Entry, Error, Kind, MAX_DEPTH, MAX_ENTRIES, MAX_SAME_NAMES, MAX_VISITED, Result, Vault,
    read_sys, scan, sys_err, write_sys,
};
use kestrel_sys::fs::{Dir, Kind as FsKind};
use std::path::Path;
use std::time::{Duration, Instant};

const TRASH: &str = ".trash";
const AGAIN: &str = " (지움 ";
const MAX_CHANGED_BYTES: usize = 256 << 20;
const TRIES: usize = 3;
const LONGEST_PLAN: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub path: String,
    pub notes: usize,
    pub links: usize,
    pub unread: usize,
}

pub(crate) struct Folder {
    pub(crate) dir: Dir,
    pub(crate) path: String,
    pub(crate) made: Vec<String>,
}

pub(crate) fn is_taken(error: &kestrel_sys::Error) -> bool {
    matches!(error, kestrel_sys::Error::Os { errno: 17, .. })
}

pub(crate) fn unmake(base: &Dir, made: &[String]) {
    for path in made.iter().rev() {
        let _ = base.remove_dir(Path::new(path));
    }
}

pub(crate) fn enter(base: &Dir, path: &str, named: fn(&str) -> Result<String>) -> Result<Folder> {
    let mut folder = Folder {
        dir: base.try_clone().map_err(sys_err)?,
        path: String::new(),
        made: Vec::new(),
    };
    for part in path.split('/').filter(|part| !part.is_empty()) {
        if let Err(error) = folder.enter(part, named) {
            unmake(base, &folder.made);
            return Err(error);
        }
    }
    Ok(folder)
}

impl Folder {
    fn enter(&mut self, part: &str, named: fn(&str) -> Result<String>) -> Result<()> {
        let entries = self.dir.entries().map_err(sys_err)?.into_iter();
        let folders = entries.filter(|entry| entry.kind == FsKind::Dir);
        let names: Vec<String> = folders.filter_map(|e| e.name.into_string().ok()).collect();
        let exact = names.iter().find(|name| *name == part);
        let alike = || names.iter().find(|name| fold(name) == fold(part));
        let name = match exact.or_else(alike) {
            Some(name) => name.clone(),
            None => {
                let name = named(part)?;
                match self.dir.create_dir(Path::new(&name)) {
                    Ok(()) => self.made.push(join(&self.path, &name)),
                    Err(error) if is_taken(&error) => return Err(Error::Taken),
                    Err(error) => return Err(write_sys(error)),
                }
                name
            }
        };
        self.dir = self.dir.open_dir(Path::new(&name)).map_err(write_sys)?;
        self.path = join(&self.path, &name);
        Ok(())
    }
}

fn as_is(name: &str) -> Result<String> {
    Ok(name.to_owned())
}

fn first_free(
    name: &str,
    number: impl Fn(&str, u16) -> String,
    mut put: impl FnMut(&str) -> std::result::Result<(), kestrel_sys::Error>,
) -> Result<String> {
    let title = stem(name);
    let end = name.get(title.len()..).unwrap_or_default();
    for n in 1..=MAX_SAME_NAMES {
        let name = if n == 1 {
            name.to_owned()
        } else {
            format!("{}{end}", number(title, n))
        };
        match put(&name) {
            Ok(()) => return Ok(name),
            Err(error) if is_taken(&error) => {}
            Err(error) => return Err(write_sys(error)),
        }
    }
    Err(Error::Taken)
}

fn original(name: &str) -> String {
    let title = stem(name);
    let end = name.get(title.len()..).unwrap_or_default();
    let numbered = title.strip_suffix(')').and_then(|t| t.rsplit_once(AGAIN));
    let first = numbered.filter(|(first, n)| !first.is_empty() && n.parse::<u16>().is_ok());
    format!("{}{end}", first.map_or(title, |(first, _)| first))
}

fn home(path: &str) -> String {
    let parts: Vec<String> = path.split('/').map(original).collect();
    parts.join("/")
}

impl Vault {
    pub fn create_in(&self, folder: &str, title: &str) -> Result<String> {
        let folder = enter(&self.dir, folder, clean_title)?;
        let created = self.create_only(&folder.path, title);
        if created.is_err() {
            unmake(&self.dir, &folder.made);
        }
        created
    }

    pub fn relocate(&self, from: &str, to: &str) -> Result<Moved> {
        let entries = self.scan()?;
        let mut moved = Move::new(&entries, from, to)?;
        let (folder, name) = split(&moved.to);
        let folder = enter(&self.dir, folder, clean_title)?;
        moved.to = join(&folder.path, name);
        let done = self.carry_out(&entries, &moved);
        if done.is_err() {
            unmake(&self.dir, &folder.made);
        }
        done
    }

    fn carry_out(&self, entries: &[Entry], moved: &Move) -> Result<Moved> {
        let mut done = Moved {
            path: moved.to.clone(),
            notes: 0,
            links: 0,
            unread: 0,
        };
        if moved.from == moved.to {
            return Ok(done);
        }
        if self.exists(&moved.to) && !self.is_itself(&moved.from, &moved.to) {
            return Err(Error::Taken);
        }
        let mut paths = entries.iter().filter_map(|entry| moved.place(&entry.path));
        let far = |path: &String| path.len() > 1023 || path.split('/').count() > MAX_DEPTH + 1;
        if paths.any(|path| far(&path)) {
            return Err(Error::Invalid("path"));
        }
        let exists = |path: &str| {
            let moved = moved.place(path);
            self.exists(path) || moved.is_some_and(|path| self.exists(&path))
        };
        let links = Links::new(entries, moved, &exists);
        let changes = self.plan(entries, &links, &mut done)?;
        self.rename(&moved.from, &moved.to)?;
        let mut ready: Vec<Change> = Vec::new();
        for mut change in changes {
            if self.write_change(&links, &mut change).is_ok() {
                ready.push(change);
                continue;
            }
            let last = self.undo(&change, false);
            let kept = ready.iter().rev().filter(|change| !self.undo(change, true));
            let whole = kept.count() == 0 && last;
            let back = self.rename(&moved.to, &moved.from).is_ok();
            return Err(if whole && back {
                Error::Stuck(change.from)
            } else {
                Error::Torn(change.from)
            });
        }
        Ok(done)
    }

    fn plan(&self, entries: &[Entry], links: &Links<'_>, done: &mut Moved) -> Result<Vec<Change>> {
        let clock = Instant::now();
        let mut changes = Vec::new();
        let mut room = MAX_CHANGED_BYTES;
        for entry in entries.iter().filter(|entry| entry.kind == Kind::Note) {
            if clock.elapsed() > LONGEST_PLAN {
                return Err(Error::Limit("move time"));
            }
            let text = match self.read(&entry.path) {
                Ok(text) => text,
                Err(Error::Missing) => continue,
                Err(_) => {
                    done.unread += 1;
                    continue;
                }
            };
            if let Some(change) = links.change(&entry.path, &text)? {
                let left = room.checked_sub(change.before.len() + change.after.len());
                room = left.ok_or(Error::Limit("changed bytes"))?;
                done.links += change.links;
                changes.push(change);
            }
        }
        done.notes = changes.len();
        Ok(changes)
    }

    fn undo(&self, change: &Change, written: bool) -> bool {
        let _ = self.save(&change.path, &change.after, &change.before);
        match self.read(&change.path) {
            Ok(text) => text == change.before || !written && text != change.after,
            Err(error) => matches!(error, Error::Missing),
        }
    }

    pub(crate) fn write_change(&self, links: &Links<'_>, change: &mut Change) -> Result<()> {
        for _ in 0..TRIES {
            match self.save(&change.path, &change.before, &change.after) {
                Err(Error::Changed) => {}
                Err(Error::Missing) => return Ok(()),
                done => return done,
            }
            let text = match self.read(&change.path) {
                Err(Error::Missing) => return Ok(()),
                text => text?,
            };
            match links.change(&change.from, &text)? {
                Some(again) => *change = again,
                None => return Ok(()),
            }
        }
        Err(Error::Changed)
    }

    fn exists(&self, path: &str) -> bool {
        self.dir.metadata(Path::new(path)).is_ok()
    }

    fn is_itself(&self, from: &str, to: &str) -> bool {
        let file = |path: &str| self.dir.metadata(Path::new(path)).map(|meta| meta.ino).ok();
        let same = split(from).0 == split(to).0 && fold(from) == fold(to);
        same && file(from).is_some() && file(from) == file(to)
    }

    fn rename(&self, from: &str, to: &str) -> Result<()> {
        let (old, new) = (Path::new(from), Path::new(to));
        if let Err(error) = self.dir.rename_new(old, &self.dir, new) {
            if !is_taken(&error) {
                return Err(write_sys(error));
            }
            if !self.is_itself(from, to) {
                return Err(Error::Taken);
            }
            self.dir.rename(old, &self.dir, new).map_err(write_sys)?;
        }
        self.settle(split(from).0);
        self.settle(split(to).0);
        Ok(())
    }

    fn settle(&self, folder: &str) {
        let _ = if folder.is_empty() {
            self.dir.sync()
        } else {
            let dir = self.dir.open_dir(Path::new(folder));
            dir.and_then(|dir| dir.sync())
        };
    }

    fn trash(&self) -> Result<Dir> {
        self.dir.open_dir(Path::new(TRASH)).map_err(write_sys)
    }

    pub fn discard(&self, path: &str) -> Result<String> {
        check_entry(path)?;
        self.dir.metadata(Path::new(path)).map_err(read_sys)?;
        match self.dir.create_dir(Path::new(TRASH)) {
            Err(error) if !is_taken(&error) => return Err(write_sys(error)),
            _ => {}
        }
        let trash = self.trash()?;
        let (from, name) = split(path);
        let folder = enter(&trash, from, as_is)?;
        let number = |title: &str, n| format!("{title}{AGAIN}{n})");
        let discarded = first_free(name, number, |name| {
            let (old, new) = (Path::new(path), Path::new(name));
            self.dir.rename_new(old, &folder.dir, new)
        });
        if discarded.is_err() {
            unmake(&trash, &folder.made);
        }
        let name = discarded?;
        let _ = folder.dir.sync();
        self.settle(from);
        Ok(join(&folder.path, &name))
    }

    pub fn discarded(&self) -> Result<Vec<Entry>> {
        let trash = match self.trash() {
            Err(Error::Missing) => return Ok(Vec::new()),
            trash => trash?,
        };
        let mut entries = scan::scan(&trash, MAX_ENTRIES, MAX_VISITED, MAX_DEPTH)?;
        entries.retain(|entry| entry.kind == Kind::Note || !self.exists(&home(&entry.path)));
        Ok(entries)
    }

    pub fn restore(&self, path: &str) -> Result<String> {
        check_entry(path)?;
        let trash = self.trash()?;
        let home = home(path);
        let (to, name) = split(&home);
        let folder = enter(&self.dir, to, as_is)?;
        let number = |title: &str, n| format!("{title} {n}");
        let restored = first_free(name, number, |name| {
            trash.rename_new(Path::new(path), &folder.dir, Path::new(name))
        });
        if restored.is_err() {
            unmake(&self.dir, &folder.made);
        }
        let name = restored?;
        let _ = folder.dir.sync();
        let mut emptied = split(path).0;
        while !emptied.is_empty() && trash.remove_dir(Path::new(emptied)).is_ok() {
            emptied = split(emptied).0;
        }
        Ok(join(&folder.path, &name))
    }
}
