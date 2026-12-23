use crate::entity;
use crate::map::MappedText;
use std::ops::Range;

#[derive(Debug, Clone, Copy)]
pub struct LineSpan {
    pub start: usize,
    pub end: usize,
    pub line_end: usize,
}

pub fn split_lines(source: &str, from: usize) -> Vec<LineSpan> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut i = from;
    while i < bytes.len() {
        let start = i;
        while let Some(&b) = bytes.get(i) {
            if b == b'\n' || b == b'\r' {
                break;
            }
            i += 1;
        }
        let end = i;
        if bytes.get(i) == Some(&b'\r') {
            i += 1;
            if bytes.get(i) == Some(&b'\n') {
                i += 1;
            }
        } else if bytes.get(i) == Some(&b'\n') {
            i += 1;
        }
        lines.push(LineSpan {
            start,
            end,
            line_end: i,
        });
    }
    lines
}

pub fn parse_frontmatter(source: &str, lines: &[LineSpan]) -> Option<(Range<usize>, usize)> {
    let first = lines.first()?;
    let first_str = source.get(first.start..first.end)?;
    if first_str.trim_end_matches([' ', '\t']) != "---" {
        return None;
    }
    for (idx, line) in lines.iter().enumerate().skip(1) {
        let text = source.get(line.start..line.end)?;
        let trimmed = text.trim_end_matches([' ', '\t']);
        if trimmed == "---" || trimmed == "..." {
            return Some((first.line_end..line.start, idx + 1));
        }
    }
    None
}

#[derive(Clone, Copy)]
pub struct LineCursor<'a> {
    pub source: &'a str,
    pub byte: usize,
    pub end: usize,
    pub col: usize,
    pub tab_rem: usize,
}

impl<'a> LineCursor<'a> {
    pub fn new(source: &'a str, line: LineSpan) -> Self {
        Self {
            source,
            byte: line.start,
            end: line.end,
            col: 0,
            tab_rem: 0,
        }
    }

    pub fn peek_indent(&self) -> (usize, usize, usize) {
        let bytes = self.source.as_bytes();
        let mut cols = self.tab_rem;
        let mut col = self.col + self.tab_rem;
        let mut b = if self.tab_rem > 0 {
            self.byte + 1
        } else {
            self.byte
        };
        while b < self.end {
            match bytes.get(b) {
                Some(&b' ') => {
                    cols += 1;
                    col += 1;
                    b += 1;
                }
                Some(&b'\t') => {
                    let w = 4 - (col % 4);
                    cols += w;
                    col += w;
                    b += 1;
                }
                _ => break,
            }
        }
        (cols, b, col)
    }

    pub fn indent(&self) -> usize {
        self.peek_indent().0
    }

    pub fn is_blank(&self) -> bool {
        self.peek_indent().1 >= self.end
    }

    pub fn next_non_ws_byte(&self) -> Option<u8> {
        let (_, b, _) = self.peek_indent();
        if b < self.end {
            self.source.as_bytes().get(b).copied()
        } else {
            None
        }
    }

    pub fn advance_cols(&mut self, mut n: usize) {
        let bytes = self.source.as_bytes();
        if self.tab_rem > 0 {
            if n < self.tab_rem {
                self.tab_rem -= n;
                self.col += n;
                return;
            }
            n -= self.tab_rem;
            self.col += self.tab_rem;
            self.tab_rem = 0;
            self.byte += 1;
        }
        while n > 0 && self.byte < self.end {
            match bytes.get(self.byte) {
                Some(&b' ') => {
                    self.byte += 1;
                    self.col += 1;
                    n -= 1;
                }
                Some(&b'\t') => {
                    let w = 4 - (self.col % 4);
                    if n < w {
                        self.col += n;
                        self.tab_rem = w - n;
                        return;
                    }
                    n -= w;
                    self.col += w;
                    self.byte += 1;
                }
                _ => break,
            }
        }
    }

    pub fn advance_to_non_ws(&mut self) {
        let (_, b, col) = self.peek_indent();
        self.byte = b;
        self.col = col;
        self.tab_rem = 0;
    }

    pub fn advance_bytes(&mut self, count: usize) {
        if self.tab_rem > 0 {
            self.col += self.tab_rem;
            self.tab_rem = 0;
            self.byte += 1;
        }
        let target = (self.byte + count).min(self.end);
        self.col += target - self.byte;
        self.byte = target;
    }

