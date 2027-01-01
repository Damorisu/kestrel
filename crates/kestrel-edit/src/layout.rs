use crate::buffer::Buffer;
use kestrel_text::segment::grapheme_indices;
use kestrel_ui::{Face, Font, Measure, PieceKind, Result, Span, Widths, WrappedRow, wrap};
use std::ops::Range;

const FONT_PT: f64 = 15.0;
const CODE_PT: f64 = 13.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Body,
    Heading,
    Code,
}

impl Style {
    pub fn font(self) -> Result<Font> {
        match self {
            Self::Body => Font::new(Face::System, FONT_PT),
            Self::Heading => Font::new(Face::Emphasis, FONT_PT),
            Self::Code => Font::new(Face::Mono, CODE_PT),
        }
    }
}

#[derive(Debug)]
struct Line {
    style: Style,
    rows: Vec<WrappedRow>,
}

#[derive(Debug, Default)]
pub struct Layout {
    width: f64,
    widths: Widths,
    lines: Vec<Option<Line>>,
    tops: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spot {
    pub at: usize,
    pub hang: bool,
}

#[derive(Debug)]
pub struct RowView<'a> {
    pub index: usize,
    pub range: Range<usize>,
    pub line: Range<usize>,
    pub font: Font,
    row: &'a WrappedRow,
    text: &'a str,
}

impl Layout {
    pub fn changed(&mut self, lines: Range<usize>, count: usize) {
        if lines.end <= self.lines.len() {
            self.lines.splice(lines, (0..count).map(|_| None));
        }
    }

    pub fn refresh(&mut self, buffer: &Buffer, width: f64, measure: &dyn Measure) -> Result<()> {
        if self.width != width || self.lines.len() != buffer.lines() {
            self.width = width;
            self.lines.clear();
            self.lines.resize_with(buffer.lines(), || None);
        }
        self.tops.clear();
        let mut top = 0;
        let mut fence = Fence::default();
        for (index, line) in self.lines.iter_mut().enumerate() {
            let text = buffer.slice(buffer.line(index));
            let style = fence.style(index, text);
            if line.as_ref().is_none_or(|line| line.style != style) {
                let font = style.font()?;
                let rows = wrap(&[Span { text, font }], width, measure, &mut self.widths)?;
                *line = Some(Line { style, rows });
            }
            self.tops.push(top);
            top += line.as_ref().map_or(0, |line| line.rows.len());
        }
        self.tops.push(top);
        Ok(())
    }

    pub fn is_code(&self, line: usize) -> bool {
        let line = self.lines.get(line).and_then(Option::as_ref);
        line.is_some_and(|line| line.style == Style::Code)
    }

    pub fn rows(&self) -> usize {
        self.tops.last().copied().unwrap_or(0)
    }

    pub fn line_of_row(&self, row: usize) -> usize {
        let last = self.lines.len().saturating_sub(1);
        self.tops
            .partition_point(|&top| top <= row)
            .saturating_sub(1)
            .min(last)
    }

    pub fn row<'a>(&'a self, buffer: &'a Buffer, index: usize) -> Option<RowView<'a>> {
        let at = self
            .tops
            .partition_point(|&top| top <= index)
            .checked_sub(1)?;
        let line = self.lines.get(at)?.as_ref()?;
        let row = line.rows.get(index - self.tops.get(at)?)?;
        let span = buffer.line(at);
        let ends = [row.pieces.first(), row.pieces.last()];
        let range = match ends {
            [Some(first), Some(last)] => {
                span.start + first.range.start..span.start + last.range.end
            }
            _ => span.clone(),
        };
        Some(RowView {
            index,
            range,
            text: buffer.slice(span.clone()),
            line: span,
            font: line.style.font().ok()?,
            row,
        })
    }

    pub fn row_of<'a>(&'a self, buffer: &'a Buffer, spot: Spot) -> Option<RowView<'a>> {
        let line = buffer.line_at(spot.at);
        let (first, end) = (*self.tops.get(line)?, *self.tops.get(line + 1)?);
        let mut rows = (first..end)
            .rev()
            .filter_map(|index| self.row(buffer, index));
        rows.find(|row| {
            let start = row.range.start;
            start < spot.at || start == spot.at && !spot.hang || row.index == first
        })
    }
}

