use crate::Span;
use crate::emphasis::DelimKind;
use crate::unicode::{
    is_cjk, is_open_bracket, is_unicode_punctuation, is_unicode_whitespace, replace_nul,
};
use std::collections::HashMap;

pub struct BacktickIndex {
    runs: HashMap<usize, Vec<usize>>,
    cursors: HashMap<usize, usize>,
}

impl BacktickIndex {
    pub fn build(bytes: &[u8], from: usize) -> Self {
        let mut runs: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut i = from;
        while i < bytes.len() {
            if bytes.get(i) == Some(&b'`') {
                let start = i;
                while bytes.get(i) == Some(&b'`') {
                    i += 1;
                }
                runs.entry(i - start).or_default().push(start);
            } else {
                i += 1;
            }
        }
        Self {
            runs,
            cursors: HashMap::new(),
        }
    }

    pub fn find_next(&mut self, len: usize, min_pos: usize) -> Option<usize> {
        let positions = self.runs.get(&len)?;
        let cursor = self.cursors.entry(len).or_insert(0);
        while let Some(&pos) = positions.get(*cursor) {
            if pos >= min_pos {
                return Some(pos);
            }
            *cursor += 1;
        }
        None
    }
}

pub fn scan_wikilink(s: &str, open_bracket: usize, embed: bool) -> Option<(usize, Span)> {
    let bytes = s.as_bytes();
    if bytes.get(open_bracket) != Some(&b'[') || bytes.get(open_bracket + 1) != Some(&b'[') {
        return None;
    }
    let inner_start = open_bracket + 2;
    let mut i = inner_start;
    let mut close_start = None;
    while let Some(&b) = bytes.get(i) {
        if matches!(b, b'\n' | b'[') {
            return None;
        }
        if b == b']' {
            if bytes.get(i + 1) == Some(&b']') {
                close_start = Some(i);
                break;
            }
            return None;
        }
        i += 1;
    }
    let close = close_start?;
    let inner = s.get(inner_start..close)?;
    let (target_part, alias) = match inner.split_once('|') {
        Some((left, right)) => {
            let trimmed = right.trim();
            (left, (!trimmed.is_empty()).then(|| replace_nul(trimmed)))
        }
        None => (inner, None),
    };
    let (note_raw, place) = match target_part.split_once('#') {
        Some((n, p)) => {
            let p_trim = p.trim();
            (n.trim(), (!p_trim.is_empty()).then(|| replace_nul(p_trim)))
        }
        None => (target_part.trim(), None),
    };
    if note_raw.is_empty() && place.is_none() {
        return None;
    }
    Some((
        close + 2,
        Span::Wiki {
            note: replace_nul(note_raw),
            place,
            alias,
            embed,
        },
    ))
}

pub fn scan_autolink(s: &str, start: usize) -> Option<(usize, String, String)> {
    let bytes = s.as_bytes();
    if bytes.get(start) != Some(&b'<') {
        return None;
    }
    let mut i = start + 1;
    while let Some(&b) = bytes.get(i) {
        if b == b'>' {
            let inner = s.get(start + 1..i)?;
            if is_uri_autolink(inner) {
                return Some((i + 1, inner.to_owned(), inner.to_owned()));
            }
            if is_email_autolink(inner) {
                return Some((i + 1, format!("mailto:{inner}"), inner.to_owned()));
            }
            return None;
        }
        if b <= 0x20 || b == 0x7F || b == b'<' {
            return None;
        }
        i += 1;
    }
    None
}

fn is_uri_autolink(s: &str) -> bool {
    let Some((scheme, _)) = s.split_once(':') else {
        return false;
    };
    let bytes = scheme.as_bytes();
    if !(2..=32).contains(&bytes.len()) {
        return false;
    }
    let Some(&first) = bytes.first() else {
        return false;
    };
    if !first.is_ascii_alphabetic() {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-'))
}

fn is_email_autolink(s: &str) -> bool {
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return false;
    }
    if !local.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'.' | b'!'
                    | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b'/'
                    | b'='
                    | b'?'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'{'
                    | b'|'
                    | b'}'
                    | b'~'
                    | b'-'
            )
    }) {
        return false;
    }
    for label in domain.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            return false;
        }
        if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
            return false;
        }
        if !bytes
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return false;
        }
    }
    true
}

