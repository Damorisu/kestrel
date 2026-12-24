use crate::cursor::{
    LineCursor, LineSpan, match_atx_heading, match_callout_header, match_fenced_close,
    match_fenced_open, match_hidden_line, match_list_marker, match_setext_underline,
    match_thematic_break, parse_frontmatter, split_lines,
};
use crate::finalize::{ParaLine, RawBlock, RawKind, build_para_mapped, finalize_blocks};
use crate::link::LinkDefs;
use crate::map::MappedText;
use crate::stack::{BlockStack, OpenBlock, OpenKind};
use crate::table::{parse_delimiter_row, split_row};
use crate::{Document, MAX_DEPTH};

const MAX_FILLED_CELLS: usize = 1 << 16;
const HIDDEN_STEPS_PER_LINE: usize = 8;

pub fn parse_document(source: &str) -> Document {
    let start_offset = if source.starts_with('\u{FEFF}') { 3 } else { 0 };
    let lines = split_lines(source, start_offset);
    let (front, first_line) = match parse_frontmatter(source, &lines) {
        Some((range, next)) => (Some(range), next),
        None => (None, 0),
    };
    let mut parser = BlockParser {
        source,
        lines: &lines,
        stack: BlockStack::new(source),
        cells_left: MAX_FILLED_CELLS,
        hidden_steps_left: lines.len() * HIDDEN_STEPS_PER_LINE,
    };
    let mut idx = first_line;
    while idx < lines.len() {
        idx = parser.process_line(idx);
    }
    parser.stack.close_down_to(0);
    let defs = LinkDefs::new(parser.stack.defs, source.len());
    let blocks = finalize_blocks(parser.stack.root, &defs);
    Document {
        front,
        blocks,
        addresses: defs.into_addresses(),
    }
}

struct BlockParser<'a> {
    source: &'a str,
    lines: &'a [LineSpan],
    stack: BlockStack<'a>,
    cells_left: usize,
    hidden_steps_left: usize,
}

impl<'a> BlockParser<'a> {
    fn match_open_containers(
        &mut self,
        cursor: &mut LineCursor<'a>,
        line: LineSpan,
    ) -> (usize, bool) {
        let mut matched = 0usize;
        for k in 0..self.stack.open.len() {
            let Some(block) = self.stack.open.get(k) else {
                break;
            };
            match &block.kind {
                OpenKind::Quote { .. } | OpenKind::Callout { .. } => {
                    if cursor.indent() <= 3 && cursor.next_non_ws_byte() == Some(b'>') {
                        advance_quote(cursor);
                        matched = k + 1;
                    } else {
                        break;
                    }
                }
                OpenKind::List { .. } => matched = k + 1,
                OpenKind::Item {
                    padding,
                    had_content,
                    ..
                } => {
                    if cursor.is_blank() {
                        if !*had_content {
                            break;
                        }
                        cursor.advance_cols(*padding);
                        matched = k + 1;
                    } else if cursor.indent() >= *padding {
                        cursor.advance_cols(*padding);
                        matched = k + 1;
                    } else {
                        break;
                    }
                }
                OpenKind::FencedCode {
                    fence_char,
                    fence_len,
                    indent,
                    ..
                } => {
                    let (fc, fl, fi) = (*fence_char, *fence_len, *indent);
                    if match_fenced_close(cursor, fc, fl) {
                        if let Some(b) = self.stack.open.get_mut(k) {
                            b.source.end = line.end;
                        }
                        self.stack.update_ancestors(k, line.end);
                        self.stack.close_down_to(k);
                        return (matched, true);
                    }
                    cursor.advance_cols(fi.min(cursor.indent()));
                    let text_line = cursor.rest_with_tab_spaces();
                    if let Some(b) = self.stack.open.get_mut(k) {
                        if let OpenKind::FencedCode { text, .. } = &mut b.kind {
                            text.push_str(&text_line);
                            text.push('\n');
                        }
                        b.source.end = line.end;
                    }
                    self.stack.update_ancestors(k, line.end);
                    return (matched, true);
                }
                OpenKind::IndentedCode { .. } => {
                    if cursor.is_blank() {
                        cursor.advance_cols(4.min(cursor.indent()));
                        let text_line = cursor.rest_with_tab_spaces();
                        if let Some(b) = self.stack.open.get_mut(k)
                            && let OpenKind::IndentedCode { lines, .. } = &mut b.kind
                        {
                            lines.push((text_line, true));
                        }
                        return (matched, true);
                    } else if cursor.indent() >= 4 {
                        cursor.advance_cols(4);
                        let text_line = cursor.rest_with_tab_spaces();
                        if let Some(b) = self.stack.open.get_mut(k) {
                            if let OpenKind::IndentedCode {
                                lines,
                                last_non_blank_end,
                            } = &mut b.kind
                            {
                                lines.push((text_line, false));
                                *last_non_blank_end = line.end;
                            }
                            b.source.end = line.end;
                        }
                        self.stack.update_ancestors(k, line.end);
                        return (matched, true);
                    } else {
                        break;
                    }
                }
                OpenKind::Paragraph { .. } | OpenKind::Table { .. } => break,
            }
        }
        (matched, false)
    }

