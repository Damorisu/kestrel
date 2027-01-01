#![allow(clippy::panic, clippy::unwrap_used)]

use kestrel_base::rng::Rng;
use kestrel_base::speed::is_within;
use kestrel_md::{Part, Property, Span, Value, parse};
use std::time::{Duration, Instant};

fn read(front: &str) -> Vec<Property> {
    let source = format!("---\n{front}\n---\n본문 [[끝]]\n");
    let document = parse(&source).unwrap();
    let found = document.properties(&source);
    let range = document.front.unwrap();
    let mut end = range.start;
    for property in &found {
        assert!(property.source.start >= end && property.source.end <= range.end);
        assert!(source.get(property.source.clone()).is_some());
        end = property.source.end;
    }
    found
}

fn text(text: &str) -> Value {
    Value::Text(text.to_owned())
}

fn list(items: &[&str]) -> Value {
    Value::List(items.iter().map(|&item| item.to_owned()).collect())
}

#[test]
fn each_value_is_read_by_its_shape() {
    let number = |text: &str| Value::Number(text.to_owned());
    let date = |text: &str| Value::Date(text.to_owned());
    let cases = [
        ("값: 글 한 줄", text("글 한 줄")),
        ("값: a: b", text("a: b")),
        ("값: 12", number("12")),
        ("값: -0.50", number("-0.50")),
        ("값: 0123", text("0123")),
        ("값: 1.2.3", text("1.2.3")),
        ("값: 1e5", text("1e5")),
        ("값: -", text("-")),
        ("값: 2026-12-23", date("2026-12-23")),
        ("값: 2026-12-23T09:30", date("2026-12-23T09:30")),
        ("값: 2026-12-23 09:30:15", date("2026-12-23 09:30:15")),
        ("값: 2026-13-01", text("2026-13-01")),
        ("값: 2026-12-23 저녁", text("2026-12-23 저녁")),
        ("값: 26-12-23", text("26-12-23")),
        ("값: true", Value::Bool(true)),
        ("값: False", Value::Bool(false)),
        ("값: yes", text("yes")),
        ("값:", Value::Empty),
        ("값: null", Value::Empty),
        ("값: ~", Value::Empty),
        ("값: \"12\"", text("12")),
        (
            "값: \"쌍 \\\"따옴표\\\"\\n둘째 \\d\"",
            text("쌍 \"따옴표\"\n둘째 \\d"),
        ),
        ("값: '홑 ''따옴표'''", text("홑 '따옴표'")),
        ("값: '앞' 과 '뒤'", text("'앞' 과 '뒤'")),
        ("값: \"", text("\"")),
        ("값: 글 # 설명", text("글")),
        ("값: \"글 # 안\" # 밖", text("글 # 안")),
        ("값: \"글 \\\" # 안\"", text("글 \" # 안")),
        ("값: #태그", text("#태그")),
        ("값: it's # 설명", text("it's")),
        ("\"따옴표 이름\": 글", text("글")),
        (
            "값: 첫 줄\n  둘째 줄\n\n  셋째 줄",
            text("첫 줄 둘째 줄 셋째 줄"),
        ),
        ("값: |\n  첫 줄\n    둘째 줄", text("첫 줄\n둘째 줄")),
        ("값: >-\n  첫 줄\n  둘째 줄", text("첫 줄 둘째 줄")),
        ("값:\n  안: 1\n  밖: 2", text("안: 1 밖: 2")),
    ];
    for (front, expected) in cases {
        let found = read(front);
        let [property] = &found[..] else {
            panic!("{front:?} {found:?}");
        };
        assert_eq!(property.value, expected, "{front:?}");
        let name = front.split(':').next().unwrap().trim_matches('"');
        assert_eq!(property.name, name);
    }
}

