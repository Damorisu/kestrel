#![allow(clippy::unwrap_used)]

use kestrel_md::{Part, Span, address, parse};

fn written(source: &str) -> Vec<(&str, String)> {
    let document = parse(source).unwrap();
    let raw = |at: &std::ops::Range<usize>| source.get(at.clone()).unwrap();
    let addresses = document.addresses.iter();
    addresses.map(|at| (raw(at), address(raw(at)))).collect()
}

#[test]
fn every_written_address_is_found_where_it_stands() {
    let cases: [(&str, &[(&str, &str)]); 13] = [
        ("[가](나.md)", &[("나.md", "나.md")]),
        ("[가](<나 다.md> '제목')", &[("<나 다.md>", "나 다.md")]),
        ("[가]( \t나.md )", &[("나.md", "나.md")]),
        ("[가]()", &[]),
        ("[가](<>)", &[("<>", "")]),
        ("[가](a\\_b&amp;c.md)", &[("a\\_b&amp;c.md", "a_b&c.md")]),
        (
            "![그림](a.png) [![속](b.png)](c.md)",
            &[("a.png", "a.png"), ("b.png", "b.png"), ("c.md", "c.md")],
        ),
        ("[바깥 [안](a.md)](b.md)", &[("a.md", "a.md")]),
        ("> [가](\n> 나.md)", &[("나.md", "나.md")]),
        (
            "| 가 | 나 |\n|---|---|\n| [다](라\\|마.md) | [바](사.md) |",
            &[("라\\|마.md", "라|마.md"), ("사.md", "사.md")],
        ),
        (
            "[가][나] [나]\n\n[나]: 다.md '제목'\n[나]: 라.md\n> [마]: <바 사.md>",
            &[("다.md", "다.md"), ("<바 사.md>", "바 사.md")],
        ),
        ("`[가](나.md)` <https://a.b> https://a.b/c [[라]]", &[]),
        ("%%[가](나.md)%% [다] (라.md)\n\n    [마](바.md)", &[]),
    ];
    for (source, expected) in cases {
        let found = written(source);
        let found: Vec<_> = found.iter().map(|(raw, to)| (*raw, to.as_str())).collect();
        assert_eq!(found, expected, "{source}");
    }
}

#[test]
fn a_changed_address_changes_only_its_own_link() {
    let source = "# 제목\n\n- [가](a.md) 글\n  > ![나](b.png \"말\")\n\n| [다](c.md) | [라] |\n|---|---|\n\n[라]: d.md\n";
    let targets = |source: &str| {
        let mut targets = Vec::new();
        parse(source).unwrap().visit(&mut |part| {
            if let Part::Inline(inline) = part
                && let Span::Link { target, .. } | Span::Image { target, .. } = &inline.span
            {
                targets.push(target.clone());
            }
        });
        targets
    };
    assert_eq!(targets(source), ["a.md", "b.png", "c.md", "d.md"]);
    let addresses = parse(source).unwrap().addresses;
    for (index, at) in addresses.iter().enumerate() {
        let mut changed = source.to_owned();
        changed.replace_range(at.clone(), "../새/글.md");
        let mut expected = targets(source);
        expected[index] = "../새/글.md".to_owned();
        assert_eq!(targets(&changed), expected);
    }
}
