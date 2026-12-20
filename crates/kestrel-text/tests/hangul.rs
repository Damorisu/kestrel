use kestrel_base::rng::Rng;
use kestrel_text::hangul::{
    INITIALS, compose, decompose, initial, initials_query, matches_initials, to_nfc, to_nfd,
};
use std::borrow::Cow;

fn naive_matches_initials(text: &str, query: &[u8]) -> bool {
    if query.is_empty() {
        return false;
    }
    let mut run = Vec::new();
    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        if let Some(init) = initial(c) {
            run.push(init);
            if run.windows(query.len()).any(|w| w == query) {
                return true;
            }
        } else {
            run.clear();
        }
    }
    false
}

#[test]
fn all_syllables_roundtrip() {
    let mut total = 0usize;
    let mut lv = 0usize;
    let mut lvt = 0usize;
    for cp in 0xAC00u32..=0xD7A3u32 {
        let c = char::from_u32(cp).unwrap();
        let (l, v, t) = decompose(c).unwrap();
        assert!(('\u{1100}'..='\u{1112}').contains(&l));
        assert!(('\u{1161}'..='\u{1175}').contains(&v));
        match t {
            None => lv += 1,
            Some(trailing) => {
                assert!(('\u{11A8}'..='\u{11C2}').contains(&trailing));
                lvt += 1;
            }
        }
        assert_eq!(compose(l, v, t), Some(c));
        let expected_initial = u8::try_from((cp - 0xAC00) / 588).unwrap();
        assert_eq!(initial(c), Some(expected_initial));
        assert_eq!(initial(l), Some(expected_initial));
        total += 1;
    }
    assert_eq!(total, 11_172);
    assert_eq!(lv, 399);
    assert_eq!(lvt, 10_773);
}

#[test]
fn jamo_and_syllable_boundaries() {
    assert_eq!(compose('\u{1100}', '\u{1161}', None), Some('가'));
    assert_eq!(
        compose('\u{1100}', '\u{1161}', Some('\u{11A8}')),
        Some('각')
    );
    assert_eq!(compose('\u{1112}', '\u{1175}', None), Some('히'));
    assert_eq!(
        compose('\u{1112}', '\u{1175}', Some('\u{11C2}')),
        Some('힣')
    );

    assert_eq!(compose('\u{10FF}', '\u{1161}', None), None);
    assert_eq!(compose('\u{1113}', '\u{1161}', None), None);
    assert_eq!(compose('\u{1100}', '\u{1160}', None), None);
    assert_eq!(compose('\u{1100}', '\u{1176}', None), None);
    assert_eq!(compose('\u{1100}', '\u{1161}', Some('\u{11A7}')), None);
    assert_eq!(compose('\u{1100}', '\u{1161}', Some('\u{11C3}')), None);
    assert_eq!(compose('ㄱ', 'ㅏ', None), None);
    assert_eq!(compose('\u{1100}', '\u{1161}', Some('ㄱ')), None);

    assert_eq!(decompose('\u{ABFF}'), None);
    assert_eq!(decompose('\u{AC00}'), Some(('\u{1100}', '\u{1161}', None)));
    assert_eq!(
        decompose('\u{D7A3}'),
        Some(('\u{1112}', '\u{1175}', Some('\u{11C2}')))
    );
    assert_eq!(decompose('\u{D7A4}'), None);
    assert_eq!(decompose('A'), None);
}

