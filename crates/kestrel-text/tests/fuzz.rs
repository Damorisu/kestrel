use kestrel_text::segment::{grapheme_indices, word_indices};

fn check<'a>(text: &'a str, pieces: impl Iterator<Item = (usize, &'a str)>) {
    let mut end = 0;
    for (offset, piece) in pieces {
        assert!(!piece.is_empty());
        assert_eq!(offset, end);
        end += piece.len();
        assert_eq!(text.get(offset..end), Some(piece));
    }
    assert_eq!(end, text.len());
}

#[test]
#[ignore]
fn fuzz_segment() {
    kestrel_base::fuzz::run(
        "segment",
        &[
            b"",
            b"\xff\r\n",
            "한글 a.\u{301}b \u{94d}\u{915}".as_bytes(),
        ],
        |bytes| {
            let text = String::from_utf8_lossy(bytes);
            check(&text, grapheme_indices(&text));
            check(&text, word_indices(&text));
            Ok(())
        },
    )
    .unwrap();
}
