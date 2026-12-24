use kestrel_text::hangul::compose;
use std::ops::Range;

pub(crate) const MAX_WORD_BYTES: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Token {
    Letter(char),
    Word(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Piece {
    pub(crate) token: Token,
    pub(crate) joined: bool,
    pub(crate) place: Range<usize>,
}

const fn is_dense(c: char) -> bool {
    matches!(
        c,
        '\u{1100}'..='\u{11FF}'
            | '\u{3005}'..='\u{3007}'
            | '\u{3041}'..='\u{3096}'
            | '\u{30A1}'..='\u{30FF}'
            | '\u{3105}'..='\u{318E}'
            | '\u{31A0}'..='\u{31BF}'
            | '\u{31F0}'..='\u{31FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FF66}'..='\u{FF9F}'
            | '\u{20000}'..='\u{3FFFF}'
    )
}

pub(crate) struct Pieces<'a> {
    text: &'a str,
    at: usize,
    end: usize,
}

pub(crate) const fn pieces(text: &str) -> Pieces<'_> {
    Pieces {
        text,
        at: 0,
        end: usize::MAX,
    }
}

impl Pieces<'_> {
    fn letter(&self, first: char) -> (char, usize) {
        let mut next = self.text.get(self.at..).unwrap_or_default().chars();
        next.next();
        let Some(vowel) = next.next() else {
            return (first, first.len_utf8());
        };
        let alone = (first, first.len_utf8());
        let Some(open) = compose(first, vowel, None) else {
            return alone;
        };
        let size = first.len_utf8() + vowel.len_utf8();
        let last = next.next();
        match last.and_then(|last| Some((compose(first, vowel, Some(last))?, last.len_utf8()))) {
            Some((closed, more)) => (closed, size + more),
            None => (open, size),
        }
    }
}

impl Iterator for Pieces<'_> {
    type Item = Piece;

    fn next(&mut self) -> Option<Piece> {
        let rest = self.text.get(self.at..)?;
        let is_part = |c: char| is_dense(c) || c.is_alphanumeric();
        let skipped = rest.find(is_part)?;
        self.at += skipped;
        let rest = rest.get(skipped..)?;
        let first = rest.chars().next()?;
        let (token, size) = if is_dense(first) {
            let (letter, size) = self.letter(first);
            (Token::Letter(letter), size)
        } else {
            let size = rest.find(|c: char| is_dense(c) || !c.is_alphanumeric());
            let size = size.unwrap_or(rest.len());
            let word = rest.get(..size)?;
            let kept = word.get(..word.floor_char_boundary(MAX_WORD_BYTES))?;
            (Token::Word(kept.to_lowercase()), size)
        };
        let joined = self.end == self.at;
        let place = self.at..self.at + size;
        self.at = place.end;
        self.end = place.end;
        Some(Piece {
            token,
            joined,
            place,
        })
    }
}
