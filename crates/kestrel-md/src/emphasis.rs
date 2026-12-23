use crate::map::MappedText;
use crate::{Inline, MAX_DEPTH, Span};
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelimKind {
    Star,
    Under,
    Tilde,
    Equal,
}

impl DelimKind {
    pub fn byte(self) -> u8 {
        match self {
            Self::Star => b'*',
            Self::Under => b'_',
            Self::Tilde => b'~',
            Self::Equal => b'=',
        }
    }

    fn slot(self) -> usize {
        match self {
            Self::Star => 0,
            Self::Under => 1,
            Self::Tilde => 2,
            Self::Equal => 3,
        }
    }
}

pub enum NodeKind {
    Inline(Inline),
    Delim(DelimKind),
    Bracket(&'static str),
    Address(String),
    Empty,
}

pub struct Node {
    pub prev: Option<usize>,
    pub next: Option<usize>,
    pub buf: Range<usize>,
    pub depth: u8,
    pub kind: NodeKind,
}

pub struct DelimEntry {
    pub prev: Option<usize>,
    pub next: Option<usize>,
    pub node: usize,
    pub kind: DelimKind,
    pub orig_len: usize,
    pub count: usize,
    pub can_open: bool,
    pub can_close: bool,
    pub linked: bool,
}

pub struct Arena {
    pub nodes: Vec<Node>,
    pub head: Option<usize>,
    pub tail: Option<usize>,
    pub delims: Vec<DelimEntry>,
    pub delim_head: Option<usize>,
    pub delim_tail: Option<usize>,
    pub saturated: Vec<usize>,
}

impl Arena {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            head: None,
            tail: None,
            delims: Vec::new(),
            delim_head: None,
            delim_tail: None,
            saturated: Vec::new(),
        }
    }

    pub fn push_node(&mut self, buf: Range<usize>, depth: u8, kind: NodeKind) -> usize {
        let id = self.nodes.len();
        let prev = self.tail;
        self.nodes.push(Node {
            prev,
            next: None,
            buf,
            depth,
            kind,
        });
        if let Some(p) = prev {
            if let Some(node) = self.nodes.get_mut(p) {
                node.next = Some(id);
            }
        } else {
            self.head = Some(id);
        }
        self.tail = Some(id);
        id
    }

    pub fn insert_after(
        &mut self,
        after: Option<usize>,
        buf: Range<usize>,
        depth: u8,
        kind: NodeKind,
    ) {
        let id = self.nodes.len();
        let next = match after {
            Some(a) => self.nodes.get(a).and_then(|n| n.next),
            None => self.head,
        };
        self.nodes.push(Node {
            prev: after,
            next,
            buf,
            depth,
            kind,
        });
        if let Some(a) = after {
            if let Some(node) = self.nodes.get_mut(a) {
                node.next = Some(id);
            }
        } else {
            self.head = Some(id);
        }
        if let Some(n) = next {
            if let Some(node) = self.nodes.get_mut(n) {
                node.prev = Some(id);
            }
        } else {
            self.tail = Some(id);
        }
    }

    pub fn unlink_node(&mut self, id: usize) {
        let (prev, next) = match self.nodes.get(id) {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pn) = self.nodes.get_mut(p) {
                pn.next = next;
            }
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(nn) = self.nodes.get_mut(n) {
                nn.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        if let Some(node) = self.nodes.get_mut(id) {
            node.prev = None;
            node.next = None;
        }
    }

    pub fn push_delim(
        &mut self,
        node: usize,
        kind: DelimKind,
        count: usize,
        can_open: bool,
        can_close: bool,
    ) {
        let id = self.delims.len();
        let prev = self.delim_tail;
        self.delims.push(DelimEntry {
            prev,
            next: None,
            node,
            kind,
            orig_len: count,
            count,
            can_open,
            can_close,
            linked: true,
        });
        if let Some(p) = prev {
            if let Some(d) = self.delims.get_mut(p) {
                d.next = Some(id);
            }
        } else {
            self.delim_head = Some(id);
        }
        self.delim_tail = Some(id);
    }

    pub fn unlink_delim(&mut self, id: usize) {
        let (prev, next, linked) = match self.delims.get(id) {
            Some(d) => (d.prev, d.next, d.linked),
            None => return,
        };
        if !linked {
            return;
        }
        if let Some(p) = prev {
            if let Some(pd) = self.delims.get_mut(p) {
                pd.next = next;
            }
        } else {
            self.delim_head = next;
        }
        if let Some(n) = next {
            if let Some(nd) = self.delims.get_mut(n) {
                nd.prev = prev;
            }
        } else {
            self.delim_tail = prev;
        }
        if let Some(d) = self.delims.get_mut(id) {
            d.prev = None;
            d.next = None;
            d.linked = false;
        }
    }

    pub fn remove_delims_after(&mut self, bottom: Option<usize>) {
        let mut cur = match bottom {
            Some(b) => self.delims.get(b).and_then(|d| d.next),
            None => self.delim_head,
        };
        while let Some(id) = cur {
            let next = self.delims.get(id).and_then(|d| d.next);
            self.unlink_delim(id);
            cur = next;
        }
    }

    pub fn record_saturated(&mut self, buf_pos: usize) {
        if self.saturated.last().is_none_or(|&last| last < buf_pos) {
            self.saturated.push(buf_pos);
        } else {
            let idx = self.saturated.partition_point(|&p| p < buf_pos);
            if self.saturated.get(idx) != Some(&buf_pos) {
                self.saturated.insert(idx, buf_pos);
            }
        }
    }

    pub fn has_saturated_in(&self, lo: usize, hi: usize) -> bool {
        let idx = self.saturated.partition_point(|&p| p < lo);
        self.saturated.get(idx).is_some_and(|&p| p < hi)
    }

    pub fn collect_range(
        &mut self,
        first: Option<usize>,
        stop: Option<usize>,
        mapped: &MappedText,
        in_link: bool,
    ) -> (Vec<Inline>, u8) {
        let mut out: Vec<Inline> = Vec::new();
        let mut last_buf_end: Option<usize> = None;
        let mut max_depth = 0u8;
        let mut cur = first;
        while let Some(id) = cur {
            if Some(id) == stop {
                break;
            }
            let next = self.nodes.get(id).and_then(|n| n.next);
            self.unlink_node(id);
            let Some(node) = self.nodes.get_mut(id) else {
                cur = next;
                continue;
            };
            max_depth = max_depth.max(node.depth);
            let buf = node.buf.clone();
            let kind = std::mem::replace(&mut node.kind, NodeKind::Empty);
            let inline = match kind {
                NodeKind::Inline(inl) => Some(inl),
                NodeKind::Delim(dk) => {
                    let len = buf.end.saturating_sub(buf.start);
                    if len == 0 {
                        None
                    } else {
                        let s = std::iter::repeat_n(char::from(dk.byte()), len).collect();
                        Some(Inline {
                            source: mapped.map_range(buf.clone()),
                            span: Span::Text(s),
                        })
                    }
                }
                NodeKind::Bracket(s) => Some(Inline {
                    source: mapped.map_range(buf.clone()),
                    span: Span::Text(s.to_owned()),
                }),
                NodeKind::Address(url) => {
                    let source = mapped.map_range(buf.clone());
                    let text = Inline {
                        source: source.clone(),
                        span: Span::Text(url.clone()),
                    };
                    Some(if in_link {
                        text
                    } else {
                        Inline {
                            source,
                            span: Span::Link {
                                target: url,
                                title: String::new(),
                                text: vec![text],
                            },
                        }
                    })
                }
                NodeKind::Empty => None,
            };
            if let Some(inl) = inline {
                push_merged(&mut out, inl, &mut last_buf_end, buf);
            }
            cur = next;
        }
        (out, max_depth)
    }

    pub fn process_emphasis(
        &mut self,
        stack_bottom: Option<usize>,
        mapped: &MappedText,
        in_link: bool,
    ) {
        let min_idx = stack_bottom.map_or(0, |b| b + 1);
        let mut openers_bottom = [min_idx; 24];
        let mut closer = match stack_bottom {
            Some(b) => self.delims.get(b).and_then(|d| d.next),
            None => self.delim_head,
        };
        while let Some(c_idx) = closer {
            let (c_kind, c_orig, c_count, c_open, c_close, c_node, c_next) =
                match self.delims.get(c_idx) {
                    Some(d) => (
                        d.kind,
                        d.orig_len,
                        d.count,
                        d.can_open,
                        d.can_close,
                        d.node,
                        d.next,
                    ),
                    None => break,
                };
            if !c_close || c_count == 0 {
                closer = c_next;
                continue;
            }
            let key = c_kind.slot() * 6 + (c_orig % 3) * 2 + usize::from(c_open);
            let limit = openers_bottom.get(key).copied().unwrap_or(min_idx);
            let c_buf_start = self.nodes.get(c_node).map_or(0, |n| n.buf.start);
            let mut opener = self.delims.get(c_idx).and_then(|d| d.prev);
            let mut matched = None;
            while let Some(o_idx) = opener {
                if o_idx < limit {
                    break;
                }
                let Some(od) = self.delims.get(o_idx) else {
                    break;
                };
                if od.can_open && od.kind == c_kind && od.count > 0 {
                    let rule_ok = match c_kind {
                        DelimKind::Tilde | DelimKind::Equal => od.count == 2 && c_count == 2,
                        DelimKind::Star | DelimKind::Under => {
                            if (od.can_close || c_open) && (od.orig_len + c_orig) % 3 == 0 {
                                od.orig_len % 3 == 0 && c_orig % 3 == 0
                            } else {
                                true
                            }
                        }
                    };
                    if rule_ok {
                        let o_buf_end = self.nodes.get(od.node).map_or(0, |n| n.buf.end);
                        if self.has_saturated_in(o_buf_end, c_buf_start) {
                            break;
                        }
                        matched = Some(o_idx);
                        break;
                    }
                }
                opener = od.prev;
            }
            let Some(o_idx) = matched else {
                if let Some(slot) = openers_bottom.get_mut(key) {
                    *slot = (*slot).max(c_idx);
                }
                if !c_open {
                    self.unlink_delim(c_idx);
                }
                closer = c_next;
                continue;
            };
            let (o_node, o_count) = match self.delims.get(o_idx) {
                Some(od) => (od.node, od.count),
                None => {
                    closer = c_next;
                    continue;
                }
            };
            let use_delims = match c_kind {
                DelimKind::Tilde | DelimKind::Equal => 2,
                DelimKind::Star | DelimKind::Under => {
                    if o_count >= 2 && c_count >= 2 {
                        2
                    } else {
                        1
                    }
                }
            };
            let first_child = self.nodes.get(o_node).and_then(|n| n.next);
            let (children, inner_depth) =
                self.collect_range(first_child, Some(c_node), mapped, in_link);
            let new_depth = inner_depth.saturating_add(1);
            let o_used_start = self
                .nodes
                .get(o_node)
                .map_or(0, |n| n.buf.end.saturating_sub(use_delims));
            let c_used_end = self
                .nodes
                .get(c_node)
                .map_or(0, |n| n.buf.start.saturating_add(use_delims));
            let wrap_buf = o_used_start..c_used_end;
            let wrap_source = mapped.map_range(wrap_buf.clone());
            let span = match c_kind {
                DelimKind::Tilde => Span::Strike(children),
                DelimKind::Equal => Span::Highlight(children),
                DelimKind::Star | DelimKind::Under => {
                    if use_delims == 2 {
                        Span::Strong(children)
                    } else {
                        Span::Emphasis(children)
                    }
                }
            };
            self.insert_after(
                Some(o_node),
                wrap_buf.clone(),
                new_depth,
                NodeKind::Inline(Inline {
                    source: wrap_source,
                    span,
                }),
            );
            if usize::from(new_depth) >= MAX_DEPTH {
                self.record_saturated(wrap_buf.start);
            }
            let mut mid = self.delims.get(o_idx).and_then(|d| d.next);
            while let Some(m_idx) = mid {
                if m_idx == c_idx {
                    break;
                }
                let next_mid = self.delims.get(m_idx).and_then(|d| d.next);
                self.unlink_delim(m_idx);
                mid = next_mid;
            }
            if let Some(od) = self.delims.get_mut(o_idx) {
                od.count = od.count.saturating_sub(use_delims);
            }
            if let Some(on) = self.nodes.get_mut(o_node) {
                on.buf.end = on.buf.end.saturating_sub(use_delims);
            }
            if self.delims.get(o_idx).is_some_and(|d| d.count == 0) {
                self.unlink_delim(o_idx);
                self.unlink_node(o_node);
            }
            if let Some(cd) = self.delims.get_mut(c_idx) {
                cd.count = cd.count.saturating_sub(use_delims);
            }
            if let Some(cn) = self.nodes.get_mut(c_node) {
                cn.buf.start = cn.buf.start.saturating_add(use_delims);
            }
            if self.delims.get(c_idx).is_some_and(|d| d.count == 0) {
                self.unlink_delim(c_idx);
                self.unlink_node(c_node);
                closer = c_next;
            }
        }
        self.remove_delims_after(stack_bottom);
    }
}

pub fn push_merged(
    out: &mut Vec<Inline>,
    inl: Inline,
    last_buf_end: &mut Option<usize>,
    buf: Range<usize>,
) {
    if let Span::Text(ref new_text) = inl.span {
        if new_text.is_empty() {
            return;
        }
        if *last_buf_end == Some(buf.start)
            && let Some(prev) = out.last_mut()
            && let Span::Text(ref mut prev_text) = prev.span
        {
            prev_text.push_str(new_text);
            prev.source.end = inl.source.end.max(prev.source.end);
            *last_buf_end = Some(buf.end);
            return;
        }
    }
    *last_buf_end = Some(buf.end);
    out.push(inl);
}
