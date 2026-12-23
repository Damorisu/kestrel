use crate::Align;
use crate::cursor::ListMarker;
use crate::finalize::{
    ParaLine, RawBlock, RawItem, RawKind, build_para_mapped, extract_leading_ref_defs,
};
use crate::link::LinkDef;
use crate::map::MappedText;
use crate::unicode::replace_nul;
use std::collections::HashMap;
use std::ops::Range;

pub struct OpenBlock {
    pub source: Range<usize>,
    pub kind: OpenKind,
}

pub enum OpenKind {
    Quote {
        blocks: Vec<RawBlock>,
    },
    Callout {
        name: String,
        title: MappedText,
        folded: Option<bool>,
        blocks: Vec<RawBlock>,
    },
    List {
        marker: ListMarker,
        start: Option<u32>,
        tight: bool,
        items: Vec<RawItem>,
        last_line_blank: bool,
    },
    Item {
        padding: usize,
        blocks: Vec<RawBlock>,
        last_line_blank: bool,
        had_content: bool,
    },
    Paragraph {
        lines: Vec<ParaLine>,
        ref_defs_done: bool,
    },
    FencedCode {
        fence_char: u8,
        fence_len: usize,
        indent: usize,
        info: String,
        text: String,
    },
    IndentedCode {
        lines: Vec<(String, bool)>,
        last_non_blank_end: usize,
    },
    Table {
        align: Vec<Align>,
        head: Vec<MappedText>,
        rows: Vec<Vec<MappedText>>,
    },
}

impl OpenKind {
    pub fn is_container(&self) -> bool {
        matches!(
            self,
            Self::Quote { .. } | Self::Callout { .. } | Self::List { .. } | Self::Item { .. }
        )
    }

    pub fn counts_depth(&self) -> bool {
        matches!(
            self,
            Self::Quote { .. } | Self::Callout { .. } | Self::List { .. }
        )
    }
}

pub struct BlockStack<'a> {
    pub source: &'a str,
    pub root: Vec<RawBlock>,
    pub open: Vec<OpenBlock>,
    pub defs: HashMap<String, LinkDef>,
    pub container_depth: usize,
}

