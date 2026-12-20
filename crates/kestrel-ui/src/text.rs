use crate::{Error, Result, display::MAX_TEXT_BYTES};
use std::fmt::Write as _;

pub(crate) fn is_hidden(ch: char) -> bool {
    matches!(
        ch,
        '\u{0000}'..='\u{001F}'
            | '\u{007F}'..='\u{009F}'
            | '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
    )
}

pub fn visible(input: &str) -> Result<String> {
    if input.len() > MAX_TEXT_BYTES {
        return Err(Error::Limit("text bytes"));
    }
    let mut output_len = 0usize;
    for ch in input.chars() {
        let added = if is_hidden(ch) { 8 } else { ch.len_utf8() };
        output_len = output_len
            .checked_add(added)
            .filter(|&len| len <= MAX_TEXT_BYTES)
            .ok_or(Error::Limit("text bytes"))?;
    }
    let mut output = String::with_capacity(output_len);
    for ch in input.chars() {
        if is_hidden(ch) {
            let _ = write!(output, "<U+{:04X}>", u32::from(ch));
        } else {
            output.push(ch);
        }
    }
    Ok(output)
}
