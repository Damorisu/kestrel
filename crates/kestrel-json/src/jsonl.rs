use crate::{Limits, Value, parse_with};
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};

pub const DEFAULT_MAX_LINE: usize = 8 << 20;
pub const MAX_LINE: usize = 64 << 20;
const CHUNK: usize = 64 << 10;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    LineTooLong,
    Json(crate::Error),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Json(e) => e.fmt(f),
            Self::LineTooLong => f.write_str("jsonl: line too long"),
        }
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub bytes: Vec<u8>,
    pub terminated: bool,
}

pub struct Reader<R> {
    input: BufReader<R>,
    limit: usize,
    bytes: Vec<u8>,
    extra_cr: bool,
    discard: bool,
}

impl<R: Read> Reader<R> {
    pub fn new(r: R, max_line: usize) -> Result<Self> {
        if max_line > MAX_LINE {
            return Err(Error::LineTooLong);
        }
        Ok(Self {
            limit: max_line,
            ..Self::from(r)
        })
    }

    pub fn next_line(&mut self) -> Result<Option<Line>> {
        loop {
            let chunk = match self.input.fill_buf() {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                other => other.map_err(Error::Io)?,
            };
            let eof = chunk.is_empty();
            let mut parts = chunk.splitn(2, |b| *b == b'\n');
            let part = parts.next().unwrap_or_default();
            let terminated = parts.next().is_some();
            let consumed = part.len() + usize::from(terminated);
            if self.discard {
                self.input.consume(consumed);
                self.discard = !terminated && !eof;
                if eof {
                    return Ok(None);
                }
                continue;
            }
            let room = self.limit - self.bytes.len();
            let overflow_cr = part.len() == room + 1 && part.ends_with(b"\r");
            if (self.extra_cr && (!terminated || !part.is_empty()))
                || (part.len() > room && !overflow_cr)
            {
                self.input.consume(consumed);
                self.bytes.clear();
                self.extra_cr = false;
                self.discard = !terminated && !eof;
                return Err(Error::LineTooLong);
            }
            let data = if overflow_cr {
                part.strip_suffix(b"\r").unwrap_or(part)
            } else {
                part
            };
            let needed = self.bytes.len() + data.len();
            if needed > self.bytes.capacity() {
                let target = needed.max(self.bytes.capacity() * 2).min(self.limit);
                self.bytes.reserve_exact(target - self.bytes.len());
            }
            self.bytes.extend_from_slice(data);
            self.input.consume(consumed);
            self.extra_cr |= overflow_cr;
            if !terminated && !eof {
                continue;
            }
            if terminated && !self.extra_cr && self.bytes.last() == Some(&b'\r') {
                self.bytes.pop();
            }
            self.extra_cr = false;
            if self.bytes.iter().all(|b| matches!(b, b' ' | b'\t' | b'\r')) {
                self.bytes.clear();
                if eof {
                    return Ok(None);
                }
                continue;
            }
            return Ok(Some(Line {
                bytes: std::mem::take(&mut self.bytes),
                terminated,
            }));
        }
    }

    pub fn next_value(&mut self, limits: &Limits) -> Result<Option<(Value, bool)>> {
        self.next_line()?
            .map(|line| {
                parse_with(&line.bytes, limits)
                    .map(|v| (v, line.terminated))
                    .map_err(Error::Json)
            })
            .transpose()
    }
}

impl<R: Read> From<R> for Reader<R> {
    fn from(r: R) -> Self {
        Self {
            input: BufReader::with_capacity(CHUNK, r),
            limit: DEFAULT_MAX_LINE,
            bytes: Vec::new(),
            extra_cr: false,
            discard: false,
        }
    }
}

pub fn write(out: &mut impl Write, value: &Value) -> Result<()> {
    crate::write(out, value).map_err(Error::Io)?;
    out.write_all(b"\n").map_err(Error::Io)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discard_at_eof() {
        assert_eq!(Reader::from(io::empty()).limit, 8 << 20);
        let mut r = Reader::new(io::repeat(b'x').take(3 * 65536), 1).unwrap();
        assert!(matches!(r.next_line(), Err(Error::LineTooLong)));
        assert!(r.next_line().unwrap().is_none());
        assert!(r.bytes.capacity() + r.input.capacity() <= 1 + 65536);
    }
    #[test]
    fn gigabyte_line() {
        let stream = io::repeat(b'x').take(1 << 30).chain(&b"\n1\n"[..]);
        let mut r = Reader::new(stream, 70001).unwrap();
        assert!(matches!(r.next_line(), Err(Error::LineTooLong)));
        assert!(r.bytes.capacity() + r.input.capacity() <= r.limit + CHUNK);
        assert_eq!(r.next_line().unwrap().unwrap().bytes, b"1");
        assert!(r.next_line().unwrap().is_none());
    }
}
