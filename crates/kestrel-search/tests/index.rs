use kestrel_base::{
    rng::Rng,
    speed::{best, is_within},
};
use kestrel_search::{Filter, Found, Index, Query, rank};
use std::time::{Duration, Instant};

fn random_text(rng: &mut Rng, letters: &[&str], most: u64) -> String {
    let count = rng.below(most + 1);
    let letters = (0..count).filter_map(|_| rng.pick(letters));
    letters.copied().collect()
}

fn index(notes: &[(&str, &str)]) -> Index {
    let mut index = Index::default();
    for (title, text) in notes {
        assert!(index.put(title, title, text));
    }
    index
}

fn find<'a>(index: &'a Index, query: &str) -> Vec<&'a str> {
    index.find(&Query::parse(query), &|_| true).names
}

fn sorted(mut names: Vec<&str>) -> Vec<&str> {
    names.sort_unstable();
    names
}

#[test]
fn korean_words_are_found_with_their_endings() {
    let index = index(&[
        ("하나", "검색을 고친다. 검색에서 찾는다."),
        ("둘", "전문검색기는 빠르다"),
        ("셋", "검정 색연필"),
        (
            "넷",
            "\u{1100}\u{1165}\u{11B7}\u{1109}\u{1162}\u{11A8}이 느리다",
        ),
        ("다섯", "JavaScript와 Java를 쓴다. 漢字かな"),
    ]);
    for (query, expected) in [
        ("검색", &["넷", "둘", "하나"][..]),
        ("검", &["넷", "둘", "셋", "하나"]),
        ("색", &["넷", "둘", "셋", "하나"]),
        ("검색이", &["넷"]),
        ("java", &["다섯"]),
        ("JAVAS", &["다섯"]),
        ("script", &[]),
        ("\"java\"", &["다섯"]),
        ("\"javas\"", &[]),
        ("漢字", &["다섯"]),
        ("な", &["다섯"]),
        ("찾는다 검색", &["하나"]),
        ("java를", &["다섯"]),
        ("java와", &[]),
        ("찾는다 빠르다", &[]),
        ("!?", &[]),
        ("", &[]),
    ] {
        assert_eq!(sorted(find(&index, query)), expected, "{query}");
    }
}

#[test]
fn a_phrase_keeps_the_order_and_skips_marks() {
    let index = index(&[
        ("a", "흐름 화면, 두 번째"),
        ("b", "화면 흐름"),
        ("c", "흐름\n화면"),
        ("d", "흐름의 화면"),
        ("e", "the note list"),
        ("f", "a note, listed"),
        ("흐름", "화면"),
    ]);
    for (query, expected) in [
        ("\"흐름 화면\"", &["a", "c"][..]),
        ("흐름 화면", &["a", "b", "c", "d", "흐름"]),
        ("\"note list\"", &["e"]),
        ("note-list", &["e", "f"]),
        ("\"note li", &["e", "f"]),
        ("\"화면, 두\"", &["a"]),
    ] {
        assert_eq!(sorted(find(&index, query)), expected, "{query}");
    }
}

#[test]
fn better_matches_come_first() {
    let long = "다른 이야기를 길게 쓴다. ".repeat(40);
    let index = index(&[
        ("긴 글", &format!("검색 {long}")),
        ("짧은 글", "검색 이야기"),
        ("많은 글", "검색 검색 검색 이야기"),
        ("검색 이야기", "제목에만 있다"),
        ("드문 글", "검색 드문말"),
        ("흔한 글", "이야기 이야기 드문말"),
    ]);
    assert_eq!(
        find(&index, "검색"),
        ["검색 이야기", "많은 글", "드문 글", "짧은 글", "긴 글"]
    );
    assert_eq!(find(&index, "검색 드문말"), ["드문 글"]);
    let short = |name: &str| name.chars().count() == 4;
    let found = index.find(&Query::parse("검색"), &short);
    assert_eq!(found.names, ["많은 글", "드문 글", "짧은 글"]);
}

