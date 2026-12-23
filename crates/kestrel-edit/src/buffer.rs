use kestrel_ui::{Error, Result};
use std::ops::Range;

const MAX_BYTES: usize = 4 << 20;

#[derive(Debug)]
pub struct Buffer {
    text: String,
    starts: Vec<usize>,
}

impl Buffer {
    pub fn new(text: String) -> Result<Self> {
        if text.len() > MAX_BYTES {
            return Err(Error::Limit("note bytes"));
        }
        let starts = std::iter::once(0).chain(breaks(&text, 0)).collect();
        Ok(Self { text, starts })
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn slice(&self, range: Range<usize>) -> &str {
        self.text.get(range).unwrap_or_default()
    }

    pub fn lines(&self) -> usize {
        self.starts.len()
    }

    pub fn line_at(&self, offset: usize) -> usize {
        self.starts.partition_point(|&start| start <= offset) - 1
    }

    pub fn full_line(&self, line: usize) -> Range<usize> {
        let edge = |line| self.starts.get(line).copied().unwrap_or(self.text.len());
        edge(line)..edge(line + 1)
    }

    pub fn line(&self, line: usize) -> Range<usize> {
        let full = self.full_line(line);
        let text = self.slice(full.clone());
        let ended = text.strip_suffix('\n');
        let text = ended.map_or(text, |text| text.strip_suffix('\r').unwrap_or(text));
        full.start..full.start + text.len()
    }

    pub fn replace(&mut self, range: &Range<usize>, with: &str) -> Result<()> {
        if self.text.get(range.clone()).is_none() {
            return Err(Error::Invalid("edit range"));
        }
        if self.text.len() - range.len() + with.len() > MAX_BYTES {
            return Err(Error::Limit("note bytes"));
        }
        self.text.replace_range(range.clone(), with);
        let first = self.starts.partition_point(|&start| start <= range.start);
        let last = self.starts.partition_point(|&start| start <= range.end);
        if let Some(after) = self.starts.get_mut(last..) {
            for start in after {
                *start = *start - range.len() + with.len();
            }
        }
        self.starts.splice(first..last, breaks(with, range.start));
        Ok(())
    }
}

fn breaks(text: &str, at: usize) -> impl Iterator<Item = usize> {
    text.match_indices('\n').map(move |(i, _)| at + i + 1)
}
