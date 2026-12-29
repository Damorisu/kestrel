#![allow(clippy::indexing_slicing)]

use kestrel_base::rng::Rng;
use kestrel_json::parse as parse_json;
use kestrel_md::{
    Block, Document, Error, Inline, Kind, MAX_DEPTH, MAX_SOURCE_BYTES, Span, parse, plain,
};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

fn check_range(source: &str, range: &Range<usize>, parent: &Range<usize>, prev_end: usize) {
    assert!(range.start <= range.end, "inverted range {range:?}");
    assert!(
        range.end <= source.len(),
        "out of bounds {range:?} > {}",
        source.len()
    );
    assert!(
        source.is_char_boundary(range.start),
        "start not char boundary {range:?}"
    );
    assert!(
        source.is_char_boundary(range.end),
        "end not char boundary {range:?}"
    );
    assert!(
        parent.start <= range.start && range.end <= parent.end,
        "child {range:?} outside parent {parent:?}"
    );
    assert!(
        prev_end <= range.start,
        "overlapping or out of order: prev_end {prev_end} > start {}",
        range.start
    );
}

fn verify_inlines(source: &str, inlines: &[Inline], parent: &Range<usize>, depth: usize) -> usize {
    assert!(
        depth <= MAX_DEPTH,
        "inline depth {depth} exceeded {MAX_DEPTH}"
    );
    let mut prev_end = parent.start;
    let mut max_depth = depth;
    for inl in inlines {
        check_range(source, &inl.source, parent, prev_end);
        prev_end = inl.source.end;
        let child_depth = match &inl.span {
            Span::Emphasis(v)
            | Span::Strong(v)
            | Span::Strike(v)
            | Span::Highlight(v)
            | Span::Link { text: v, .. }
            | Span::Image { alt: v, .. } => verify_inlines(source, v, &inl.source, depth + 1),
            Span::Text(_)
            | Span::Code(_)
            | Span::Wiki { .. }
            | Span::Tag(_)
            | Span::Soft
            | Span::Break => depth,
        };
        max_depth = max_depth.max(child_depth);
    }
    max_depth
}

fn verify_blocks(
    source: &str,
    blocks: &[Block],
    parent: &Range<usize>,
    depth: usize,
) -> (usize, usize) {
    assert!(
        depth <= MAX_DEPTH,
        "block depth {depth} exceeded {MAX_DEPTH}"
    );
    let mut prev_end = parent.start;
    let mut max_b = depth;
    let mut max_i = 0usize;
    for block in blocks {
        check_range(source, &block.source, parent, prev_end);
        prev_end = block.source.end;
        match &block.kind {
            Kind::Paragraph(v) => {
                max_i = max_i.max(verify_inlines(source, v, &block.source, 0));
            }
            Kind::Heading { level, text } => {
                assert!((1..=6).contains(level));
                max_i = max_i.max(verify_inlines(source, text, &block.source, 0));
            }
            Kind::Code { .. } | Kind::Rule => {}
            Kind::Quote(children) => {
                let (cb, ci) = verify_blocks(source, children, &block.source, depth + 1);
                max_b = max_b.max(cb);
                max_i = max_i.max(ci);
            }
            Kind::Callout { title, body, .. } => {
                max_i = max_i.max(verify_inlines(source, title, &block.source, 0));
                let (cb, ci) = verify_blocks(source, body, &block.source, depth + 1);
                max_b = max_b.max(cb);
                max_i = max_i.max(ci);
                if let (Some(t), Some(b)) = (title.last(), body.first()) {
                    assert!(t.source.end <= b.source.start);
                }
            }
            Kind::List { items, .. } => {
                let mut item_prev = block.source.start;
                for item in items {
                    check_range(source, &item.source, &block.source, item_prev);
                    item_prev = item.source.end;
                    if let Some(task) = item.task {
                        assert!(task.at < source.len());
                        assert!(source.is_char_boundary(task.at));
                        assert!(item.source.start <= task.at && task.at < item.source.end);
                        assert!(matches!(source.as_bytes()[task.at], b' ' | b'x' | b'X'));
                    }
                    let (cb, ci) = verify_blocks(source, &item.blocks, &item.source, depth + 1);
                    max_b = max_b.max(cb);
                    max_i = max_i.max(ci);
                }
            }
            Kind::Table { align, head, rows } => {
                assert_eq!(head.len(), align.len());
                let mut cell_prev = block.source.start;
                for cell in head {
                    max_i = max_i.max(verify_inlines(source, cell, &block.source, 0));
                    if let Some(first) = cell.first() {
                        assert!(cell_prev <= first.source.start);
                    }
                    if let Some(last) = cell.last() {
                        cell_prev = last.source.end;
                    }
                }
                for row in rows {
                    assert_eq!(row.len(), align.len());
                    for cell in row {
                        max_i = max_i.max(verify_inlines(source, cell, &block.source, 0));
                        if let Some(first) = cell.first() {
                            assert!(cell_prev <= first.source.start);
                        }
                        if let Some(last) = cell.last() {
                            cell_prev = last.source.end;
                        }
                    }
                }
            }
        }
    }
    (max_b, max_i)
}

