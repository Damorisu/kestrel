use kestrel_ui::{Id, Row, search};

fn found(query: &str) -> Vec<u64> {
    let titles = ["검색 기능", "검색", "Open note", "새 노트", "쓰지 않음"];
    let rows: Vec<Row> = (1..)
        .zip(titles)
        .map(|(id, title)| Row {
            id: Id(id),
            depth: 0,
            title: title.to_owned(),
            detail: String::new(),
            enabled: id != 5,
        })
        .collect();
    search(&rows, query).iter().map(|row| row.id.0).collect()
}

#[test]
fn queries_match_names_initials_and_decomposed_text() {
    let cases: [(&str, &[u64]); 11] = [
        ("", &[1, 2, 3, 4]),
        ("  ", &[1, 2, 3, 4]),
        ("검색", &[1, 2]),
        ("\u{1100}\u{1165}\u{11B7}\u{1109}\u{1162}\u{11A8}", &[1, 2]),
        ("ㄱㅅ", &[1, 2]),
        ("ㄳ", &[1, 2]),
        ("ㅅㄱ", &[1]),
        ("oPEN", &[3]),
        (" 노트 ", &[4]),
        ("ㅆ", &[]),
        ("없는 이름", &[]),
    ];
    for (query, expected) in cases {
        assert_eq!(found(query), expected, "{query}");
    }
}
