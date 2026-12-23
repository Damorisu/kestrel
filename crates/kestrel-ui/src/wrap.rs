use crate::{Error, Face, Font, Measure, Result, text::is_hidden, visible};
use kestrel_text::segment::grapheme_indices;
use std::{collections::HashMap, ops::Range};

const MAX_WIDTHS: usize = 65_536;
const MAX_WORD_BYTES: usize = 256;
const MAX_ROW_BYTES: usize = 4096;
const TAB_COLUMNS: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span<'a> {
    pub text: &'a str,
    pub font: Font,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceKind {
    Text,
    Tab,
    Mark,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub span: usize,
    pub range: Range<usize>,
    pub kind: PieceKind,
    pub x: f64,
    pub width: f64,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct WrappedRow {
    pub pieces: Vec<Piece>,
    pub width: f64,
}

#[derive(Debug, Default)]
pub struct Widths(HashMap<(Face, u64), HashMap<Box<str>, f64>>);

impl Widths {
    fn of(&mut self, font: Font, text: &str, measure: &dyn Measure) -> Result<f64> {
        let words = self
            .0
            .entry((font.face(), font.pt().to_bits()))
            .or_default();
        if let Some(width) = words.get(text) {
            return Ok(*width);
        }
        let width = measure.metrics(font, text)?.width;
        if words.len() >= MAX_WIDTHS {
            words.clear();
        }
        words.insert(text.into(), width);
        Ok(width)
    }
}

pub fn mark_label(piece: &str) -> Result<String> {
    if piece.len() > MAX_WORD_BYTES {
        return Ok(format!("<{} bytes>", piece.len()));
    }
    visible(piece)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Tail,
    Wide,
    Open,
    Close,
    Space,
    Tab,
    Mark,
    Newline,
}

fn classify(piece: &str) -> Class {
    let Some(first) = piece.chars().next() else {
        return Class::Mark;
    };
    match first {
        '\n' => Class::Newline,
        '\r' if piece.ends_with('\n') => Class::Newline,
        '\t' => Class::Tab,
        _ if is_hidden(first) || piece.len() > MAX_WORD_BYTES => Class::Mark,
        ' ' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200A}' | '\u{3000}' => {
            Class::Space
        }
        ',' | '.' | '!' | '?' | ':' | ';' | ')' | ']' | '}' | '\'' | '"' | '%' => Class::Tail,
        '\u{3001}' | '\u{3002}' | '\u{3005}' | '\u{30FB}' | '\u{30FC}' | '\u{2026}'
        | '\u{FF01}' | '\u{FF09}' | '\u{FF0C}' | '\u{FF0E}' | '\u{FF1A}' | '\u{FF1B}'
        | '\u{FF1F}' | '\u{FF3D}' | '\u{FF5D}' => Class::Close,
        '\u{FF08}' | '\u{FF3B}' | '\u{FF5B}' => Class::Open,
        '\u{3008}'..='\u{3011}' | '\u{3014}'..='\u{301B}' => {
            if u32::from(first) % 2 == 0 {
                Class::Open
            } else {
                Class::Close
            }
        }
        '\u{2E80}'..='\u{30FF}'
        | '\u{31F0}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FF66}'..='\u{FF9D}'
        | '\u{20000}'..='\u{3FFFF}' => Class::Wide,
        _ => Class::Word,
    }
}

fn breaks(before: Class, after: Class) -> bool {
    !matches!(
        (before, after),
        (Class::Open, _)
            | (_, Class::Close | Class::Tail)
            | (Class::Word | Class::Tail, Class::Word)
    )
}

struct Rows<'a> {
    spans: &'a [Span<'a>],
    max: f64,
    measure: &'a dyn Measure,
    widths: &'a mut Widths,
    done: Vec<WrappedRow>,
    row: WrappedRow,
    x: f64,
    bytes: usize,
}

impl<'a> Rows<'a> {
    fn text(&self, span: usize, range: &Range<usize>) -> Result<(Font, &'a str)> {
        self.spans
            .get(span)
            .and_then(|s| Some((s.font, s.text.get(range.clone())?)))
            .ok_or(Error::Invalid("wrap range"))
    }

    fn width(&mut self, span: usize, range: &Range<usize>) -> Result<f64> {
        let (font, text) = self.text(span, range)?;
        self.widths.of(font, text, self.measure)
    }

    fn next_row(&mut self) {
        self.done.push(std::mem::take(&mut self.row));
        self.x = 0.0;
        self.bytes = 0;
    }

