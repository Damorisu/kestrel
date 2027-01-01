use super::*;
use kestrel_ui::{Builder, Command, Fixed, Mode, Rect, Theme};
use std::fmt::Write;
const LIGHT: Theme = Theme::new(Mode::Light);
fn picture(s: &str) -> Picture {
    read(s).unwrap().lay_out(780., &Fixed).unwrap()
}
fn rejects(s: &str, line: usize) {
    let e = read(s).unwrap_err();
    assert_eq!(e.line, Some(line), "{s}");
    assert!(matches!(e.why, Why::Syntax | Why::Unsupported))
}
#[test]
fn a_name_for_a_link_needs_the_link() {
    for (text, line) in [
        ("graph\nA e1@", 2),
        ("graph\nA --> B\nA e1@ ", 3),
        ("graph\ne1@", 2),
    ] {
        rejects(text, line);
    }
    for text in ["graph\nA e1@--> B", "graph\nA-->B\ne1@{ animate: true }"] {
        assert!(read(text).is_ok(), "{text}");
    }
}

#[test]
fn nothing_written_is_left_out_without_a_word() {
    for (text, line) in [
        ("graph\nA -- 거절 -->|승인| B", 2),
        ("graph\nA-->B\ne1@{ animate: true } C", 3),
        ("graph\nA e1@--> B\ne1@{ animate: true } --> C", 3),
        ("graph\nA\naccDescr {\nB-->C", 3),
        ("graph\nA\naccDescr {\n설명 } B-->C", 4),
        ("graph\nA\naccDescr { 설명 } B-->C", 3),
        ("graph\nA\n%%{init: {\nB-->C", 3),
        ("sequenceDiagram\nparticipant A as Alice @{broken", 2),
        ("sequenceDiagram\nparticipant A @{broken", 2),
        ("sequenceDiagram\nNote left of A,A: 확인", 2),
        ("sequenceDiagram\nNote right of A,B: 확인", 2),
    ] {
        rejects(text, line);
    }
    let shown = |text: &str| {
        let scene = picture(text).scene;
        let lines = scene.cards.into_iter().flat_map(|card| card.lines);
        let lines: Vec<_> = lines.map(|line| line.0).collect();
        lines.join("|")
    };
    let node = shown("graph;Z;e1@{shape: rect, label: \"결제\"} --> B");
    assert_eq!(node, "Z|결제|B");
    assert_eq!(
        shown("graph;A\naccDescr { a; b }\naccDescr: 값 {\nB"),
        "A|B"
    );
    assert_eq!(shown("graph;accDescr{설명};A;accDescr {둘째};B"), "A|B");
    for text in [
        "graph;accDescr{첫줄\n둘째}\nA;B",
        "graph\nA;accDescr{첫줄; C\n둘째; D};B",
        "graph\naccDescr{하나; 둘};A;accDescr {셋} ;B",
        "graph\nA\naccDescr {\n하나;\n}; B",
        "graph;A;accDescr{\"};B",
        "graph;A;accDescr{하나;둘};accDescr{[};B",
    ] {
        assert_eq!(shown(text), "A|B", "{text}");
    }
    rejects("graph;A;accDescr{설명 B", 1);
    rejects("graph;A;accDescr{설명} B", 1);
    for (text, parts) in [
        ("결제 취소 (승인)", "root|결제 취소 (승인)"),
        ("결제 취소(승인)", "root|결제 취소(승인)"),
        ("취소(승인)", "root|승인"),
        ("a b)구름(", "root|a b)구름("),
    ] {
        assert_eq!(shown(&format!("mindmap\n root\n  {text}")), parts);
    }
    for (text, label) in [
        ("graph;subgraph G;A;end;A-->|거절|G", "거절"),
        ("graph;subgraph G;A;end;G-->|거절|A", "거절"),
        (
            "graph LR;subgraph G;subgraph H;A;end;end;A-->|거절|G",
            "거절",
        ),
        ("graph;subgraph G;A-->|안|G;end;A-->|밖|B", "안|밖"),
    ] {
        let all = shown(text);
        for label in label.split('|') {
            assert_eq!(
                all.split('|').filter(|one| *one == label).count(),
                1,
                "{all}"
            );
        }
    }
}

#[test]
fn a_period_band_is_not_counted_and_a_tangle_has_no_line() {
    let count = |text: &str| read(text).unwrap().count();
    assert_eq!(count("timeline\nsection S\n2026 : 행사"), 2);
    assert_eq!(count("timeline\n2026 : 행사"), 2);
    assert_eq!(count("graph;subgraph G;A-->B;end"), 4);
    let mut text = String::from("graph\n");
    for step in 0..400 {
        let _ = writeln!(text, "n{step}-->n{}", step + 1);
    }
    for step in 0..500 {
        let _ = writeln!(text, "n{}-->n{}", step % 9, 400 - step % 11);
    }
    let trouble = read(&text).unwrap().lay_out(780., &Fixed).unwrap_err();
    assert_eq!((trouble.line, trouble.why), (None, Why::Tangled));
    assert_eq!(trouble.to_string(), "그림이 너무 복잡합니다");
}

