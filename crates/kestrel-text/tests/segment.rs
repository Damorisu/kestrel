use kestrel_text::segment::{grapheme_indices, graphemes, word_indices, words};
use std::{fs, path::Path};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn conformance(file: &str, count: usize, boundaries: impl Fn(&str) -> Vec<usize>) -> TestResult {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/data/unicode-18.0.0")
        .join(file);
    let data = fs::read_to_string(path)?;
    let mut cases = 0;
    for (line_no, line) in data.lines().enumerate() {
        let case = line.split_once('#').map_or(line, |(body, _)| body).trim();
        if case.is_empty() {
            continue;
        }
        let mut text = String::new();
        let mut expected = Vec::new();
        for token in case.split_whitespace() {
            match token {
                "÷" => expected.push(text.len()),
                "×" => (),
                hex => text.push(char::try_from(u32::from_str_radix(hex, 16)?)?),
            }
        }
        let mut actual = boundaries(&text);
        actual.push(text.len());
        assert_eq!(actual, expected, "{file}:{} {case}", line_no + 1);
        cases += 1;
    }
    assert_eq!(cases, count);
    Ok(())
}

#[test]
fn grapheme_break_test() -> TestResult {
    conformance("GraphemeBreakTest.txt", 853, |s| {
        grapheme_indices(s).map(|p| p.0).collect()
    })
}

#[test]
fn word_break_test() -> TestResult {
    conformance("WordBreakTest.txt", 1944, |s| {
        word_indices(s).map(|p| p.0).collect()
    })
}

#[test]
fn korean_and_empty() {
    let text = "한글 단어 검색";
    assert!(words(text).eq(["한글", " ", "단어", " ", "검색"]));
    assert!(graphemes(text).eq(["한", "글", " ", "단", "어", " ", "검", "색"]));
    assert_eq!(words("").count(), 0);
    assert_eq!(graphemes("").count(), 0);
}

#[test]
fn emoji_flags_crlf_and_marks() {
    let pieces = [
        "\u{1f469}\u{200d}\u{1f4bb}",
        "\u{1f1f0}\u{1f1f7}",
        "\u{1f1fa}\u{1f1f8}",
        "\r\n",
        "e\u{301}",
    ];
    let text = pieces.concat();
    assert!(graphemes(&text).eq(pieces));
    assert!(words(&text).eq(pieces));
    assert!(graphemes("\u{94d}\u{301}\u{915}").eq(["\u{94d}\u{301}\u{915}"]));
}

#[test]
fn ignored_word_context() {
    for gap in ["\u{301}", "\u{ad}", "\u{200d}", "\u{301}\u{ad}\u{200d}"] {
        for (left, mid, right) in [("a", "'", "b"), ("א", "\"", "ב"), ("1", ",", "2")] {
            let text = format!("{left}{gap}{mid}{gap}{right}");
            assert!(words(&text).eq([text.as_str()]));
        }
    }
    assert!(words(" \u{301} ").eq([" \u{301}", " "]));
    assert!(words("a.\u{ad}1").eq(["a", ".\u{ad}", "1"]));
}
