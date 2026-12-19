use crate::cursor::Cursor;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Invalid,
    Open,
    Close,
    OpenBrace,
    CloseBrace,
    Equals,
    Dot,
    Comma,
    Newline,
    Comment,
    Text(String),
    Word(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub column: usize,
    multiline: bool,
}

pub fn lex(src: &str) -> Vec<Token> {
    let mut cursor = Cursor::new(src);
    let mut tokens = Vec::new();
    while let Some(c) = cursor.peek(0) {
        let (line, column) = (cursor.line, cursor.column);
        let kind = match c {
            '\n' => {
                cursor.bump();
                TokenKind::Newline
            }
            ' ' | '\t' | '\r' if c != '\r' || cursor.peek(1) == Some('\n') => {
                cursor.bump();
                continue;
            }
            '#' => {
                cursor.bump_while(|c| c != '\n');
                TokenKind::Comment
            }
            '"' | '\'' => string(&mut cursor, c).map_or(TokenKind::Invalid, TokenKind::Text),
            _ => match punct(c) {
                Some(kind) => {
                    cursor.bump();
                    kind
                }
                None if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+') => {
                    TokenKind::Word(word(&mut cursor))
                }
                None => {
                    cursor.bump();
                    TokenKind::Invalid
                }
            },
        };
        tokens.push(Token {
            kind,
            line,
            column,
            multiline: cursor.line != line,
        });
    }
    tokens
}

fn punct(c: char) -> Option<TokenKind> {
    Some(match c {
        '[' => TokenKind::Open,
        ']' => TokenKind::Close,
        '{' => TokenKind::OpenBrace,
        '}' => TokenKind::CloseBrace,
        '=' => TokenKind::Equals,
        '.' => TokenKind::Dot,
        ',' => TokenKind::Comma,
        _ => return None,
    })
}

fn word(cursor: &mut Cursor) -> String {
    let start = cursor.offset();
    cursor.bump();
    cursor.bump_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+'));
    cursor.slice(start, cursor.offset()).to_string()
}

fn string(cursor: &mut Cursor, quote: char) -> Option<String> {
    let triple: String = [quote; 3].iter().collect();
    let multi = cursor.starts_with(&triple);
    cursor.bump_n(if multi { 3 } else { 1 });
    if multi {
        if cursor.starts_with("\r\n") {
            cursor.bump_n(2);
        } else if cursor.starts_with("\n") {
            cursor.bump();
        }
    }
    let mut text = String::new();
    let mut valid = true;
    while let Some(c) = cursor.peek(0) {
        if multi && cursor.starts_with(&triple) {
            cursor.bump_n(3);
            for _ in 0..2 {
                if cursor.peek(0) == Some(quote) {
                    cursor.bump();
                    text.push(quote);
                }
            }
            return valid.then_some(text);
        }
        if !multi && (c == quote || c == '\n') {
            if c == quote {
                cursor.bump();
                return valid.then_some(text);
            }
            return None;
        }
        cursor.bump();
        if quote == '"' && c == '\\' {
            valid &= escape(cursor, &mut text, multi);
        } else {
            valid &= !c.is_ascii_control()
                || c == '\t'
                || (multi && (c == '\n' || (c == '\r' && cursor.peek(0) == Some('\n'))));
            text.push(c);
        }
    }
    None
}

fn escape(cursor: &mut Cursor, text: &mut String, multi: bool) -> bool {
    let Some(c) = cursor.peek(0) else {
        return false;
    };
    if c == '\n' && !multi {
        return false;
    }
    cursor.bump();
    let decoded = match c {
        'b' => Some('\u{8}'),
        't' => Some('\t'),
        'n' => Some('\n'),
        'f' => Some('\u{c}'),
        'r' => Some('\r'),
        '"' => Some('"'),
        '\\' => Some('\\'),
        'u' => hex(cursor, 4),
        'U' => hex(cursor, 8),
        _ if multi && matches!(c, ' ' | '\t' | '\n' | '\r') => {
            let mut newline = c == '\n';
            cursor.bump_while(|ch| matches!(ch, ' ' | '\t' | '\r'));
            newline |= cursor.peek(0) == Some('\n');
            cursor.bump_while(|ch| matches!(ch, ' ' | '\t' | '\n' | '\r'));
            return newline;
        }
        _ => None,
    };
    text.extend(decoded);
    decoded.is_some()
}

