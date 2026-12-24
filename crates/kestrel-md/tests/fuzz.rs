use kestrel_md::{Block, Document, Inline, Kind, MAX_DEPTH, Span, parse, plain};
use std::ops::Range;

fn check_range(
    source: &str,
    r: &Range<usize>,
    parent: &Range<usize>,
    prev: usize,
) -> Result<(), String> {
    if r.start > r.end || r.end > source.len() {
        return Err(format!("bad bounds {r:?} len {}", source.len()));
    }
    if !source.is_char_boundary(r.start) || !source.is_char_boundary(r.end) {
        return Err(format!("non char boundary {r:?}"));
    }
    if r.start < parent.start || r.end > parent.end {
        return Err(format!("outside parent {r:?} not in {parent:?}"));
    }
    if prev > r.start {
        return Err(format!("overlap {prev} > {}", r.start));
    }
    Ok(())
}

fn check_inlines(
    source: &str,
    inlines: &[Inline],
    parent: &Range<usize>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("inline depth {depth}"));
    }
    let mut prev = parent.start;
    for inl in inlines {
        check_range(source, &inl.source, parent, prev)?;
        prev = inl.source.end;
        match &inl.span {
            Span::Emphasis(v)
            | Span::Strong(v)
            | Span::Strike(v)
            | Span::Highlight(v)
            | Span::Link { text: v, .. }
            | Span::Image { alt: v, .. } => check_inlines(source, v, &inl.source, depth + 1)?,
            _ => {}
        }
    }
    Ok(())
}

fn check_blocks(
    source: &str,
    blocks: &[Block],
    parent: &Range<usize>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("block depth {depth}"));
    }
    let mut prev = parent.start;
    for block in blocks {
        check_range(source, &block.source, parent, prev)?;
        prev = block.source.end;
        match &block.kind {
            Kind::Paragraph(v) => {
                let _ = plain(v);
                check_inlines(source, v, &block.source, 0)?;
            }
            Kind::Heading { text, .. } => {
                let _ = plain(text);
                check_inlines(source, text, &block.source, 0)?;
            }
            Kind::Quote(children) => check_blocks(source, children, &block.source, depth + 1)?,
            Kind::Callout { title, body, .. } => {
                check_inlines(source, title, &block.source, 0)?;
                check_blocks(source, body, &block.source, depth + 1)?;
            }
            Kind::List { items, .. } => {
                let mut item_prev = block.source.start;
                for item in items {
                    check_range(source, &item.source, &block.source, item_prev)?;
                    item_prev = item.source.end;
                    if let Some(task) = item.task
                        && (task.at >= source.len()
                            || !source.is_char_boundary(task.at)
                            || task.at < item.source.start
                            || task.at >= item.source.end)
                    {
                        return Err(format!("bad task offset {}", task.at));
                    }
                    check_blocks(source, &item.blocks, &item.source, depth + 1)?;
                }
            }
            Kind::Table { align, head, rows } => {
                if head.len() != align.len() {
                    return Err("head len mismatch".into());
                }
                for cell in head {
                    check_inlines(source, cell, &block.source, 0)?;
                }
                for row in rows {
                    if row.len() != align.len() {
                        return Err("row len mismatch".into());
                    }
                    for cell in row {
                        check_inlines(source, cell, &block.source, 0)?;
                    }
                }
            }
            Kind::Code { .. } | Kind::Rule => {}
        }
    }
    Ok(())
}

fn check_doc(source: &str, doc: &Document) -> Result<(), String> {
    let root = 0..source.len();
    if let Some(front) = &doc.front {
        check_range(source, front, &root, 0)?;
    }
    let mut prev = 0;
    for address in &doc.addresses {
        check_range(source, address, &root, prev)?;
        prev = address.end;
    }
    check_blocks(source, &doc.blocks, &root, 0)
}

#[test]
#[ignore]
fn fuzz_parse() {
    kestrel_base::fuzz::run(
        "md",
        &[
            b"---\na: 1\n---\n# Title ^id\n",
            b"**\xea\xb0\x92(\xeb\x8b\xa8\xec\x9c\x84)**\xec\x9d\x80 ~~a~~ ==b== #tag [[note|alias]]\n",
            b"> [!note]+ title\n> - [x] task\n> | a | b |\n> | - | - |\n> | `x\\|y` | [[n\\|a]] |\n",
            b"%%\nhidden\n%%\nfoo %%bar%% baz https://example.com/(a).\n",
            b"[a]: /url \"t\"\n[a] ![b][a] <https://example.com>\n",
            b"[![a](<b c.md> 't')](d.md) | [e]( f\\|g )\n> [h]: <i j>\n",
            b"- text\n  more\n  a | b\n  :-: | -\n  [**https://a.b**](c) | [^1]\n\n[^1]: d\n",
        ],
        |bytes| {
            let text = String::from_utf8_lossy(bytes);
            let doc = parse(&text).map_err(|e| e.to_string())?;
            check_doc(&text, &doc)
        },
    )
    .unwrap();
}
