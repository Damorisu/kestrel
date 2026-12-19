use super::cursor::Cursor;
use super::{Finding, Kind};

pub fn comments(src: &str) -> Vec<Finding> {
    let mut cursor = Cursor::new(src);
    let mut findings = Vec::new();
    while let Some(c) = cursor.peek(0) {
        if cursor.starts_with("\"\"\"") {
            cursor.bump_n(3);
            multi_line(&mut cursor, '"', true);
        } else if cursor.starts_with("'''") {
            cursor.bump_n(3);
            multi_line(&mut cursor, '\'', false);
        } else if c == '"' || c == '\'' {
            cursor.bump();
            single_line(&mut cursor, c, c == '"');
        } else if c == '#' {
            findings.push(Finding {
                line: cursor.line,
                column: cursor.column,
                kind: Kind::TomlComment,
            });
            cursor.bump_while(|c| c != '\n');
        } else {
            cursor.bump();
        }
    }
    findings
}

fn single_line(cursor: &mut Cursor, quote: char, escapes: bool) {
    while let Some(c) = cursor.peek(0) {
        if c == '\n' {
            break;
        }
        cursor.bump();
        if escapes && c == '\\' {
            cursor.bump();
        } else if c == quote {
            break;
        }
    }
}

fn multi_line(cursor: &mut Cursor, quote: char, escapes: bool) {
    let closing: String = [quote; 3].iter().collect();
    while cursor.peek(0).is_some() {
        if escapes && cursor.peek(0) == Some('\\') {
            cursor.bump_n(2);
        } else if cursor.starts_with(&closing) {
            cursor.bump_n(3);
            for _ in 0..2 {
                if cursor.peek(0) == Some(quote) {
                    cursor.bump();
                }
            }
            break;
        } else {
            cursor.bump();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::comments;
    use crate::comments::Kind;

    fn found(src: &str) -> Vec<(usize, usize)> {
        comments(src)
            .into_iter()
            .inspect(|f| assert_eq!(f.kind, Kind::TomlComment))
            .map(|f| (f.line, f.column))
            .collect()
    }

    #[test]
    fn hash_outside_strings_is_a_comment() {
        assert_eq!(found("# top\na = 1 # trailing\n"), [(1, 1), (2, 7)]);
    }

    #[test]
    fn strings_and_quoted_keys_hide_hashes() {
        let src = concat!(
            "a = \"x # y\"\n",
            "b = 'x # y'\n",
            "c = \"esc \\\" # still\"\n",
            "\"d # key\" = 1\n",
            "e = \"\"\"\nline # one\n\"\"\"\n",
            "f = '''\n# two\n'''\n",
        );
        assert!(found(src).is_empty());
    }

    #[test]
    fn multi_line_strings_may_end_with_extra_quotes() {
        assert_eq!(found("a = \"\"\"x\"\"\"\" # c\n"), [(1, 14)]);
        assert_eq!(found("b = '''y''''' # c\n"), [(1, 15)]);
    }
}
