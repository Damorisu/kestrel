use crate::Align;
use crate::map::MappedText;
use std::ops::Range;

pub fn parse_delimiter_row(line: &str) -> Option<Vec<Align>> {
    let trimmed = line.trim_matches([' ', '\t']);
    if !trimmed.contains('|') {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    if bytes.first() == Some(&b'|') {
        start += 1;
    }
    if end > start && bytes.get(end - 1) == Some(&b'|') && !is_escaped_pipe(bytes, end - 1) {
        end -= 1;
    }
    if start >= end {
        return None;
    }
    let inner = trimmed.get(start..end)?;
    let mut aligns = Vec::new();
    for part in inner.split('|') {
        let cell = part.trim_matches([' ', '\t']);
        aligns.push(parse_align(cell)?);
    }
    Some(aligns)
}

fn parse_align(cell: &str) -> Option<Align> {
    let bytes = cell.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let left = bytes.first() == Some(&b':');
    let right = bytes.len() >= 2 && bytes.last() == Some(&b':');
    let dash_start = usize::from(left);
    let dash_end = bytes.len() - usize::from(right);
    if dash_start >= dash_end {
        return None;
    }
    let dashes = bytes.get(dash_start..dash_end)?;
    if !dashes.iter().all(|&b| b == b'-') {
        return None;
    }
    Some(match (left, right) {
        (true, true) => Align::Center,
        (true, false) => Align::Left,
        (false, true) => Align::Right,
        (false, false) => Align::None,
    })
}

pub fn split_row(source: &str, range: Range<usize>, limit: Option<usize>) -> Vec<MappedText> {
    let Some(raw) = source.get(range.clone()) else {
        return Vec::new();
    };
    let bytes = raw.as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && matches!(bytes.get(start), Some(b' ' | b'\t')) {
        start += 1;
    }
    while end > start && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
        end -= 1;
    }
    if start < end && bytes.get(start) == Some(&b'|') {
        start += 1;
    }
    if end > start && bytes.get(end - 1) == Some(&b'|') && !is_escaped_pipe(bytes, end - 1) {
        end -= 1;
    }
    if start >= end {
        return if bytes.contains(&b'|') {
            let mut count = 0usize;
            for (idx, &b) in bytes.iter().enumerate() {
                if b == b'|' && !is_escaped_pipe(bytes, idx) {
                    count += 1;
                }
            }
            if count >= 2 {
                vec![MappedText::new()]
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
    }
    let mut cells = Vec::new();
    let mut cell_start = start;
    let mut i = start;
    while i <= end {
        let is_sep = i == end || (bytes.get(i) == Some(&b'|') && !is_escaped_pipe(bytes, i));
        if is_sep {
            if let Some(max) = limit
                && cells.len() >= max
            {
                break;
            }
            cells.push(build_cell(
                source,
                range.start + cell_start..range.start + i,
            ));
            cell_start = i + 1;
        }
        i += 1;
    }
    cells
}

fn is_escaped_pipe(bytes: &[u8], pipe_idx: usize) -> bool {
    let mut slashes = 0usize;
    let mut k = pipe_idx;
    while k > 0 {
        k -= 1;
        if bytes.get(k) == Some(&b'\\') {
            slashes += 1;
        } else {
            break;
        }
    }
    slashes % 2 == 1
}

fn build_cell(source: &str, range: Range<usize>) -> MappedText {
    let Some(raw) = source.get(range.clone()) else {
        return MappedText::new();
    };
    let bytes = raw.as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && matches!(bytes.get(start), Some(b' ' | b'\t')) {
        start += 1;
    }
    while end > start && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
        end -= 1;
    }
    let mut out = MappedText::new();
    let mut seg_start = start;
    let mut i = start;
    while i < end {
        if bytes.get(i) == Some(&b'\\') && bytes.get(i + 1) == Some(&b'|') {
            if i > seg_start {
                out.push_slice(source, range.start + seg_start..range.start + i);
            }
            out.push_mapped("|", range.start + i..range.start + i + 2);
            i += 2;
            seg_start = i;
        } else {
            i += 1;
        }
    }
    if end > seg_start {
        out.push_slice(source, range.start + seg_start..range.start + end);
    }
    out
}
