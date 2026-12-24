use crate::entity;
use crate::unicode::normalize_label;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;

const MIN_REFERENCE_BYTES: usize = 100_000;

pub struct LinkDef {
    pub target: String,
    pub title: String,
    pub at: Range<usize>,
}

pub struct LinkDefs {
    map: HashMap<String, LinkDef>,
    bytes_left: Cell<usize>,
    addresses: RefCell<Vec<Range<usize>>>,
}

impl LinkDefs {
    pub fn new(map: HashMap<String, LinkDef>, source_bytes: usize) -> Self {
        let addresses = map.values().map(|def| def.at.clone()).collect();
        Self {
            map,
            bytes_left: Cell::new(source_bytes.max(MIN_REFERENCE_BYTES)),
            addresses: RefCell::new(addresses),
        }
    }

    pub fn written(&self, address: Range<usize>) {
        self.addresses.borrow_mut().push(address);
    }

    pub fn into_addresses(self) -> Vec<Range<usize>> {
        let mut addresses = self.addresses.into_inner();
        addresses.sort_unstable_by_key(|address| address.start);
        addresses
    }

    pub fn resolve(&self, label: &str) -> Option<(String, String)> {
        let def = self.map.get(&normalize_label(label))?;
        let bytes = def.target.len() + def.title.len();
        self.bytes_left
            .set(self.bytes_left.get().checked_sub(bytes)?);
        Some((def.target.clone(), def.title.clone()))
    }
}

pub fn parse_label(s: &str, start: usize) -> Option<(usize, String)> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'[') {
        return None;
    }
    let mut i = start + 1;
    let mut chars = 0usize;
    let mut has_non_ws = false;
    while i < bytes.len() {
        let b = *bytes.get(i)?;
        if b == b'\\' {
            if let Some(&next) = bytes.get(i + 1)
                && next.is_ascii_punctuation()
            {
                chars += 2;
                if chars > 999 {
                    return None;
                }
                has_non_ws = true;
                i += 2;
                continue;
            }
            chars += 1;
            if chars > 999 {
                return None;
            }
            has_non_ws = true;
            i += 1;
            continue;
        }
        if b == b'[' {
            return None;
        }
        if b == b']' {
            if !has_non_ws {
                return None;
            }
            let raw = s.get(start + 1..i)?;
            return Some((i + 1, raw.to_owned()));
        }
        let ch = s.get(i..)?.chars().next()?;
        chars += 1;
        if chars > 999 {
            return None;
        }
        if !matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0C') {
            has_non_ws = true;
        }
        i += ch.len_utf8();
    }
    None
}

pub fn valid_shortcut_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    let mut i = 0;
    let mut chars = 0usize;
    let mut has_non_ws = false;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if b == b'\\' {
            if let Some(&next) = bytes.get(i + 1)
                && next.is_ascii_punctuation()
            {
                chars += 2;
                if chars > 999 {
                    return false;
                }
                has_non_ws = true;
                i += 2;
                continue;
            }
            chars += 1;
            if chars > 999 {
                return false;
            }
            has_non_ws = true;
            i += 1;
            continue;
        }
        if matches!(b, b'[' | b']') {
            return false;
        }
        let Some(ch) = label.get(i..).and_then(|r| r.chars().next()) else {
            break;
        };
        chars += 1;
        if chars > 999 {
            return false;
        }
        if !matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0C') {
            has_non_ws = true;
        }
        i += ch.len_utf8();
    }
    has_non_ws
}