pub fn scan_tag(s: &str, start: usize) -> Option<(usize, String)> {
    let prev_ok = match s.get(..start).and_then(|head| head.chars().next_back()) {
        None => true,
        Some(c) => is_unicode_whitespace(c) || is_open_bracket(c),
    };
    if !prev_ok {
        return None;
    }
    let rest = s.get(start + 1..)?;
    let mut end = start + 1;
    let mut has_non_digit = false;
    for ch in rest.chars() {
        if ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/') {
            if !ch.is_numeric() {
                has_non_digit = true;
            }
            end += ch.len_utf8();
        } else {
            break;
        }
    }
    if end > start + 1 && has_non_digit {
        let tag = s.get(start + 1..end)?.to_owned();
        Some((end, tag))
    } else {
        None
    }
}

pub fn scan_bare_url(s: &str, start: usize) -> Option<(usize, usize, String)> {
    let rest = s.get(start..)?;
    let prefix_len = if rest.starts_with("https://") {
        8
    } else if rest.starts_with("http://") {
        7
    } else {
        return None;
    };
    let boundary_ok = match s.get(..start).and_then(|head| head.chars().next_back()) {
        None => true,
        Some(c) => !c.is_alphanumeric() && c != '_',
    };
    if !boundary_ok {
        return None;
    }
    let mut end = start + prefix_len;
    let mut brackets = 0usize;
    for ch in s.get(end..)?.chars() {
        match ch {
            '[' => brackets += 1,
            ']' if brackets == 0 => break,
            ']' => brackets -= 1,
            '<' => break,
            _ if is_unicode_whitespace(ch) || ch.is_control() => break,
            _ => {}
        }
        end += ch.len_utf8();
    }
    let url = s.get(start..end)?.as_bytes();
    let opens = url.iter().filter(|&&b| b == b'(').count();
    let mut closes = url.iter().filter(|&&b| b == b')').count();
    for &last in url.iter().rev() {
        match last {
            b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' | b'\'' | b'"' => {}
            b')' if closes > opens => closes -= 1,
            _ => break,
        }
        end -= 1;
    }
    Some((prefix_len, end, s.get(start..end)?.to_owned()))
}

pub fn classify_delim(s: &str, start: usize, end: usize, kind: DelimKind) -> (bool, bool) {
    let before = s
        .get(..start)
        .and_then(|head| head.chars().next_back())
        .unwrap_or('\n');
    let after = s
        .get(end..)
        .and_then(|tail| tail.chars().next())
        .unwrap_or('\n');
    match kind {
        DelimKind::Tilde | DelimKind::Equal => (
            !is_unicode_whitespace(after),
            !is_unicode_whitespace(before),
        ),
        DelimKind::Star | DelimKind::Under => {
            let b_ws = is_unicode_whitespace(before);
            let a_ws = is_unicode_whitespace(after);
            let b_p = is_unicode_punctuation(before);
            let a_p = is_unicode_punctuation(after);
            let b_ws_open = b_ws || (a_p && is_cjk(before));
            let a_ws_close = a_ws || (b_p && is_cjk(after));
            let left = !a_ws && (!a_p || b_ws_open || b_p);
            let right = !b_ws && (!b_p || a_ws_close || a_p);
            if kind == DelimKind::Star {
                (left, right)
            } else {
                let right_for_open = !b_ws_open && (!b_p || a_ws || a_p);
                let left_for_close = !a_ws_close && (!a_p || b_ws || b_p);
                (
                    left && (!right_for_open || b_p),
                    right && (!left_for_close || a_p),
                )
            }
        }
    }
}
