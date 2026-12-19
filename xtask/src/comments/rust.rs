use super::{Finding, Kind};
use crate::cursor::Cursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    Ident,
    Lifetime,
    Literal,
    Punct,
    LineComment,
    BlockComment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Token<'a> {
    pub kind: TokenKind,
    pub text: &'a str,
    pub line: usize,
    pub column: usize,
}

impl Token<'_> {
    pub fn is_comment(&self) -> bool {
        matches!(self.kind, TokenKind::LineComment | TokenKind::BlockComment)
    }

    pub fn is_ident(&self, name: &str) -> bool {
        self.kind == TokenKind::Ident && self.text.strip_prefix("r#").unwrap_or(self.text) == name
    }

    pub fn is_punct(&self, mark: &str) -> bool {
        self.kind == TokenKind::Punct && self.text == mark
    }
}

pub fn comments(src: &str) -> Vec<Finding> {
    let tokens = tokenize(src);
    let mut findings: Vec<Finding> = tokens
        .iter()
        .filter_map(|token| {
            let kind = match token.kind {
                TokenKind::LineComment => Kind::RustLineComment,
                TokenKind::BlockComment => Kind::RustBlockComment,
                _ => return None,
            };
            Some(Finding {
                line: token.line,
                column: token.column,
                kind,
            })
        })
        .collect();
    let code: Vec<&Token> = tokens.iter().filter(|token| !token.is_comment()).collect();
    let groups = Groups::new(&code);
    for (index, hash) in code.iter().enumerate() {
        if !hash.is_punct("#") {
            continue;
        }
        let bang = code.get(index + 1).is_some_and(|token| token.is_punct("!"));
        let open = index + 1 + usize::from(bang);
        if code.get(open).is_some_and(|token| token.is_punct("["))
            && groups.is_doc_attribute(open + 1, 0)
        {
            findings.push(Finding {
                line: hash.line,
                column: hash.column,
                kind: Kind::RustDocAttribute,
            });
        }
    }
    findings.sort_by_key(|finding| (finding.line, finding.column));
    findings
}

const MAX_NESTING: usize = 32;

struct Groups<'t, 'a> {
    code: &'t [&'t Token<'a>],
    close: Vec<usize>,
}

impl<'t, 'a> Groups<'t, 'a> {
    fn new(code: &'t [&'t Token<'a>]) -> Self {
        let mut close = vec![code.len(); code.len()];
        let mut open = Vec::new();
        for (index, token) in code.iter().enumerate() {
            if token.kind != TokenKind::Punct {
                continue;
            }
            match token.text {
                "(" | "[" | "{" => open.push(index),
                ")" | "]" | "}" => {
                    if let Some(slot) = open.pop().and_then(|start| close.get_mut(start)) {
                        *slot = index;
                    }
                }
                _ => {}
            }
        }
        Groups { code, close }
    }

    fn close_of(&self, open: usize) -> usize {
        self.close.get(open).copied().unwrap_or(self.code.len())
    }

    fn is_open(&self, index: usize) -> bool {
        self.code.get(index).is_some_and(|token| {
            token.kind == TokenKind::Punct && matches!(token.text, "(" | "[" | "{")
        })
    }

    fn is_doc_attribute(&self, start: usize, nesting: usize) -> bool {
        if nesting > MAX_NESTING {
            return true;
        }
        let Some(first) = self.code.get(start) else {
            return false;
        };
        if first.is_ident("doc") {
            return true;
        }
        if !first.is_ident("cfg_attr") || !self.code.get(start + 1).is_some_and(|t| t.is_punct("("))
        {
            return false;
        }
        self.part_starts(start + 2, self.close_of(start + 1))
            .into_iter()
            .skip(1)
            .any(|part| self.is_doc_attribute(part, nesting + 1))
    }

    fn part_starts(&self, start: usize, end: usize) -> Vec<usize> {
        let mut starts = vec![start];
        let mut index = start;
        while index < end {
            if self.is_open(index) {
                index = self.close_of(index) + 1;
                continue;
            }
            if self
                .code
                .get(index)
                .is_some_and(|token| token.is_punct(","))
            {
                starts.push(index + 1);
            }
            index += 1;
        }
        starts
    }
}

