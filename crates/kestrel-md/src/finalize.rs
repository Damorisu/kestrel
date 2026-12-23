use crate::inline::parse_inlines;
use crate::link::{LinkDef, LinkDefs, parse_ref_def};
use crate::map::MappedText;
use crate::{Align, Block, Item, Kind, Task};
use std::collections::HashMap;
use std::ops::Range;

pub struct ParaLine {
    pub source_start: usize,
    pub content: Range<usize>,
    pub nl: Range<usize>,
}

pub struct RawBlock {
    pub source: Range<usize>,
    pub kind: RawKind,
}

pub enum RawKind {
    Paragraph(MappedText),
    Heading {
        level: u8,
        text: MappedText,
    },
    Code {
        info: String,
        text: String,
    },
    Quote(Vec<RawBlock>),
    Callout {
        name: String,
        title: MappedText,
        folded: Option<bool>,
        body: Vec<RawBlock>,
    },
    List {
        start: Option<u32>,
        tight: bool,
        items: Vec<RawItem>,
    },
    Table {
        align: Vec<Align>,
        head: Vec<MappedText>,
        rows: Vec<Vec<MappedText>>,
    },
    Rule,
}

pub struct RawItem {
    pub source: Range<usize>,
    pub blocks: Vec<RawBlock>,
}

pub fn build_para_mapped(source: &str, lines: &[ParaLine]) -> MappedText {
    let mut mapped = MappedText::new();
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0
            && let Some(prev) = lines.get(idx - 1)
        {
            mapped.push_mapped("\n", prev.nl.clone());
        }
        mapped.push_slice(source, line.content.clone());
    }
    mapped
}

pub fn extract_leading_ref_defs(
    source: &str,
    lines: &[ParaLine],
    defs: &mut HashMap<String, LinkDef>,
) -> usize {
    if lines.is_empty() {
        return 0;
    }
    let mut joined = String::new();
    let mut line_starts = Vec::with_capacity(lines.len());
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            joined.push('\n');
        }
        line_starts.push(joined.len());
        if let Some(s) = source.get(line.content.clone()) {
            joined.push_str(s);
        }
    }
    let mut pos = 0usize;
    let mut consumed_lines = 0usize;
    while pos < joined.len() {
        let Some((next_pos, key, def)) = parse_ref_def(&joined, pos) else {
            break;
        };
        defs.entry(key).or_insert(def);
        if next_pos >= joined.len() {
            return lines.len();
        }
        let next_line = line_starts
            .partition_point(|&start| start < next_pos)
            .min(lines.len());
        if next_line <= consumed_lines {
            return consumed_lines + 1;
        }
        consumed_lines = next_line;
        pos = next_pos;
    }
    consumed_lines
}

