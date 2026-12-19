use std::fmt::Display;
use std::io::Write;
use std::path::Path;

pub fn line(text: impl Display) {
    let _ = writeln!(std::io::stdout().lock(), "{text}");
}

pub fn error(text: impl Display) {
    let _ = writeln!(std::io::stderr().lock(), "{text}");
}

pub fn path(path: &Path) -> String {
    let mut shown = String::new();
    for c in path.to_string_lossy().chars() {
        if c.is_control() || is_bidi_control(c) {
            shown.extend(c.escape_unicode());
        } else {
            shown.push(c);
        }
    }
    shown
}

fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

#[cfg(test)]
mod tests {
    use super::path;
    use std::path::Path;

    #[test]
    fn control_and_bidi_characters_are_escaped() {
        assert_eq!(path(Path::new("a/b.rs")), "a/b.rs");
        assert_eq!(path(Path::new("a\nb.rs")), "a\\u{a}b.rs");
        assert_eq!(path(Path::new("x\u{202E}y\u{1b}")), "x\\u{202e}y\\u{1b}");
        assert_eq!(path(Path::new("한글.rs")), "한글.rs");
    }
}