#[test]
fn header_comments_entities_and_inert_decorations() {
    let s = "\u{feff}\n%% skip\n---\ntitle: \"제목\"\n  title: secret\n---\n%%{init:\nsecret}%%\nflowchart; A[\"a;b\"] ::: auto; B[#35;#x1F600;#quot;#amp;#lt;#gt;#semi;#colon;#num;#lpar;#rpar;&amp;&what;];A e1@-->B\ne1@{ color: secret }\naccDescr {\nsecret\n}\naccTitle: secret\nstyle A secret\nclassDef secret\nclass A secret\nlinkStyle 1 secret\nclick A \"https://secret\"\nC[\"`**a** *b* __c__ _d_`\"]\nD[a<BR>b<br/>c<br />d\\ne\u{202e}\u{1}]";
    let d = read(s).unwrap();
    assert_eq!(d.title(), Some("제목"));
    assert_eq!(d.kind(), Kind::Flowchart);
    assert_eq!(d.nodes[0].text, "a;b");
    assert_eq!(d.nodes[1].text, "#😀\"&<>;:#()&&what;");
    assert_eq!(d.nodes[2].text, "a b c d");
    assert_eq!(d.nodes[3].text, "a\nb\nc\nd\ne<U+202E><U+0001>");
    assert!(!format!("{d:?}").contains("secret"));
    assert!(!picture(s).svg(LIGHT).contains("secret"));
    assert_eq!(
        read("\n%%test\npie").unwrap_err().to_string(),
        "3번째 줄: 지원하지 않는 문장입니다"
    );
    assert_eq!(read("%%").unwrap_err().why, Why::Empty)
}
#[test]
fn shapes_and_mermaid_pitfalls() {
    use Shape::*;
    for (raw, alias, k) in [
        ("[x]", "rectangle", Box),
        ("(x)", "rounded", Round),
        ("([x])", "stadium", Pill),
        ("[[x]]", "subroutine", Double),
        ("[(x)]", "db", Cylinder),
        ("((x))", "circle", Circle),
        ("(((x)))", "double-circle", Ring),
        (">x]", "odd", Flag),
        ("{x}", "decision", Diamond),
        ("{{x}}", "hex", Hex),
        ("[/x/]", "lean-r", LeanR),
        ("[\\x\\]", "lean-l", LeanL),
        ("[/x\\]", "trap-b", TrapB),
        ("[\\x/]", "trap-t", TrapT),
    ] {
        let s = format!("graph\n가_1.a/b-c {raw} --> B @{{shape: {alias}, label: \"x\"}}");
        let d = read(&s).unwrap();
        assert!(d.nodes.iter().all(|n| n.shape == k && n.text == "x"));
        assert!(picture(&s).svg(LIGHT).contains(">x<"))
    }
    let d=read("graph;A[재고 (주)] :::foo;B(Low | High);subgraph 🔴 Breaks; C @{shape: other};end;A---oB;B---xC;End[\"end\"]").unwrap();
    assert_eq!(d.nodes[2].text, "🔴 Breaks");
    assert_eq!(d.nodes[3].shape, Box);
    assert_eq!(d.edges[0].stroke.end, Tip::Dot);
    assert_eq!(d.edges[1].stroke.end, Tip::Cross);
    assert_eq!(d.nodes.len(), 5);
    for bad in [
        "A[재고 (주]",
        "A[)]",
        "A --> end",
        "end",
        "A[",
        "A -->",
        "A + B",
        "subgraph foo",
    ] {
        rejects(&format!("graph\n{bad}"), 2)
    }
    rejects("graph ZZ", 1)
}
#[test]
fn links_directions_and_chains() {
    for dir in ["TB", "TD", "BT", "LR", "RL", "<", ">", "^", "v"] {
        let p = picture(&format!("graph {dir}; A-->B"));
        let [a, b] = p.scene.cards.as_slice() else {
            panic!()
        };
        match dir {
            "LR" | ">" => assert!(a.x < b.x),
            "RL" | "<" => assert!(a.x > b.x),
            "BT" | "^" => assert!(a.y > b.y),
            _ => assert!(a.y < b.y),
        }
    }
    for l in [
        "---",
        "-->",
        "-.-",
        "-.->",
        "===",
        "==>",
        "~~~",
        "--o",
        "--x",
        "<-->",
        "o--o",
        "x--x",
        "-->|글|",
        "-- 글 -->",
        "-. 글 .->",
        "== 글 ==>",
    ] {
        let s = format!("graph; A {l} B");
        let d = read(&s).unwrap();
        assert_eq!(d.edges[0].text, if l.contains('글') { "글" } else { "" });
        assert_eq!(picture(&s).scene.paths.is_empty(), l == "~~~")
    }
    let d = read("graph; A & B --> C & D --> E; E --> E; A((끝));A------------------->E").unwrap();
    assert_eq!(d.nodes.len(), 5);
    assert_eq!(d.edges.len(), 8);
    assert_eq!(d.nodes[0].shape, Shape::Circle);
    assert_eq!(d.edges[7].span, 10);
    d.lay_out(10., &Fixed).unwrap();
}
#[test]
fn groups_and_cycles() {
    let p = picture("graph;subgraph G [안];direction LR;A-->B;end;G-->C;C-->G");
    assert_eq!(p.scene.cards[2].y, p.scene.cards[3].y);
    let p = picture("graph;subgraph;direction LR;A-->B;end;B-->C;C-->A");
    assert!(p.scene.cards[1].y < p.scene.cards[2].y);
    assert_eq!(p.scene.paths.len(), 5);
    let d = read("graph;A;subgraph g;A-->B;end").unwrap();
    assert_eq!(d.nodes[0].parent, ROOT);
    assert_eq!(d.nodes[2].parent, 1)
}
#[test]
fn participants_messages_frames_and_notes() {
    let mut s = String::from(
        "sequenceDiagram; title: 이름; actor A as 사람; participant B @{type: secret, alias: \"서버\"}; autonumber 3 2;activate A;",
    );
    for arrow in [
        "->", "-->", "->>", "-->>", "<<->>", "<<-->>", "-x", "--x", "-)", "--)",
    ] {
        write!(s, "A{arrow}B: 12:30;").unwrap()
    }
    s.push_str("autonumber off;B->>+C: hello;C-->>-C: self;deactivate A;NOTE LEFT OF A: x;note right of B: y; Note over A,C: z;rect secret;loop test;alt a;else b;end;end;par x;and y;end;critical x;option y;end;opt x;break y;end;end;end");
    let d = read(&s).unwrap();
    assert_eq!(d.kind(), Kind::Sequence);
    assert_eq!(d.title(), Some("이름"));
    assert_eq!(d.nodes[0].shape, Shape::Round);
    assert_eq!(d.nodes[1].text, "서버");
    assert_eq!(d.nodes[2].text, "C");
    assert_eq!(d.edges[1].text, "5. 12:30");
    assert_eq!(d.edges[10].text, "hello");
    assert_eq!(d.edges.len(), 15);
    let p = picture(&s);
    assert_eq!(
        p.scene
            .cards
            .iter()
            .filter(|c| c.shape == Shape::Group)
            .count(),
        6
    );
    assert!(!p.svg(LIGHT).contains("secret"));
    for bad in [
        "box x",
        "create participant A",
        "destroy A",
        "A-/>B: x",
        "A->>end: msg",
        "else x",
        "loop",
        "participant",
        "autonumber nope",
        "Note xx: x",
    ] {
        rejects(&format!("sequenceDiagram\n{bad}"), 2)
    }
    assert_eq!(
        read("sequenceDiagram;title foo;A->B:x").unwrap().title(),
        Some("foo")
    )
}
#[test]
fn mind_indent_and_sides() {
    let s = "mindmap\nroot((r))\n\ta[x]\n  b(y)\n ::icon(fa)\n :::bar\n c{{z}}\n d))w((\n e)v(";
    let d = read(s).unwrap();
    assert_eq!(d.nodes.len(), 6);
    assert_eq!(d.nodes[2].parent, 1);
    assert_eq!(d.nodes[3].parent, 0);
    let p = picture(s);
    assert!(p.scene.cards[1].x > p.scene.cards[0].x);
    assert!(p.scene.cards[5].x < p.scene.cards[0].x);
    let p = picture("mindmap\nr\n a\n b");
    assert!(p.scene.cards[2].x > p.scene.cards[0].x);
    rejects("mindmap\nr\ns", 3);
    rejects("mindmap\na))b(", 2)
}
#[test]
fn timeline_width_sections_and_colons() {
    let d = read("timeline LR\ntitle 한 해\nsection 봄\n12:30 : a : b\n: c\n13:00 : d").unwrap();
    assert_eq!(d.title(), Some("한 해"));
    assert_eq!(d.nodes[1].text, "12:30");
    assert_eq!(d.nodes[4].parent, 1);
    let wide = d.lay_out(800., &Fixed).unwrap();
    let narrow = d.lay_out(80., &Fixed).unwrap();
    assert!(
        wide.scene.paths[0].0[0].1 == wide.scene.paths[0].0[1].1
            && narrow.scene.paths[0].0[0].0 == narrow.scene.paths[0].0[1].0
    );
    assert!(wide.scene.cards.iter().any(|c| c.shape == Shape::Band));
    assert_eq!(
        narrow,
        picture("timeline TD\ntitle 한 해\nsection 봄\n12:30 : a : b\n: c\n13:00 : d")
    );
    rejects("timeline\n: first", 2);
    rejects("timeline BT", 1)
}
#[test]
fn svg_escaping_and_scaled_text() {
    let s = format!(
        "graph;A[\"<script>&amp;#quot;'\"]-.->B{{{}}};B==>C",
        "가\u{301}".repeat(60)
    );
    let p = picture(&s);
    let svg = p.svg(LIGHT);
    for part in [
        "&lt;script&gt;&amp;&quot;&apos;",
        "stroke-dasharray=\"6 4\"",
        "stroke-width=\"2.50\"",
        "<polygon",
        "version=\"1.1\"",
    ] {
        assert!(svg.contains(part), "{svg}")
    }
    assert!(!svg.contains("<script>"));
    let controls = picture("graph;A[a\t#1;b]");
    assert_eq!(controls.scene.cards[0].lines[0].0, "a <U+0001>b");
    assert!(controls.svg(LIGHT).contains("a &lt;U+0001&gt;b"));
    let odd = picture("graph;A[#65534;#65535;]").svg(LIGHT);
    assert!(odd.contains("&lt;U+FFFE&gt;&lt;U+FFFF&gt;"), "{odd}");
    assert_eq!(svg.matches("가\u{301}").count(), 60);
    for scale in [0.5, 2.] {
        let mut b = Builder::new(p.size()).unwrap();
        p.draw(
            Rect::new(12., 8., p.size().w() * scale, p.size().h()).unwrap(),
            p.size().rect(),
            LIGHT,
            &Fixed,
            &mut b,
        )
        .unwrap();
        let list = b.finish().unwrap();
        assert!(
            list.commands()
                .iter()
                .any(|c| matches!(c,Command::Text{font,..} if font.pt()==14.*scale.min(1.)))
        )
    }
}
#[test]
fn limits_at_and_beyond() {
    let mut bytes = String::from("graph;A\n%%");
    bytes.push_str(&"a".repeat(MAX_BYTES - bytes.len()));
    assert!(read(&bytes).is_ok());
    bytes.push('a');
    assert_eq!(read(&bytes).unwrap_err().why, Why::TooLong);
    for (prefix, part, suffix, n, why) in [
        ("graph;", "subgraph;", "end;", 8, Why::TooDeep),
        (
            "sequenceDiagram;participant A;",
            "loop;",
            "end;",
            8,
            Why::TooDeep,
        ),
        ("graph;", "A-->A;", "", 1000, Why::TooMany),
        (
            "sequenceDiagram;",
            "Note over A: x;",
            "",
            1000,
            Why::TooMany,
        ),
        ("timeline\nnow\n", ": x\n", "", 499, Why::TooMany),
    ] {
        let s = |k| format!("{prefix}{}{}", part.repeat(k), suffix.repeat(k));
        assert!(read(&s(n)).is_ok());
        assert_eq!(read(&s(n + 1)).unwrap_err().why, why)
    }
    let mut s = String::from("mindmap\n");
    for i in 0..32 {
        writeln!(s, "{}a", " ".repeat(i)).unwrap()
    }
    assert!(read(&s).is_ok());
    s.push_str(&format!("{}a", " ".repeat(32)));
    assert_eq!(read(&s).unwrap_err().why, Why::TooDeep);
    let mut s = String::from("graph\n");
    for i in 0..499 {
        writeln!(s, "N{i}-->N{}", i + 1).unwrap()
    }
    assert_eq!(read(&s).unwrap().nodes.len(), 500);
    assert_eq!(read(&format!("{s}X")).unwrap_err().why, Why::TooMany);
    s.push_str(&"N0-->N499;".repeat(101));
    assert_eq!(
        read(&s).unwrap().lay_out(500., &Fixed).unwrap_err().why,
        Why::Tangled
    )
}