pub fn finalize_blocks(raw_blocks: Vec<RawBlock>, defs: &LinkDefs) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::with_capacity(raw_blocks.len());
    for raw in raw_blocks {
        match raw.kind {
            RawKind::Paragraph(mapped) => {
                if let Some(anchor) = standalone_anchor(&mapped)
                    && let Some(prev) = out.last_mut()
                {
                    prev.anchor = Some(anchor);
                    continue;
                }
                let (clean, anchor) = strip_trailing_anchor(&mapped);
                let inlines = parse_inlines(&clean, defs);
                out.push(Block {
                    source: raw.source,
                    anchor,
                    kind: Kind::Paragraph(inlines),
                });
            }
            RawKind::Heading { level, text } => {
                let (clean, anchor) = strip_trailing_anchor(&text);
                let inlines = parse_inlines(&clean, defs);
                out.push(Block {
                    source: raw.source,
                    anchor,
                    kind: Kind::Heading {
                        level,
                        text: inlines,
                    },
                });
            }
            RawKind::Code { info, text } => out.push(Block {
                source: raw.source,
                anchor: None,
                kind: Kind::Code { info, text },
            }),
            RawKind::Quote(children) => out.push(Block {
                source: raw.source,
                anchor: None,
                kind: Kind::Quote(finalize_blocks(children, defs)),
            }),
            RawKind::Callout {
                name,
                title,
                folded,
                body,
            } => out.push(Block {
                source: raw.source,
                anchor: None,
                kind: Kind::Callout {
                    name,
                    title: parse_inlines(&title, defs),
                    folded,
                    body: finalize_blocks(body, defs),
                },
            }),
            RawKind::List {
                start,
                tight,
                items,
            } => {
                let items = items
                    .into_iter()
                    .map(|mut item| {
                        let task = extract_item_task(&mut item.blocks);
                        Item {
                            source: item.source,
                            task,
                            blocks: finalize_blocks(item.blocks, defs),
                        }
                    })
                    .collect();
                out.push(Block {
                    source: raw.source,
                    anchor: None,
                    kind: Kind::List {
                        start,
                        tight,
                        items,
                    },
                });
            }
            RawKind::Table { align, head, rows } => {
                let head = head.iter().map(|c| parse_inlines(c, defs)).collect();
                let rows = rows
                    .iter()
                    .map(|r| r.iter().map(|c| parse_inlines(c, defs)).collect())
                    .collect();
                out.push(Block {
                    source: raw.source,
                    anchor: None,
                    kind: Kind::Table { align, head, rows },
                });
            }
            RawKind::Rule => out.push(Block {
                source: raw.source,
                anchor: None,
                kind: Kind::Rule,
            }),
        }
    }
    out
}

fn extract_item_task(blocks: &mut [RawBlock]) -> Option<Task> {
    let first = blocks.first_mut()?;
    let RawKind::Paragraph(mapped) = &mut first.kind else {
        return None;
    };
    let s = mapped.as_str();
    let bytes = s.as_bytes();
    let mut i = 0;
    while matches!(bytes.get(i), Some(b' ' | b'\t')) {
        i += 1;
    }
    if bytes.get(i) != Some(&b'[') || bytes.get(i + 2) != Some(&b']') {
        return None;
    }
    let mark = *bytes.get(i + 1)?;
    let done = match mark {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    if !matches!(bytes.get(i + 3), Some(b' ' | b'\t')) {
        return None;
    }
    let at = mapped.map_start(i + 1);
    let mut rest = i + 4;
    while matches!(bytes.get(rest), Some(b' ' | b'\t')) {
        rest += 1;
    }
    *mapped = mapped.subslice(rest..s.len());
    Some(Task { done, at })
}

fn is_valid_anchor(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn standalone_anchor(mapped: &MappedText) -> Option<String> {
    let trimmed = mapped.as_str().trim_matches([' ', '\t']);
    let name = trimmed.strip_prefix('^')?;
    is_valid_anchor(name).then(|| name.to_owned())
}

fn strip_trailing_anchor(mapped: &MappedText) -> (MappedText, Option<String>) {
    let s = mapped.as_str();
    let bytes = s.as_bytes();
    let mut end = bytes.len();
    while end > 0 && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
        end -= 1;
    }
    let mut caret = end;
    while caret > 0
        && bytes
            .get(caret - 1)
            .is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'-')
    {
        caret -= 1;
    }
    if caret == end || caret < 2 || bytes.get(caret - 1) != Some(&b'^') {
        return (mapped.clone(), None);
    }
    let before_caret = caret - 1;
    if !matches!(bytes.get(before_caret - 1), Some(b' ' | b'\t' | b'\n')) {
        return (mapped.clone(), None);
    }
    let mut cut = before_caret;
    while cut > 0 && matches!(bytes.get(cut - 1), Some(b' ' | b'\t' | b'\n')) {
        cut -= 1;
    }
    if cut == 0 {
        return (mapped.clone(), None);
    }
    let Some(name) = s.get(caret..end) else {
        return (mapped.clone(), None);
    };
    (mapped.subslice(0..cut), Some(name.to_owned()))
}
