use crate::{
    Entry, Error, Kind, Result,
    path::{is_md, strip_md},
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

pub(crate) fn scan(
    dir: &Dir,
    max_entries: usize,
    max_visited: usize,
    max_depth: usize,
) -> Result<Vec<Entry>> {
    let mut out = Vec::new();
    let mut visited = 0usize;
    let limits = (max_entries, max_visited, max_depth);
    walk(dir, "", 0, limits, &mut visited, &mut out)?;
    Ok(out)
}

fn join(prefix: &str, raw: String) -> String {
    if prefix.is_empty() {
        raw
    } else {
        format!("{prefix}/{raw}")
    }
}

fn walk(
    dir: &Dir,
    prefix: &str,
    depth: usize,
    limits: (usize, usize, usize),
    visited: &mut usize,
    out: &mut Vec<Entry>,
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
            FsKind::File if is_md(&raw) => (Kind::Note, strip_md(&raw)),
            _ => continue,
        };
        let title = to_nfc(stem).into_owned();
        let key = title.to_lowercase();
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
            let path = join(prefix, raw);
            let start = out.len();
            out.push(Entry {
                path: path.clone(),
                title,
                depth,
                kind,
            });
            walk(&sub, &path, depth + 1, limits, visited, out)?;
            if out.len() == start + 1 {
                out.pop();
            }
        } else {
            if out.len() >= limits.0 {
                return Err(Error::Limit("entries"));
            }
            out.push(Entry {
                path: join(prefix, raw),
                title,
                depth,
                kind,
            });
        }
    }
    Ok(())
}
