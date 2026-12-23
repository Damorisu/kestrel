use crate::{Error, Result};
use kestrel_text::hangul::to_nfc;

pub(crate) fn is_md(name: &str) -> bool {
    name.len() > 3
        && name
            .as_bytes()
            .last_chunk::<3>()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(b".md"))
}

pub(crate) fn strip_md(name: &str) -> &str {
    name.len()
        .checked_sub(3)
        .and_then(|n| name.get(..n))
        .unwrap_or(name)
}

pub(crate) fn check_path(path: &str, note: bool) -> Result<()> {
    if path.is_empty() {
        return if note {
            Err(Error::Invalid("path"))
        } else {
            Ok(())
        };
    }
    if path.len() > 1023 || path.as_bytes().contains(&0) {
        return Err(Error::Invalid("path"));
    }
    let max_parts = if note { 64 } else { 63 };
    let mut last = "";
    for (i, part) in path.split('/').enumerate() {
        if i >= max_parts || part.is_empty() || part.starts_with('.') {
            return Err(Error::Invalid("path"));
        }
        last = part;
    }
    if note && !is_md(last) {
        return Err(Error::Invalid("path"));
    }
    Ok(())
}

const MAX_TITLE_BYTES: usize = 200;

fn unusable(c: char) -> bool {
    c.is_control()
        || "/\\:#^[]|".contains(c)
        || matches!(
            c,
            '\u{061C}' | '\u{200E}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
}

pub fn title_from(text: &str, suffix: &str) -> String {
    let spaced = text.replace(unusable, " ");
    let start = spaced.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    let title = to_nfc(start);
    let room = MAX_TITLE_BYTES.saturating_sub(suffix.len());
    let title = title.get(..title.floor_char_boundary(room)).unwrap_or("");
    let title = title.trim_end();
    let title = if title.is_empty() { "노트" } else { title };
    format!("{title}{suffix}")
}

pub(crate) fn clean_title(title: &str) -> Result<String> {
    if title.chars().any(unusable) {
        return Err(Error::Invalid("title"));
    }
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.len() > 600 || trimmed.starts_with('.') {
        return Err(Error::Invalid("title"));
    }
    let clean = to_nfc(trimmed);
    if clean.len() > MAX_TITLE_BYTES {
        return Err(Error::Invalid("title"));
    }
    Ok(clean.into_owned())
}
