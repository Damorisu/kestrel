use crate::{Error, Result};

#[derive(Clone, Copy)]
enum Alphabet {
    Standard,
    Url,
}

pub fn encode(bytes: &[u8]) -> String {
    Alphabet::Standard.encode(bytes)
}
pub fn encode_url(bytes: &[u8]) -> String {
    Alphabet::Url.encode(bytes)
}
pub fn decode(input: &str) -> Result<Vec<u8>> {
    Alphabet::Standard.decode(input)
}
pub fn decode_url(input: &str) -> Result<Vec<u8>> {
    Alphabet::Url.decode(input)
}

impl Alphabet {
    fn symbol(self, value: u8) -> char {
        char::from(match value {
            0..=25 => b'A' + value,
            26..=51 => b'a' + value - 26,
            52..=61 => b'0' + value - 52,
            62 => match self {
                Self::Standard => b'+',
                Self::Url => b'-',
            },
            _ => match self {
                Self::Standard => b'/',
                Self::Url => b'_',
            },
        })
    }

    fn encode(self, bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        let mut buffer = 0u16;
        let mut bits = 0;
        for &byte in bytes {
            buffer = buffer << 8 | u16::from(byte);
            bits += 8;
            while bits >= 6 {
                bits -= 6;
                out.push(self.symbol(((buffer >> bits) & 63u16) as u8));
            }
        }
        if bits != 0 {
            out.push(self.symbol(((buffer << (6 - bits)) & 63u16) as u8));
            if matches!(self, Self::Standard) {
                out.push_str(if bits == 2 { "==" } else { "=" });
            }
        }
        out
    }

    fn decode(self, input: &str) -> Result<Vec<u8>> {
        let data = match self {
            Self::Standard => {
                if !input.len().is_multiple_of(4) {
                    return Err(Error::Invalid("base64 length"));
                }
                input
                    .strip_suffix("==")
                    .or_else(|| input.strip_suffix('='))
                    .unwrap_or(input)
            }
            Self::Url => input,
        };
        if data.len() % 4 == 1 {
            return Err(Error::Invalid("base64 length"));
        }
        let mut out = Vec::with_capacity(data.len() / 4 * 3 + 2);
        let mut buffer = 0u16;
        let mut bits = 0;
        for byte in data.bytes() {
            let value = match (self, byte) {
                (_, b'A'..=b'Z') => byte - b'A',
                (_, b'a'..=b'z') => byte - b'a' + 26,
                (_, b'0'..=b'9') => byte - b'0' + 52,
                (Self::Standard, b'+') | (Self::Url, b'-') => 62,
                (Self::Standard, b'/') | (Self::Url, b'_') => 63,
                _ => return Err(Error::Invalid("base64 character")),
            };
            buffer = buffer << 6 | u16::from(value);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buffer >> bits) as u8);
            }
        }
        if buffer & ((1u16 << bits) - 1) != 0 {
            return Err(Error::Invalid("base64 trailing bits"));
        }
        Ok(out)
    }
}
