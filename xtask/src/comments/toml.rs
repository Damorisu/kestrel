use super::{Finding, Kind};
use crate::toml::{TokenKind, lex};

pub fn comments(src: &str) -> Vec<Finding> {
    lex(src)
        .into_iter()
        .filter(|token| token.kind == TokenKind::Comment)
        .map(|token| Finding {
            line: token.line,
            column: token.column,
            kind: Kind::TomlComment,
        })
        .collect()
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

    #[test]
    fn rejected_forms_keep_comments() {
        for src in [
            "a={key # one\n=1}",
            "a={key\n=1,} # two",
            r#"a="\e#\x41" # three"#,
            "a=@ # four",
            "a=\"bad\n# five",
        ] {
            assert_eq!(found(src).len(), 1, "{src}");
        }
    }
}