pub fn tokenize(src: &str) -> Vec<Token<'_>> {
    let mut cursor = Cursor::new(src);
    let mut tokens = Vec::new();
    while let Some(c) = cursor.peek(0) {
        let (line, column, start) = (cursor.line, cursor.column, cursor.offset());
        let kind = if c.is_whitespace() {
            cursor.bump();
            continue;
        } else if cursor.starts_with("//") {
            cursor.bump_while(|c| c != '\n');
            TokenKind::LineComment
        } else if cursor.starts_with("/*") {
            block_comment(&mut cursor);
            TokenKind::BlockComment
        } else if c == '"' {
            cursor.bump();
            cursor.bump_escaped('"');
            TokenKind::Literal
        } else if c == '\'' {
            quote_or_lifetime(&mut cursor)
        } else if is_ident_start(c) {
            word(&mut cursor)
        } else if c.is_ascii_digit() {
            number(&mut cursor);
            TokenKind::Literal
        } else {
            cursor.bump();
            TokenKind::Punct
        };
        tokens.push(Token {
            kind,
            text: cursor.slice(start, cursor.offset()),
            line,
            column,
        });
    }
    tokens
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c.is_alphabetic()
}

fn is_ident_continue(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

fn block_comment(cursor: &mut Cursor) {
    cursor.bump_n(2);
    let mut depth = 1usize;
    while depth > 0 {
        if cursor.starts_with("/*") {
            cursor.bump_n(2);
            depth += 1;
        } else if cursor.starts_with("*/") {
            cursor.bump_n(2);
            depth -= 1;
        } else if cursor.bump().is_none() {
            break;
        }
    }
}

fn raw_string(cursor: &mut Cursor) {
    let mut hashes = 0;
    while cursor.peek(0) == Some('#') {
        cursor.bump();
        hashes += 1;
    }
    cursor.bump();
    while let Some(c) = cursor.bump() {
        if c != '"' {
            continue;
        }
        let mut seen = 0;
        while seen < hashes && cursor.peek(0) == Some('#') {
            cursor.bump();
            seen += 1;
        }
        if seen == hashes {
            break;
        }
    }
}

fn quote_or_lifetime(cursor: &mut Cursor) -> TokenKind {
    let next = cursor.peek(1);
    let after = cursor.peek(2);
    let plain_char = next.is_some_and(|c| c != '\'' && c != '\n') && after == Some('\'');
    if next == Some('\\') || plain_char {
        cursor.bump();
        cursor.bump_escaped('\'');
        TokenKind::Literal
    } else if next.is_some_and(is_ident_start) {
        cursor.bump();
        cursor.bump_while(is_ident_continue);
        TokenKind::Lifetime
    } else {
        cursor.bump();
        TokenKind::Punct
    }
}

fn word(cursor: &mut Cursor) -> TokenKind {
    let start = cursor.offset();
    cursor.bump_while(is_ident_continue);
    let word = cursor.slice(start, cursor.offset());
    match (word, cursor.peek(0), cursor.peek(1)) {
        ("r" | "br" | "cr", Some('"'), _) | ("r" | "br" | "cr", Some('#'), Some('"' | '#')) => {
            raw_string(cursor);
            TokenKind::Literal
        }
        ("r", Some('#'), Some(c)) if is_ident_start(c) => {
            cursor.bump();
            cursor.bump_while(is_ident_continue);
            TokenKind::Ident
        }
        ("b" | "c", Some('"'), _) => {
            cursor.bump();
            cursor.bump_escaped('"');
            TokenKind::Literal
        }
        ("b", Some('\''), _) => {
            cursor.bump();
            cursor.bump_escaped('\'');
            TokenKind::Literal
        }
        _ => TokenKind::Ident,
    }
}

fn number(cursor: &mut Cursor) {
    cursor.bump_while(|c| c.is_ascii_alphanumeric() || c == '_');
    if cursor.peek(0) == Some('.') && cursor.peek(1).is_some_and(|c| c.is_ascii_digit()) {
        cursor.bump();
        cursor.bump_while(|c| c.is_ascii_alphanumeric() || c == '_');
    }
}

#[cfg(test)]
mod tests {
    use super::{TokenKind, comments, tokenize};
    use crate::comments::Kind;

    fn found(src: &str) -> Vec<(usize, usize, Kind)> {
        comments(src)
            .into_iter()
            .map(|f| (f.line, f.column, f.kind))
            .collect()
    }

    #[test]
    fn line_comments_including_doc_forms_are_found() {
        assert_eq!(
            found("let a = 1; // note\n/// outer\n//! inner\n"),
            [
                (1, 12, Kind::RustLineComment),
                (2, 1, Kind::RustLineComment),
                (3, 1, Kind::RustLineComment),
            ]
        );
    }

    #[test]
    fn block_comments_nest_and_include_doc_forms() {
        assert_eq!(
            found("a /* x /* y */ z */ b\n/** d */ /*! e */ /**/"),
            [
                (1, 3, Kind::RustBlockComment),
                (2, 1, Kind::RustBlockComment),
                (2, 10, Kind::RustBlockComment),
                (2, 19, Kind::RustBlockComment),
            ]
        );
    }

    #[test]
    fn doc_attributes_are_found() {
        assert_eq!(
            found("#[doc = \"x\"]\nfn f() {}\n#![doc(hidden)]\n#[cfg_attr(test, doc = \"y\")]\n"),
            [
                (1, 1, Kind::RustDocAttribute),
                (3, 1, Kind::RustDocAttribute),
                (4, 1, Kind::RustDocAttribute),
            ]
        );
        assert_eq!(
            found("#[cfg_attr(a, cfg_attr(b, doc = \"z\"))]"),
            [(1, 1, Kind::RustDocAttribute)]
        );
    }

    #[test]
    fn other_attributes_and_doc_cfg_are_not_comments() {
        assert!(found("#![forbid(unsafe_code)]\n#[derive(Debug)]\nstruct S;").is_empty());
        assert!(found("#[cfg_attr(doc, derive(Debug))]\n#[cfg(doc)]\nfn f() {}").is_empty());
    }

    #[test]
    fn strings_hide_comment_markers() {
        let src = concat!(
            "let a = \"// x /* y\";\n",
            "let b = \"q \\\" // still\";\n",
            "let c = b\"//\";\n",
            "let d = c\"/*\";\n",
        );
        assert!(found(src).is_empty());
    }

    #[test]
    fn raw_strings_hide_comment_markers() {
        let src = concat!(
            "let a = r\"// x\";\n",
            "let b = r#\"has \" quote // x\"#;\n",
            "let c = br##\"a \"# b // c\"##;\n",
            "let d = cr#\"/* x\"#;\n",
        );
        assert!(found(src).is_empty());
        assert_eq!(found("r#\"x\"# // y"), [(1, 8, Kind::RustLineComment)]);
    }

    #[test]
    fn char_literals_and_lifetimes_are_told_apart() {
        let src = concat!(
            "let a = '/'; let b = '\"'; let c = '\\''; let d = '한';\n",
            "let e = '\\u{AC00}'; let f = b'#'; let g = b'\\'';\n",
            "fn h<'a>(x: &'a str) -> &'static str { 'outer: loop { break 'outer; } }\n",
            "fn i(_: &'_ str) {}\n",
        );
        assert!(found(src).is_empty());
        assert_eq!(
            found("let q = '\"'; // c"),
            [(1, 14, Kind::RustLineComment)]
        );
    }

    #[test]
    fn raw_identifiers_are_identifiers() {
        let tokens = tokenize("let r#type = 1; r#match");
        let idents: Vec<&str> = tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Ident)
            .map(|t| t.text)
            .collect();
        assert_eq!(idents, ["let", "r#type", "r#match"]);
    }

    #[test]
    fn deeply_nested_cfg_attr_is_bounded_and_rejected() {
        let src = "#[".to_string()
            + &"cfg_attr(a, ".repeat(5_000)
            + "derive(Debug)"
            + &")".repeat(5_000)
            + "]";
        assert_eq!(found(&src), [(1, 1, Kind::RustDocAttribute)]);
    }

    #[test]
    fn raw_identifier_attribute_names_are_normalized() {
        assert_eq!(
            found("#[r#doc = \"x\"]\nstruct A;\n#[r#cfg_attr(test, r#doc = \"y\")]\n"),
            [
                (1, 1, Kind::RustDocAttribute),
                (3, 1, Kind::RustDocAttribute)
            ]
        );
    }

    #[test]
    fn nested_attribute_openers_take_linear_time() {
        let src = "#[".repeat(50_000) + &"]".repeat(50_000);
        let started = std::time::Instant::now();
        assert!(found(&src).is_empty());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        let commas = "#[cfg_attr(a".to_string() + &", b".repeat(50_000) + ")]";
        assert!(found(&commas).is_empty());
    }

    #[test]
    fn positions_count_characters_not_bytes() {
        assert_eq!(found("let 한 = 1; // x"), [(1, 12, Kind::RustLineComment)]);
    }

    #[test]
    fn unterminated_input_does_not_hang() {
        assert_eq!(found("/* open"), [(1, 1, Kind::RustBlockComment)]);
        assert!(found("let s = \"open").is_empty());
        assert!(found("r##\"open").is_empty());
    }
}
