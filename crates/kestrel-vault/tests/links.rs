#![allow(clippy::unwrap_used)]

use kestrel_vault::{Entry, Error, Kind, Links, Move, listing};
use std::time::{Duration, Instant};

const NOTES: [&str; 8] = [
    "회의/첫 모임.md",
    "회의/둘째 모임.md",
    "회의/2027/계획.md",
    "자료/용어.md",
    "자료/계획.md",
    "자료 (옛)/표 #1.md",
    "시작.md",
    "Read Me.MD",
];

fn change(from: &str, to: &str, path: &str, text: &str) -> Result<String, Error> {
    let moved = Move {
        from: from.to_owned(),
        to: to.to_owned(),
    };
    let entries = listing(NOTES);
    let exists = |path: &str| path.contains("있는") || NOTES.contains(&path);
    let links = Links::new(&entries, &moved, &exists);
    let change = links.change(path, text)?;
    Ok(change.map_or_else(|| text.to_owned(), |change| change.after))
}

#[test]
fn a_listing_keeps_folders_first_and_numbers_in_order() {
    let entries = listing([
        "b.md", "a/10.md", "a/2.md", "a/c/x.md", "A2/y.md", "10.md", "9.md",
    ]);
    let shown = |entry: &Entry| {
        let mark = if entry.kind == Kind::Folder { "/" } else { "" };
        format!("{}{}{mark}", " ".repeat(entry.depth), entry.title)
    };
    let shown: Vec<_> = entries.iter().map(shown).collect();
    let expected = ["a/", " c/", "  x", " 2", " 10", "A2/", " y", "9", "10", "b"];
    assert_eq!(shown, expected);
}

#[test]
fn a_new_name_is_written_in_every_link() {
    let cases = [
        (
            "[[첫 모임]] ![[첫 모임#다음|별칭]]",
            "[[새 모임]] ![[새 모임#다음|별칭]]",
        ),
        (
            "[[ 첫 모임 |별칭 ]] [[첫 모임.md]]",
            "[[ 새 모임 |별칭 ]] [[새 모임.md]]",
        ),
        (
            "[[회의/첫 모임]] [[/회의/첫 모임#^가]]",
            "[[회의/새 모임]] [[/회의/새 모임#^가]]",
        ),
        (
            "| [[첫 모임\\|표]] |\n|---|\n",
            "| [[새 모임\\|표]] |\n|---|\n",
        ),
        (
            "[가](회의/첫%20모임.md#다음%20글 '제목')",
            "[가](회의/새%20모임.md#다음%20글 '제목')",
        ),
        ("[가](<회의/첫 모임.md>)", "[가](<회의/새%20모임.md>)"),
        (
            "[가](./회의/../회의/첫%20모임.md)",
            "[가](회의/새%20모임.md)",
        ),
        ("[가](/회의/첫%20모임.md)", "[가](/회의/새%20모임.md)"),
        (
            "[가][나]\n\n[나]: 회의/첫%20모임.md",
            "[가][나]\n\n[나]: 회의/새%20모임.md",
        ),
        (
            "---\n관련: \"[[첫 모임]]\"\n---\n글",
            "---\n관련: \"[[새 모임]]\"\n---\n글",
        ),
        (
            "---\n관련:\n  - '[[첫 모임|가]]'\n---\n",
            "---\n관련:\n  - '[[새 모임|가]]'\n---\n",
        ),
        (
            "`[[첫 모임]]` [[용어]] #첫 [[#첫 모임]]",
            "`[[첫 모임]]` [[용어]] #첫 [[#첫 모임]]",
        ),
        (
            "    [[첫 모임]]\n\n%%[[첫 모임]]%%",
            "    [[첫 모임]]\n\n%%[[첫 모임]]%%",
        ),
        (
            "[[없는 노트]] [가](없는.md) <https://a.b>",
            "[[없는 노트]] [가](없는.md) <https://a.b>",
        ),
    ];
    for (text, expected) in cases {
        let changed = change("회의/첫 모임.md", "회의/새 모임.md", "시작.md", text).unwrap();
        assert_eq!(changed, expected, "{text}");
    }
}

#[test]
fn a_moved_note_keeps_what_its_own_links_reach() {
    let cases = [
        ("[가](둘째%20모임.md)", "[가](../회의/둘째%20모임.md)"),
        (
            "[가](첫%20모임.md#위) [나](#위)",
            "[가](첫%20모임.md#위) [나](#위)",
        ),
        ("[가](../자료/용어.md)", "[가](../자료/용어.md)"),
        (
            "[가](../시작.md) ![나](있는%20그림.png)",
            "[가](../시작.md) ![나](../회의/있는%20그림.png)",
        ),
        (
            "![나](없는.png) [다](www.a.b)",
            "![나](없는.png) [다](www.a.b)",
        ),
        (
            "[밖](../../다른%20볼트/a.md)",
            "[밖](../../다른%20볼트/a.md)",
        ),
        ("[[둘째 모임]] [[계획]]", "[[둘째 모임]] [[계획]]"),
    ];
    for (text, expected) in cases {
        let changed = change(
            "회의/첫 모임.md",
            "자료/첫 모임.md",
            "회의/첫 모임.md",
            text,
        );
        assert_eq!(changed.unwrap(), expected, "{text}");
    }
    let up = |text| change("회의/첫 모임.md", "첫 모임.md", "회의/첫 모임.md", text).unwrap();
    assert_eq!(up("[밖](../../a/b.png)"), "[밖](../a/b.png)");
    assert_eq!(up("[가](2027/계획.md)"), "[가](회의/2027/계획.md)");
}