impl RowView<'_> {
    pub fn pieces(&self) -> impl Iterator<Item = (PieceKind, Range<usize>, f64, f64)> {
        let start = self.line.start;
        let place = move |r: &Range<usize>| start + r.start..start + r.end;
        let pieces = self.row.pieces.iter();
        pieces.map(move |p| (p.kind, place(&p.range), p.x, p.width))
    }

    pub fn wrapped(&self) -> bool {
        self.range.end < self.line.end
    }

    fn piece(&self, range: &Range<usize>) -> &str {
        let start = self.line.start;
        let text = self.text.get(range.start - start..range.end - start);
        text.unwrap_or_default()
    }

    pub fn x(&self, at: usize, measure: &dyn Measure) -> Result<f64> {
        for (kind, range, x, width) in self.pieces() {
            if at <= range.start {
                return Ok(x);
            }
            if at < range.end {
                return Ok(match kind {
                    PieceKind::Text => {
                        let text = self.piece(&range);
                        x + measure.x(self.font, text, floor(text, at - range.start))?
                    }
                    PieceKind::Tab | PieceKind::Mark => x + width,
                });
            }
        }
        Ok(self
            .pieces()
            .last()
            .map_or(0.0, |(_, _, x, width)| x + width))
    }

    pub fn hit(&self, target: f64, measure: &dyn Measure) -> Result<Spot> {
        for (kind, range, x, width) in self.pieces() {
            if target >= x + width {
                continue;
            }
            let at = match kind {
                PieceKind::Text if width > 0.0 => {
                    let inside = (target - x).max(0.0);
                    range.start + measure.hit(self.font, self.piece(&range), inside)?
                }
                _ if target < x + width / 2.0 => range.start,
                _ => range.end,
            };
            return Ok(self.spot(at));
        }
        Ok(self.spot(self.range.end))
    }

    pub fn spot(&self, at: usize) -> Spot {
        Spot {
            at,
            hang: at == self.range.end && self.wrapped(),
        }
    }
}

pub fn floor(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    let starts = grapheme_indices(text).map(|(start, _)| start);
    starts.take_while(|start| *start <= at).last().unwrap_or(0)
}

#[derive(Default)]
struct Fence {
    open: Option<(char, usize)>,
    front: bool,
}

impl Fence {
    fn style(&mut self, index: usize, text: &str) -> Style {
        if index == 0 && text.trim_end() == "---" {
            self.front = true;
            return Style::Code;
        }
        if self.front {
            self.front = !matches!(text.trim_end(), "---" | "...");
            return Style::Code;
        }
        let body = text.trim_start_matches(' ');
        let first = body.chars().next().unwrap_or(' ');
        let run = body.len() - body.trim_start_matches(first).len();
        let fence = matches!(first, '`' | '~') && run >= 3 && text.len() - body.len() < 4;
        let rest = body.get(run..).unwrap_or_default();
        match self.open {
            Some((open, count)) => {
                if fence && first == open && run >= count && rest.trim().is_empty() {
                    self.open = None;
                }
                Style::Code
            }
            None if fence && !(first == '`' && rest.contains('`')) => {
                self.open = Some((first, run));
                Style::Code
            }
            None if first == '#' && run <= 6 && (rest.is_empty() || rest.starts_with(' ')) => {
                Style::Heading
            }
            None => Style::Body,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_follow_front_matter_fences_and_headings() {
        let text =
            "---\ntag: a\n---\n# 제목\n본문\n```rust\n# 코드\n``\n```\n## 둘\n#태그\n~~~\n```\n~~~";
        let mut fence = Fence::default();
        let styles: String = text
            .lines()
            .enumerate()
            .map(|(index, line)| match fence.style(index, line) {
                Style::Body => 'b',
                Style::Heading => 'h',
                Style::Code => 'c',
            })
            .collect();
        assert_eq!(styles, "ccchbcccchbccc");
    }
}