#[test]
fn nfc_nfd_conversion_and_borrowing() {
    let nfd_gak = to_nfd("각");
    assert!(matches!(nfd_gak, Cow::Owned(_)));
    assert_eq!(nfd_gak, "\u{1100}\u{1161}\u{11A8}");
    assert_eq!(to_nfd("가"), "\u{1100}\u{1161}");
    assert_eq!(to_nfd("a각b"), "a\u{1100}\u{1161}\u{11A8}b");

    let nfc_gak = to_nfc("\u{1100}\u{1161}\u{11A8}");
    assert!(matches!(nfc_gak, Cow::Owned(_)));
    assert_eq!(nfc_gak, "각");
    assert_eq!(to_nfc("가\u{11A8}"), "각");
    assert_eq!(to_nfc("\u{1100}\u{1100}\u{1161}"), "\u{1100}가");
    assert_eq!(to_nfc("\u{1100}\u{1161}\u{11A8}\u{11A8}"), "각\u{11A8}");
    assert_eq!(to_nfc("가\u{11A8}\u{11A8}"), "각\u{11A8}");
    assert_eq!(
        to_nfc("pre \u{1100}\u{1161} mid 가\u{11A8} suf"),
        "pre 가 mid 각 suf"
    );

    for unchanged_nfc in [
        "",
        "abc 123 \u{1F600}",
        "한글 완성형",
        "가",
        "각",
        "각\u{11A8}",
        "가\u{1161}",
        "\u{1100}",
        "\u{1161}",
        "\u{11A8}",
        "\u{1100}\u{11A8}",
        "\u{1161}\u{11A8}",
        "\u{1100}a\u{1161}",
        "가a\u{11A8}",
        "ㄱㅏ",
        "\u{1113}\u{1161}",
        "\u{1100}\u{1176}",
        "가\u{11A7}",
        "가\u{11C3}",
    ] {
        let out = to_nfc(unchanged_nfc);
        assert!(matches!(out, Cow::Borrowed(_)), "{unchanged_nfc:?}");
        assert_eq!(out, unchanged_nfc);
    }

    for unchanged_nfd in [
        "",
        "abc 123 \u{1F600}",
        "\u{1100}\u{1161}\u{11A8}",
        "ㄱㄲㄴㄷ",
        "\u{ABFF}\u{D7A4}",
    ] {
        let out = to_nfd(unchanged_nfd);
        assert!(matches!(out, Cow::Borrowed(_)), "{unchanged_nfd:?}");
        assert_eq!(out, unchanged_nfd);
    }
}

#[test]
fn nfc_nfd_roundtrip_random() {
    let mut rng = Rng::from_seed(0x8080_2026);
    let alphabet = [
        '가',
        '각',
        '한',
        '글',
        '히',
        '힣',
        '\u{1100}',
        '\u{1112}',
        '\u{1113}',
        '\u{1161}',
        '\u{1175}',
        '\u{1176}',
        '\u{11A7}',
        '\u{11A8}',
        '\u{11C2}',
        '\u{11C3}',
        'ㄱ',
        'ㅏ',
        'a',
        ' ',
        '\u{1F600}',
    ];
    for _ in 0..500 {
        let len = usize::try_from(rng.below(40)).unwrap();
        let mut text = String::new();
        for _ in 0..len {
            text.push(*rng.pick(&alphabet).unwrap());
        }
        let nfc = to_nfc(&text);
        let nfd = to_nfd(&text);
        assert_eq!(to_nfc(&nfd), nfc);
        assert_eq!(to_nfd(&nfc), nfd);
        assert!(matches!(to_nfc(&nfc), Cow::Borrowed(_)));
        assert!(matches!(to_nfd(&nfd), Cow::Borrowed(_)));
        assert_eq!(matches!(nfc, Cow::Borrowed(_)), nfc.as_ref() == text);
        assert_eq!(matches!(nfd, Cow::Borrowed(_)), nfd.as_ref() == text);
    }
}

#[test]
fn initials_table_and_compound_finals() {
    assert_eq!(
        INITIALS,
        [
            'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ',
            'ㅊ', 'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
        ]
    );
    for (i, &ch) in INITIALS.iter().enumerate() {
        let idx = u8::try_from(i).unwrap();
        assert_eq!(initial(ch), Some(idx));
        let leading = char::from_u32(0x1100 + u32::from(idx)).unwrap();
        assert_eq!(initial(leading), Some(idx));
        let syllable = compose(leading, '\u{1161}', None).unwrap();
        assert_eq!(initial(syllable), Some(idx));
        assert_eq!(initials_query(&ch.to_string()), Some(vec![idx]));
        assert_eq!(initials_query(&leading.to_string()), Some(vec![idx]));
        assert_eq!(initials_query(&syllable.to_string()), None);
    }

    let compounds = [
        ('ㄳ', 'ㄱ', 'ㅅ'),
        ('ㄵ', 'ㄴ', 'ㅈ'),
        ('ㄶ', 'ㄴ', 'ㅎ'),
        ('ㄺ', 'ㄹ', 'ㄱ'),
        ('ㄻ', 'ㄹ', 'ㅁ'),
        ('ㄼ', 'ㄹ', 'ㅂ'),
        ('ㄽ', 'ㄹ', 'ㅅ'),
        ('ㄾ', 'ㄹ', 'ㅌ'),
        ('ㄿ', 'ㄹ', 'ㅍ'),
        ('ㅀ', 'ㄹ', 'ㅎ'),
        ('ㅄ', 'ㅂ', 'ㅅ'),
    ];
    for (compound, first, second) in compounds {
        assert_eq!(initial(compound), None);
        assert_eq!(
            initials_query(&compound.to_string()),
            Some(vec![initial(first).unwrap(), initial(second).unwrap()])
        );
    }

    let mut compat_initials = 0usize;
    let mut compat_compounds = 0usize;
    for cp in 0x3131u32..=0x314Eu32 {
        let c = char::from_u32(cp).unwrap();
        if initial(c).is_some() {
            compat_initials += 1;
        } else {
            assert_eq!(initials_query(&c.to_string()).unwrap().len(), 2);
            compat_compounds += 1;
        }
    }
    assert_eq!(compat_initials, 19);
    assert_eq!(compat_compounds, 11);

    assert_eq!(initial('ㅏ'), None);
    assert_eq!(initial('\u{1113}'), None);
    assert_eq!(initial('\u{1161}'), None);
    assert_eq!(initial('\u{11A8}'), None);
    assert_eq!(initial('a'), None);

    for rejected in [
        "",
        "   \t\n\u{3000}",
        "ㅏ",
        "가",
        "ㄱ가",
        "ㄱa",
        "\u{1113}",
        "\u{1161}",
        "\u{11A8}",
    ] {
        assert_eq!(initials_query(rejected), None, "{rejected:?}");
    }
    assert_eq!(initials_query(" ㄱ ㄳ \u{1100} "), Some(vec![0, 0, 9, 0]));
}

