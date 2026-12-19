use crate::{Error, Result};

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        for digit in [byte >> 4, byte & 15] {
            out.push(char::from(if digit < 10 {
                b'0' + digit
            } else {
                b'a' + digit - 10
            }));
        }
    }
    out
}

fn digit(byte: u8) -> Result<u8> {
    char::from(byte)
        .to_digit(16)
        .map(|n| n as u8)
        .ok_or(Error::Invalid("hex digit"))
}

pub fn decode(input: &str) -> Result<Vec<u8>> {
    let (pairs, tail) = input.as_bytes().as_chunks::<2>();
    if !tail.is_empty() {
        return Err(Error::Invalid("hex length"));
    }
    pairs
        .iter()
        .map(|&[hi, lo]| Ok(digit(hi)? << 4 | digit(lo)?))
        .collect()
}