fn verify_tree(source: &str, doc: &Document) -> (usize, usize) {
    let root = 0..source.len();
    if let Some(front) = &doc.front {
        check_range(source, front, &root, 0);
        if let Some(first) = doc.blocks.first() {
            assert!(front.end <= first.source.start);
        }
    }
    let mut prev = 0;
    for address in &doc.addresses {
        check_range(source, address, &root, prev);
        prev = address.end;
    }
    verify_blocks(source, &doc.blocks, &root, 0)
}

#[test]
fn spec_examples_satisfy_range_invariants() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/commonmark-0.31.2");
    let raw = fs::read(root.join("spec.json")).unwrap();
    let json = parse_json(&raw).unwrap();
    let examples = json.as_array().unwrap();
    assert_eq!(examples.len(), 652);
    for item in examples {
        let md = item.get("markdown").unwrap().as_str().unwrap();
        let doc = parse(md).unwrap();
        verify_tree(md, &doc);
    }
}

#[test]
fn random_inputs_satisfy_range_invariants() {
    const TOKENS: &[&str] = &[
        "가",
        "나",
        "한글",
        "漢",
        "あ",
        "ア",
        "a",
        "1",
        " ",
        "\t",
        "\n",
        "\r\n",
        "*",
        "**",
        "_",
        "__",
        "~",
        "~~",
        "=",
        "==",
        "`",
        "```",
        ">",
        "- ",
        "1. ",
        "[",
        "]",
        "[[",
        "]]",
        "![[",
        "![",
        "(",
        ")",
        "|",
        "\\|",
        "\na|b\n-|-\n",
        "\n|-|\n",
        "](a)",
        "\\",
        "#",
        "^a",
        "%%",
        "---",
        "...",
        "&amp;",
        "&#65;",
        "http://example.com/a",
        "https://example.org/(b)",
        "[x] ",
        "[ ] ",
        "[!note]+ ",
        "<http://example.com>",
        ":",
        "\"",
        "'",
        "!",
        ".",
    ];
    let mut rng = Rng::from_seed(0x4B45_5354_5245_4C31);
    for _ in 0..20_000 {
        let count = 1 + rng.below(40) as usize;
        let mut s = String::new();
        for _ in 0..count {
            s.push_str(rng.pick(TOKENS).unwrap());
        }
        let doc = parse(&s).unwrap();
        verify_tree(&s, &doc);
    }
}