    fn process_line(&mut self, idx: usize) -> usize {
        let Some(&line) = self.lines.get(idx) else {
            return idx + 1;
        };
        let mut cursor = LineCursor::new(self.source, line);
        let (mut container_matched, consumed) = self.match_open_containers(&mut cursor, line);
        if consumed {
            return idx + 1;
        }
        let mut all_containers_matched = self
            .stack
            .open
            .get(container_matched)
            .is_none_or(|b| !b.kind.is_container());
        let mut leaf_para = matches!(
            self.stack.open.last().map(|b| &b.kind),
            Some(OpenKind::Paragraph { .. })
        );
        let mut leaf_table = matches!(
            self.stack.open.last().map(|b| &b.kind),
            Some(OpenKind::Table { .. })
        );
        let mut closed_unmatched = false;

        loop {
            if cursor.is_blank() {
                let opened_empty_item = closed_unmatched
                    && matches!(
                        self.stack.open.last().map(|b| &b.kind),
                        Some(OpenKind::Item {
                            had_content: false,
                            ..
                        })
                    );
                if !closed_unmatched {
                    self.stack.close_down_to(container_matched);
                }
                if !opened_empty_item {
                    self.stack.mark_blank_line();
                }
                return idx + 1;
            }

            let indent = cursor.indent();
            if indent >= 4 && !leaf_para && !leaf_table {
                if !closed_unmatched {
                    self.stack.close_non_list(container_matched);
                }
                let src_start = cursor.source_start();
                cursor.advance_cols(4);
                let text_line = cursor.rest_with_tab_spaces();
                self.stack.push_open(OpenBlock {
                    source: src_start..line.end,
                    kind: OpenKind::IndentedCode {
                        lines: vec![(text_line, false)],
                        last_non_blank_end: line.end,
                    },
                });
                return idx + 1;
            }

            if indent <= 3 {
                if cursor.next_non_ws_byte() == Some(b'>') && self.stack.container_depth < MAX_DEPTH
                {
                    if !closed_unmatched {
                        self.stack.close_non_list(container_matched);
                        closed_unmatched = true;
                    }
                    let src_start = cursor.source_start();
                    advance_quote(&mut cursor);
                    if let Some((name, folded, title)) = match_callout_header(&cursor) {
                        self.stack.push_open(OpenBlock {
                            source: src_start..line.end,
                            kind: OpenKind::Callout {
                                name,
                                title,
                                folded,
                                blocks: Vec::new(),
                            },
                        });
                        return idx + 1;
                    }
                    self.stack.push_open(OpenBlock {
                        source: src_start..line.end,
                        kind: OpenKind::Quote { blocks: Vec::new() },
                    });
                    container_matched = self.stack.open.len();
                    all_containers_matched = true;
                    leaf_para = false;
                    leaf_table = false;
                    continue;
                }

                if let Some((level, content)) = match_atx_heading(&cursor) {
                    if !closed_unmatched {
                        self.stack.close_non_list(container_matched);
                    }
                    let src_start = cursor.source_start();
                    let mut mapped = MappedText::new();
                    mapped.push_slice(self.source, content);
                    self.stack.push_leaf(RawBlock {
                        source: src_start..line.end,
                        kind: RawKind::Heading {
                            level,
                            text: mapped,
                        },
                    });
                    return idx + 1;
                }

                if let Some((fence_char, fence_len, fence_indent, info)) =
                    match_fenced_open(&cursor)
                {
                    if !closed_unmatched {
                        self.stack.close_non_list(container_matched);
                    }
                    let src_start = cursor.source_start();
                    self.stack.push_open(OpenBlock {
                        source: src_start..line.end,
                        kind: OpenKind::FencedCode {
                            fence_char,
                            fence_len,
                            indent: fence_indent,
                            info,
                            text: String::new(),
                        },
                    });
                    return idx + 1;
                }

                if match_hidden_line(&cursor)
                    && let Some(close_idx) = self.find_hidden_close(idx, container_matched)
                {
                    if !closed_unmatched {
                        self.stack.close_non_list(container_matched);
                    }
                    return close_idx + 1;
                }

                if all_containers_matched
                    && leaf_para
                    && let Some(level) = match_setext_underline(&cursor)
                {
                    self.stack.strip_open_para_ref_defs();
                    let has_lines = matches!(
                        self.stack.open.last().map(|b| &b.kind),
                        Some(OpenKind::Paragraph { lines, .. }) if !lines.is_empty()
                    );
                    if has_lines {
                        if let Some(para) = self.stack.open.pop()
                            && let OpenKind::Paragraph { lines, .. } = para.kind
                        {
                            let mapped = build_para_mapped(self.source, &lines);
                            let src_start =
                                lines.first().map_or(para.source.start, |l| l.source_start);
                            self.stack.push_leaf(RawBlock {
                                source: src_start..line.end,
                                kind: RawKind::Heading {
                                    level,
                                    text: mapped,
                                },
                            });
                        }
                        return idx + 1;
                    }
                    self.stack.open.pop();
                    leaf_para = false;
                }

                if all_containers_matched
                    && leaf_para
                    && let Some(align) = parse_delimiter_row(cursor.rest_str())
                {
                    self.stack.strip_open_para_ref_defs();
                    let above = match self.stack.open.last().map(|b| &b.kind) {
                        Some(OpenKind::Paragraph { lines, .. }) => {
                            lines.last().map(|l| (l.source_start, l.content.clone()))
                        }
                        _ => None,
                    };
                    if let Some((src_start, header_range)) = above {
                        let head = split_row(self.source, header_range, None);
                        if head.len() == align.len() {
                            self.stack.close_para_above_table();
                            self.stack.push_open(OpenBlock {
                                source: src_start..line.end,
                                kind: OpenKind::Table {
                                    align,
                                    head,
                                    rows: Vec::new(),
                                },
                            });
                            return idx + 1;
                        }
                    } else {
                        self.stack.open.pop();
                        leaf_para = false;
                    }
                }

                if match_thematic_break(&cursor) {
                    if !closed_unmatched {
                        self.stack.close_non_list(container_matched);
                    }
                    let src_start = cursor.source_start();
                    self.stack.push_leaf(RawBlock {
                        source: src_start..line.end,
                        kind: RawKind::Rule,
                    });
                    return idx + 1;
                }

                if let Some(lm) = match_list_marker(&cursor) {
                    let same_list = container_matched > 0
                        && matches!(
                            self.stack.open.get(container_matched - 1).map(|b| &b.kind),
                            Some(OpenKind::List { marker, .. }) if *marker == lm.marker
                        );
                    let replace_list = container_matched > 0
                        && matches!(
                            self.stack.open.get(container_matched - 1).map(|b| &b.kind),
                            Some(OpenKind::List { marker, .. }) if *marker != lm.marker
                        );
                    let can_interrupt = !leaf_para
                        || same_list
                        || replace_list
                        || (!lm.is_empty_line && lm.start.is_none_or(|s| s == 1));
                    let depth_ok =
                        same_list || replace_list || self.stack.container_depth < MAX_DEPTH;
                    if can_interrupt && depth_ok {
                        if !closed_unmatched {
                            let target = if replace_list {
                                container_matched - 1
                            } else {
                                container_matched
                            };
                            self.stack.close_down_to(target);
                            closed_unmatched = true;
                        }
                        let src_start = cursor.source_start();
                        cursor.advance_to_non_ws();
                        cursor.advance_bytes(lm.marker_bytes);
                        cursor.advance_cols(lm.consume_cols);
                        let reuse_list = matches!(
                            self.stack.open.last().map(|b| &b.kind),
                            Some(OpenKind::List { marker, .. }) if *marker == lm.marker
                        );
                        if !reuse_list {
                            self.stack.push_open(OpenBlock {
                                source: src_start..line.end,
                                kind: OpenKind::List {
                                    marker: lm.marker,
                                    start: lm.start,
                                    tight: true,
                                    items: Vec::new(),
                                    last_line_blank: false,
                                },
                            });
                        } else if let Some(OpenBlock {
                            source: list_src,
                            kind:
                                OpenKind::List {
                                    tight,
                                    items,
                                    last_line_blank,
                                    ..
                                },
                        }) = self.stack.open.last_mut()
                        {
                            if !items.is_empty() && *last_line_blank {
                                *tight = false;
                            }
                            *last_line_blank = false;
                            list_src.end = line.end;
                        }
                        self.stack.push_open(OpenBlock {
                            source: src_start..line.end,
                            kind: OpenKind::Item {
                                padding: lm.padding,
                                blocks: Vec::new(),
                                last_line_blank: false,
                                had_content: false,
                            },
                        });
                        container_matched = self.stack.open.len();
                        all_containers_matched = true;
                        leaf_para = false;
                        leaf_table = false;
                        continue;
                    }
                }
            }

            if leaf_para {
                let para_idx = self.stack.open.len().saturating_sub(1);
                if let Some(para) = self.stack.open.last_mut() {
                    if let OpenKind::Paragraph { lines, .. } = &mut para.kind {
                        lines.push(ParaLine {
                            source_start: cursor.source_start(),
                            content: cursor.rest_range(),
                            nl: line.end..line.line_end,
                        });
                    }
                    para.source.end = line.end;
                }
                self.stack.update_ancestors(para_idx, line.end);
                return idx + 1;
            }

            if leaf_table && all_containers_matched && self.push_table_row(&cursor, line) {
                return idx + 1;
            }

            if !closed_unmatched {
                self.stack.close_non_list(container_matched);
            }
            let src_start = cursor.source_start();
            self.stack.push_open(OpenBlock {
                source: src_start..line.end,
                kind: OpenKind::Paragraph {
                    lines: vec![ParaLine {
                        source_start: src_start,
                        content: cursor.rest_range(),
                        nl: line.end..line.line_end,
                    }],
                    ref_defs_done: false,
                },
            });
            return idx + 1;
        }
    }