fn hex(cursor: &mut Cursor, digits: usize) -> Option<char> {
    let mut value = 0u32;
    for _ in 0..digits {
        let digit = cursor.peek(0)?.to_digit(16)?;
        cursor.bump();
        value = value * 16 + digit;
    }
    char::from_u32(value)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Text(String),
    Word(String),
    Array,
    Table,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Header {
        array: bool,
        path: Vec<String>,
        line: usize,
    },
    Key {
        path: Vec<String>,
        table: usize,
        value: Value,
        line: usize,
    },
    Item {
        path: Vec<String>,
        value: Value,
        line: usize,
    },
}

pub fn events(src: &str) -> Option<Vec<Event>> {
    let mut tokens = Vec::new();
    let mut braces = 0usize;
    for token in lex(src.strip_prefix('\u{feff}').unwrap_or(src)) {
        if braces != 0 && token.multiline {
            return None;
        }
        match token.kind {
            TokenKind::Invalid => return None,
            TokenKind::Comment if braces != 0 => return None,
            TokenKind::Comment => continue,
            TokenKind::OpenBrace => braces += 1,
            TokenKind::CloseBrace => {
                braces = braces.checked_sub(1)?;
                if tokens
                    .last()
                    .is_some_and(|prev: &Token| prev.kind == TokenKind::Comma)
                {
                    return None;
                }
            }
            _ => {}
        }
        tokens.push(token);
    }
    let mut parser = Parser {
        tokens,
        at: 0,
        remaining: Some(16 * 1024 * 1024),
        events: Vec::new(),
    };
    parser.document()?;
    parser.remaining.map(|_| parser.events)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Want {
    Value,
    Key,
    Separator,
}

struct Frame {
    table: bool,
    path: Vec<String>,
}

struct Parser {
    remaining: Option<usize>,
    tokens: Vec<Token>,
    at: usize,
    events: Vec<Event>,
}

fn scalar_word(value: &str) -> bool {
    fn digits(part: &str) -> bool {
        part.split('_')
            .all(|group| !group.is_empty() && group.bytes().all(|b| b.is_ascii_digit()))
    }
    if matches!(value, "true" | "false") {
        return true;
    }
    let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
    if matches!(unsigned, "inf" | "nan") {
        return true;
    }
    let mantissa = match unsigned.split_once(['e', 'E']) {
        Some((base, exponent)) if digits(exponent.strip_prefix(['+', '-']).unwrap_or(exponent)) => {
            base
        }
        Some(_) => return false,
        None => unsigned,
    };
    let integer = match mantissa.split_once('.') {
        Some((whole, fraction)) if digits(fraction) => whole,
        Some(_) => return false,
        None => mantissa,
    };
    integer == "0" || (!integer.starts_with('0') && digits(integer))
}

impl Parser {
    fn kind(&self) -> Option<&TokenKind> {
        self.remaining?;
        self.tokens.get(self.at).map(|token| &token.kind)
    }

    fn take(&mut self, expected: TokenKind) -> Option<()> {
        if self.kind()? != &expected {
            return None;
        }
        self.at += 1;
        Some(())
    }

    fn document(&mut self) -> Option<()> {
        let mut table = Vec::new();
        while let Some(kind) = self.kind() {
            match kind {
                TokenKind::Newline => {
                    self.at += 1;
                    continue;
                }
                TokenKind::Open => {
                    let line = self.tokens.get(self.at)?.line;
                    self.at += 1;
                    let array = self.take(TokenKind::Open).is_some();
                    table = self.key()?;
                    self.take(TokenKind::Close)?;
                    if array {
                        self.take(TokenKind::Close)?;
                    }
                    self.events.push(Event::Header {
                        array,
                        path: table.clone(),
                        line,
                    });
                }
                _ => {
                    let key = self.key()?;
                    self.take(TokenKind::Equals)?;
                    self.value([table.as_slice(), &key].concat(), table.len())?;
                }
            }
            if self.kind().is_some() {
                self.take(TokenKind::Newline)?;
            }
        }
        Some(())
    }

    fn key(&mut self) -> Option<Vec<String>> {
        let mut path = Vec::new();
        loop {
            let part = match self.kind()? {
                TokenKind::Text(part) => part,
                TokenKind::Word(part) if !part.contains('+') => part,
                _ => return None,
            };
            path.push(part.clone());
            self.at += 1;
            if self.take(TokenKind::Dot).is_none() {
                return Some(path);
            }
        }
    }

    fn value(&mut self, path: Vec<String>, table: usize) -> Option<()> {
        let mut frames: Vec<Frame> = Vec::new();
        let mut target = path;
        let mut keyed = true;
        let mut want = Want::Value;
        loop {
            if !frames.is_empty() {
                while self.kind() == Some(&TokenKind::Newline) {
                    self.at += 1;
                }
            }
            self.remaining?;
            let token = self.tokens.get(self.at)?.clone();
            let inside = frames.last().map(|frame| frame.table);
            match (want, token.kind, inside) {
                (Want::Value, TokenKind::Open, _) => {
                    self.record(keyed, &target, table, Value::Array, token.line);
                    frames.push(Frame {
                        table: false,
                        path: target.clone(),
                    });
                    keyed = false;
                }
                (Want::Value, TokenKind::OpenBrace, _) => {
                    self.record(keyed, &target, table, Value::Table, token.line);
                    frames.push(Frame {
                        table: true,
                        path: target.clone(),
                    });
                    want = Want::Key;
                }
                (Want::Value, TokenKind::Text(text), _) => {
                    self.record(keyed, &target, table, Value::Text(text), token.line);
                    want = Want::Separator;
                }
                (Want::Value, TokenKind::Word(word), _) => {
                    let mut scalar = word;
                    if self
                        .tokens
                        .get(self.at + 1)
                        .is_some_and(|next| next.kind == TokenKind::Dot)
                    {
                        let dot = token.column + scalar.len();
                        if self.tokens.get(self.at + 1)?.column != dot
                            || self.tokens.get(self.at + 2)?.column != dot + 1
                        {
                            return None;
                        }
                        self.at += 2;
                        let TokenKind::Word(fraction) = self.kind()? else {
                            return None;
                        };
                        scalar.push('.');
                        scalar.push_str(fraction);
                    }
                    if !scalar_word(&scalar) {
                        return None;
                    }
                    self.record(keyed, &target, table, Value::Word(scalar), token.line);
                    want = Want::Separator;
                }
                (Want::Key, TokenKind::Text(_) | TokenKind::Word(_), Some(true)) => {
                    let key = self.key()?;
                    if self.kind() != Some(&TokenKind::Equals) {
                        return None;
                    }
                    let base = frames
                        .last()
                        .map(|frame| frame.path.clone())
                        .unwrap_or_default();
                    target = [base, key].concat();
                    keyed = true;
                    want = Want::Value;
                }

                (Want::Separator, TokenKind::Comma, Some(true)) => want = Want::Key,
                (Want::Separator, TokenKind::Comma, Some(false)) => {
                    target = frames
                        .last()
                        .map(|frame| frame.path.clone())
                        .unwrap_or_default();
                    keyed = false;
                    want = Want::Value;
                }
                (Want::Value | Want::Separator, TokenKind::Close, Some(false))
                | (Want::Key | Want::Separator, TokenKind::CloseBrace, Some(true)) => {
                    frames.pop();
                    want = Want::Separator;
                }
                _ => return None,
            }
            self.at += 1;
            if frames.is_empty() && want == Want::Separator {
                return Some(());
            }
        }
    }

    fn record(&mut self, keyed: bool, path: &[String], table: usize, value: Value, line: usize) {
        let bytes = std::mem::size_of_val(path) + path.iter().map(String::len).sum::<usize>();
        self.remaining = self.remaining.and_then(|left| left.checked_sub(bytes));
        let path = path.to_vec();
        if keyed {
            self.events.push(Event::Key {
                path,
                table,
                value,
                line,
            });
        } else if matches!(value, Value::Text(_) | Value::Word(_)) {
            self.events.push(Event::Item { path, value, line });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Event, TokenKind, Value, lex};

    fn events(src: &str) -> Vec<Event> {
        super::events(src).unwrap()
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_string())
    }

    fn word(value: &str) -> Value {
        Value::Word(value.to_string())
    }

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| part.to_string()).collect()
    }

    #[test]
    fn repeated_long_paths_have_a_budget() {
        let src = format!("[{}]\n{}", "a".repeat(65536), "x=1\n".repeat(300));
        assert!(super::events(&src).is_none());
    }

    #[test]
    fn strings_decode_escapes_and_keep_hashes() {
        let kinds: Vec<TokenKind> = lex("a = \"b\\u0023\\u0041\\\"\" # c\n'''\nd'''''\n")
            .into_iter()
            .map(|token| token.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                TokenKind::Word("a".to_string()),
                TokenKind::Equals,
                TokenKind::Text("b#A\"".to_string()),
                TokenKind::Comment,
                TokenKind::Newline,
                TokenKind::Text("d''".to_string()),
                TokenKind::Newline,
            ]
        );
    }

    #[test]
    fn line_ending_backslashes_join_lines() {
        let tokens = lex("a = \"\"\"x \\\n   y\"\"\"\nb = 1\n");
        assert_eq!(
            tokens.get(2).map(|t| &t.kind),
            Some(&TokenKind::Text("x y".to_string()))
        );
        assert_eq!(tokens.get(4).map(|t| t.line), Some(3));
    }

    #[test]
    fn headers_dotted_keys_and_inline_tables_give_full_paths() {
        let src = "[target.'cfg(unix)'.dependencies]\nfoo = { path = \"../x\", version.workspace = true }\n";
        assert_eq!(
            events(src),
            [
                Event::Header {
                    array: false,
                    path: path(&["target", "cfg(unix)", "dependencies"]),
                    line: 1
                },
                Event::Key {
                    path: path(&["target", "cfg(unix)", "dependencies", "foo"]),
                    table: 3,
                    value: Value::Table,
                    line: 2
                },
                Event::Key {
                    path: path(&["target", "cfg(unix)", "dependencies", "foo", "path"]),
                    table: 3,
                    value: text("../x"),
                    line: 2
                },
                Event::Key {
                    path: path(&[
                        "target",
                        "cfg(unix)",
                        "dependencies",
                        "foo",
                        "version",
                        "workspace"
                    ]),
                    table: 3,
                    value: word("true"),
                    line: 2
                },
            ]
        );
    }

    #[test]
    fn multi_line_arrays_give_items_and_end_cleanly() {
        let src = "members = [\n  \"app\", # one\n  1.5,\n  [\"x\"],\n  { k = 'v' },\n]\n[next]\n";
        assert_eq!(
            events(src),
            [
                Event::Key {
                    path: path(&["members"]),
                    table: 0,
                    value: Value::Array,
                    line: 1
                },
                Event::Item {
                    path: path(&["members"]),
                    value: text("app"),
                    line: 2
                },
                Event::Item {
                    path: path(&["members"]),
                    value: word("1.5"),
                    line: 3
                },
                Event::Item {
                    path: path(&["members"]),
                    value: text("x"),
                    line: 4
                },
                Event::Key {
                    path: path(&["members", "k"]),
                    table: 0,
                    value: text("v"),
                    line: 5
                },
                Event::Header {
                    array: false,
                    path: path(&["next"]),
                    line: 7
                },
            ]
        );
    }

    #[test]
    fn strings_that_look_like_headers_are_values() {
        let src = "a = \"\"\"\nx = [\n[build-dependencies]\n\"\"\"\n[b]\n";
        let headers: Vec<Vec<String>> = events(src)
            .into_iter()
            .filter_map(|event| match event {
                Event::Header { path, .. } => Some(path),
                _ => None,
            })
            .collect();
        assert_eq!(headers, [path(&["b"])]);
    }

    #[test]
    fn scalar_words_must_be_complete() {
        for word in [
            "1__2", "01", "1e", "1._0", "Infinity", "+true", "1 .2", "1. 2",
        ] {
            assert!(super::events(&format!("a={word}")).is_none());
        }
        assert!(super::events("a=[1_000,-0.2e+3,true,+inf]").is_some());
    }

    #[test]
    fn malformed_input_ends() {
        for src in [
            "= = =", "[", "a = [", "a = {b", "a = [1 2", "]]]\n}}}", "a.b.c", "\"", "'''",
        ] {
            assert!(super::events(src).is_none());
        }
        let deep = "a = ".to_string() + &"[".repeat(100_000) + &"]".repeat(100_000);
        assert_eq!(events(&deep).len(), 1);
    }
}