#[test]
fn a_letter_being_typed_does_not_empty_the_list() {
    let index = index(&[("하나", "검색 기능"), ("둘", "검정 가가"), ("셋", "사과")]);
    let typed = |query: &str| index.find(&Query::parse(query), &|_| true);
    for (query, expected) in [
        ("검ㅅ", "하나"),
        ("검새", "하나"),
        ("검색 긴", "하나"),
        ("검저", "둘"),
        ("각", "둘"),
        ("사고", "셋"),
        ("\"검색 기느", "하나"),
    ] {
        let found = typed(query);
        assert_eq!(
            (found.names, found.grown),
            (vec![expected], true),
            "{query}"
        );
        let whole = format!("{query} \"");
        let whole = whole.trim_end_matches(if query.starts_with('"') { ' ' } else { '"' });
        assert!(find(&index, whole).is_empty(), "{whole}");
    }
    assert_eq!(typed("가각"), Found::default());
    let whole = typed("검");
    assert_eq!(
        (sorted(whole.names), whole.grown),
        (vec!["둘", "하나"], false)
    );
}

#[test]
fn filters_are_told_apart_from_text() {
    let tag = |text: &str| Filter::Tag(text.to_owned());
    let path = |text: &str| Filter::Path(text.to_owned());
    let own = |name: &str, text: &str| Filter::Property(name.to_owned(), text.to_owned());
    for (text, filters, words) in [
        (
            "tag:회의/주간 path:노트",
            vec![tag("회의/주간"), path("노트")],
            false,
        ),
        ("Tag:#회의 검색", vec![tag("회의")], true),
        ("tag:\"긴 태그\" 뒤", vec![tag("긴 태그")], true),
        ("상태:\"쓰는 중\"", vec![own("상태", "쓰는 중")], false),
        ("상태:\"쓰는", vec![own("상태", "쓰는")], false),
        ("주소:\"a:b\"나머지", vec![own("주소", "a:b")], true),
        ("tag: path:", vec![], false),
        ("tag:\"\"", vec![], false),
        ("회의:", vec![], true),
        ("12:30", vec![], true),
        ("https://example.com", vec![], true),
        ("std::fs", vec![], true),
        ("\"tag:회의\"", vec![], true),
        (":값", vec![], true),
    ] {
        let query = Query::parse(text);
        assert_eq!(query.filters(), filters, "{text}");
        assert_eq!(query.has_words(), words, "{text}");
    }
}

#[test]
fn marks_point_at_every_place_that_matched() {
    let text = "검색은 빠르다.\n\n- 전문 검색\n- Note와 noted";
    let marks = |query: &str| -> Vec<&str> {
        let marks = Query::parse(query).marks(text);
        let shown = marks.iter().map(|at| &text[*at..]);
        shown
            .map(|rest| rest.split_whitespace().next().unwrap())
            .collect()
    };
    assert_eq!(marks("검색"), ["검색은", "검색"]);
    assert_eq!(marks("note 전문"), ["전문", "Note와", "noted"]);
    assert_eq!(marks("\"note\""), ["Note와"]);
    assert_eq!(marks("검새"), ["검색은", "검색"]);
    assert_eq!(marks("검새 "), [""; 0]);
    assert_eq!(marks("tag:검색"), [""; 0]);
}

#[test]
fn a_title_is_sought_as_one_whole_phrase() {
    let index = index(&[
        ("a", "첫 모임과 첫모임, 첫-모임"),
        ("b", "모임이 첫 번째"),
        ("c", "tag:회의 \"Note list\""),
        ("d", "note lists"),
    ]);
    let marks = |title: &str, text: &str| Query::phrase(title).marks(text).len();
    for (title, expected) in [
        ("첫 모임", &["a"][..]),
        ("tag:회의", &["c"]),
        ("note \"list", &["c"]),
        ("!?", &[]),
    ] {
        let found = index.find(&Query::phrase(title), &|_| true);
        assert_eq!(sorted(found.names), expected, "{title}");
    }
    assert_eq!(marks("첫 모임", "첫 모임과 첫모임, 첫-모임"), 3);
    assert_eq!(marks("!?", "!?"), 0);
}

