use crate::props::{Gcb, Incb, Wb, ext_pict, gcb, incb, wb};

fn segments(
    text: &str,
    mut joins: impl FnMut(char, &str) -> bool,
) -> impl Iterator<Item = (usize, &str)> {
    let mut chars = text.char_indices();
    let mut start = 0;
    std::iter::from_fn(move || {
        if start == text.len() {
            return None;
        }
        let mut end = text.len();
        while let Some((offset, c)) = chars.next() {
            if !joins(c, chars.as_str()) && offset != 0 {
                end = offset;
                break;
            }
        }
        let piece = text.get(start..end)?;
        let offset = std::mem::replace(&mut start, end);
        Some((offset, piece))
    })
}

pub fn graphemes(text: &str) -> impl Iterator<Item = &str> {
    grapheme_indices(text).map(|(_, piece)| piece)
}

pub fn grapheme_indices(text: &str) -> impl Iterator<Item = (usize, &str)> {
    use Gcb::*;
    let mut left = Other;
    let mut linker = false;
    let mut pictographic = false;
    let mut pictographic_zwj = false;
    let mut odd_ri = false;
    segments(text, move |c, _| {
        let right = gcb(c);
        let indic = incb(c);
        let pict = ext_pict(c);
        let join = match (left, right) {
            (Cr, Lf) => true,
            (Control | Cr | Lf, _) | (_, Control | Cr | Lf) => false,
            (L, L | V | Lv | Lvt) | (Lv | V, V | T) | (Lvt | T, T) => true,
            (_, Extend | Zwj | SpacingMark) | (Prepend, _) => true,
            _ => {
                (linker && indic == Incb::Consonant)
                    || (pictographic_zwj && pict)
                    || (odd_ri && right == RegionalIndicator)
            }
        };
        linker = indic == Incb::Linker || (linker && indic == Incb::Extend);
        pictographic_zwj = pictographic && right == Zwj;
        pictographic = pict || (pictographic && right == Extend);
        odd_ri = right == RegionalIndicator && !odd_ri;
        left = right;
        join
    })
}

pub fn words(text: &str) -> impl Iterator<Item = &str> {
    word_indices(text).map(|(_, piece)| piece)
}

fn ignored(property: Wb) -> bool {
    matches!(property, Wb::Extend | Wb::Format | Wb::Zwj)
}

pub fn word_indices(text: &str) -> impl Iterator<Item = (usize, &str)> {
    use Wb::*;
    let mut adjacent = Other;
    let mut before = Other;
    let mut left = Other;
    let mut odd_ri = false;
    segments(text, move |c, tail| {
        let right = wb(c);
        let join = match (adjacent, right) {
            (Cr, Lf) => true,
            (Cr | Lf | Newline, _) | (_, Cr | Lf | Newline) => false,
            (Zwj, _) if ext_pict(c) => true,
            (WSegSpace, WSegSpace) => true,
            (_, Extend | Format | Zwj) => true,
            (_, RegionalIndicator) => odd_ri,
            _ => word_pair(before, left, right, tail),
        };
        if !ignored(right) {
            before = left;
            left = right;
            odd_ri = right == RegionalIndicator && !odd_ri;
        }
        adjacent = right;
        join
    })
}

fn word_pair(before: Wb, left: Wb, right: Wb, tail: &str) -> bool {
    use Wb::*;
    let next = || tail.chars().map(wb).find(|&p| !ignored(p));
    match (left, right) {
        (ALetter | HebrewLetter | Numeric, ALetter | HebrewLetter | Numeric) => true,
        (HebrewLetter, SingleQuote) => true,
        (ALetter | HebrewLetter, MidLetter | MidNumLet | SingleQuote) => {
            matches!(next(), Some(ALetter | HebrewLetter))
        }
        (MidLetter | MidNumLet | SingleQuote, ALetter | HebrewLetter) => {
            matches!(before, ALetter | HebrewLetter)
        }
        (HebrewLetter, DoubleQuote) => next() == Some(HebrewLetter),
        (DoubleQuote, HebrewLetter) => before == HebrewLetter,
        (Numeric, MidNum | MidNumLet | SingleQuote) => next() == Some(Numeric),
        (MidNum | MidNumLet | SingleQuote, Numeric) => before == Numeric,
        (Katakana, Katakana)
        | (ALetter | HebrewLetter | Numeric | Katakana | ExtendNumLet, ExtendNumLet)
        | (ExtendNumLet, ALetter | HebrewLetter | Numeric | Katakana) => true,
        _ => false,
    }
}
