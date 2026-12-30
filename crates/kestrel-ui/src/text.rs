use crate::{Error, Result, display::MAX_TEXT_BYTES};
use std::fmt::Write as _;

const MAX_PASTE_BYTES: usize = 4_194_304;

pub fn is_hidden(ch: char) -> bool {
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

const fn is_unseen(ch: char) -> bool {
    matches!(
        ch,
        '\r' | '\u{00A0}'
            | '\u{00AD}'
            | '\u{034F}'
            | '\u{115F}'..='\u{1160}'
            | '\u{1680}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{2000}'..='\u{200F}'
            | '\u{202F}'
            | '\u{205F}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3000}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFFB}'
            | '\u{13430}'..='\u{13440}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D159}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}

const fn is_symbol(ch: char) -> bool {
    matches!(ch, '\u{2190}'..='\u{27FF}' | '\u{2900}'..='\u{2BFF}' | '\u{1F000}'..='\u{1FAFF}')
}

pub fn exposed(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut before = ' ';
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let joins = match ch {
            '\u{FE0F}' => is_symbol(before),
            '\u{200D}' => {
                let follows = is_symbol(before) || before == '\u{FE0F}';
                follows && chars.peek().copied().is_some_and(is_symbol)
            }
            _ => false,
        };
        if is_unseen(ch) && !joins {
            let _ = write!(out, "<U+{:04X}>", u32::from(ch));
            before = ' ';
        } else {
            out.push(ch);
            before = ch;
        }
    }
    out
}

pub fn single_line(pasted: &str) -> Result<String> {
    if pasted.len() > MAX_PASTE_BYTES {
        return Err(Error::Limit("paste bytes"));
    }
    let mut line = String::new();
    let mut chars = pasted.trim_end_matches(['\r', '\n']).chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            chars.next_if_eq(&'\n');
        }
        let ch = if matches!(ch, '\r' | '\n' | '\t') {
            ' '
        } else {
            ch
        };
        if is_hidden(ch) {
            return Err(Error::Invalid("edit text"));
        }
        if line.len() + ch.len_utf8() > MAX_TEXT_BYTES {
            return Err(Error::Limit("edit bytes"));
        }
        line.push(ch);
    }
    Ok(line)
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