#[test]
fn seeded_layout_properties() {
    let mut rng = kestrel_base::rng::Rng::from_seed(5261);
    for _ in 0..200 {
        let dir = rng.pick(&["TB", "BT", "LR", "RL"]).unwrap();
        let mut s = format!("graph {dir};subgraph G [inside];");
        let n = 6 + rng.below(12);
        for i in 0..n {
            if i == n / 2 {
                s.push_str("end;")
            }
            let (l, r) = rng
                .pick(&[
                    ("[", "]"),
                    ("(", ")"),
                    ("((", "))"),
                    ("{", "}"),
                    ("{{", "}}"),
                    ("[/", "/]"),
                    ("([", "])"),
                ])
                .unwrap();
            write!(s, "N{i}{l}N{i}{r};").unwrap()
        }
        for j in 1..n {
            let a = rng.below(j);
            write!(s, "N{a}-->|L{j}|N{j};").unwrap()
        }
        for _ in 0..5 {
            let a = rng.below(n);
            let b = rng.below(n);
            if a != b {
                write!(s, "N{a}-->N{b};").unwrap()
            }
        }
        let p = picture(&s);
        assert_eq!(p, picture(&s));
        let cards = &p.scene.cards;
        let group = cards.iter().find(|c| c.shape == Shape::Group).unwrap();
        let inside = |(x, y): (f64, f64)| x >= 0. && y >= 0. && x <= p.size.w() && y <= p.size.h();
        for (i, c) in cards.iter().enumerate() {
            assert!(
                inside((c.x - c.w / 2., c.y - c.h / 2.))
                    && inside((c.x + c.w / 2., c.y + c.h / 2.))
            );
            if c.shape == Shape::Group {
                continue;
            }
            for b in &cards[..i] {
                if b.shape != Shape::Group {
                    assert!(
                        (b.x - c.x).abs() >= (c.w + b.w) / 2. - 0.001
                            || (b.y - c.y).abs() >= (c.h + b.h) / 2. - 0.001,
                        "{s} {b:?} {c:?}"
                    )
                }
            }
            let name = &c.lines[0].0;
            if let Some(id) = name.strip_prefix('N') {
                let belongs = id.parse::<u64>().unwrap() < n / 2;
                assert_eq!(
                    (group.x - c.x).abs() + c.w / 2. <= group.w / 2.
                        && (group.y - c.y).abs() + c.h / 2. <= group.h / 2.,
                    belongs
                );
                if !belongs {
                    assert!(
                        (group.x - c.x).abs() >= (group.w + c.w) / 2.
                            || (group.y - c.y).abs() >= (group.h + c.h) / 2.
                    )
                }
            }
            let corner = (c.x + name.chars().count() as f64 * 4., c.y + 8.);
            let limit = paint::boundary(c, corner);
            assert!(limit.0 >= corner.0 && limit.1 >= corner.1);
        }
        for (path, _) in &p.scene.paths {
            assert!(path.iter().copied().all(inside));
            for &end in [path.first().unwrap(), path.last().unwrap()] {
                assert!(
                    cards.iter().filter(|c| c.shape != Shape::Plain).any(|c| {
                        let q = paint::boundary(c, end);
                        (q.0 - end.0).hypot(q.1 - end.1) < 0.001
                    }),
                    "{s} {end:?}"
                )
            }
        }
    }
}
#[test]
fn fixed_layout_snapshots() {
    let mut out = String::new();
    for s in [
        "graph;A-->B",
        "graph RL;A{a}-->|yes|B;B-->A",
        "graph;subgraph g;A-->B;end;B-->C",
        "sequenceDiagram;A->>B: hello",
        "sequenceDiagram;actor A;A-->>A: loop",
        "sequenceDiagram;alt x;Note over A,B: note;end",
        "mindmap\nr\n a",
        "mindmap\nr\n a\n b\n c",
        "mindmap\nr((root))\n a\n  b{{c}}",
        "timeline\nnow : start",
        "timeline TD\nthen : a : b\nnow : c",
        "timeline LR\nsection year\njan : a\nfeb : b",
    ] {
        let p = picture(s);
        writeln!(out, "{s:?} {:.2} {:.2}", p.size.w(), p.size.h()).unwrap();
        for c in &p.scene.cards {
            writeln!(
                out,
                "{:?} {:.2} {:.2} {:.2} {:.2} {:?}",
                c.shape,
                c.x,
                c.y,
                c.w,
                c.h,
                c.lines.iter().map(|v| &v.0).collect::<Vec<_>>()
            )
            .unwrap()
        }
        for (path, _) in &p.scene.paths {
            for (x, y) in path {
                write!(out, " {x:.2},{y:.2}").unwrap()
            }
            out.push('\n')
        }
    }
    assert_eq!(out, include_str!("../tests/fixed.txt"));
}
#[test]
fn spacing_wrap_and_bounded_expansion() {
    let p = picture("graph; a --> d; b --> c; a; b");
    let [a, d, b, c] = p.scene.cards.as_slice() else {
        panic!()
    };
    assert!(a.x < b.x && d.x < c.x);
    assert!(b.x - a.x >= (a.w + b.w) / 2. + 28.);
    assert!(d.y - a.y >= (a.h + d.h) / 2. + 36.);
    assert_eq!(a.x, d.x);
    let p = picture("graph; a[12345678901234567890 hello-world]");
    assert_eq!(p.scene.cards[0].lines[0].0, "12345678901234567890");
    assert_eq!(p.scene.cards[0].lines[1].0, "hello-world");
    let set = (0..32)
        .map(|i| format!("n{i}"))
        .collect::<Vec<_>>()
        .join(" & ");
    let expanded = |n| format!("graph;{set} -->|{}| Z", "a".repeat(n));
    assert_eq!(read(&expanded(16320)).unwrap().edges.len(), 32);
    assert_eq!(read(&expanded(16321)).unwrap_err().why, Why::Tangled);
    let times = format!("timeline\nsection S\nnow\n{}", ": item\n".repeat(499));
    assert!(read(&times).is_ok());
    assert_eq!(
        read(&format!("{times}: one")).unwrap_err().why,
        Why::TooMany
    );
    let mut graph = String::from("graph;");
    for i in 0..201 {
        write!(graph, "n{i}-->n{};", i + 1).unwrap()
    }
    graph.push_str(&"n0-->n201;".repeat(250));
    assert!(read(&graph).unwrap().lay_out(0., &Fixed).is_ok());
    graph.push_str("n0-->n2");
    assert_eq!(
        read(&graph).unwrap().lay_out(0., &Fixed).unwrap_err().why,
        Why::Tangled
    );
}
#[test]
fn a_repeated_label_cannot_outgrow_its_source() {
    let names = |mark: &str, n: usize| {
        let names = (0..n).map(|i| format!("{mark}{i}"));
        names.collect::<Vec<_>>().join("&")
    };
    let made = |rows: usize| {
        let (a, b) = (names("A", 31), names("B", 32));
        format!("graph;{a}-->|{}x|{b}", "\\n".repeat(rows))
    };
    assert_eq!(read(&made(528)).unwrap_err().why, Why::Tangled);
    let small = read(&made(6)).unwrap();
    assert_eq!(small.count(), 63 + 992);
    let picture = small.lay_out(720., &Fixed).unwrap();
    let lines: usize = picture
        .scene
        .cards
        .iter()
        .map(|card| card.lines.len())
        .sum();
    assert!(lines <= MAX_BYTES * 8 / 64);
}