    fn push_table_row(&mut self, cursor: &LineCursor<'a>, line: LineSpan) -> bool {
        let table_idx = self.stack.open.len().saturating_sub(1);
        let Some(OpenBlock {
            source,
            kind: OpenKind::Table { align, rows, .. },
        }) = self.stack.open.last_mut()
        else {
            return false;
        };
        let mut cells = split_row(self.source, cursor.rest_range(), Some(align.len()));
        let missing = align.len().saturating_sub(cells.len());
        let Some(left) = self.cells_left.checked_sub(missing) else {
            return false;
        };
        self.cells_left = left;
        cells.resize(align.len(), MappedText::new());
        rows.push(cells);
        source.end = line.end;
        self.stack.update_ancestors(table_idx, line.end);
        true
    }

    fn find_hidden_close(&mut self, open_idx: usize, container_count: usize) -> Option<usize> {
        if self.hidden_steps_left == 0 {
            return None;
        }
        let mut scan = open_idx + 1;
        'lines: while let Some(&line) = self.lines.get(scan) {
            let mut cursor = LineCursor::new(self.source, line);
            for block in self.stack.open.iter().take(container_count) {
                match &block.kind {
                    OpenKind::Quote { .. } | OpenKind::Callout { .. }
                        if cursor.indent() <= 3 && cursor.next_non_ws_byte() == Some(b'>') =>
                    {
                        advance_quote(&mut cursor);
                    }
                    OpenKind::List { .. } => {}
                    OpenKind::Item { padding, .. }
                        if cursor.is_blank() || cursor.indent() >= *padding =>
                    {
                        cursor.advance_cols(*padding);
                    }
                    _ => break 'lines,
                }
            }
            if match_hidden_line(&cursor) {
                return Some(scan);
            }
            scan += 1;
        }
        let steps = (scan - open_idx) * (container_count + 1);
        self.hidden_steps_left = self.hidden_steps_left.saturating_sub(steps);
        None
    }
}

fn advance_quote(cursor: &mut LineCursor<'_>) {
    cursor.advance_to_non_ws();
    cursor.advance_bytes(1);
    if matches!(
        cursor.source.as_bytes().get(cursor.byte),
        Some(b' ' | b'\t')
    ) && cursor.byte < cursor.end
    {
        cursor.advance_cols(1);
    }
}
