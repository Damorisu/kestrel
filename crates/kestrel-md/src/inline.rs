use crate::emphasis::{Arena, DelimKind, NodeKind};
use crate::entity::decode_entity;
use crate::link::{
    LinkDefs, parse_destination, parse_label, parse_title, skip_ws_one_nl, valid_shortcut_label,
};
use crate::map::MappedText;
use crate::scan::{
    BacktickIndex, classify_delim, scan_autolink, scan_bare_url, scan_tag, scan_wikilink,
};
use crate::unicode::replace_nul;
use crate::{Inline, MAX_DEPTH, Span};
use std::ops::Range;

type Resolved = (usize, String, String, Option<Range<usize>>);

struct Bracket {
    node: usize,
    buf_pos: usize,
    delim_bottom: Option<usize>,
    is_image: bool,
    active: bool,
}

pub fn parse_inlines(mapped: &MappedText, defs: &LinkDefs) -> Vec<Inline> {
    let trimmed = trim_inline_ends(mapped);
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut parser = InlineParser::new(&trimmed, defs);
    parser.run()
}

fn trim_inline_ends(mapped: &MappedText) -> MappedText {
    let bytes = mapped.as_str().as_bytes();
    let mut start = 0;
    let mut end = bytes.len();
    while start < end && matches!(bytes.get(start), Some(b' ' | b'\t')) {
        start += 1;
    }
    while end > start && matches!(bytes.get(end - 1), Some(b' ' | b'\t')) {
        end -= 1;
    }
    mapped.subslice(start..end)
}

struct InlineParser<'a> {
    mapped: &'a MappedText,
    s: &'a str,
    bytes: &'a [u8],
    defs: &'a LinkDefs,
    pos: usize,
    arena: Arena,
    brackets: Vec<Bracket>,
    active_links: Vec<usize>,
    backticks: Option<BacktickIndex>,
    no_percent_close: bool,
    last_rparen: Option<Option<usize>>,
}

impl<'a> InlineParser<'a> {
    fn new(mapped: &'a MappedText, defs: &'a LinkDefs) -> Self {
        let s = mapped.as_str();
        Self {
            mapped,
            s,
            bytes: s.as_bytes(),
            defs,
            pos: 0,
            arena: Arena::new(),
            brackets: Vec::new(),
            active_links: Vec::new(),
            backticks: None,
            no_percent_close: false,
            last_rparen: None,
        }
    }

    fn run(&mut self) -> Vec<Inline> {
        while self.pos < self.bytes.len() {
            let Some(&b) = self.bytes.get(self.pos) else {
                break;
            };
            match b {
                b'\\' => self.parse_backslash(),
                b'`' => self.parse_backticks(),
                b'%' if self.bytes.get(self.pos + 1) == Some(&b'%') => self.parse_hidden(),
                b'&' => self.parse_entity(),
                b'<' => self.parse_autolink(),
                b'\n' => self.parse_newline(self.pos, 0),
                b' ' => self.parse_spaces(),
                b'*' | b'_' | b'~' | b'=' => self.parse_delim(b),
                b'!' => self.parse_bang(),
                b'[' => self.parse_open_bracket(),
                b']' => self.parse_close_bracket(),
                b'#' => self.parse_tag(),
                b'h' => self.parse_bare_url(),
                _ => self.parse_text_chunk(),
            }
        }
        self.arena.process_emphasis(None, self.mapped, false);
        let head = self.arena.head;
        let (out, _) = self.arena.collect_range(head, None, self.mapped, false);
        out
    }

    fn deactivate_links(&mut self) {
        for idx in self.active_links.drain(..) {
            if let Some(b) = self.brackets.get_mut(idx) {
                b.active = false;
            }
        }
    }

    fn push_text(&mut self, start: usize, end: usize, text: String) {
        let inl = Inline {
            source: self.mapped.map_range(start..end),
            span: Span::Text(replace_nul(&text)),
        };
        self.arena.push_node(start..end, 0, NodeKind::Inline(inl));
    }

    fn parse_backslash(&mut self) {
        let start = self.pos;
        if let Some(&next) = self.bytes.get(start + 1) {
            if next == b'\n' {
                let mut end = start + 2;
                while matches!(self.bytes.get(end), Some(b' ' | b'\t')) {
                    end += 1;
                }
                let inl = Inline {
                    source: self.mapped.map_range(start..end),
                    span: Span::Break,
                };
                self.arena.push_node(start..end, 0, NodeKind::Inline(inl));
                self.pos = end;
                return;
            }
            if next.is_ascii_punctuation() {
                self.push_text(start, start + 2, char::from(next).to_string());
                self.pos = start + 2;
                return;
            }
        }
        self.push_text(start, start + 1, "\\".to_owned());
        self.pos = start + 1;
    }