#[test]
fn an_arrow_reaches_the_group_that_holds_its_other_end() {
    for (source, tips) in [
        ("graph;subgraph G;A;end;A-->G", (Tip::None, Tip::Arrow)),
        ("graph;subgraph G;A;end;G-->A", (Tip::None, Tip::Arrow)),
        (
            "graph;subgraph G;subgraph H;A;end;end;A<-->G",
            (Tip::Arrow, Tip::Arrow),
        ),
    ] {
        let picture = picture(source);
        let paths = &picture.scene.paths;
        let has = |is: &dyn Fn(&Stroke) -> Tip, tip| paths.iter().any(|(_, s)| is(s) == tip);
        assert!(has(&|s| s.end, tips.1), "{source} {paths:?}");
        assert_eq!(
            has(&|s| s.start, Tip::Arrow),
            tips.0 == Tip::Arrow,
            "{source}"
        );
        assert!(
            paths.iter().all(|(path, _)| path.len() < 5),
            "{source} {paths:?}"
        );
    }
}

#[test]
fn sentences_end_after_names_joined_with_an_ampersand() {
    let count = |s: &str| read(s).unwrap().count();
    assert_eq!(count("graph;A-->B&C;D-->E"), 5 + 3);
    assert_eq!(count("graph;A-->B&35;D-->E"), 5 + 3);
    assert_eq!(count("graph;A[&amp;x]-->B[#35;];C"), 3 + 1);
    assert_eq!(count("graph;A[x&y;z]-->|x&y;z|B&C;D"), 4 + 2);
    assert_eq!(count("sequenceDiagram;A->>B: x &y; z;B->>A: x"), 2 + 2);
}