pub fn parse_destination(s: &str, start: usize) -> Option<(usize, String)> {
    let bytes = s.as_bytes();
    if bytes.get(start) == Some(&b'<') {
        let mut i = start + 1;
        while i < bytes.len() {
            let b = *bytes.get(i)?;
            if b == b'\\'
                && let Some(&next) = bytes.get(i + 1)
                && next.is_ascii_punctuation()
            {
                i += 2;
                continue;
            }
            if matches!(b, b'<' | b'\n' | b'\r') {
                return None;
            }
            if b == b'>' {
                let raw = s.get(start + 1..i)?;
                return Some((i + 1, entity::unescape(raw)));
            }
            i += 1;
        }
        return None;
    }
    let mut i = start;
    let mut parens = 0usize;
    while i < bytes.len() {
        let b = *bytes.get(i)?;
        if b <= 0x20 || b == 0x7F {
            break;
        }
        if b == b'\\'
            && let Some(&next) = bytes.get(i + 1)
            && next.is_ascii_punctuation()
        {
            i += 2;
            continue;
        }
        if b == b'(' {
            parens += 1;
            if parens > 32 {
                return None;
            }
            i += 1;
            continue;
        }
        if b == b')' {
            if parens == 0 {
                break;
            }
            parens -= 1;
            i += 1;
            continue;
        }
        i += 1;
    }
    if parens != 0 || i == start {
        return None;
    }
    let raw = s.get(start..i)?;
    Some((i, entity::unescape(raw)))
}

pub fn parse_title(s: &str, start: usize) -> Option<(usize, String)> {
    let bytes = s.as_bytes();
    let open = *bytes.get(start)?;
    let close = match open {
        b'"' => b'"',
        b'\'' => b'\'',
        b'(' => b')',
        _ => return None,
    };
    let mut i = start + 1;
    let mut saw_nl = false;
    while i < bytes.len() {
        let b = *bytes.get(i)?;
        if b == b'\\'
            && let Some(&next) = bytes.get(i + 1)
            && next.is_ascii_punctuation()
        {
            saw_nl = false;
            i += 2;
            continue;
        }
        if open == b'(' && b == b'(' {
            return None;
        }
        if b == close {
            let raw = s.get(start + 1..i)?;
            return Some((i + 1, entity::unescape(raw)));
        }
        if b == b'\n' {
            if saw_nl {
                return None;
            }
            saw_nl = true;
        } else if !matches!(b, b' ' | b'\t') {
            saw_nl = false;
        }
        i += 1;
    }
    None
}

pub fn skip_ws_one_nl(bytes: &[u8], mut i: usize) -> usize {
    let mut saw_nl = false;
    while let Some(&b) = bytes.get(i) {
        if matches!(b, b' ' | b'\t') {
            i += 1;
        } else if b == b'\n' && !saw_nl {
            saw_nl = true;
            i += 1;
        } else {
            break;
        }
    }
    i
}

fn rest_of_line_blank(bytes: &[u8], mut i: usize) -> Option<usize> {
    while let Some(&b) = bytes.get(i) {
        if matches!(b, b' ' | b'\t') {
            i += 1;
        } else if b == b'\n' {
            return Some(i + 1);
        } else {
            return None;
        }
    }
    Some(i)
}

pub fn parse_ref_def(s: &str, start: usize) -> Option<(usize, String, LinkDef)> {
    let bytes = s.as_bytes();
    let mut i = start;
    let mut spaces = 0usize;
    while spaces < 3 && bytes.get(i) == Some(&b' ') {
        spaces += 1;
        i += 1;
    }
    let (after_label, raw_label) = parse_label(s, i)?;
    if bytes.get(after_label) != Some(&b':') || raw_label.starts_with('^') {
        return None;
    }
    let dest_start = skip_ws_one_nl(bytes, after_label + 1);
    let (after_dest, target) = parse_destination(s, dest_start)?;
    let title_start = skip_ws_one_nl(bytes, after_dest);
    if title_start > after_dest
        && let Some((after_title, title)) = parse_title(s, title_start)
        && let Some(end) = rest_of_line_blank(bytes, after_title)
    {
        let at = dest_start..after_dest;
        return Some((
            end,
            normalize_label(&raw_label),
            LinkDef { target, title, at },
        ));
    }
    let end = rest_of_line_blank(bytes, after_dest)?;
    Some((
        end,
        normalize_label(&raw_label),
        LinkDef {
            target,
            title: String::new(),
            at: dest_start..after_dest,
        },
    ))
}