    fn parse_backticks(&mut self) {
        let start = self.pos;
        let mut end = start;
        while self.bytes.get(end) == Some(&b'`') {
            end += 1;
        }
        let len = end - start;
        let index = self
            .backticks
            .get_or_insert_with(|| BacktickIndex::build(self.bytes, start));
        if let Some(close_start) = index.find_next(len, end) {
            let close_end = close_start + len;
            let raw = self.s.get(end..close_start).unwrap_or_default();
            let mut code = String::with_capacity(raw.len());
            for ch in raw.chars() {
                match ch {
                    '\n' => code.push(' '),
                    '\0' => code.push('\u{FFFD}'),
                    _ => code.push(ch),
                }
            }
            if code.len() >= 2
                && code.starts_with(' ')
                && code.ends_with(' ')
                && code.bytes().any(|b| b != b' ')
            {
                code = code.get(1..code.len() - 1).unwrap_or_default().to_owned();
            }
            let inl = Inline {
                source: self.mapped.map_range(start..close_end),
                span: Span::Code(code),
            };
            self.arena
                .push_node(start..close_end, 0, NodeKind::Inline(inl));
            self.pos = close_end;
        } else {
            let s = self.s.get(start..end).unwrap_or_default().to_owned();
            self.push_text(start, end, s);
            self.pos = end;
        }
    }

    fn parse_hidden(&mut self) {
        let start = self.pos;
        if !self.no_percent_close
            && let Some(rest) = self.s.get(start + 2..)
            && let Some(rel) = rest.find("%%")
        {
            self.pos = start + 2 + rel + 2;
            return;
        }
        self.no_percent_close = true;
        self.push_text(start, start + 2, "%%".to_owned());
        self.pos = start + 2;
    }

    fn parse_entity(&mut self) {
        let start = self.pos;
        if let Some(rest) = self.s.get(start..)
            && let Some((consumed, ch)) = decode_entity(rest)
        {
            self.push_text(start, start + consumed, ch.to_string());
            self.pos = start + consumed;
            return;
        }
        self.push_text(start, start + 1, "&".to_owned());
        self.pos = start + 1;
    }

    fn parse_autolink(&mut self) {
        let start = self.pos;
        if let Some((end, target, label)) = scan_autolink(self.s, start) {
            let inner = start + 1..end - 1;
            let text_inl = Inline {
                source: self.mapped.map_range(inner),
                span: Span::Text(label),
            };
            let link_inl = Inline {
                source: self.mapped.map_range(start..end),
                span: Span::Link {
                    target,
                    title: String::new(),
                    text: vec![text_inl],
                },
            };
            self.arena
                .push_node(start..end, 1, NodeKind::Inline(link_inl));
            self.deactivate_links();
            self.pos = end;
            return;
        }
        self.push_text(start, start + 1, "<".to_owned());
        self.pos = start + 1;
    }

    fn parse_spaces(&mut self) {
        let start = self.pos;
        let mut end = start;
        while self.bytes.get(end) == Some(&b' ') {
            end += 1;
        }
        if self.bytes.get(end) == Some(&b'\n') {
            self.parse_newline(start, end - start);
        } else {
            let s = self.s.get(start..end).unwrap_or_default().to_owned();
            self.push_text(start, end, s);
            self.pos = end;
        }
    }

    fn parse_newline(&mut self, start: usize, spaces: usize) {
        let mut end = start + spaces + 1;
        while matches!(self.bytes.get(end), Some(b' ' | b'\t')) {
            end += 1;
        }
        let span = if spaces >= 2 { Span::Break } else { Span::Soft };
        let inl = Inline {
            source: self.mapped.map_range(start..end),
            span,
        };
        self.arena.push_node(start..end, 0, NodeKind::Inline(inl));
        self.pos = end;
    }

