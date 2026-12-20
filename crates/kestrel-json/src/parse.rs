use super::{Error, ErrorKind as K, Limits, MAX_DEPTH, Number, Object, Value};
use std::collections::HashSet;
type Result<T> = std::result::Result<T, Error>;

pub fn parse(bytes: &[u8]) -> Result<Value> {
    parse_with(bytes, &Limits::default())
}
pub fn parse_with(bytes: &[u8], limits: &Limits) -> Result<Value> {
    if limits.max_bytes > 1 << 30 || bytes.len() > limits.max_bytes {
        return Err(Error {
            kind: K::Size,
            offset: limits.max_bytes.min(bytes.len()),
        });
    }
    if !(1..=MAX_DEPTH).contains(&limits.max_depth) {
        return Err(Error {
            kind: K::Depth,
            offset: 0,
        });
    }
    if bytes.starts_with(b"\xef\xbb\xbf") {
        return Err(Error {
            kind: K::Bom,
            offset: 0,
        });
    }
    let rest = str::from_utf8(bytes).map_err(|e| Error {
        kind: K::Utf8,
        offset: e.valid_up_to(),
    })?;
    let mut p = Parser {
        rest,
        len: bytes.len(),
    };
    let value = p.value(limits.max_depth)?;
    p.space();
    if !p.rest.is_empty() {
        return Err(p.error(K::Trailing));
    }
    Ok(value)
}

struct Parser<'a> {
    rest: &'a str,
    len: usize,
}
impl Parser<'_> {
    fn offset(&self) -> usize {
        self.len - self.rest.len()
    }
    fn error(&self, kind: K) -> Error {
        Error {
            kind,
            offset: self.offset(),
        }
    }
    fn peek(&self) -> Option<char> {
        self.rest.chars().next()
    }
    fn take(&mut self, c: char) -> bool {
        if let Some(rest) = self.rest.strip_prefix(c) {
            self.rest = rest;
            true
        } else {
            false
        }
    }
    fn next(&mut self) -> Result<char> {
        let mut chars = self.rest.chars();
        let c = chars.next().ok_or_else(|| self.error(K::Eof))?;
        self.rest = chars.as_str();
        Ok(c)
    }
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n'])
    }
    fn require(&mut self, c: char) -> Result<()> {
        if self.take(c) {
            Ok(())
        } else {
            Err(self.error(if self.rest.is_empty() {
                K::Eof
            } else {
                K::Syntax
            }))
        }
    }
    fn literal(&mut self, text: &str, value: Value) -> Result<Value> {
        for c in text.chars() {
            self.require(c)?
        }
        Ok(value)
    }
    fn value(&mut self, depth: usize) -> Result<Value> {
        self.space();
        match self.peek() {
            Some('n') => self.literal("null", Value::Null),
            Some('t') => self.literal("true", Value::Bool(true)),
            Some('f') => self.literal("false", Value::Bool(false)),
            Some('"') => self.string().map(Value::String),
            Some('-' | '0'..='9') => self.number(),
            Some('[' | '{') if depth == 0 => Err(self.error(K::Depth)),
            Some('[') => self.array(depth - 1),
            Some('{') => self.object(depth - 1),
            Some(_) => Err(self.error(K::Syntax)),
            None => Err(self.error(K::Eof)),
        }
    }
    fn array(&mut self, depth: usize) -> Result<Value> {
        self.require('[')?;
        self.space();
        let mut values = Vec::new();
        if !self.take(']') {
            loop {
                values.push(self.value(depth)?);
                self.space();
                if self.take(']') {
                    break;
                }
                self.require(',')?;
            }
        }
        Ok(Value::Array(values))
    }
    fn object(&mut self, depth: usize) -> Result<Value> {
        self.require('{')?;
        self.space();
        let mut entries = Vec::new();
        let mut keys = HashSet::new();
        if !self.take('}') {
            loop {
                self.space();
                let offset = self.offset();
                let key = self.string()?;
                if !keys.insert(key.clone()) {
                    return Err(Error {
                        kind: K::DuplicateKey,
                        offset,
                    });
                }
                self.space();
                self.require(':')?;
                entries.push((key, self.value(depth)?));
                self.space();
                if self.take('}') {
                    break;
                }
                self.require(',')?;
            }
        }
        Ok(Value::Object(Object(entries)))
    }
    fn digits(&mut self) -> Result<()> {
        let before = self.rest.len();
        self.rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if self.rest.len() == before {
            return Err(self.error(K::Number));
        }
        Ok(())
    }
    fn number(&mut self) -> Result<Value> {
        let start = self.rest;
        self.take('-');
        if self.take('0') {
            if matches!(self.peek(), Some('0'..='9')) {
                return Err(self.error(K::Number));
            }
        } else {
            self.digits()?
        }
        if self.take('.') {
            self.digits()?
        }
        if self.take('e') || self.take('E') {
            if !self.take('+') {
                self.take('-');
            }
            self.digits()?
        }
        let raw = start
            .get(..start.len() - self.rest.len())
            .ok_or_else(|| self.error(K::Number))?;
        Ok(Value::Number(Number(raw.into())))
    }
    fn string(&mut self) -> Result<String> {
        self.require('"')?;
        let mut s = String::new();
        loop {
            let offset = self.offset();
            match self.next()? {
                '"' => return Ok(s),
                '\\' => s.push(self.escape(offset)?),
                '\0'..='\x1f' => {
                    return Err(Error {
                        kind: K::ControlChar,
                        offset,
                    });
                }
                c => s.push(c),
            }
        }
    }
    fn hex(&mut self) -> Result<u32> {
        let mut unit = 0;
        for _ in 0..4 {
            let err = self.error(K::Escape);
            unit = unit * 16 + self.next()?.to_digit(16).ok_or(err)?;
        }
        Ok(unit)
    }
    fn escape(&mut self, offset: usize) -> Result<char> {
        let err = Error {
            kind: K::LoneSurrogate,
            offset,
        };
        Ok(match self.next()? {
            c @ ('"' | '\\' | '/') => c,
            'b' => '\x08',
            'f' => '\x0c',
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'u' => {
                let high = self.hex()?;
                let scalar = if (0xd800..=0xdbff).contains(&high) {
                    if !self.take('\\') || !self.take('u') {
                        return Err(err);
                    }
                    let low = self.hex()?;
                    if !(0xdc00..=0xdfff).contains(&low) {
                        return Err(err);
                    }
                    0x10000 + (high - 0xd800) * 1024 + low - 0xdc00
                } else {
                    high
                };
                char::from_u32(scalar).ok_or(err)?
            }
            _ => {
                return Err(Error {
                    kind: K::Escape,
                    offset,
                });
            }
        })
    }
}