#[test]
fn a_directive_ends_where_it_closes() {
    let count = |s: &str| read(s).unwrap().count();
    assert_eq!(count("%%{init: {}\n}%%\ngraph;A"), 1);
    assert_eq!(count("%%{init: {'theme': 'x'}}\ngraph;A"), 1);
    assert_eq!(count("%%{init: {}}%%\ngraph;A"), 1);
}

#[test]
fn letters_too_small_to_read_are_left_out() {
    let rows = "x\\n".repeat(100);
    let names = (0..300).map(|n| format!("B{n}")).collect::<Vec<_>>();
    let picture = picture(&format!("graph;A[{rows}];{}", names.join(";")));
    for (width, shows) in [(720., false), (picture.size().w(), true)] {
        let scale = width / picture.size().w();
        let area = Rect::new(0., 200., width, picture.size().h() * scale).unwrap();
        let view = Rect::new(0., 0., width, 1e6).unwrap();
        let mut out = Builder::new(view.size()).unwrap();
        picture.draw(area, view, LIGHT, &Fixed, &mut out).unwrap();
        let list = out.finish().unwrap();
        let texts = list.commands().iter().filter_map(|command| match command {
            Command::Text { origin, .. } => Some(origin.y()),
            _ => None,
        });
        let texts = texts.collect::<Vec<_>>();
        assert_eq!(!texts.is_empty(), shows);
        assert!(texts.iter().all(|y| (area.y()..area.bottom()).contains(y)));
    }
}