#[test]
fn a_line_fits_when_every_word_is_in_it() {
    let line = "검색 화면에서 Note를 고친다";
    for (query, fits) in [
        ("", true),
        ("tag:회의", true),
        ("고친다 검색", true),
        ("검색 없음", false),
        ("없음 검색", false),
        ("no", true),
        ("\"no\"", false),
        ("화며", true),
        ("화며 ", false),
        ("검색 화며", true),
        ("없음 화며", false),
    ] {
        assert_eq!(Query::parse(query).fits(line), fits, "{query}");
    }
}

fn spelled(text: &str) -> Vec<(usize, String)> {
    let mut letters: Vec<(usize, String)> = Vec::new();
    for (run, part) in text.split([' ', '-']).enumerate() {
        let mut joins = false;
        for letter in part.chars() {
            match letters.last_mut().filter(|_| joins && letter.is_ascii()) {
                Some((_, word)) => word.push(letter),
                None => letters.push((run, letter.to_string())),
            }
            joins = letter.is_ascii();
        }
    }
    letters
}

fn holds(text: &str, chunk: &str, closed: bool) -> bool {
    let (text, wanted) = (spelled(text), spelled(chunk));
    let dense = |one: &(usize, String)| !one.1.is_ascii();
    let pairs = |letters: &[(usize, String)]| -> Vec<bool> {
        let joined = letters.windows(2).map(|two| match two {
            [a, b] => dense(a) && dense(b) && a.0 == b.0,
            _ => false,
        });
        joined.collect()
    };
    let joined = pairs(&wanted);
    text.windows(wanted.len()).any(|here| {
        let mut letters = here.iter().zip(&wanted).enumerate();
        let same = letters.all(|(at, ((_, letter), (_, want)))| {
            let open = !closed && want.is_ascii() && at + 1 == wanted.len();
            letter == want || open && letter.starts_with(want)
        });
        same && pairs(here)
            .iter()
            .zip(&joined)
            .all(|(have, want)| have | !want)
    })
}

#[test]
fn random_notes_match_a_plain_reading() {
    let mut rng = Rng::from_seed(0x5EED_1234);
    let letters = ["가", "나", "각", "a", "b", " ", " ", "-"];
    let mut index = Index::default();
    let mut notes: Vec<(String, String, String)> = Vec::new();
    for round in 0..3_000 {
        let name = rng.below(40).to_string();
        notes.retain(|(known, ..)| *known != name);
        if rng.chance(1, 5) {
            index.remove(&name);
        } else {
            let title = random_text(&mut rng, &letters, 4);
            let text = random_text(&mut rng, &letters, 60);
            assert!(index.put(&name, &title, &text));
            notes.push((name, title, text));
        }
        if round % 500 == 499 {
            let odd = |name: &str| name.len() % 2 == 1;
            index.retain(odd);
            notes.retain(|(name, ..)| odd(name));
        }
        let chunks: Vec<(String, bool)> = (0..=rng.below(2))
            .map(|_| {
                let chunk = random_text(&mut rng, &letters, 4).replace(' ', "-");
                (chunk, rng.chance(1, 3))
            })
            .filter(|(chunk, _)| !spelled(chunk).is_empty())
            .collect();
        let query = chunks.iter().map(|(chunk, closed)| match closed {
            true => format!("\"{chunk}\" "),
            false => format!("{chunk} "),
        });
        let query: String = query.collect();
        let expected = notes.iter().filter(|(_, title, text)| {
            let holds = |(chunk, closed): &(String, bool)| {
                holds(title, chunk, *closed) || holds(text, chunk, *closed)
            };
            !chunks.is_empty() && chunks.iter().all(holds)
        });
        let expected = expected.map(|(name, ..)| name.as_str()).collect();
        assert_eq!(sorted(find(&index, &query)), sorted(expected), "{query}");
    }
}

