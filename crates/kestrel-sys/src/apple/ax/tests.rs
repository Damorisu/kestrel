use super::*;

fn range(location: usize, length: usize) -> Range16 {
    Range16 { location, length }
}

#[test]
fn text_is_counted_the_way_macos_counts_it() {
    let text = "가나\n🦅b\n";
    assert_eq!(units(text), 7);
    for (at, line) in [
        (0, Some(0)),
        (2, Some(0)),
        (3, Some(1)),
        (4, None),
        (5, Some(1)),
        (7, Some(2)),
        (8, None),
    ] {
        assert_eq!(line_of(text, at), line, "{at}");
    }
    for (line, expected) in [
        (0, Some(range(0, 3))),
        (1, Some(range(3, 4))),
        (2, Some(range(7, 0))),
        (3, None),
        (usize::MAX, None),
    ] {
        assert_eq!(range_of(text, line), expected, "{line}");
    }
    assert_eq!(range_of("", 0), Some(range(0, 0)));
    assert_eq!(range_of("끝", 0), Some(range(0, 1)));
    assert_eq!(range_of("끝", 1), None);
}

#[test]
fn a_range_that_does_not_fit_gives_nothing() {
    let text = "가🦅b";
    for (at, length, expected) in [
        (0, 4, Some("가🦅b")),
        (1, 2, Some("🦅")),
        (4, 0, Some("")),
        (1, 1, None),
        (2, 1, None),
        (0, 5, None),
        (5, 0, None),
        (NS_NOT_FOUND, 0, None),
        (1, usize::MAX, None),
    ] {
        assert_eq!(cut(text, range(at, length)), expected, "{at} {length}");
    }
}
