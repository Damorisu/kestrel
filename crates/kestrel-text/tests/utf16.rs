use kestrel_text::utf16::{
    decode, decode_lossy, from_utf8_offset, len, range_to_utf8, to_utf8_offset,
    to_utf8_offset_floor,
};

#[test]
fn lengths_of_joined_and_paired_characters() {
    let cases: &[(&str, usize, usize, &[u16])] = &[
        ("abc", 3, 3, &[0x0061, 0x0062, 0x0063]),
        ("\u{AC00}", 3, 1, &[0xAC00]),
        ("\u{1100}\u{1161}", 6, 2, &[0x1100, 0x1161]),
        ("\u{1F600}", 4, 2, &[0xD83D, 0xDE00]),
        (
            "\u{1F469}\u{200D}\u{1F4BB}",
            11,
            5,
            &[0xD83D, 0xDC69, 0x200D, 0xD83D, 0xDCBB],
        ),
        (
            "\u{1F1F0}\u{1F1F7}",
            8,
            4,
            &[0xD83C, 0xDDF0, 0xD83C, 0xDDF7],
        ),
    ];
    for &(text, utf8_bytes, utf16_units, units) in cases {
        assert_eq!(text.len(), utf8_bytes);
        assert_eq!(len(text), utf16_units);
        assert!(text.encode_utf16().eq(units.iter().copied()));
        assert_eq!(decode(units).as_deref(), Some(text));
        assert_eq!(decode_lossy(units), text);
    }

    for (cp, expected_units) in [
        (0x0000u32, 1usize),
        (0x007F, 1),
        (0x0080, 1),
        (0x07FF, 1),
        (0x0800, 1),
        (0xD7FF, 1),
        (0xE000, 1),
        (0xFFFF, 1),
        (0x10000, 2),
        (0x10FFFF, 2),
    ] {
        let s = char::from_u32(cp).unwrap().to_string();
        assert_eq!(len(&s), expected_units, "U+{cp:04X}");
        assert_eq!(len(&s), s.encode_utf16().count());
    }
}

#[test]
fn offsets_and_surrogate_boundaries() {
    assert_eq!(len(""), 0);
    assert_eq!(from_utf8_offset("", 0), Some(0));
    assert_eq!(from_utf8_offset("", 1), None);
    assert_eq!(to_utf8_offset("", 0), Some(0));
    assert_eq!(to_utf8_offset("", 1), None);
    assert_eq!(to_utf8_offset_floor("", 0), 0);
    assert_eq!(to_utf8_offset_floor("", 99), 0);

    let emoji = "\u{1F600}";
    assert_eq!(from_utf8_offset(emoji, 0), Some(0));
    assert_eq!(from_utf8_offset(emoji, 1), None);
    assert_eq!(from_utf8_offset(emoji, 2), None);
    assert_eq!(from_utf8_offset(emoji, 3), None);
    assert_eq!(from_utf8_offset(emoji, 4), Some(2));
    assert_eq!(from_utf8_offset(emoji, 5), None);
    assert_eq!(to_utf8_offset(emoji, 0), Some(0));
    assert_eq!(to_utf8_offset(emoji, 1), None);
    assert_eq!(to_utf8_offset(emoji, 2), Some(4));
    assert_eq!(to_utf8_offset(emoji, 3), None);
    assert_eq!(to_utf8_offset_floor(emoji, 0), 0);
    assert_eq!(to_utf8_offset_floor(emoji, 1), 0);
    assert_eq!(to_utf8_offset_floor(emoji, 2), 4);
    assert_eq!(to_utf8_offset_floor(emoji, 3), 4);
    assert_eq!(to_utf8_offset_floor(emoji, usize::MAX), 4);

    let mixed = "a가\u{1F600}b";
    let expected_from = [
        Some(0),
        Some(1),
        None,
        None,
        Some(2),
        None,
        None,
        None,
        Some(4),
        Some(5),
        None,
    ];
    for (byte, expected) in expected_from.into_iter().enumerate() {
        assert_eq!(from_utf8_offset(mixed, byte), expected, "byte={byte}");
    }
    let expected_to = [Some(0), Some(1), Some(4), None, Some(8), Some(9), None];
    let expected_floor = [0, 1, 4, 4, 8, 9, 9];
    for unit in 0..expected_to.len() {
        assert_eq!(
            to_utf8_offset(mixed, unit),
            expected_to[unit],
            "unit={unit}"
        );
        assert_eq!(
            to_utf8_offset_floor(mixed, unit),
            expected_floor[unit],
            "unit={unit}"
        );
    }
    assert_eq!(to_utf8_offset(mixed, usize::MAX), None);
    assert_eq!(to_utf8_offset_floor(mixed, usize::MAX), mixed.len());

    let zwj = "\u{1F469}\u{200D}\u{1F4BB}";
    assert_eq!(to_utf8_offset(zwj, 1), None);
    assert_eq!(to_utf8_offset_floor(zwj, 1), 0);
    assert_eq!(to_utf8_offset(zwj, 2), Some(4));
    assert_eq!(to_utf8_offset(zwj, 3), Some(7));
    assert_eq!(to_utf8_offset(zwj, 4), None);
    assert_eq!(to_utf8_offset_floor(zwj, 4), 7);
    assert_eq!(to_utf8_offset(zwj, 5), Some(11));
}