#[test]
fn numbered_messages_and_equal_extra_space() {
    let s = "sequenceDiagram;participant A;participant B;participant C;autonumber;A->>C: abcdefghijklmnopqrstuvwxyz;autonumber off;B->>C: ok";
    let d = read(s).unwrap();
    assert_eq!(d.edges[0].text, "1. abcdefghijklmnopqrstuvwxyz");
    assert_eq!(d.edges[1].text, "ok");
    let p = picture(s);
    let [_, _, a, b, c] = p.scene.cards.as_slice() else {
        panic!()
    };
    assert_eq!(b.x - a.x, c.x - b.x);
    assert!(c.x - a.x > 136.);
    let s = "sequenceDiagram;participant X as first;actor B @{\"alias\":\"second\"};title: hello;loop test;activate X;X-->>B: hello;deactivate X;end";
    let p = picture(s);
    let frame = p
        .scene
        .cards
        .iter()
        .find(|c| c.shape == Shape::Group)
        .unwrap();
    let text = p
        .scene
        .cards
        .iter()
        .find(|c| c.lines.first().is_some_and(|v| v.0 == "loop test"))
        .unwrap();
    assert_eq!(text.x - text.w / 2., frame.x - frame.w / 2. + 12.);
    assert_eq!(text.y - text.h / 2., frame.y - frame.h / 2. + 12.);
    assert!(p.scene.cards.iter().any(|c| c.w == 8. && c.h > 2.));
    assert_eq!(p.scene.paths.iter().filter(|(_, s)| s.dash).count(), 3);
}
#[test]
fn draw_card_origin_line_pattern_and_palette() {
    let p = picture("graph;A-.->B");
    let theme = Theme::new(Mode::Dark);
    let mut builder = Builder::new(p.size()).unwrap();
    p.draw(
        Rect::new(10., 20., p.size().w(), p.size().h()).unwrap(),
        p.size().rect(),
        theme,
        &Fixed,
        &mut builder,
    )
    .unwrap();
    let list = builder.finish().unwrap();
    let mut starts = vec![];
    for cmd in list.commands() {
        match cmd {
            Command::Line {
                from,
                to,
                width,
                color,
            } => {
                assert_eq!(*width, 1.25);
                assert_eq!(*color, theme.color(kestrel_ui::Role::Muted));
                assert_eq!(to.y() - from.y(), 6.);
                starts.push(from.y())
            }
            Command::Text {
                origin,
                text,
                color,
                ..
            } if text == "A" => {
                assert_eq!(origin.x(), 38.);
                assert_eq!(origin.y(), 56.);
                assert_eq!(*color, theme.color(kestrel_ui::Role::Text))
            }
            _ => (),
        }
    }
    assert_eq!(starts, [68., 78., 88., 98.]);
    let mut builder = Builder::new(p.size()).unwrap();
    p.draw(
        Rect::new(0., 0., 1., 2.).unwrap(),
        p.size().rect(),
        theme,
        &Fixed,
        &mut builder,
    )
    .unwrap();
    let list = builder.finish().unwrap();
    let is_text = |command: &Command| matches!(command, Command::Text { .. });
    assert!(!list.commands().is_empty() && !list.commands().iter().any(is_text));
}
#[test]
fn nested_ports_and_loop_labels() {
    for dir in ["RL", "TB", "LR", "BT"] {
        let p = picture(&format!(
            "graph {dir};D-->G;subgraph G;subgraph H;A-->B;A-->|self|A;end;end;B-->C"
        ));
        let inside = p
            .scene
            .cards
            .iter()
            .find(|c| c.lines.first().is_some_and(|l| l.0 == "self"))
            .unwrap();
        for frame in p.scene.cards.iter().filter(|c| c.shape == Shape::Group) {
            assert!((inside.x - frame.x).abs() + inside.w / 2. <= frame.w / 2.);
            assert!((inside.y - frame.y).abs() + inside.h / 2. <= frame.h / 2.)
        }
        assert_eq!(
            p.scene
                .paths
                .iter()
                .filter(|(_, s)| s.end == Tip::Arrow)
                .count(),
            4
        );
    }
}