#[test]
fn nesting_depth_and_size_limits() {
    let deep_quote = format!("{}끝", "> ".repeat(100));
    let dq = parse(&deep_quote).unwrap();
    let (bd, _) = verify_tree(&deep_quote, &dq);
    assert_eq!(bd, MAX_DEPTH);

    let deep_list = format!("{}끝", "- ".repeat(100));
    let dl = parse(&deep_list).unwrap();
    let (bd, _) = verify_tree(&deep_list, &dl);
    assert_eq!(bd, MAX_DEPTH);

    let deep_em = format!("{}가{}", "*a ".repeat(100), " a*".repeat(100));
    let de = parse(&deep_em).unwrap();
    let (_, id) = verify_tree(&deep_em, &de);
    assert_eq!(id, MAX_DEPTH);
    if let Kind::Paragraph(inlines) = &de.blocks[0].kind {
        assert!(plain(inlines).contains('*'));
    } else {
        panic!("expected paragraph");
    }

    let deep_strong = format!("{}가{}", "*".repeat(200), "*".repeat(200));
    let ds = parse(&deep_strong).unwrap();
    let (_, id) = verify_tree(&deep_strong, &ds);
    assert_eq!(id, MAX_DEPTH);
    if let Kind::Paragraph(inlines) = &ds.blocks[0].kind {
        assert!(plain(inlines).contains('*'));
    } else {
        panic!("expected paragraph");
    }

    let deep_strike = format!("{}가{}", "~~a ".repeat(100), " a~~".repeat(100));
    let d_st = parse(&deep_strike).unwrap();
    let (_, id) = verify_tree(&deep_strike, &d_st);
    assert_eq!(id, MAX_DEPTH);

    let deep_hl = format!("{}가{}", "==a ".repeat(100), " a==".repeat(100));
    let d_hl = parse(&deep_hl).unwrap();
    let (_, id) = verify_tree(&deep_hl, &d_hl);
    assert_eq!(id, MAX_DEPTH);

    let deep_img = format!("{}가{}", "![".repeat(100), "](u)".repeat(100));
    let di = parse(&deep_img).unwrap();
    let (_, id) = verify_tree(&deep_img, &di);
    assert_eq!(id, MAX_DEPTH);

    let exact_limit = "a".repeat(MAX_SOURCE_BYTES);
    let d_ok = parse(&exact_limit).unwrap();
    verify_tree(&exact_limit, &d_ok);
    let over_limit = "a".repeat(MAX_SOURCE_BYTES + 1);
    assert_eq!(parse(&over_limit), Err(Error::Limit("source bytes")));
}

fn repeat_to_bytes(piece: &str, target: usize) -> String {
    let mut out = String::with_capacity(target + piece.len());
    while out.len() < target {
        out.push_str(piece);
    }
    out.truncate(out.floor_char_boundary(target));
    out
}

fn stair_lines(marker: &str, target: usize) -> String {
    let mut out = String::with_capacity(target + 256);
    let mut indent = 0usize;
    while out.len() < target {
        for _ in 0..indent {
            out.push(' ');
        }
        out.push_str(marker);
        out.push('\n');
        indent += 1;
    }
    out.truncate(out.floor_char_boundary(target));
    out
}

fn hidden_stair(target: usize) -> String {
    let mut out = String::with_capacity(target);
    for depth in 0..MAX_DEPTH {
        out.push_str(&"  ".repeat(depth));
        out.push_str("- %%\n");
    }
    out.push_str(&"\n".repeat(target - out.len()));
    out
}

fn growing_backticks(target: usize) -> String {
    let mut out = String::with_capacity(target + 256);
    let mut n = 1usize;
    while out.len() < target {
        for _ in 0..n {
            out.push('`');
        }
        out.push(' ');
        n += 1;
    }
    out.truncate(out.floor_char_boundary(target));
    out
}