    fn parse_delim(&mut self, byte: u8) {
        let start = self.pos;
        let mut end = start;
        while self.bytes.get(end) == Some(&byte) {
            end += 1;
        }
        let count = end - start;
        let kind = match byte {
            b'*' => DelimKind::Star,
            b'_' => DelimKind::Under,
            b'~' => DelimKind::Tilde,
            _ => DelimKind::Equal,
        };
        if matches!(kind, DelimKind::Tilde | DelimKind::Equal) && count != 2 {
            let s = self.s.get(start..end).unwrap_or_default().to_owned();
            self.push_text(start, end, s);
            self.pos = end;
            return;
        }
        let (can_open, can_close) = classify_delim(self.s, start, end, kind);
        if !can_open && !can_close {
            let s = self.s.get(start..end).unwrap_or_default().to_owned();
            self.push_text(start, end, s);
            self.pos = end;
            return;
        }
        let node = self.arena.push_node(start..end, 0, NodeKind::Delim(kind));
        self.arena
            .push_delim(node, kind, count, can_open, can_close);
        self.pos = end;
    }

    fn parse_bang(&mut self) {
        let start = self.pos;
        if self.bytes.get(start + 1) == Some(&b'[') {
            if self.bytes.get(start + 2) == Some(&b'[')
                && let Some((end, wiki)) = scan_wikilink(self.s, start + 1, true)
            {
                let inl = Inline {
                    source: self.mapped.map_range(start..end),
                    span: wiki,
                };
                self.arena.push_node(start..end, 0, NodeKind::Inline(inl));
                self.pos = end;
                return;
            }
            let node = self
                .arena
                .push_node(start..start + 2, 0, NodeKind::Bracket("!["));
            self.brackets.push(Bracket {
                node,
                buf_pos: start,
                delim_bottom: self.arena.delim_tail,
                is_image: true,
                active: true,
            });
            self.pos = start + 2;
            return;
        }
        self.push_text(start, start + 1, "!".to_owned());
        self.pos = start + 1;
    }

    fn parse_open_bracket(&mut self) {
        let start = self.pos;
        if self.bytes.get(start + 1) == Some(&b'[')
            && let Some((end, wiki)) = scan_wikilink(self.s, start, false)
        {
            let inl = Inline {
                source: self.mapped.map_range(start..end),
                span: wiki,
            };
            self.arena.push_node(start..end, 0, NodeKind::Inline(inl));
            self.pos = end;
            return;
        }
        let node = self
            .arena
            .push_node(start..start + 1, 0, NodeKind::Bracket("["));
        let b_idx = self.brackets.len();
        self.brackets.push(Bracket {
            node,
            buf_pos: start,
            delim_bottom: self.arena.delim_tail,
            is_image: false,
            active: true,
        });
        self.active_links.push(b_idx);
        self.pos = start + 1;
    }

    fn parse_close_bracket(&mut self) {
        let close_pos = self.pos;
        let Some(opener) = self.brackets.pop() else {
            self.push_text(close_pos, close_pos + 1, "]".to_owned());
            self.pos = close_pos + 1;
            return;
        };
        if !opener.is_image && self.active_links.last() == Some(&self.brackets.len()) {
            self.active_links.pop();
        }
        if !opener.active {
            self.push_text(close_pos, close_pos + 1, "]".to_owned());
            self.pos = close_pos + 1;
            return;
        }
        let after_bracket = close_pos + 1;
        let Some((end_pos, target, title, written)) =
            self.try_resolve_link(&opener, close_pos, after_bracket)
        else {
            self.push_text(close_pos, close_pos + 1, "]".to_owned());
            self.pos = close_pos + 1;
            return;
        };
        self.arena
            .process_emphasis(opener.delim_bottom, self.mapped, true);
        let open_end = opener.buf_pos + if opener.is_image { 2 } else { 1 };
        if self.arena.has_saturated_in(open_end, close_pos) {
            self.push_text(close_pos, close_pos + 1, "]".to_owned());
            self.pos = close_pos + 1;
            return;
        }
        if let Some(written) = written {
            self.defs.written(self.mapped.map_range(written));
        }
        let first_child = self.arena.nodes.get(opener.node).and_then(|n| n.next);
        let (children, inner_depth) =
            self.arena
                .collect_range(first_child, None, self.mapped, true);
        let new_depth = inner_depth.saturating_add(1);
        let span = if opener.is_image {
            Span::Image {
                target,
                title,
                alt: children,
            }
        } else {
            Span::Link {
                target,
                title,
                text: children,
            }
        };
        let wrap_buf = opener.buf_pos..end_pos;
        let inl = Inline {
            source: self.mapped.map_range(wrap_buf.clone()),
            span,
        };
        let prev_of_opener = self.arena.nodes.get(opener.node).and_then(|n| n.prev);
        self.arena.unlink_node(opener.node);
        self.arena.insert_after(
            prev_of_opener,
            wrap_buf.clone(),
            new_depth,
            NodeKind::Inline(inl),
        );
        if usize::from(new_depth) >= MAX_DEPTH {
            self.arena.record_saturated(wrap_buf.start);
        }
        if !opener.is_image {
            self.deactivate_links();
        }
        self.pos = end_pos;
    }