#[test]
fn unicode_whitespace_in_query_and_text() {
    for space in ['\t', '\n', '\u{85}', '\u{a0}', '\u{2003}', '\u{3000}'] {
        assert_eq!(initials_query(&format!("ㄱ{space}ㅅ")), Some(vec![0, 9]));
        assert!(matches_initials(&format!("검{space}색"), &[0, 9]));
    }
    assert_eq!(initials_query("ㄱ\u{200b}ㅅ"), None);
    assert!(!matches_initials("검\u{200b}색", &[0, 9]));
}

#[test]
fn matches_initials_cases() {
    let gs = initials_query("ㄱㅅ").unwrap();
    let gsg = initials_query("ㄱㅅㄱ").unwrap();
    let sg = initials_query("ㅅㄱ").unwrap();
    let gs_compound = initials_query("ㄳ").unwrap();
    assert_eq!(gs, gs_compound);

    assert!(matches_initials("검색 기능", &gs));
    assert!(matches_initials("검색 기능", &gsg));
    assert!(!matches_initials("검색", &sg));

    assert!(!matches_initials("검색", &[]));
    assert!(!matches_initials("", &[]));
    assert!(!matches_initials("", &gs));
    assert!(!matches_initials("검색", &[19]));
    assert!(!matches_initials("검색", &[0, 255]));
    assert!(matches_initials("검색", &[9]));
    assert!(!matches_initials("검색", &[18]));

    assert!(!matches_initials("검-색", &gs));
    assert!(!matches_initials("검a색", &gs));
    assert!(matches_initials("a-검색-b", &gs));
    assert!(matches_initials("검 \t\n\u{3000} 색", &gs));
    assert!(matches_initials("ㄱㅅ", &gs));
    assert!(matches_initials("\u{1100}\u{1109}", &gs));

    assert!(matches_initials("가가가까", &[0, 0, 1]));
    assert!(matches_initials("가가가 까", &[0, 0, 1]));
    assert!(!matches_initials("가가-가까", &[0, 0, 1]));
    assert!(matches_initials("가까가까가까나", &[0, 1, 0, 1, 2]));

    let nfd = to_nfd("검색 기능");
    assert!(!matches_initials(&nfd, &gsg));
    assert!(matches_initials(&to_nfc(&nfd), &gsg));

    let mut long_text = "가".repeat(20_000);
    let mut long_query = vec![0u8; 10_000];
    long_query.push(1);
    assert!(!matches_initials(&long_text, &long_query));
    long_text.push('까');
    assert!(matches_initials(&long_text, &long_query));

    let mut rng = Rng::from_seed(0xC0DE_1234);
    let chars = ['가', '까', '나', '다', ' ', '-', 'a', 'ㄱ', '\u{1100}'];
    for _ in 0..300 {
        let text_len = usize::try_from(rng.below(32)).unwrap();
        let mut text = String::new();
        for _ in 0..text_len {
            text.push(*rng.pick(&chars).unwrap());
        }
        let q_len = usize::try_from(rng.below(6)).unwrap();
        let mut query = Vec::with_capacity(q_len);
        for _ in 0..q_len {
            query.push(u8::try_from(rng.below(5)).unwrap());
        }
        assert_eq!(
            matches_initials(&text, &query),
            naive_matches_initials(&text, &query),
            "text={text:?} query={query:?}"
        );
    }
}