    pub fn rest_range(&self) -> Range<usize> {
        let start = if self.tab_rem > 0 {
            (self.byte + 1).min(self.end)
        } else {
            self.byte.min(self.end)
        };
        start..self.end
    }

    pub fn rest_str(&self) -> &'a str {
        self.source.get(self.rest_range()).unwrap_or_default()
    }

    pub fn rest_with_tab_spaces(&self) -> String {
        let mut out = String::with_capacity(self.tab_rem + self.end.saturating_sub(self.byte));
        for _ in 0..self.tab_rem {
            out.push(' ');
        }
        out.push_str(self.rest_str());
        out
    }

    pub fn source_start(&self) -> usize {
        self.byte.min(self.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListMarker {
    Bullet(u8),
    Ordered(u8),
}

pub struct ListMatch {
    pub marker: ListMarker,
    pub start: Option<u32>,
    pub padding: usize,
    pub consume_cols: usize,
    pub marker_bytes: usize,
    pub is_empty_line: bool,
}

pub fn match_thematic_break(cursor: &LineCursor<'_>) -> bool {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b >= cursor.end {
        return false;
    }
    let Some(rest) = cursor.source.get(b..cursor.end) else {
        return false;
    };
    let bytes = rest.as_bytes();
    let Some(&ch) = bytes.first() else {
        return false;
    };
    if !matches!(ch, b'-' | b'*' | b'_') {
        return false;
    }
    let mut count = 0usize;
    for &c in bytes {
        if c == ch {
            count += 1;
        } else if !matches!(c, b' ' | b'\t') {
            return false;
        }
    }
    count >= 3
}

pub fn match_atx_heading(cursor: &LineCursor<'_>) -> Option<(u8, Range<usize>)> {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b >= cursor.end {
        return None;
    }
    let bytes = cursor.source.as_bytes();
    let mut i = b;
    while i < cursor.end && bytes.get(i) == Some(&b'#') {
        i += 1;
    }
    let level = i - b;
    if !(1..=6).contains(&level) {
        return None;
    }
    if i < cursor.end && !matches!(bytes.get(i), Some(b' ' | b'\t')) {
        return None;
    }
    while i < cursor.end && matches!(bytes.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    let mut end = cursor.end;
    while end > i && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
        end -= 1;
    }
    let mut hash_start = end;
    while hash_start > i && bytes.get(hash_start - 1) == Some(&b'#') {
        hash_start -= 1;
    }
    if hash_start < end
        && (hash_start == i || matches!(bytes.get(hash_start - 1), Some(b' ' | b'\t')))
    {
        end = hash_start;
        while end > i && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
            end -= 1;
        }
    }
    Some((level as u8, i..end))
}

pub fn match_setext_underline(cursor: &LineCursor<'_>) -> Option<u8> {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b >= cursor.end {
        return None;
    }
    let bytes = cursor.source.as_bytes();
    let ch = *bytes.get(b)?;
    if !matches!(ch, b'=' | b'-') {
        return None;
    }
    let mut i = b;
    while i < cursor.end && bytes.get(i) == Some(&ch) {
        i += 1;
    }
    while i < cursor.end && matches!(bytes.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    if i == cursor.end {
        Some(if ch == b'=' { 1 } else { 2 })
    } else {
        None
    }
}

pub fn match_fenced_open(cursor: &LineCursor<'_>) -> Option<(u8, usize, usize, String)> {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b >= cursor.end {
        return None;
    }
    let bytes = cursor.source.as_bytes();
    let ch = *bytes.get(b)?;
    if !matches!(ch, b'`' | b'~') {
        return None;
    }
    let mut i = b;
    while i < cursor.end && bytes.get(i) == Some(&ch) {
        i += 1;
    }
    let len = i - b;
    if len < 3 {
        return None;
    }
    let raw_info = cursor.source.get(i..cursor.end)?;
    if ch == b'`' && raw_info.contains('`') {
        return None;
    }
    let info = entity::unescape(raw_info.trim_matches([' ', '\t']));
    Some((ch, len, indent, info))
}

pub fn match_fenced_close(cursor: &LineCursor<'_>, fence_char: u8, fence_len: usize) -> bool {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b >= cursor.end {
        return false;
    }
    let bytes = cursor.source.as_bytes();
    let mut i = b;
    while i < cursor.end && bytes.get(i) == Some(&fence_char) {
        i += 1;
    }
    if i - b < fence_len {
        return false;
    }
    while i < cursor.end && matches!(bytes.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    i == cursor.end
}