impl<'a> BlockStack<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            root: Vec::new(),
            open: Vec::new(),
            defs: HashMap::new(),
            container_depth: 0,
        }
    }

    pub fn mark_child_added(&mut self, end: usize) {
        let len = self.open.len();
        if let Some(parent) = self.open.last_mut() {
            match &mut parent.kind {
                OpenKind::Item {
                    blocks,
                    last_line_blank,
                    had_content,
                    ..
                } => {
                    let make_loose = *last_line_blank && !blocks.is_empty();
                    *last_line_blank = false;
                    *had_content = true;
                    parent.source.end = parent.source.end.max(end);
                    if make_loose
                        && len >= 2
                        && let Some(OpenBlock {
                            kind: OpenKind::List { tight, .. },
                            ..
                        }) = self.open.get_mut(len - 2)
                    {
                        *tight = false;
                    }
                }
                OpenKind::List {
                    last_line_blank, ..
                } => {
                    *last_line_blank = false;
                    parent.source.end = parent.source.end.max(end);
                }
                OpenKind::Quote { .. } | OpenKind::Callout { .. } => {
                    parent.source.end = parent.source.end.max(end);
                }
                _ => {}
            }
        }
        self.update_ancestors(len.saturating_sub(1), end);
    }

    pub fn update_ancestors(&mut self, below: usize, end: usize) {
        for b in self
            .open
            .get_mut(..below)
            .unwrap_or_default()
            .iter_mut()
            .rev()
        {
            b.source.end = b.source.end.max(end);
            match &mut b.kind {
                OpenKind::List {
                    last_line_blank, ..
                } => *last_line_blank = false,
                OpenKind::Item {
                    last_line_blank,
                    had_content,
                    ..
                } => {
                    *last_line_blank = false;
                    *had_content = true;
                }
                _ => {}
            }
        }
    }

    pub fn mark_blank_line(&mut self) {
        if let Some(top) = self.open.last_mut() {
            match &mut top.kind {
                OpenKind::List {
                    last_line_blank, ..
                }
                | OpenKind::Item {
                    last_line_blank, ..
                } => *last_line_blank = true,
                _ => {}
            }
        }
    }

    pub fn push_open(&mut self, block: OpenBlock) {
        let end = block.source.end;
        let is_item = matches!(block.kind, OpenKind::Item { .. });
        if !is_item {
            self.mark_child_added(end);
        } else {
            let len = self.open.len();
            self.update_ancestors(len, end);
        }
        if block.kind.counts_depth() {
            self.container_depth += 1;
        }
        self.open.push(block);
    }

    pub fn push_leaf(&mut self, block: RawBlock) {
        self.mark_child_added(block.source.end);
        self.attach_block(block);
    }

    pub fn attach_block(&mut self, block: RawBlock) {
        let end = block.source.end;
        if let Some(parent) = self.open.last_mut() {
            parent.source.end = parent.source.end.max(end);
            match &mut parent.kind {
                OpenKind::Quote { blocks }
                | OpenKind::Callout { blocks, .. }
                | OpenKind::Item { blocks, .. } => blocks.push(block),
                _ => self.root.push(block),
            }
        } else {
            self.root.push(block);
        }
    }

    pub fn strip_open_para_ref_defs(&mut self) {
        let Some(OpenBlock {
            source,
            kind:
                OpenKind::Paragraph {
                    lines,
                    ref_defs_done,
                },
        }) = self.open.last_mut()
        else {
            return;
        };
        if *ref_defs_done {
            return;
        }
        if !starts_with_bracket(self.source, lines) {
            *ref_defs_done = true;
            return;
        }
        let consumed = extract_leading_ref_defs(self.source, lines, &mut self.defs);
        if consumed > 0 {
            lines.drain(..consumed);
            if let Some(first) = lines.first() {
                source.start = first.source_start;
            }
        }
        if !starts_with_bracket(self.source, lines)
            || lines.iter().map(|l| l.content.len()).sum::<usize>() > 1024
        {
            *ref_defs_done = true;
        }
    }

    pub fn close_para_above_table(&mut self) {
        if let Some(OpenBlock {
            source,
            kind: OpenKind::Paragraph { lines, .. },
        }) = self.open.last_mut()
        {
            lines.pop();
            if let Some(last) = lines.last() {
                source.end = last.nl.start;
            }
        }
        self.close_down_to(self.open.len().saturating_sub(1));
    }

    pub fn close_non_list(&mut self, mut target: usize) {
        while target > 0
            && matches!(
                self.open.get(target - 1).map(|b| &b.kind),
                Some(OpenKind::List { .. })
            )
        {
            target -= 1;
        }
        self.close_down_to(target);
    }

    pub fn close_down_to(&mut self, target: usize) {
        let mut propagate_blank = false;
        while self.open.len() > target {
            let Some(block) = self.open.pop() else {
                break;
            };
            if block.kind.counts_depth() {
                self.container_depth = self.container_depth.saturating_sub(1);
            }
            match block.kind {
                OpenKind::Quote { blocks } => {
                    propagate_blank = false;
                    self.attach_block(RawBlock {
                        source: block.source,
                        kind: RawKind::Quote(blocks),
                    });
                }
                OpenKind::Callout {
                    name,
                    title,
                    folded,
                    blocks,
                } => {
                    propagate_blank = false;
                    self.attach_block(RawBlock {
                        source: block.source,
                        kind: RawKind::Callout {
                            name,
                            title,
                            folded,
                            body: blocks,
                        },
                    });
                }
                OpenKind::List {
                    start,
                    tight,
                    items,
                    last_line_blank,
                    ..
                } => {
                    propagate_blank = last_line_blank;
                    let src = match (items.first(), items.last()) {
                        (Some(f), Some(l)) => f.source.start..l.source.end.max(block.source.end),
                        _ => block.source,
                    };
                    self.attach_block(RawBlock {
                        source: src,
                        kind: RawKind::List {
                            start,
                            tight,
                            items,
                        },
                    });
                }
                OpenKind::Item {
                    blocks,
                    last_line_blank,
                    ..
                } => {
                    let ended_blank = last_line_blank || propagate_blank;
                    propagate_blank = false;
                    let item_src = match blocks.last() {
                        Some(last) => block.source.start..block.source.end.max(last.source.end),
                        None => block.source,
                    };
                    if let Some(OpenBlock {
                        source: list_src,
                        kind:
                            OpenKind::List {
                                items,
                                last_line_blank: list_blank,
                                ..
                            },
                    }) = self.open.last_mut()
                    {
                        list_src.end = list_src.end.max(item_src.end);
                        *list_blank = ended_blank;
                        items.push(RawItem {
                            source: item_src,
                            blocks,
                        });
                    }
                }
                OpenKind::Paragraph {
                    mut lines,
                    ref_defs_done,
                } => {
                    propagate_blank = false;
                    if !ref_defs_done && starts_with_bracket(self.source, &lines) {
                        let consumed =
                            extract_leading_ref_defs(self.source, &lines, &mut self.defs);
                        if consumed > 0 {
                            lines.drain(..consumed);
                        }
                    }
                    if let Some(first) = lines.first() {
                        let start = first.source_start;
                        let end = block.source.end;
                        let mapped = build_para_mapped(self.source, &lines);
                        self.attach_block(RawBlock {
                            source: start..end.max(start),
                            kind: RawKind::Paragraph(mapped),
                        });
                    }
                }
                OpenKind::FencedCode { info, text, .. } => {
                    propagate_blank = false;
                    self.attach_block(RawBlock {
                        source: block.source,
                        kind: RawKind::Code {
                            info,
                            text: replace_nul(&text),
                        },
                    });
                }
                OpenKind::IndentedCode {
                    mut lines,
                    last_non_blank_end,
                } => {
                    let mut trailing_blank = false;
                    while lines.last().is_some_and(|(_, blank)| *blank) {
                        lines.pop();
                        trailing_blank = true;
                    }
                    propagate_blank = trailing_blank;
                    let mut text = String::new();
                    for (line_text, _) in lines {
                        text.push_str(&line_text);
                        text.push('\n');
                    }
                    self.attach_block(RawBlock {
                        source: block.source.start..last_non_blank_end.max(block.source.start),
                        kind: RawKind::Code {
                            info: String::new(),
                            text: replace_nul(&text),
                        },
                    });
                }
                OpenKind::Table { align, head, rows } => {
                    propagate_blank = false;
                    self.attach_block(RawBlock {
                        source: block.source,
                        kind: RawKind::Table { align, head, rows },
                    });
                }
            }
            if propagate_blank {
                self.mark_blank_line();
            }
        }
    }
}

fn starts_with_bracket(source: &str, lines: &[ParaLine]) -> bool {
    let Some(first) = lines.first() else {
        return false;
    };
    let Some(s) = source.get(first.content.clone()) else {
        return false;
    };
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < 3 && bytes.get(i) == Some(&b' ') {
        i += 1;
    }
    bytes.get(i) == Some(&b'[')
}