#[test]
fn a_name_that_would_reach_another_note_is_written_in_full() {
    let cases = [
        ("시작.md", "계획.md", "[[계획]]", "[[자료/계획]]"),
        (
            "자료",
            "후자료",
            "[[계획]] [[용어]]",
            "[[후자료/계획]] [[용어]]",
        ),
        (
            "회의/첫 모임.md",
            "회의/용어.md",
            "[[첫 모임]]",
            "[[회의/용어]]",
        ),
        (
            "회의/2027/계획.md",
            "자료/2027/계획.md",
            "[[회의/2027/계획]]",
            "[[자료/2027/계획]]",
        ),
        (
            "자료/용어.md",
            "자료 #2/용어.md",
            "[[자료/용어]]",
            "[[용어]]",
        ),
        ("시작.md", "첫 모임.md", "[[첫 모임]]", "[[회의/첫 모임]]"),
    ];
    for (from, to, text, expected) in cases {
        let changed = change(from, to, "Read Me.MD", text).unwrap();
        assert_eq!(changed, expected, "{from} → {to}: {text}");
    }
}

#[test]
fn a_moved_folder_takes_its_files_along() {
    let from_outside = [
        (
            "[[회의/첫 모임]] [가](회의/첫%20모임.md)",
            "[[모임/첫 모임]] [가](모임/첫%20모임.md)",
        ),
        (
            "![[회의/그림.png]] ![](회의/있는.png)",
            "![[모임/그림.png]] ![](모임/있는.png)",
        ),
        (
            "[[회의/아직 없음]] [[회의]] [나](회의/없음.md)",
            "[[모임/아직 없음]] [[회의]] [나](회의/없음.md)",
        ),
        (
            "[[첫 모임]] [[계획]] [다](회의록.md)",
            "[[첫 모임]] [[자료/계획]] [다](회의록.md)",
        ),
    ];
    for (text, expected) in from_outside {
        assert_eq!(
            change("회의", "모임", "시작.md", text).unwrap(),
            expected,
            "{text}"
        );
    }
    let inside = "[가](둘째%20모임.md) [나](2027/계획.md) ![다](있는.png) [라](../자료/용어.md)";
    let renamed = change("회의", "모임", "회의/첫 모임.md", inside);
    assert_eq!(renamed.unwrap(), inside);
    let deeper = change("회의", "자료/회의", "회의/첫 모임.md", inside);
    let expected = "[가](둘째%20모임.md) [나](2027/계획.md) ![다](있는.png) [라](../용어.md)";
    assert_eq!(deeper.unwrap(), expected);
}

#[test]
fn odd_names_are_escaped_where_they_need_to_be() {
    let to = "회의/왜? 100% (가) [나] & `다`.md";
    let changed = change("회의/첫 모임.md", to, "시작.md", "[가](회의/첫%20모임.md)");
    let expected = "[가](회의/왜?%20100%25%20%28가%29%20%5B나%5D%20%26%20%60다%60.md)";
    assert_eq!(changed.unwrap(), expected);
    let colon = change(
        "회의/첫 모임.md",
        "회의/12:30.md",
        "회의/둘째 모임.md",
        "[가](첫%20모임.md)",
    );
    assert_eq!(colon.unwrap(), "[가](./12:30.md)");
    let decomposed = change(
        "회의/첫 모임.md",
        "회의/\u{1100}\u{1161}.md",
        "시작.md",
        "[[첫 모임]]",
    );
    assert_eq!(decomposed.unwrap(), "[[가]]");
}

#[test]
fn a_link_that_cannot_be_written_stops_the_move() {
    let cases = [
        ("회의/[새].md", "[[첫 모임]]"),
        ("회의/a\"b.md", "---\n관련: \"[[첫 모임]]\"\n---\n"),
        ("회의/a`b.md", "값은 ` 이고 [[첫 모임]]"),
    ];
    for (to, text) in cases {
        let error = change("회의/첫 모임.md", to, "시작.md", text).unwrap_err();
        assert!(
            matches!(&error, Error::Stuck(path) if path == "시작.md"),
            "{text}"
        );
        assert!(!error.to_string().contains("시작"));
    }
    let single = "---\n관련: '[[첫 모임]]'\n---\n";
    let changed = change("회의/첫 모임.md", "회의/a\"b.md", "시작.md", single);
    assert_eq!(changed.unwrap(), "---\n관련: '[[a\"b]]'\n---\n");
}

#[test]
fn a_note_full_of_links_is_changed_in_time() {
    let full = |one: &str, bytes: usize| one.repeat(bytes / one.len());
    let (names, addresses) = ("[[첫 모임]] ", "[글](회의/첫%20모임.md) ");
    let texts = [
        full(names, 1 << 20),
        full(addresses, 1 << 20),
        format!("---\n관련: {}\n---\n", full(names, 1 << 20)),
    ];
    for text in texts {
        let clock = Instant::now();
        let after = change("회의/첫 모임.md", "회의/새.md", "시작.md", &text).unwrap();
        let took = clock.elapsed();
        assert!(!after.contains("첫") && after.contains("새"));
        assert!(took < Duration::from_secs(2), "{took:?}");
    }
    let longer = format!("회의/{}.md", "긴".repeat(60));
    let stuck = change("회의/첫 모임.md", &longer, "시작.md", &full(names, 4 << 20));
    assert!(matches!(stuck, Err(Error::Stuck(path)) if path == "시작.md"));
}