#[test]
fn range_to_utf8_cases() {
    let mixed = "a가\u{1F600}b";
    assert_eq!(range_to_utf8(mixed, 0, 0), Some(0..0));
    assert_eq!(range_to_utf8(mixed, 0, 5), Some(0..9));
    assert_eq!(range_to_utf8(mixed, 1, 1), Some(1..4));
    assert_eq!(range_to_utf8(mixed, 2, 2), Some(4..8));
    assert_eq!(range_to_utf8(mixed, 4, 1), Some(8..9));
    assert_eq!(range_to_utf8(mixed, 5, 0), Some(9..9));
    assert_eq!(&mixed[range_to_utf8(mixed, 1, 3).unwrap()], "가\u{1F600}");

    assert_eq!(range_to_utf8(mixed, 3, 0), None);
    assert_eq!(range_to_utf8(mixed, 3, 1), None);
    assert_eq!(range_to_utf8(mixed, 3, 2), None);
    assert_eq!(range_to_utf8(mixed, 0, 3), None);
    assert_eq!(range_to_utf8(mixed, 2, 1), None);
    assert_eq!(range_to_utf8(mixed, 6, 0), None);
    assert_eq!(range_to_utf8(mixed, 5, 1), None);
    assert_eq!(range_to_utf8(mixed, 0, 6), None);

    assert_eq!(range_to_utf8(mixed, usize::MAX, 1), None);
    assert_eq!(range_to_utf8(mixed, 1, usize::MAX), None);
    assert_eq!(range_to_utf8(mixed, usize::MAX, usize::MAX), None);
    assert_eq!(range_to_utf8(mixed, 2, usize::MAX - 1), None);

    assert_eq!(range_to_utf8("", 0, 0), Some(0..0));
    assert_eq!(range_to_utf8("", 0, 1), None);
    assert_eq!(range_to_utf8("", 1, 0), None);
    assert_eq!(range_to_utf8("", usize::MAX, 1), None);
}

#[test]
fn decode_and_decode_lossy_cases() {
    assert_eq!(decode(&[]), Some(String::new()));
    assert_eq!(decode_lossy(&[]), "");

    assert_eq!(decode(&[0x0041, 0xD83D, 0x0042]), None);
    assert_eq!(decode_lossy(&[0x0041, 0xD83D, 0x0042]), "A\u{FFFD}B");

    assert_eq!(decode(&[0x0041, 0xDE00, 0x0042]), None);
    assert_eq!(decode_lossy(&[0x0041, 0xDE00, 0x0042]), "A\u{FFFD}B");

    assert_eq!(decode(&[0xDE00, 0xD83D]), None);
    assert_eq!(decode_lossy(&[0xDE00, 0xD83D]), "\u{FFFD}\u{FFFD}");

    assert_eq!(decode(&[0x0041, 0xD83D]), None);
    assert_eq!(decode_lossy(&[0x0041, 0xD83D]), "A\u{FFFD}");

    assert_eq!(decode(&[0xD83D, 0xD83D, 0xDE00]), None);
    assert_eq!(decode_lossy(&[0xD83D, 0xD83D, 0xDE00]), "\u{FFFD}\u{1F600}");

    assert_eq!(
        decode(&[0xD7FF, 0xE000]).as_deref(),
        Some("\u{D7FF}\u{E000}")
    );
    assert_eq!(decode(&[0xD800, 0xDC00]).as_deref(), Some("\u{10000}"));
    assert_eq!(decode(&[0xDBFF, 0xDFFF]).as_deref(), Some("\u{10FFFF}"));
    for lone in [0xD800u16, 0xDBFF, 0xDC00, 0xDFFF] {
        assert_eq!(decode(&[lone]), None);
        assert_eq!(decode_lossy(&[lone]), "\u{FFFD}");
    }
}