#[test]
fn any_text_can_be_indexed_and_what_is_found_is_marked() {
    let mut rng = Rng::from_seed(0xA11_7E57);
    let long = "긴".repeat(400) + &"w".repeat(90);
    let letters = [
        "가",
        "각",
        "ㄱ",
        "ㅏ",
        "\u{1100}",
        "\u{1161}",
        "\u{11A8}",
        "漢",
        "の",
        "a",
        "B",
        "İ",
        "ß",
        "e\u{301}",
        "9",
        " ",
        "\n",
        "\r",
        "\"",
        ":",
        "#",
        "/",
        "\0",
        "\u{200B}",
        "👩‍💻",
        &long,
    ];
    let mut index = Index::default();
    let mut found_some = 0;
    for _ in 0..3_000 {
        let title = random_text(&mut rng, &letters, 6);
        let text = random_text(&mut rng, &letters, 40);
        assert!(index.put("노트", &title, &text));
        let chunk = random_text(&mut rng, &letters, 3);
        let query = Query::parse(&chunk);
        let found = index.find(&query, &|_| true).names;
        let marks = [query.marks(&title), query.marks(&text)];
        for (text, marks) in [&title, &text].iter().zip(&marks) {
            assert!(marks.iter().all(|at| text.is_char_boundary(*at)));
        }
        if !found.is_empty() {
            found_some += 1;
            assert!(marks.iter().any(|marks| !marks.is_empty()), "{chunk:?}");
        }
        rank(&chunk, [title.as_str(), text.as_str()].into_iter());
    }
    assert!((300..2_700).contains(&found_some), "{found_some}");
}

#[test]
#[ignore = "speed"]
fn speed_ten_thousand_notes_answer_within_two_frames() {
    let mut rng = Rng::from_seed(0xC0FF_EE00);
    let common = "검색 흐름 에이전트 노트 회의 정리 권한 화면 기록 일정";
    let common: Vec<&str> = common.split(' ').collect();
    let endings = "을 에서 은 이 까지 도 으로 과 의 ".split(' ');
    let endings: Vec<&str> = endings.collect();
    let latin = "note agent search window render queue thread policy";
    let latin: Vec<&str> = latin.split(' ').collect();
    let mut letter = || char::from_u32(0xAC00 + rng.below(11_172) as u32).unwrap();
    let rare: Vec<String> = (0..4_000)
        .map(|_| [letter(), letter()].iter().collect())
        .collect();
    let rare: Vec<&str> = rare.iter().map(String::as_str).collect();
    let kinds = [&common, &latin, &rare, &rare];
    let mut note = || {
        let mut text = String::new();
        for _ in 0..250 {
            let words = rng.pick(&kinds).unwrap();
            text.extend([rng.pick(words).unwrap(), rng.pick(&endings).unwrap(), " "]);
        }
        text
    };
    let mut index = Index::default();
    let clock = Instant::now();
    for name in 0..10_000 {
        assert!(index.put(&name.to_string(), "제목", &note()));
    }
    assert!(is_within(
        "indexing",
        clock.elapsed(),
        Duration::from_secs(3)
    ));

    let replacing = best(20, || assert!(index.put("5000", "제목", &note())));
    assert!(is_within("replacing", replacing, Duration::from_millis(50)));

    for query in [
        "검색",
        "검",
        "이",
        "에",
        "에이전트를",
        "흐름 화면",
        "\"흐름을 화면",
        "a",
        "s",
        "note agent",
        "검색 회의 정리",
        "없는말",
        "search",
        "회의에서",
        "기록 일정 권한",
        "까지",
        "렌더",
        "의",
    ] {
        let parsed = Query::parse(query);
        let absent = ["에이전트를", "없는말", "렌더"].contains(&query);
        let finding = best(5, || {
            let found = index.find(&parsed, &|_| true);
            assert_eq!(found.names.is_empty(), absent, "{query}");
        });
        assert!(is_within(query, finding, Duration::from_millis(30)));
    }
}