#[test]
fn lists_are_read_from_one_line_or_many() {
    let cases = [
        ("값: []", list(&[])),
        ("값: [가, 나 다 ,,라]", list(&["가", "나 다", "라"])),
        (
            "값: [\"가, 나\", '다', \"라\\\"마\"]",
            list(&["가, 나", "다", "라\"마"]),
        ),
        ("값: [it's, 나]", list(&["it's", "나"])),
        ("값: [[가]]", text("[[가]]")),
        ("값: [[가]], [[나]]", text("[[가]], [[나]]")),
        ("값: [[[가]], [[나, 다]]]", list(&["[[가]]", "[[나, 다]]"])),
        ("값: [#가, #나]", list(&["#가", "#나"])),
        ("값: [가,\n  나]", list(&["가", "나"])),
        (
            "값:\n- 가\n- \"나: 다\"\n-\n- 라 # 설명",
            list(&["가", "나: 다", "라"]),
        ),
        (
            "값:\n  - 가\n    이어짐\n  # 설명\n\n  - 나",
            list(&["가 이어짐", "나"]),
        ),
    ];
    for (front, expected) in cases {
        let found = read(front);
        assert_eq!(found.len(), 1, "{front:?} {found:?}");
        assert_eq!(found[0].value, expected, "{front:?}");
    }
}

#[test]
fn lines_without_a_name_are_kept_as_text() {
    let found = read("# 설명\n이름 없는 줄\n- 목록\n가: 1\n\n: 빈 이름\n나:다\n 들여 씀: 1");
    let seen: Vec<_> = found
        .iter()
        .map(|p| (p.name.as_str(), p.value.clone()))
        .collect();
    let expected = [
        ("", text("이름 없는 줄")),
        ("", text("- 목록")),
        ("가", Value::Number("1".to_owned())),
        ("", text(": 빈 이름")),
        ("", text("나:다")),
        ("", text("들여 씀: 1")),
    ];
    assert_eq!(seen, expected);
    let source = "\u{FEFF}---\r\n가: 1\r\n나:\r\n- 다\r\n---\r\n글";
    let document = parse(source).unwrap();
    let found = document.properties(source);
    assert_eq!(found.len(), 2);
    assert_eq!(&source[found[1].source.clone()], "나:\r\n- 다");
    let plain = parse("가: 1").unwrap();
    assert!(plain.properties("가: 1").is_empty());
}

#[test]
fn any_front_matter_is_read_quickly_and_in_order() {
    let parts = [
        "가: ",
        "나:",
        "\n",
        "\n",
        "- ",
        "  ",
        "[",
        "]",
        ",",
        "\"",
        "'",
        "\\",
        "# ",
        "#",
        "|",
        ">",
        ":",
        "글",
        "12",
        "2026-01-02",
        "[[가]]",
        "\t",
        "\r",
    ];
    for seed in 0..2_000 {
        let mut rng = Rng::from_seed(seed);
        let count = rng.below(40);
        let front: String = (0..count).map(|_| *rng.pick(&parts).unwrap()).collect();
        let source = format!("---\n{front}\n---\n");
        let document = parse(&source).unwrap();
        let mut end = 0;
        for property in document.properties(&source) {
            assert!(source.get(property.source.clone()).is_some(), "{front:?}");
            assert!(property.source.start >= end, "{front:?}");
            end = property.source.end;
        }
    }
    for part in [
        "[", "\"", "'", "' ", " \"", "- ", "가:", "가: \n", "\n  -", "\n ", " # ", "\\", ",\"", ",",
    ] {
        for start in ["가: ", "가: [", "가: \"", "가:\n- ", &" ".repeat(1 << 18)] {
            let source = format!(
                "---\n{start}{}]\n---\n",
                part.repeat((1 << 19) / part.len())
            );
            let document = parse(&source).unwrap();
            let clock = Instant::now();
            let _ = document.properties(&source);
            let limit = Duration::from_secs(1);
            assert!(is_within(part, clock.elapsed(), limit));
        }
    }
}

#[test]
fn a_visit_meets_every_part_once_in_order() {
    let source = "# 제목 #가\n\n> [!note] [[나]]\n> - **[[다]] ==글 #라==**\n>   - [x] ![[마]]\n\n|[[바]]|b|\n|-|-|\n|1|[글 #사](주소)|\n\n`#아`\n";
    let document = parse(source).unwrap();
    let (mut names, mut blocks) = (Vec::new(), 0);
    document.visit(&mut |part| match part {
        Part::Block(_) => blocks += 1,
        Part::Inline(inline) => match &inline.span {
            Span::Tag(name) | Span::Wiki { note: name, .. } => names.push(name.as_str()),
            _ => {}
        },
    });
    assert_eq!(names, ["가", "나", "다", "라", "마", "바", "사"]);
    assert_eq!(blocks, 8);
}
