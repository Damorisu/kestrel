pub fn decode_entity(s: &str) -> Option<(usize, char)> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&b'&') {
        return None;
    }
    if bytes.get(1) == Some(&b'#') {
        return decode_numeric(bytes);
    }
    let rest = bytes.get(1..)?;
    let max_len = rest.len().min(8);
    let semi = rest.get(..max_len)?.iter().position(|&b| b == b';')?;
    let name = s.get(1..1 + semi)?;
    let ch = named_entity(name)?;
    Some((semi + 2, ch))
}

fn decode_numeric(bytes: &[u8]) -> Option<(usize, char)> {
    let (hex, start, max_digits) = match bytes.get(2) {
        Some(b'x' | b'X') => (true, 3usize, 6usize),
        _ => (false, 2usize, 7usize),
    };
    let rest = bytes.get(start..)?;
    let mut val = 0u32;
    for (count, &b) in rest.iter().take(max_digits + 1).enumerate() {
        if b == b';' {
            if count == 0 {
                return None;
            }
            let ch = if val == 0 {
                '\u{FFFD}'
            } else {
                char::from_u32(val).unwrap_or('\u{FFFD}')
            };
            return Some((start + count + 1, ch));
        }
        if count >= max_digits {
            return None;
        }
        let digit = if hex {
            hex_digit(b)?
        } else if b.is_ascii_digit() {
            u32::from(b - b'0')
        } else {
            return None;
        };
        val = val
            .saturating_mul(if hex { 16 } else { 10 })
            .saturating_add(digit);
    }
    None
}

fn hex_digit(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'a'..=b'f' => Some(u32::from(b - b'a') + 10),
        b'A'..=b'F' => Some(u32::from(b - b'A') + 10),
        _ => None,
    }
}

fn named_entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some('\u{00A0}'),
        "copy" => Some('\u{00A9}'),
        "reg" => Some('\u{00AE}'),
        "trade" => Some('\u{2122}'),
        "hellip" => Some('\u{2026}'),
        "mdash" => Some('\u{2014}'),
        "ndash" => Some('\u{2013}'),
        "lsquo" => Some('\u{2018}'),
        "rsquo" => Some('\u{2019}'),
        "ldquo" => Some('\u{201C}'),
        "rdquo" => Some('\u{201D}'),
        "laquo" => Some('\u{00AB}'),
        "raquo" => Some('\u{00BB}'),
        "times" => Some('\u{00D7}'),
        "divide" => Some('\u{00F7}'),
        "deg" => Some('\u{00B0}'),
        "plusmn" => Some('\u{00B1}'),
        "frac12" => Some('\u{00BD}'),
        "frac14" => Some('\u{00BC}'),
        "frac34" => Some('\u{00BE}'),
        "middot" => Some('\u{00B7}'),
        "bull" => Some('\u{2022}'),
        "larr" => Some('\u{2190}'),
        "rarr" => Some('\u{2192}'),
        "uarr" => Some('\u{2191}'),
        "darr" => Some('\u{2193}'),
        "harr" => Some('\u{2194}'),
        "sect" => Some('\u{00A7}'),
        "para" => Some('\u{00B6}'),
        "euro" => Some('\u{20AC}'),
        "pound" => Some('\u{00A3}'),
        "yen" => Some('\u{00A5}'),
        "cent" => Some('\u{00A2}'),
        "ouml" => Some('\u{00F6}'),
        "auml" => Some('\u{00E4}'),
        "uuml" => Some('\u{00FC}'),
        "Ouml" => Some('\u{00D6}'),
        "Auml" => Some('\u{00C4}'),
        "Uuml" => Some('\u{00DC}'),
        "szlig" => Some('\u{00DF}'),
        _ => None,
    }
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let Some(&b) = bytes.get(i) else {
            break;
        };
        if b == b'\\'
            && let Some(&next) = bytes.get(i + 1)
            && next.is_ascii_punctuation()
        {
            out.push(char::from(next));
            i += 2;
            continue;
        }
        if b == b'&'
            && let Some(rest) = s.get(i..)
            && let Some((consumed, ch)) = decode_entity(rest)
        {
            out.push(ch);
            i += consumed;
            continue;
        }
        if b == 0 {
            out.push('\u{FFFD}');
            i += 1;
            continue;
        }
        if let Some(ch) = s.get(i..).and_then(|rest| rest.chars().next()) {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}