    fn try_resolve_link(
        &mut self,
        opener: &Bracket,
        close_pos: usize,
        after: usize,
    ) -> Option<Resolved> {
        if self.bytes.get(after) == Some(&b'(')
            && let Some(res) = self.parse_inline_link(after)
        {
            return Some(res);
        }
        if let Some((end, label)) = parse_label(self.s, after) {
            let (target, title) = self.defs.resolve(&label)?;
            return Some((end, target, title, None));
        }
        let collapsed = self
            .s
            .get(after..)
            .is_some_and(|rest| rest.starts_with("[]"));
        let end = if collapsed { after + 2 } else { after };
        let inner_start = opener.buf_pos + if opener.is_image { 2 } else { 1 };
        let label = self.s.get(inner_start..close_pos)?;
        if !valid_shortcut_label(label) {
            return None;
        }
        let (target, title) = self.defs.resolve(label)?;
        Some((end, target, title, None))
    }

    fn parse_inline_link(&mut self, open_paren: usize) -> Option<Resolved> {
        let last_rp = *self
            .last_rparen
            .get_or_insert_with(|| self.bytes.iter().rposition(|&b| b == b')'));
        if last_rp.is_none_or(|rp| rp <= open_paren) {
            return None;
        }
        let p = skip_ws_one_nl(self.bytes, open_paren + 1);
        if self.bytes.get(p) == Some(&b')') {
            return Some((p + 1, String::new(), String::new(), None));
        }
        let (after_dest, target) = parse_destination(self.s, p)?;
        let written = Some(p..after_dest);
        let after_ws = skip_ws_one_nl(self.bytes, after_dest);
        if self.bytes.get(after_ws) == Some(&b')') {
            return Some((after_ws + 1, target, String::new(), written));
        }
        if after_ws > after_dest
            && let Some((after_title, title)) = parse_title(self.s, after_ws)
        {
            let end_ws = skip_ws_one_nl(self.bytes, after_title);
            if self.bytes.get(end_ws) == Some(&b')') {
                return Some((end_ws + 1, target, title, written));
            }
        }
        None
    }

    fn parse_tag(&mut self) {
        let start = self.pos;
        if let Some((end, tag)) = scan_tag(self.s, start) {
            let inl = Inline {
                source: self.mapped.map_range(start..end),
                span: Span::Tag(tag),
            };
            self.arena.push_node(start..end, 0, NodeKind::Inline(inl));
            self.pos = end;
            return;
        }
        self.push_text(start, start + 1, "#".to_owned());
        self.pos = start + 1;
    }

    fn parse_bare_url(&mut self) {
        let start = self.pos;
        let Some((prefix_len, end, url)) = scan_bare_url(self.s, start) else {
            self.parse_text_chunk();
            return;
        };
        if end > start + prefix_len {
            self.arena.push_node(start..end, 1, NodeKind::Address(url));
            self.pos = end;
            return;
        }
        let s = self
            .s
            .get(start..start + prefix_len)
            .unwrap_or_default()
            .to_owned();
        self.push_text(start, start + prefix_len, s);
        self.pos = start + prefix_len;
    }

    fn parse_text_chunk(&mut self) {
        let start = self.pos;
        let first_len = self
            .s
            .get(start..)
            .and_then(|r| r.chars().next())
            .map_or(1, char::len_utf8);
        let mut end = start + first_len;
        while let Some(&b) = self.bytes.get(end) {
            if matches!(
                b,
                b'\\'
                    | b'`'
                    | b'%'
                    | b'&'
                    | b'<'
                    | b'\n'
                    | b' '
                    | b'*'
                    | b'_'
                    | b'~'
                    | b'='
                    | b'!'
                    | b'['
                    | b']'
                    | b'#'
                    | b'h'
            ) {
                break;
            }
            let ch_len = self
                .s
                .get(end..)
                .and_then(|r| r.chars().next())
                .map_or(1, char::len_utf8);
            end += ch_len;
        }
        let chunk = self.s.get(start..end).unwrap_or_default().to_owned();
        self.push_text(start, end, chunk);
        self.pos = end;
    }
}