#[test]
fn flow_only_directives() {
    for word in ["style", "class", "classDef", "linkStyle", "click"] {
        for source in [
            format!("mindmap\n root\n  {word} child"),
            format!("timeline\n{word} day : event"),
            format!("sequenceDiagram\n{word} ->> B: hi"),
        ] {
            let svg = picture(&source).svg(LIGHT);
            assert!(svg.contains(word), "{source}");
            assert!(svg.contains(r#"font-family="system-ui, sans-serif""#));
        }
    }
}
#[test]
fn forward_group_members() {
    let d = read("graph;c1-->a2;subgraph one;a1-->a2;end").unwrap();
    assert_eq!(d.nodes[1].parent, 2);
    let d =
        read("graph;one-->two;subgraph outer;subgraph one;A;end;end;subgraph two;B;end").unwrap();
    assert_eq!(d.nodes[0].parent, 2);
    d.lay_out(720., &Fixed).unwrap();
    rejects(
        "graph\nsubgraph a\nX\nend\nsubgraph b\nsubgraph X\nY\nend\nend",
        6,
    );
}
#[test]
fn visible_slices() {
    let draw = |p: &Picture, view| {
        let mut b = Builder::new(p.size()).unwrap();
        p.draw(p.size().rect(), view, LIGHT, &Fixed, &mut b)
            .unwrap();
        b.finish().unwrap().commands().to_vec()
    };
    let p = picture("sequenceDiagram\nA-->>B: hello\nB->>A: next");
    let all = draw(&p, p.size().rect());
    let mut parts = vec![];
    for y in (0..p.size().h().ceil() as usize).step_by(31) {
        parts.extend(draw(
            &p,
            Rect::new(0., y as f64, p.size().w(), 31.).unwrap(),
        ));
    }
    assert!(all.iter().all(|cmd| parts.contains(cmd)));
    assert!(parts.iter().all(|cmd| all.contains(cmd)));
    let count = |n| {
        let mut s = String::from("sequenceDiagram\n");
        for i in 0..60 {
            s.push_str(&format!("participant P{i}\n"))
        }
        s.push_str(&"P0-->>P1: hi\n".repeat(n));
        let p = picture(&s);
        draw(&p, Rect::new(0., 500., 960., 720.).unwrap()).len()
    };
    assert_eq!(count(90), count(900));
}

#[test]
fn a_crowded_list_stops_the_drawing() {
    let p = picture(&format!("sequenceDiagram\n{}", "A-->>B: hi\n".repeat(1000)));
    let whole = p.size().rect();
    let mut filled = Builder::new(p.size()).unwrap();
    while !filled.is_crowded() {
        let color = LIGHT.color(kestrel_ui::Role::Text);
        let dot = Command::Fill {
            rect: whole,
            radius: 0.,
            color,
        };
        filled.push(dot).unwrap();
    }
    let most = filled.finish().unwrap().commands().len() + 8;
    let mut out = Builder::new(p.size()).unwrap();
    while !out.is_crowded() {
        p.draw(whole, whole, LIGHT, &Fixed, &mut out).unwrap();
    }
    assert!(out.finish().unwrap().commands().len() <= most);
}

#[test]
fn hidden_lines_are_not_measured() {
    use kestrel_ui::{Font, Metrics, Result};
    struct Visible;
    impl Measure for Visible {
        fn metrics(&self, font: Font, text: &str) -> Result<Metrics> {
            assert_eq!(text, "top");
            Fixed.metrics(font, text)
        }
        fn x(&self, font: Font, text: &str, offset: usize) -> Result<f64> {
            Fixed.x(font, text, offset)
        }
        fn hit(&self, font: Font, text: &str, x: f64) -> Result<usize> {
            Fixed.hit(font, text, x)
        }
    }
    let p = picture("graph;A[top<br>bottom]-->B");
    let card = &p.scene.cards[0];
    let view = Rect::new(0., card.y - 15., p.size().w(), 14.).unwrap();
    let mut out = Builder::new(p.size()).unwrap();
    p.draw(p.size().rect(), view, LIGHT, &Visible, &mut out)
        .unwrap();
    assert!(
        out.finish()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c,Command::Text{text,..} if text=="top"))
    );
}

mod geometry;

#[test]
fn card_wraps_at_220() {
    let font = kestrel_ui::Font::new(kestrel_ui::Face::System, 14.).unwrap();
    for unit in ["한글과 English, 문장! ", "abcdefghijklmnopqrstuvwxyz", "👩‍💻"] {
        let text = unit.repeat(60);
        let p = picture(&format!("graph; A[{text}]"));
        let lines = &p.scene.cards[0].lines;
        assert!(lines.len() > 1);
        let mut restored = String::new();
        for (line, _, _, width) in lines {
            assert!(*width <= 220.);
            assert_eq!(*width, Fixed.metrics(font, line).unwrap().width);
            if unit == "👩‍💻" {
                assert!(line.replace(unit, "").is_empty());
            }
            restored.push_str(line);
        }
        assert_eq!(restored.replace(' ', ""), text.replace(' ', ""));
    }
    let p = picture("graph; A[첫째<br><br>끝]");
    let lines = &p.scene.cards[0].lines;
    assert_eq!(
        lines.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(),
        ["첫째", "", "끝"]
    );
    assert!(
        layout::Card::new("", Shape::Box, &Fixed)
            .unwrap()
            .lines
            .is_empty()
    );
}