    fn push(&mut self, span: usize, range: Range<usize>, kind: PieceKind, width: f64) {
        if self.bytes + range.len() > MAX_ROW_BYTES && !self.row.pieces.is_empty() {
            self.next_row();
        }
        self.bytes += range.len();
        let x = self.x;
        self.x += width;
        if let Some(last) = self.row.pieces.last_mut()
            && kind == PieceKind::Text
            && last.kind == PieceKind::Text
            && last.span == span
            && last.range.end == range.start
        {
            last.range.end = range.end;
            last.width += width;
            return;
        }
        self.row.pieces.push(Piece {
            span,
            range,
            kind,
            x,
            width,
        });
    }

    fn word(&mut self, parts: &mut Vec<(usize, Range<usize>)>) -> Result<()> {
        let bytes: usize = parts.iter().map(|(_, range)| range.len()).sum();
        let mut sizes = Vec::with_capacity(parts.len());
        if bytes <= MAX_WORD_BYTES {
            for (span, range) in parts.iter() {
                sizes.push(self.width(*span, range)?);
            }
        }
        let width: f64 = sizes.iter().sum();
        let whole = bytes <= MAX_WORD_BYTES && width <= self.max;
        if !self.row.pieces.is_empty() && (!whole || self.x + width > self.max) {
            self.next_row();
        }
        if whole {
            for ((span, range), size) in parts.drain(..).zip(sizes) {
                self.push(span, range, PieceKind::Text, size);
            }
        } else {
            for (span, range) in parts.drain(..) {
                let (_, text) = self.text(span, &range)?;
                let ends: Vec<_> = grapheme_indices(text)
                    .map(|(at, g)| at..at + g.len())
                    .collect();
                for part in ends {
                    let part = range.start + part.start..range.start + part.end;
                    let size = self.width(span, &part)?;
                    if self.x + size > self.max && !self.row.pieces.is_empty() {
                        self.next_row();
                    }
                    self.push(span, part, PieceKind::Text, size);
                }
            }
        }
        self.row.width = self.x;
        Ok(())
    }

    fn tab(&mut self, span: usize, range: Range<usize>) -> Result<()> {
        let (font, _) = self.text(span, &range)?;
        let stop = (self.widths.of(font, " ", self.measure)? * TAB_COLUMNS).max(1.0);
        let next = |x: f64| ((x / stop).floor() + 1.0) * stop;
        if next(self.x) > self.max && !self.row.pieces.is_empty() {
            self.next_row();
        }
        let width = next(self.x) - self.x;
        self.push(span, range, PieceKind::Tab, width);
        Ok(())
    }

    fn mark(&mut self, span: usize, range: Range<usize>) -> Result<()> {
        let (font, text) = self.text(span, &range)?;
        let label = mark_label(text)?;
        let width = self.widths.of(font, &label, self.measure)?;
        if self.x + width > self.max && !self.row.pieces.is_empty() {
            self.next_row();
        }
        self.push(span, range, PieceKind::Mark, width);
        self.row.width = self.x;
        Ok(())
    }
}

pub fn wrap(
    spans: &[Span<'_>],
    max: f64,
    measure: &dyn Measure,
    widths: &mut Widths,
) -> Result<Vec<WrappedRow>> {
    let mut rows = Rows {
        spans,
        max,
        measure,
        widths,
        done: Vec::new(),
        row: WrappedRow::default(),
        x: 0.0,
        bytes: 0,
    };
    let mut word: Vec<(usize, Range<usize>)> = Vec::new();
    let mut before = Class::Space;
    for (span, text) in spans.iter().map(|span| span.text).enumerate() {
        for (at, piece) in grapheme_indices(text) {
            let range = at..at + piece.len();
            let class = classify(piece);
            let joins = matches!(
                class,
                Class::Word | Class::Tail | Class::Wide | Class::Open | Class::Close
            );
            if !word.is_empty() && (!joins || breaks(before, class)) {
                rows.word(&mut word)?;
            }
            before = class;
            match class {
                Class::Newline => rows.next_row(),
                Class::Tab => rows.tab(span, range)?,
                Class::Mark => rows.mark(span, range)?,
                Class::Space => {
                    let width = rows.width(span, &range)?;
                    rows.push(span, range, PieceKind::Text, width);
                }
                _ => match word.last_mut() {
                    Some((last, part)) if *last == span && part.end == at => part.end = range.end,
                    _ => word.push((span, range)),
                },
            }
        }
    }
    if !word.is_empty() {
        rows.word(&mut word)?;
    }
    rows.next_row();
    Ok(rows.done)
}
