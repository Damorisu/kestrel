use kestrel_text::hangul;
use kestrel_text::segment::{grapheme_indices, word_indices};
use kestrel_text::utf16;
use std::borrow::Cow;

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

#[test]
#[ignore]
fn fuzz_hangul() {
    kestrel_base::fuzz::run(
        "hangul",
        &[
            b"",
            "한글 검색 기능".as_bytes(),
            "\u{1100}\u{1161}\u{11A8}\u{1100}\u{1161}".as_bytes(),
            "가\u{11A8}\u{11A8}\u{1100}\u{1100}\u{1161}".as_bytes(),
            "ㄱㄲㄳㄵㄶㄺㄻㄼㄽㄾㄿㅀㅄ \u{1100}\u{1112}".as_bytes(),
            "가각힣\u{1113}\u{1176}\u{11A7}\u{11C3}".as_bytes(),
        ],
        |bytes| {
            let text = String::from_utf8_lossy(bytes);
            let nfc = hangul::to_nfc(&text);
            let nfd = hangul::to_nfd(&text);
            assert_eq!(hangul::to_nfc(&nfd), nfc);
            assert_eq!(hangul::to_nfd(&nfc), nfd);
            assert!(matches!(hangul::to_nfc(&nfc), Cow::Borrowed(_)));
            assert!(matches!(hangul::to_nfd(&nfd), Cow::Borrowed(_)));
            assert_eq!(
                matches!(nfc, Cow::Borrowed(_)),
                nfc.as_ref() == text.as_ref()
            );
            assert_eq!(
                matches!(nfd, Cow::Borrowed(_)),
                nfd.as_ref() == text.as_ref()
            );
            for c in text.chars() {
                if let Some((l, v, t)) = hangul::decompose(c) {
                    assert_eq!(hangul::compose(l, v, t), Some(c));
                    assert_eq!(hangul::initial(c), hangul::initial(l));
                }
            }
            if let Some(query) = hangul::initials_query(&text) {
                assert!(!query.is_empty());
                assert!(
                    query
                        .iter()
                        .all(|&q| usize::from(q) < hangul::INITIALS.len())
                );
                let _ = hangul::matches_initials(&nfc, &query);
            }
            Ok(())
        },
    )
    .unwrap();
}

#[test]
#[ignore]
fn fuzz_utf16() {
    kestrel_base::fuzz::run(
        "utf16",
        &[
            b"",
            b"abc",
            "가\u{1100}\u{1161}\u{1F600}\u{1F469}\u{200D}\u{1F4BB}\u{1F1F0}\u{1F1F7}".as_bytes(),
            b"\x41\x00\x3d\xd8\x42\x00\x00\xde\x3d\xd8",
        ],
        |bytes| {
            let full = String::from_utf8_lossy(bytes);
            let full_units = utf16::len(&full);
            assert_eq!(full_units, full.encode_utf16().count());
            assert_eq!(utf16::from_utf8_offset(&full, full.len()), Some(full_units));
            assert_eq!(utf16::to_utf8_offset(&full, full_units), Some(full.len()));
            assert_eq!(
                utf16::to_utf8_offset_floor(&full, full_units + 1),
                full.len()
            );
            assert_eq!(
                utf16::range_to_utf8(&full, 0, full_units),
                Some(0..full.len())
            );
            assert_eq!(utf16::range_to_utf8(&full, usize::MAX, 1), None);

            let sample = &bytes[..bytes.len().min(128)];
            let text = String::from_utf8_lossy(sample);
            let total = utf16::len(&text);
            assert_eq!(total, text.encode_utf16().count());
            for b in 0..=text.len() {
                if text.is_char_boundary(b) {
                    let expected = text[..b].encode_utf16().count();
                    assert_eq!(utf16::from_utf8_offset(&text, b), Some(expected));
                    assert_eq!(utf16::to_utf8_offset(&text, expected), Some(b));
                    assert_eq!(utf16::to_utf8_offset_floor(&text, expected), b);
                } else {
                    assert_eq!(utf16::from_utf8_offset(&text, b), None);
                }
            }
            assert_eq!(utf16::from_utf8_offset(&text, text.len() + 1), None);
            for u in 0..=total + 1 {
                let floor = utf16::to_utf8_offset_floor(&text, u);
                assert!(floor <= text.len() && text.is_char_boundary(floor));
                if let Some(exact) = utf16::to_utf8_offset(&text, u) {
                    assert_eq!(exact, floor);
                    assert_eq!(utf16::from_utf8_offset(&text, exact), Some(u));
                } else if u < total {
                    assert_eq!(utf16::to_utf8_offset(&text, u - 1), Some(floor));
                    assert_eq!(utf16::from_utf8_offset(&text, floor), Some(u - 1));
                } else {
                    assert_eq!(floor, text.len());
                }
            }
            if bytes.len() >= 2 {
                let start = usize::from(bytes[0]) % (total + 2);
                let span = usize::from(bytes[1]) % (total + 2);
                let expected = utf16::to_utf8_offset(&text, start)
                    .zip(utf16::to_utf8_offset(&text, start + span))
                    .map(|(from, to)| from..to);
                assert_eq!(utf16::range_to_utf8(&text, start, span), expected);
            }
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            let lossy = utf16::decode_lossy(&units);
            if let Some(strict) = utf16::decode(&units) {
                assert_eq!(strict, lossy);
                assert!(strict.encode_utf16().eq(units.iter().copied()));
            }
            Ok(())
        },
    )
    .unwrap();
}
