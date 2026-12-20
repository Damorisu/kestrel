use std::ops::Range;

pub fn len(s: &str) -> usize {
    let mut units = 0usize;
    for &b in s.as_bytes() {
        if (b & 0xC0) != 0x80 {
            units += 1 + usize::from(b >= 0xF0);
        }
    }
    units
}

pub fn from_utf8_offset(s: &str, byte: usize) -> Option<usize> {
    s.get(..byte).map(len)
}

pub fn to_utf8_offset(s: &str, unit: usize) -> Option<usize> {
    let mut units = 0usize;
    for (byte, c) in s.char_indices() {
        if units == unit {
            return Some(byte);
        }
        units += c.len_utf16();
        if units > unit {
            return None;
        }
    }
    (units == unit).then_some(s.len())
}

pub fn to_utf8_offset_floor(s: &str, unit: usize) -> usize {
    let mut units = 0usize;
    for (byte, c) in s.char_indices() {
        units += c.len_utf16();
        if units > unit {
            return byte;
        }
    }
    s.len()
}

pub fn range_to_utf8(s: &str, start: usize, len: usize) -> Option<Range<usize>> {
    start.checked_add(len)?;
    let from = to_utf8_offset(s, start)?;
    let tail = s.get(from..)?;
    let rel_end = to_utf8_offset(tail, len)?;
    Some(from..from + rel_end)
}

pub fn decode(units: &[u16]) -> Option<String> {
    String::from_utf16(units).ok()
}

pub fn decode_lossy(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}
