use kestrel_search::rank;

const NAMES: [&str; 12] = [
    "검색 화면 검수 기록",
    "전문 검색",
    "검색",
    "검색 기능",
    "에이전트",
    "사과",
    "회의록 12월 3일",
    "값과 닭",
    "openNote",
    "Open Note List",
    "보고서",
    "기록의 능률",
];

fn found(query: &str) -> Vec<&'static str> {
    let found = rank(query, NAMES.into_iter());
    let names = found.iter().filter_map(|at| NAMES.get(*at));
    names.copied().collect()
}

#[test]
fn closer_names_come_first() {
    for (query, expected) in [
        (
            "검색",
            &["검색", "검색 기능", "검색 화면 검수 기록", "전문 검색"][..],
        ),
        ("검색기능", &["검색 기능"]),
        (
            "\u{1100}\u{1165}\u{11B7}\u{1109}\u{1162}\u{11A8} 기",
            &["검색 기능", "검색 화면 검수 기록"],
        ),
        ("note", &["openNote", "Open Note List"]),
        ("NOTE list", &["Open Note List"]),
        ("3일 회의", &["회의록 12월 3일"]),
        ("opli", &["Open Note List"]),
        ("기능", &["검색 기능", "기록의 능률"]),
        ("없는 이름", &[]),
    ] {
        assert_eq!(found(query), expected, "{query}");
    }
    assert_eq!(found("  "), NAMES);
}

#[test]
fn initials_find_names_across_spaces() {
    for (query, expected) in [
        ("ㅇㅈㅌ", &["에이전트"][..]),
        ("ㅇㅇㅈㅌ", &["에이전트"]),
        ("ㄱㅅㄱ", &["검색 기능", "검색 화면 검수 기록"]),
        ("ㄳㄱㄴ", &["검색 기능"]),
        ("에ㅇㅈ", &["에이전트"]),
        ("ㅎㅎㅎ", &[]),
    ] {
        assert_eq!(found(query), expected, "{query}");
    }
}

#[test]
fn a_letter_still_being_typed_finds_what_it_may_become() {
    for (query, expected) in [
        ("에이ㅈ", "에이전트"),
        ("에이저", "에이전트"),
        ("에이전ㅌ", "에이전트"),
        ("에잊", "에이전트"),
        ("회읠", "회의록 12월 3일"),
        ("회으", "회의록 12월 3일"),
        ("사고", "사과"),
        ("닭", "값과 닭"),
    ] {
        assert_eq!(found(query), [expected], "{query}");
    }
    for query in ["에이저 ", "에잊 ", "회읠 ", "회으 ", "사고 "] {
        assert!(found(query).is_empty(), "{query}");
    }
}