pub fn match_hidden_line(cursor: &LineCursor<'_>) -> bool {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b + 2 > cursor.end {
        return false;
    }
    let bytes = cursor.source.as_bytes();
    if bytes.get(b) != Some(&b'%') || bytes.get(b + 1) != Some(&b'%') {
        return false;
    }
    let mut i = b + 2;
    while i < cursor.end && matches!(bytes.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    i == cursor.end
}

pub fn match_list_marker(cursor: &LineCursor<'_>) -> Option<ListMatch> {
    let (indent, b, col_after_indent) = cursor.peek_indent();
    if indent > 3 || b >= cursor.end {
        return None;
    }
    let bytes = cursor.source.as_bytes();
    let first = *bytes.get(b)?;
    let (marker, start, marker_bytes) = if matches!(first, b'-' | b'*' | b'+') {
        (ListMarker::Bullet(first), None, 1usize)
    } else if first.is_ascii_digit() {
        let mut i = b;
        let mut val = 0u32;
        while i < cursor.end && i - b < 9 && bytes.get(i).is_some_and(u8::is_ascii_digit) {
            let d = u32::from(bytes.get(i).copied().unwrap_or(b'0') - b'0');
            val = val.saturating_mul(10).saturating_add(d);
            i += 1;
        }
        let delim = *bytes.get(i)?;
        if !matches!(delim, b'.' | b')') {
            return None;
        }
        (ListMarker::Ordered(delim), Some(val), i - b + 1)
    } else {
        return None;
    };
    let after_marker = b + marker_bytes;
    let col_after_marker = col_after_indent + marker_bytes;
    if after_marker < cursor.end && !matches!(bytes.get(after_marker), Some(b' ' | b'\t')) {
        return None;
    }
    let mut probe = *cursor;
    probe.byte = after_marker;
    probe.col = col_after_marker;
    probe.tab_rem = 0;
    let (spaces_after, next_b, _) = probe.peek_indent();
    let is_empty_line = next_b >= cursor.end;
    let consume_cols = if is_empty_line || spaces_after >= 5 {
        if after_marker < cursor.end { 1 } else { 0 }
    } else {
        spaces_after
    };
    let padding = indent
        + marker_bytes
        + if is_empty_line || spaces_after >= 5 {
            1
        } else {
            spaces_after
        };
    Some(ListMatch {
        marker,
        start,
        padding,
        consume_cols,
        marker_bytes,
        is_empty_line,
    })
}

pub fn match_callout_header(cursor: &LineCursor<'_>) -> Option<(String, Option<bool>, MappedText)> {
    let (indent, b, _) = cursor.peek_indent();
    if indent > 3 || b + 3 > cursor.end {
        return None;
    }
    let bytes = cursor.source.as_bytes();
    if bytes.get(b) != Some(&b'[') || bytes.get(b + 1) != Some(&b'!') {
        return None;
    }
    let name_start = b + 2;
    let mut i = name_start;
    while i < cursor.end {
        let ch = cursor.source.get(i..cursor.end)?.chars().next()?;
        if ch == ']' {
            break;
        }
        if ch == '[' || ch.is_whitespace() || ch.is_control() {
            return None;
        }
        i += ch.len_utf8();
    }
    if i == name_start || i >= cursor.end || bytes.get(i) != Some(&b']') {
        return None;
    }
    let name = cursor.source.get(name_start..i)?.to_lowercase();
    let mut pos = i + 1;
    let folded = match bytes.get(pos) {
        Some(&b'+') => {
            pos += 1;
            Some(false)
        }
        Some(&b'-') => {
            pos += 1;
            Some(true)
        }
        _ => None,
    };
    if pos < cursor.end && !matches!(bytes.get(pos), Some(b' ' | b'\t')) {
        return None;
    }
    while pos < cursor.end && matches!(bytes.get(pos), Some(b' ' | b'\t')) {
        pos += 1;
    }
    let mut end = cursor.end;
    while end > pos && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
        end -= 1;
    }
    let mut title = MappedText::new();
    if pos < end {
        title.push_slice(cursor.source, pos..end);
    }
    Some((name, folded, title))
}
