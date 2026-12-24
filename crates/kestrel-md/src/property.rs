use crate::Document;
use crate::cursor::split_lines;
use std::fmt;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub source: Range<usize>,
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Empty,
    Text(String),
    Number(String),
    Date(String),
    Bool(bool),
    List(Vec<String>),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => Ok(()),
            Self::Text(text) | Self::Number(text) | Self::Date(text) => f.write_str(text),
            Self::Bool(yes) => yes.fmt(f),
            Self::List(items) => f.write_str(&items.join(", ")),
        }
    }
}

impl Document {
    pub fn properties(&self, source: &str) -> Vec<Property> {
        let front = self.front.clone().unwrap_or_default();
        let source = source.get(..front.end).unwrap_or_default();
        let lines = split_lines(source, front.start);
        let mut lines = lines.iter().map(|line| {
            let text = source.get(line.start..line.end).unwrap_or_default();
            (line.start..line.end, text)
        });
        let mut found = Vec::new();
        let mut next = lines.next();
        while let Some((mut range, line)) = next.take() {
            next = lines.next();
            if is_blank(line) {
                continue;
            }
            let Some((name, first)) = split_key(line) else {
                found.push(Property {
                    source: range,
                    name: String::new(),
                    value: Value::Text(line.trim().to_owned()),
                });
                continue;
            };
            let mut below = Vec::new();
            while let Some((under, text)) = &next {
                let blank = is_blank(text);
                let inner = text.starts_with([' ', '\t']) || first.is_empty() && is_item(text);
                if !blank && !inner {
                    break;
                }
                if !blank {
                    range.end = under.end;
                    below.push(text.trim());
                }
                next = lines.next();
            }
            found.push(Property {
                source: range,
                name,
                value: value(uncommented(first), &below),
            });
        }
        found
    }
}

fn is_blank(line: &str) -> bool {
    let line = line.trim();
    line.is_empty() || line == "#" || line.starts_with("# ")
}

fn is_item(line: &str) -> bool {
    line == "-" || line.starts_with("- ")
}

fn split_key(line: &str) -> Option<(String, &str)> {
    if line.starts_with([' ', '\t']) || is_item(line) {
        return None;
    }
    let mut colons = line.match_indices(':').map(|(at, _)| at);
    let after = |at: usize| line.get(at + 1..).unwrap_or_default();
    let at = colons.find(|&at| after(at).is_empty() || after(at).starts_with([' ', '\t']))?;
    let name = line.get(..at)?.trim_end();
    let name = unquoted(name).unwrap_or_else(|| name.to_owned());
    (!name.is_empty()).then(|| (name, after(at).trim()))
}

fn value(first: &str, below: &[&str]) -> Value {
    match first.trim_end_matches(['+', '-']) {
        "|" => Value::Text(below.join("\n")),
        ">" => Value::Text(below.join(" ")),
        "" if below.first().is_some_and(|line| is_item(line)) => Value::List(items(below)),
        _ if below.is_empty() => scalar(first),
        _ => scalar(format!("{first} {}", below.join(" ")).trim()),
    }
}

fn items(lines: &[&str]) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    for line in lines {
        if is_item(line) {
            let item = line.trim_start_matches('-').trim_start();
            items.push(uncommented(item).to_owned());
        } else if let Some(item) = items.last_mut() {
            item.push(' ');
            item.push_str(line);
        }
    }
    items.retain(|item| !item.is_empty());
    let plain = |item: String| unquoted(&item).unwrap_or(item);
    items.into_iter().map(plain).collect()
}

