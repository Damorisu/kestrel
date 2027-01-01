use crate::meta::fold;
use crate::path::{is_md, split};
use std::fmt::Write;

#[derive(Debug)]
pub(crate) struct Reached {
    pub(crate) above: usize,
    pub(crate) parts: Vec<String>,
}

pub(crate) fn destination(from: &str, target: &str, wiki: bool) -> Option<String> {
    if wiki {
        return Some(decoded(target).unwrap_or_else(|| target.to_owned()));
    }
    let path = decoded(divide(target).0)?;
    Reached::from(from, &path)?.inside()
}

pub fn local(from: &str, address: &str) -> Option<(String, String)> {
    let (path, place) = divide(address);
    let place = decoded(place.strip_prefix('#').unwrap_or(place))?;
    if path.is_empty() {
        return Some((from.to_owned(), place));
    }
    let path = decoded(path)?;
    if !is_md(&path) {
        return None;
    }
    Some((Reached::from(from, &path)?.inside()?, place))
}

pub(crate) fn divide(address: &str) -> (&str, &str) {
    address.split_at(address.find('#').unwrap_or(address.len()))
}

pub(crate) fn decoded(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let digit = |b: u8| char::from(b).to_digit(16);
            let (high, low) = (digit(bytes.next()?)?, digit(bytes.next()?)?);
            u8::try_from(high * 16 + low).ok()?
        } else {
            byte
        });
    }
    String::from_utf8(out).ok()
}

pub(crate) fn encoded(text: &str, keep: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        let special = c.is_ascii_control() || " \"#%&()<>[\\]^`{|}".contains(c);
        if special && !keep.contains(c) {
            let _ = write!(out, "%{:02X}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    out
}

fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|part| !part.is_empty())
}

impl Reached {
    pub(crate) fn from(note: &str, path: &str) -> Option<Self> {
        if path.split('/').next()?.contains(':') {
            return None;
        }
        let folder = if path.starts_with('/') {
            ""
        } else {
            split(note).0
        };
        let mut reached = Self {
            above: 0,
            parts: parts(folder).map(str::to_owned).collect(),
        };
        for part in parts(path).filter(|part| *part != ".") {
            if part != ".." {
                reached.parts.push(part.to_owned());
            } else if reached.parts.pop().is_none() {
                reached.above += 1;
            }
        }
        Some(reached)
    }

    pub(crate) fn inside(&self) -> Option<String> {
        (self.above == 0).then(|| self.parts.join("/"))
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        self.above == other.above
            && self.parts.len() == other.parts.len()
            && self.starts_with(&other.parts)
    }

    pub(crate) fn starts_with(&self, parts: &[impl AsRef<str>]) -> bool {
        let mut pairs = self.parts.iter().zip(parts);
        self.parts.len() >= parts.len() && pairs.all(|(a, b)| fold(a) == fold(b.as_ref()))
    }

    pub(crate) fn seen_from(&self, note: &str) -> String {
        let folder: Vec<&str> = parts(split(note).0).collect();
        let pairs = self.parts.iter().zip(&folder);
        let shared = pairs.take_while(|(a, b)| self.above == 0 && fold(a) == fold(b));
        let shared = shared.count();
        let ups = std::iter::repeat_n("..".to_owned(), self.above + folder.len() - shared);
        let names = self.parts.iter().skip(shared);
        let mut names: Vec<String> = ups.chain(names.map(|name| encoded(name, ""))).collect();
        if names.first().is_none_or(|first| first.contains(':')) {
            names.insert(0, ".".to_owned());
        }
        names.join("/")
    }

    pub(crate) fn seen_from_top(&self) -> String {
        let ups = std::iter::repeat_n("/..", self.above).map(str::to_owned);
        let names = self
            .parts
            .iter()
            .map(|name| format!("/{}", encoded(name, "")));
        ups.chain(names).collect()
    }
}
