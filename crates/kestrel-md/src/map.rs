use std::ops::Range;

#[derive(Debug, Clone, Copy)]
struct Seg {
    buf_start: usize,
    buf_end: usize,
    src_start: usize,
    src_end: usize,
    direct: bool,
}

#[derive(Debug, Clone, Default)]
pub struct MappedText {
    text: String,
    segs: Vec<Seg>,
}

impl MappedText {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn push_slice(&mut self, source: &str, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        let Some(slice) = source.get(range.clone()) else {
            return;
        };
        let buf_start = self.text.len();
        self.text.push_str(slice);
        let buf_end = self.text.len();
        if let Some(last) = self.segs.last_mut()
            && last.direct
            && last.buf_end == buf_start
            && last.src_end == range.start
        {
            last.buf_end = buf_end;
            last.src_end = range.end;
            return;
        }
        self.segs.push(Seg {
            buf_start,
            buf_end,
            src_start: range.start,
            src_end: range.end,
            direct: true,
        });
    }

    pub fn push_mapped(&mut self, piece: &str, src: Range<usize>) {
        if piece.is_empty() {
            return;
        }
        let buf_start = self.text.len();
        self.text.push_str(piece);
        let buf_end = self.text.len();
        self.segs.push(Seg {
            buf_start,
            buf_end,
            src_start: src.start,
            src_end: src.end,
            direct: false,
        });
    }

    pub fn map_start(&self, buf_pos: usize) -> usize {
        if self.segs.is_empty() {
            return 0;
        }
        if buf_pos >= self.text.len() {
            return self.segs.last().map_or(0, |s| s.src_end);
        }
        let idx = self.segs.partition_point(|s| s.buf_end <= buf_pos);
        if let Some(seg) = self.segs.get(idx) {
            if seg.direct {
                seg.src_start + buf_pos.saturating_sub(seg.buf_start)
            } else {
                seg.src_start
            }
        } else {
            self.segs.last().map_or(0, |s| s.src_end)
        }
    }

    pub fn map_end(&self, buf_end: usize) -> usize {
        if self.segs.is_empty() {
            return 0;
        }
        let Some(last_byte) = buf_end.checked_sub(1) else {
            return self.segs.first().map_or(0, |s| s.src_start);
        };
        let idx = self.segs.partition_point(|s| s.buf_end <= last_byte);
        if let Some(seg) = self.segs.get(idx) {
            if seg.direct {
                let offset = buf_end.saturating_sub(seg.buf_start);
                (seg.src_start + offset).min(seg.src_end)
            } else {
                seg.src_end
            }
        } else {
            self.segs.last().map_or(0, |s| s.src_end)
        }
    }

    pub fn map_range(&self, buf_range: Range<usize>) -> Range<usize> {
        if buf_range.start >= buf_range.end {
            let p = self.map_start(buf_range.start);
            return p..p;
        }
        let start = self.map_start(buf_range.start);
        let end = self.map_end(buf_range.end);
        start..end.max(start)
    }

    pub fn subslice(&self, range: Range<usize>) -> Self {
        let mut out = Self::new();
        if range.start >= range.end || range.end > self.text.len() {
            return out;
        }
        let Some(slice) = self.text.get(range.clone()) else {
            return out;
        };
        out.text.push_str(slice);
        let first_idx = self.segs.partition_point(|s| s.buf_end <= range.start);
        for seg in self.segs.get(first_idx..).unwrap_or_default() {
            if seg.buf_start >= range.end {
                break;
            }
            let bs = seg.buf_start.max(range.start);
            let be = seg.buf_end.min(range.end);
            let (ss, se) = if seg.direct {
                (
                    seg.src_start + (bs - seg.buf_start),
                    seg.src_start + (be - seg.buf_start),
                )
            } else {
                (seg.src_start, seg.src_end)
            };
            out.segs.push(Seg {
                buf_start: bs - range.start,
                buf_end: be - range.start,
                src_start: ss,
                src_end: se,
                direct: seg.direct,
            });
        }
        out
    }
}
