use crate::{
    Entry, Error, Kind, Result,
    meta::fold,
    path::{is_md, join, split, stem},
};
use kestrel_sys::fs::{Dir, Kind as FsKind};
use kestrel_text::hangul::to_nfc;
use std::{cmp::Ordering, path::Path};

enum Part<'a> {
    Byte(u8),
    Num(&'a [u8]),
}

fn next_part<'a>(bytes: &mut &'a [u8]) -> Option<Part<'a>> {
    let (&first, rest) = bytes.split_first()?;
    if !first.is_ascii_digit() {
        *bytes = rest;
        return Some(Part::Byte(first));
    }
    let len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let (digits, tail) = bytes.split_at(len);
    *bytes = tail;
    let zeros = digits.iter().take_while(|&&b| b == b'0').count();
    Some(Part::Num(digits.split_at(zeros).1))
}

fn cmp_part(a: Part<'_>, b: Part<'_>) -> Ordering {
    match (a, b) {
        (Part::Byte(x), Part::Byte(y)) => x.cmp(&y),
        (Part::Num(x), Part::Num(y)) => (x.len(), x).cmp(&(y.len(), y)),
        (Part::Byte(x), Part::Num(_)) => x.cmp(&b'0'),
        (Part::Num(_), Part::Byte(y)) => b'0'.cmp(&y),
    }
}

pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (next_part(&mut a), next_part(&mut b)) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match cmp_part(x, y) {
                Ordering::Equal => {}
                ord => return ord,
            },
        }
    }
}

pub fn listing<'a>(notes: impl IntoIterator<Item = &'a str>) -> Vec<Entry> {
    let mut notes: Vec<&str> = notes.into_iter().collect();
    notes.sort_by(|a, b| order(a, b));
    let entry = |path: &str, kind| {
        let name = split(path).1;
        let title = if kind == Kind::Note { stem(name) } else { name };
        Entry {
            path: path.to_owned(),
            title: to_nfc(title).into_owned(),
            depth: path.matches('/').count(),
            kind,
        }
    };
    let (mut entries, mut inside) = (Vec::new(), String::new());
    for note in notes {
        for (end, _) in note.match_indices('/') {
            let folder = note.get(..=end).unwrap_or_default();
            if !inside.starts_with(folder) {
                entries.push(entry(folder.trim_end_matches('/'), Kind::Folder));
            }
        }
        inside = format!("{}/", split(note).0);
        entries.push(entry(note, Kind::Note));
    }
    entries
}

pub(crate) fn order(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('/').peekable(), b.split('/').peekable());
    while let (Some(x), Some(y)) = (a.next(), b.next()) {
        let (x_ends, y_ends) = (a.peek().is_none(), b.peek().is_none());
        if x == y && x_ends == y_ends {
            continue;
        }
        let key = |name, ends| fold(if ends { stem(name) } else { name });
        let named = || natural_cmp(&key(x, x_ends), &key(y, y_ends));
        return x_ends.cmp(&y_ends).then_with(named).then_with(|| x.cmp(y));
    }
    Ordering::Equal
}

pub(crate) fn scan(
    dir: &Dir,
    max_entries: usize,
    max_visited: usize,
    max_depth: usize,
) -> Result<Vec<Entry>> {
    let mut out = Vec::new();
    let mut visited = 0usize;
    let limits = (max_entries, max_visited, max_depth);
    walk(dir, "", 0, limits, &mut visited, &mut out, &mut None)?;
    Ok(out)
}

type Wanted<'a> = Option<(&'a dyn Fn(&str) -> bool, &'a mut Vec<String>)>;

fn is_picture(name: &str) -> bool {
    let ending = name.rsplit_once('.').map(|(_, ending)| ending);
    let known = |ending: &str| matches!(ending, "png" | "jpg" | "jpeg");
    ending.is_some_and(|ending| known(&ending.to_ascii_lowercase()))
}

pub(super) fn pictures(dir: &Dir) -> Result<Vec<String>> {
    files(dir, &is_picture)
}

pub(super) fn named(dir: &Dir, name: &str) -> Result<Vec<String>> {
    let name = fold(name);
    files(dir, &|other| fold(other) == name)
}

fn files(dir: &Dir, wanted: &dyn Fn(&str) -> bool) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    walk(
        dir,
        "",
        0,
        (crate::MAX_ENTRIES, crate::MAX_VISITED, crate::MAX_DEPTH),
        &mut 0,
        &mut Vec::new(),
        &mut Some((wanted, &mut paths)),
    )?;
    paths.sort_unstable_by(|a, b| order(a, b));
    Ok(paths)
}

fn walk(
    dir: &Dir,
    prefix: &str,
    depth: usize,
    limits: (usize, usize, usize),
    visited: &mut usize,
    out: &mut Vec<Entry>,
    wanted: &mut Wanted<'_>,
) -> Result<()> {
    let raw_entries = match dir.entries() {
        Ok(list) => list,
        Err(kestrel_sys::Error::Limit(kind)) => return Err(Error::Limit(kind)),
        Err(err) if depth == 0 => return Err(Error::File(kestrel_base::Error::Sys(err))),
        Err(_) => return Ok(()),
    };
    let mut items = Vec::new();
    for entry in raw_entries {
        *visited += 1;
        if *visited > limits.1 {
            return Err(Error::Limit("visited"));
        }
        let Ok(raw) = entry.name.into_string() else {
            continue;
        };
        if raw.starts_with('.') {
            continue;
        }
        let (kind, stem) = match entry.kind {
            FsKind::Dir if depth < limits.2 => (Kind::Folder, raw.as_str()),
            FsKind::File if is_md(&raw) => (Kind::Note, stem(&raw)),
            FsKind::File => {
                if let Some((is_wanted, paths)) = wanted
                    && is_wanted(&raw)
                {
                    paths.push(join(prefix, &raw));
                }
                continue;
            }
            _ => continue,
        };
        let title = to_nfc(stem).into_owned();
        let key = fold(stem);
        items.push((kind, raw, title, key));
    }
    items.sort_unstable_by(|a, b| {
        (a.0 != Kind::Folder)
            .cmp(&(b.0 != Kind::Folder))
            .then_with(|| natural_cmp(&a.3, &b.3))
            .then_with(|| a.1.as_bytes().cmp(b.1.as_bytes()))
    });
    for (kind, raw, title, _) in items {
        if kind == Kind::Folder {
            let Ok(sub) = dir.open_dir(Path::new(&raw)) else {
                continue;
            };
            let path = join(prefix, &raw);
            let start = out.len();
            out.push(Entry {
                path: path.clone(),
                title,
                depth,
                kind,
            });
            walk(&sub, &path, depth + 1, limits, visited, out, wanted)?;
            if out.len() == start + 1 {
                out.pop();
            }
        } else {
            if out.len() >= limits.0 {
                return Err(Error::Limit("entries"));
            }
            out.push(Entry {
                path: join(prefix, &raw),
                title,
                depth,
                kind,
            });
        }
    }
    Ok(())
}
