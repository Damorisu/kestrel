use crate::tables;
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gcb {
    Other,
    Cr,
    Lf,
    Control,
    Extend,
    Zwj,
    RegionalIndicator,
    Prepend,
    SpacingMark,
    L,
    V,
    T,
    Lv,
    Lvt,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wb {
    Other,
    Cr,
    Lf,
    Newline,
    Extend,
    Zwj,
    RegionalIndicator,
    Format,
    Katakana,
    HebrewLetter,
    ALetter,
    SingleQuote,
    DoubleQuote,
    MidNumLet,
    MidLetter,
    MidNum,
    Numeric,
    ExtendNumLet,
    WSegSpace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Incb {
    None,
    Linker,
    Consonant,
    Extend,
}

fn compare(start: u32, end: u32, c: char) -> Ordering {
    let point = u32::from(c);
    point.clamp(start, end).cmp(&point)
}

fn lookup<T: Copy>(table: &[(u32, u32, T)], c: char, default: T) -> T {
    table
        .binary_search_by(|&(start, end, _)| compare(start, end, c))
        .ok()
        .and_then(|i| table.get(i))
        .map_or(default, |row| row.2)
}

pub fn gcb(c: char) -> Gcb {
    lookup(&tables::GCB, c, Gcb::Other)
}
pub fn wb(c: char) -> Wb {
    lookup(&tables::WB, c, Wb::Other)
}
pub fn incb(c: char) -> Incb {
    lookup(&tables::INCB, c, Incb::None)
}
pub fn ext_pict(c: char) -> bool {
    tables::EXT_PICT
        .binary_search_by(|&(start, end)| compare(start, end, c))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_endpoints() {
        assert_eq!(crate::UNICODE_VERSION, (18, 0, 0));
        for &(a, b, value) in &tables::GCB {
            for c in [a, b] {
                assert_eq!(gcb(char::from_u32(c).unwrap()), value);
            }
        }
        for &(a, b, value) in &tables::WB {
            for c in [a, b] {
                assert_eq!(wb(char::from_u32(c).unwrap()), value);
            }
        }
        for &(a, b, value) in &tables::INCB {
            for c in [a, b] {
                assert_eq!(incb(char::from_u32(c).unwrap()), value);
            }
        }
        for &(a, b) in &tables::EXT_PICT {
            for c in [a, b] {
                assert!(ext_pict(char::from_u32(c).unwrap()));
            }
        }
    }

    #[test]
    fn properties_and_defaults() {
        assert_eq!(gcb('각'), Gcb::Lvt);
        assert_eq!(wb('A'), Wb::ALetter);
        assert_eq!(incb('\u{94d}'), Incb::Linker);
        assert!(ext_pict('\u{1f600}'));
        for c in ['\u{378}', '\u{10ffff}'] {
            assert_eq!(gcb(c), Gcb::Other);
            assert_eq!(wb(c), Wb::Other);
            assert_eq!(incb(c), Incb::None);
            assert!(!ext_pict(c));
        }
    }
}