#[test]
fn pathological_inputs_256kib_under_budget() {
    let size = 256 * 1024;
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(10)
    } else {
        Duration::from_secs(1)
    };
    let cases: Vec<(&str, String)> = vec![
        ("*a_ ", repeat_to_bytes("*a_ ", size)),
        ("[", repeat_to_bytes("[", size)),
        ("![[]()", repeat_to_bytes("![[]()", size)),
        ("> inline", repeat_to_bytes("> ", size)),
        ("> stair", stair_lines("> ", size)),
        ("- inline", repeat_to_bytes("- ", size)),
        ("- stair", stair_lines("- ", size)),
        ("backticks", growing_backticks(size)),
        ("refdef", repeat_to_bytes("[a]: /u\n", size)),
        ("pipes", repeat_to_bytes("|", size)),
        ("percent", repeat_to_bytes("%%", size)),
        ("wiki", repeat_to_bytes("[[", size)),
        ("highlight", repeat_to_bytes("==", size)),
        ("amp", repeat_to_bytes("&", size)),
        ("a**b c* ", repeat_to_bytes("a**b c* ", size)),
        (
            "a**b + c* ",
            format!(
                "{}{}",
                repeat_to_bytes("a**b", size / 2),
                repeat_to_bytes("c* ", size / 2)
            ),
        ),
        (
            "table-mismatch",
            format!("a | b\n{}", repeat_to_bytes("| - |\n", size - 6)),
        ),
        (
            "table-fill",
            format!(
                "{}\n{}\n{}",
                repeat_to_bytes("|a", size / 4),
                repeat_to_bytes("|-", size / 4),
                repeat_to_bytes("a\n", size / 2)
            ),
        ),
        (
            "reference-copies",
            format!(
                "[a]: /{}\n\n{}",
                repeat_to_bytes("u", size / 2),
                repeat_to_bytes("[a] ", size / 2)
            ),
        ),
        (
            "nested-empty-references",
            format!(
                "{}{}",
                repeat_to_bytes("[a", size * 2 / 5),
                repeat_to_bytes("][]", size * 3 / 5)
            ),
        ),
        (
            "url-parens",
            format!("http://a{}", repeat_to_bytes(")", size)),
        ),
        ("hidden-stair", hidden_stair(size)),
    ];
    for (name, input) in cases {
        let start = Instant::now();
        let doc = parse(&input).unwrap();
        let elapsed = start.elapsed();
        assert!(
            elapsed < budget,
            "pathological case {name} took {elapsed:?} (budget {budget:?})"
        );
        verify_tree(&input, &doc);
    }
}

#[test]
fn filled_cells_are_limited_per_note() {
    let note = format!(
        "{}\n{}\n{}",
        "|a".repeat(1000),
        "|-".repeat(1000),
        "b\n".repeat(100)
    );
    let doc = parse(&note).unwrap();
    verify_tree(&note, &doc);
    assert_eq!(doc.blocks.len(), 2);
    assert!(matches!(&doc.blocks[0].kind, Kind::Table { rows, .. } if rows.len() == 65));
    assert!(
        matches!(&doc.blocks[1].kind, Kind::Paragraph(rest) if plain(rest) == ["b"; 35].join(" "))
    );
}

#[test]
fn reference_copies_are_limited_per_note() {
    let note = format!("[a]: /{}\n\n{}", "u".repeat(30_000), "[a]\n".repeat(10));
    let doc = parse(&note).unwrap();
    verify_tree(&note, &doc);
    assert!(matches!(&doc.blocks[0].kind, Kind::Paragraph(inlines)
        if inlines.iter().filter(|i| matches!(i.span, Span::Link { .. })).count() == 3
            && plain(inlines) == [["a"; 3].join(" "), ["[a]"; 7].join(" ")].join(" ")));
}

#[test]
fn one_mib_normal_note_under_budget() {
    let chunk = "# 회의 기록 ^sec-1\n\n오늘 **핵심(요약)**은 [[프로젝트|Kestrel]] 진행과 #문서/정리 확인이다. 참고: https://example.com/doc\n\n> [!NOTE]+ 메모\n> - [x] 파서 구현\n> - [ ] 시험 보강\n\n| 항목 | 상태 |\n| :--- | ---: |\n| 블록 | `완료\\|검증` |\n| 인라인 | ==통과== ~~보류~~ |\n\n";
    let note = repeat_to_bytes(chunk, 1 << 20);
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(10)
    } else {
        Duration::from_millis(100)
    };
    let measure = |_| {
        let start = Instant::now();
        parse(&note).unwrap();
        start.elapsed()
    };
    let fastest = (0..5).map(measure).min().unwrap();
    assert!(
        fastest < budget,
        "1 MiB normal note took {fastest:?} (budget {budget:?})"
    );
    verify_tree(&note, &parse(&note).unwrap());
}