fn scalar(text: &str) -> Value {
    if let Some(text) = unquoted(text) {
        return Value::Text(text);
    }
    let inner = text
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'));
    if let Some(inner) = inner.filter(|_| !text.starts_with("[[") || text.starts_with("[[[")) {
        return Value::List(flow(inner));
    }
    match text {
        "" | "~" | "null" | "Null" | "NULL" => Value::Empty,
        "true" | "True" | "TRUE" => Value::Bool(true),
        "false" | "False" | "FALSE" => Value::Bool(false),
        _ if is_number(text) => Value::Number(text.to_owned()),
        _ if is_date(text) => Value::Date(text.to_owned()),
        _ => Value::Text(text.to_owned()),
    }
}

fn flow(inner: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut start, mut depth, mut quote, mut fresh) = (0, 0_usize, None, true);
    let mut letters = inner.char_indices();
    while let Some((at, c)) = letters.next() {
        match (quote, c) {
            (Some('"'), '\\') => drop(letters.next()),
            (Some(open), _) => quote = Some(open).filter(|open| *open != c),
            (None, '"' | '\'') if fresh => quote = Some(c),
            (None, '[' | '{') => depth += 1,
            (None, ']' | '}') => depth = depth.saturating_sub(1),
            (None, ',') if depth == 0 => {
                parts.extend(inner.get(start..at));
                start = at + 1;
            }
            (None, _) => {}
        }
        fresh = start > at || fresh && c.is_whitespace();
    }
    parts.extend(inner.get(start..));
    let parts = parts.into_iter().map(str::trim).filter(|p| !p.is_empty());
    let plain = |part: &str| unquoted(part).unwrap_or_else(|| part.to_owned());
    parts.map(plain).collect()
}

fn unquoted(text: &str) -> Option<String> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut letters = text.strip_prefix(quote)?.strip_suffix(quote)?.chars();
    let mut out = String::new();
    while let Some(c) = letters.next() {
        match c {
            '\\' if quote == '"' => match letters.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                known @ ('"' | '\\' | '/') => out.push(known),
                other => out.extend(['\\', other]),
            },
            '\'' if quote == '\'' && letters.next() == Some('\'') => out.push('\''),
            c if c == quote => return None,
            c => out.push(c),
        }
    }
    Some(out)
}

fn uncommented(text: &str) -> &str {
    let (mut quote, mut apart) = (None, true);
    let mut letters = text.char_indices();
    while let Some((at, c)) = letters.next() {
        let after = || text.get(at + 1..).unwrap_or_default();
        match quote {
            Some('"') if c == '\\' => drop(letters.next()),
            Some(open) => quote = Some(open).filter(|open| *open != c),
            None if !apart => {}
            None if c == '#' && (after().is_empty() || after().starts_with([' ', '\t'])) => {
                return text.get(..at).unwrap_or_default().trim_end();
            }
            None => quote = Some(c).filter(|c| matches!(c, '"' | '\'')),
        }
        apart = c.is_whitespace() || matches!(c, '[' | ',');
    }
    text
}

fn is_number(text: &str) -> bool {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let text = text.strip_prefix('-').unwrap_or(text);
    let (whole, part) = text.split_once('.').unwrap_or((text, "0"));
    digits(whole) && digits(part) && (whole == "0" || !whole.starts_with('0'))
}

fn is_date(text: &str) -> bool {
    let fits = |text: &str, (len, least, most): (usize, u16, u16)| {
        let digits = text.len() == len && text.bytes().all(|b| b.is_ascii_digit());
        digits && text.parse().is_ok_and(|n: u16| (least..=most).contains(&n))
    };
    let shaped = |text: &str, by: char, shape: &[(usize, u16, u16)]| {
        let parts = text.split(by).count();
        parts <= shape.len() && text.split(by).zip(shape).all(|(t, s)| fits(t, *s))
    };
    let (day, time) = text.split_once(['T', ' ']).unwrap_or((text, "00:00"));
    day.split('-').count() == 3
        && shaped(day, '-', &[(4, 0, 9999), (2, 1, 12), (2, 1, 31)])
        && time.contains(':')
        && shaped(time, ':', &[(2, 0, 23), (2, 0, 59), (2, 0, 60)])
}
