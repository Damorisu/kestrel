use super::{Error, ErrorKind, MAX_DEPTH, Value};
use std::io::{self, Write};

fn check(value: &Value, depth: usize) -> Result<(), Error> {
    match value {
        Value::Array(_) | Value::Object(_) if depth == 0 => Err(Error {
            kind: ErrorKind::Depth,
            offset: 0,
        }),
        Value::Array(a) => a.iter().try_for_each(|v| check(v, depth - 1)),
        Value::Object(o) => o.iter().try_for_each(|(_, v)| check(v, depth - 1)),
        _ => Ok(()),
    }
}
pub fn write(out: &mut impl Write, value: &Value) -> io::Result<()> {
    check(value, MAX_DEPTH).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    emit(value, 0, false, &mut |s| out.write_all(s.as_bytes()))
}
pub fn to_string(value: &Value) -> Result<String, Error> {
    render(value, false)
}
pub fn to_string_pretty(value: &Value) -> Result<String, Error> {
    render(value, true)
}
fn render(value: &Value, pretty: bool) -> Result<String, Error> {
    check(value, MAX_DEPTH)?;
    let mut text = String::new();
    emit(value, 0, pretty, &mut |s| {
        text.push_str(s);
        Ok::<_, Error>(())
    })?;
    Ok(text)
}
fn quoted<E>(mut s: &str, put: &mut impl FnMut(&str) -> Result<(), E>) -> Result<(), E> {
    put("\"")?;
    while let Some((prefix, rest)) = s
        .find(|c: char| c < ' ' || matches!(c, '"' | '\\'))
        .and_then(|i| s.split_at_checked(i))
    {
        if !prefix.is_empty() {
            put(prefix)?
        }
        let mut chars = rest.chars();
        let Some(c) = chars.next() else { break };
        match c {
            '"' => put("\\\"")?,
            '\\' => put("\\\\")?,
            '\x08' => put("\\b")?,
            '\x0c' => put("\\f")?,
            '\n' => put("\\n")?,
            '\r' => put("\\r")?,
            '\t' => put("\\t")?,
            _ => put(&format!("\\u{:04x}", c as u32))?,
        }
        s = chars.as_str();
    }
    if !s.is_empty() {
        put(s)?
    }
    put("\"")
}
fn emit<E>(
    v: &Value,
    depth: usize,
    pretty: bool,
    put: &mut impl FnMut(&str) -> Result<(), E>,
) -> Result<(), E> {
    match v {
        Value::Null => put("null"),
        Value::Bool(b) => put(if *b { "true" } else { "false" }),
        Value::Number(n) => put(n.as_str()),
        Value::String(s) => quoted(s, put),
        Value::Array(a) => collection(a.iter().map(|v| (None, v)), ("[", "]"), depth, pretty, put),
        Value::Object(o) => collection(
            o.iter().map(|(k, v)| (Some(k), v)),
            ("{", "}"),
            depth,
            pretty,
            put,
        ),
    }
}
fn collection<'a, E>(
    items: impl Iterator<Item = (Option<&'a str>, &'a Value)>,
    (open, close): (&str, &str),
    depth: usize,
    pretty: bool,
    put: &mut impl FnMut(&str) -> Result<(), E>,
) -> Result<(), E> {
    put(open)?;
    let mut empty = true;
    for (key, value) in items {
        if !empty {
            put(",")?
        }
        empty = false;
        if pretty {
            put("\n")?;
            put(&"  ".repeat(depth + 1))?
        }
        if let Some(k) = key {
            quoted(k, put)?;
            put(if pretty { ": " } else { ":" })?
        }
        emit(value, depth + 1, pretty, put)?;
    }
    if pretty && !empty {
        put("\n")?;
        if depth > 0 {
            put(&"  ".repeat(depth))?
        }
    }
    put(close)
}
