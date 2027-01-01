use super::{counted, deed, ended, judged, length};
use crate::note::{Pick, column, shorten};
use crate::page::{Item, Page, draw};
use kestrel_proto::{Act, Deed, Moment, Timeline};
use kestrel_ui::{
    Builder, Command, Event, Id, Measure, Point, PointerButton, PointerKind, Rect, Result, Role,
    Scroll, Size, Theme, ax, exposed, is_hidden,
};

const TOP: f64 = 20.0;
const BOTTOM: f64 = 24.0;
const GAP: f64 = 14.0;
const CLOSE: f64 = 2.0;
const HEAD: f64 = 22.0;
const STEP: f64 = 48.0;
const MOST: usize = 2_000;
const HEAVIEST: usize = 8 << 20;
const DROPPED: usize = 500;
const PEEK: usize = 8;

struct Block {
    moment: Moment,
    outcome: Option<Act>,
    joined: bool,
    open: Option<bool>,
    dense: bool,
    laid: Option<(Vec<Item>, f64)>,
    y: f64,
}

#[derive(Default)]
pub(crate) struct Feed {
    pub(crate) raw: bool,
    root: String,
    first: u64,
    blocks: Vec<Block>,
    width: f64,
    height: f64,
    scroll: Scroll,
    away: bool,
    held: bool,
    lost: f64,
    bytes: usize,
    pressed: Option<usize>,
}

const fn weight(act: &Act) -> usize {
    match act {
        Act::Told(text)
        | Act::Said(text)
        | Act::Thought(text)
        | Act::Trouble(text)
        | Act::Returned { text, .. } => text.len(),
        Act::Called { what, .. } => what.len(),
        Act::Changed { patch, .. } => patch.len(),
        Act::Asked(ask) => ask.what.len() + ask.detail.len(),
        Act::Settled { .. } | Act::Turned { .. } => 0,
    }
}

fn inside<'a>(root: &str, deed: Deed, what: &'a str) -> &'a str {
    let is_path = matches!(deed, Deed::Read | Deed::Write);
    let short = what.strip_prefix(root).filter(|_| is_path);
    short.unwrap_or(what)
}

fn first_line(text: &str) -> String {
    let mut lines = text.lines();
    let line = shorten(lines.next().unwrap_or_default());
    let more = lines.next().is_some();
    if more { format!("{line} …") } else { line }
}

fn tail(text: &str) -> String {
    let lines: Vec<_> = text.lines().collect();
    let from = lines.len().saturating_sub(PEEK);
    lines.get(from..).unwrap_or_default().join("\n")
}

impl Block {
    const fn is_row(&self) -> bool {
        !matches!(self.moment.act, Act::Told(_) | Act::Said(_))
    }

    fn state(&self) -> (String, Role) {
        let told = |text: &str| (text.to_owned(), Role::Muted);
        match (&self.moment.act, &self.outcome) {
            (Act::Asked(_), None) => ("기다리는 중".to_owned(), Role::Text),
            (_, Some(Act::Settled { allowed, judge, .. })) => told(judged(*allowed, *judge)),
            (
                _,
                Some(Act::Returned {
                    failed: true, text, ..
                }),
            ) if text.is_empty() => told("중단됨"),
            (_, Some(Act::Returned { failed: true, .. })) => ("실패".to_owned(), Role::Danger),
            (Act::Called { deed, .. }, Some(Act::Returned { text, .. })) => match deed {
                _ if text.is_empty() => told("끝"),
                Deed::Read => told(text),
                _ => told(&format!("{}줄", text.lines().count())),
            },
            (_, Some(Act::Changed { added, removed, .. })) => told(&format!("+{added} −{removed}")),
            _ => told(""),
        }
    }

    fn detail(&self) -> Option<(String, bool)> {
        let is_open = self.open.unwrap_or(false);
        let whole = |what: &str| what.lines().nth(1).map(|_| exposed(what));
        match (&self.moment.act, &self.outcome) {
            (Act::Thought(text), _) if is_open => Some((text.clone(), false)),
            (Act::Asked(ask), outcome)
                if self
                    .open
                    .unwrap_or(outcome.is_none() && !ask.detail.is_empty()) =>
            {
                let text = format!("{}\n{}", ask.what, ask.detail);
                Some((exposed(text.trim_end()), ask.deed == Deed::Write))
            }
            (Act::Called { .. }, Some(Act::Returned { text, failed, .. }))
                if *failed && self.open.is_none() && !text.is_empty() =>
            {
                Some((tail(text), false))
            }
            (Act::Called { what, .. }, outcome) if is_open => {
                let (text, is_patch) = match outcome {
                    Some(Act::Returned { text, .. }) => (text.as_str(), false),
                    Some(Act::Changed { patch, .. }) => (patch.as_str(), true),
                    _ => ("", false),
                };
                let parts = [whole(what).unwrap_or_default(), text.to_owned()];
                let parts = parts.into_iter().filter(|part| !part.is_empty());
                let text = parts.collect::<Vec<_>>().join("\n\n");
                (!text.is_empty()).then_some((text, is_patch))
            }
            _ => None,
        }
    }

    fn lay(&mut self, (root, raw): (&str, bool), width: f64, measure: &dyn Measure) -> Result<()> {
        let known = |_: &Pick| true;
        let mut page = Page::new(&known, measure);
        let (state, tone) = self.state();
        let state = (state.as_str(), tone);
        match &self.moment.act {
            Act::Told(text) => page.quote(text, width)?,
            Act::Said(text) if raw => page.sheet(&exposed(text), false, width)?,
            Act::Said(text) => page.markdown(text, width)?,
            Act::Trouble(text) => page.small(text, Role::Danger, width)?,
            Act::Thought(text) => page.row("생각", &first_line(text), state, width)?,
            Act::Called {
                deed: kind,
                what,
                call,
            } => {
                let what = exposed(inside(root, *kind, what));
                let title = if *kind == Deed::Write && call.starts_with("note-") {
                    "쓰기"
                } else {
                    deed(*kind)
                };
                page.row(title, &first_line(&what), state, width)?;
            }
            Act::Asked(ask) => {
                let what = exposed(inside(root, ask.deed, &ask.what));
                page.row("허용 요청", &first_line(&what), state, width)?;
            }
            Act::Returned { text, .. } => page.row("결과", &first_line(text), state, width)?,
            Act::Changed { path, .. } => page.row("변경", path, state, width)?,
            Act::Settled { .. } => page.row("허용 요청", "", state, width)?,
            Act::Turned {
                end,
                input,
                output,
                took,
            } => {
                let tokens = match input.saturating_add(*output) {
                    0 => String::new(),
                    tokens => format!(" · 토큰 {}", counted(tokens)),
                };
                let told = format!("{} · {}{tokens}", ended(*end), length(*took));
                page.small(&told, Role::Muted, width)?;
            }
        }
        let detail = self.detail();
        self.dense = self.is_row() && detail.is_none();
        if let Some((text, is_patch)) = detail {
            page.sheet(&text, is_patch, width)?;
        }
        self.laid = Some((page.items, page.y));
        Ok(())
    }
}

impl Feed {
    pub(crate) fn within(folder: &str) -> Self {
        Self {
            root: format!("{folder}/"),
            ..Self::default()
        }
    }

    pub(crate) fn take(&mut self, timeline: Timeline) -> bool {
        let next = self.first + self.blocks.len() as u64;
        if self.blocks.is_empty() {
            self.first = timeline.first;
        } else if timeline.first > next {
            return false;
        }
        let known = match self.blocks.is_empty() {
            true => 0,
            false => next.saturating_sub(timeline.first),
        };
        let known = usize::try_from(known).unwrap_or(usize::MAX);
        for moment in timeline.moments.into_iter().skip(known) {
            self.push(moment);
        }
        self.trim();
        true
    }

    pub(crate) fn restart(&mut self, timeline: Timeline) {
        self.blocks.clear();
        self.bytes = 0;
        self.pressed = None;
        self.take(timeline);
    }

    fn trim(&mut self) {
        if self.blocks.len() <= MOST && self.bytes <= HEAVIEST {
            return;
        }
        let dropped = DROPPED.min(self.blocks.len() / 2);
        let gone = self.blocks.drain(..dropped);
        self.bytes -= gone.map(|block| weight(&block.moment.act)).sum::<usize>();
        self.first += dropped as u64;
        self.pressed = None;
        let mut kept = self.blocks.iter();
        let kept = kept.find(|block| !block.joined && block.laid.is_some());
        self.lost += kept.map_or(0.0, |block| block.y - TOP);
    }

    fn push(&mut self, moment: Moment) {
        let answers = |block: &&mut Block| match (&block.moment.act, &moment.act) {
            (Act::Called { call: asked, .. }, Act::Returned { call, .. })
            | (Act::Called { call: asked, .. }, Act::Changed { call, .. }) => asked == call,
            (Act::Asked(asked), Act::Settled { ask, .. }) => asked.id == *ask,
            _ => false,
        };
        let asked = self.blocks.iter_mut().rev().find(answers);
        let joined = asked.is_some();
        if let Some(asked) = asked {
            asked.outcome = Some(moment.act.clone());
            asked.laid = None;
        }
        self.bytes += weight(&moment.act);
        self.blocks.push(Block {
            moment,
            outcome: None,
            joined,
            open: None,
            dense: false,
            laid: None,
            y: 0.0,
        });
    }

    pub(crate) fn lay(&mut self, area: Rect, measure: &dyn Measure) -> Result<()> {
        let width = column(area)?.w();
        if self.width != width {
            self.blocks.iter_mut().for_each(|block| block.laid = None);
            self.width = width;
        }
        let (mut y, mut before) = (TOP, None);
        for block in self.blocks.iter_mut().filter(|block| !block.joined) {
            if block.laid.is_none() {
                block.lay((&self.root, self.raw), width, measure)?;
            }
            let is_row = block.is_row();
            y += match before {
                None => 0.0,
                Some(true) if is_row => CLOSE,
                Some(_) => GAP,
            };
            block.y = y;
            y += block.laid.as_ref().map_or(0.0, |(_, height)| *height);
            before = Some(block.dense);
        }
        self.height = y + BOTTOM;
        let lost = std::mem::take(&mut self.lost);
        self.scroll.move_by(0.0, -lost)?;
        let content = Size::new(0.0, self.height)?;
        self.scroll.resize(content, area.size())?;
        if std::mem::take(&mut self.held) {
            self.settle(area);
        } else if !self.away {
            self.scroll.move_by(0.0, self.height)?;
        }
        Ok(())
    }

    fn settle(&mut self, area: Rect) {
        self.away = self.scroll.position().y() + area.h() < self.height - 1.0;
    }

    fn head(&self, at: Point, area: Rect) -> Option<usize> {
        let y = at.y() - area.y() + self.scroll.position().y();
        let under = |block: &Block| {
            !block.joined && block.is_row() && (block.y..block.y + HEAD).contains(&y)
        };
        area.contains(at)
            .then(|| self.blocks.iter().position(under))?
    }

    pub(crate) fn event(&mut self, event: &Event, area: Rect) -> Result<()> {
        match event {
            Event::Wheel(wheel) => {
                self.scroll.wheel(wheel, STEP)?;
                self.settle(area);
            }
            Event::Key(key) => {
                self.scroll.key(key, STEP)?;
                self.settle(area);
            }
            Event::Pointer(pointer) if pointer.button() == Some(PointerButton::Left) => {
                let under = self.head(pointer.position(), area);
                match pointer.kind() {
                    PointerKind::Down => self.pressed = under,
                    PointerKind::Up => {
                        let pressed = self.pressed.take();
                        let at = under.filter(|_| pressed == under);
                        if let Some(block) = at.and_then(|at| self.blocks.get_mut(at)) {
                            let is_open = block.detail().is_some();
                            block.open = Some(!is_open);
                            block.laid = None;
                            self.held = true;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let column = column(area)?;
        let top = self.scroll.position().y();
        out.push(Command::PushClip(area))?;
        for block in self.blocks.iter().filter(|block| !block.joined) {
            let Some((items, height)) = &block.laid else {
                continue;
            };
            if block.y + height < top || block.y > top + area.h() {
                continue;
            }
            let origin = Point::new(column.x(), area.y() + block.y - top)?;
            let view = Rect::new(area.x() - column.x(), top - block.y, area.w(), area.h())?;
            draw(items, origin, view, theme, measure, out)?;
        }
        self.scroll.paint(area, theme, out)?;
        out.push(Command::PopClip)
    }

    pub(crate) fn ax_rows(&self, area: Rect, area_id: Id) -> Result<Vec<ax::Node>> {
        const BUFFER: usize = 32;
        const DETAIL_TAG: u64 = 1 << 40;
        let column = column(area)?;
        let top = self.scroll.position().y();
        let bottom = top + area.h();
        let entries: Vec<(usize, &Block)> = self
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| !block.joined)
            .collect();
        let total = entries.len();
        if total == 0 {
            return Ok(Vec::new());
        }
        let mut vis_start = None;
        let mut vis_end = 0usize;
        for (pos, (_, block)) in entries.iter().enumerate() {
            let height = block.laid.as_ref().map_or(HEAD, |(_, h)| *h);
            if block.y + height >= top && block.y <= bottom {
                vis_start.get_or_insert(pos);
                vis_end = pos + 1;
            }
        }
        let (vis_start, vis_end) = match vis_start {
            Some(start) => (start, vis_end),
            None => (total.saturating_sub(1), total),
        };
        let start = vis_start.saturating_sub(BUFFER);
        let end = (vis_end + BUFFER).min(total);
        let mut nodes = Vec::with_capacity(end - start);
        for pos in start..end {
            let Some(&(raw_idx, block)) = entries.get(pos) else {
                continue;
            };
            let height = block.laid.as_ref().map_or(HEAD, |(_, h)| *h);
            let rect = Rect::new(column.x(), area.y() + block.y - top, column.w(), height)?
                .intersect(area)
                .unwrap_or(Rect::ZERO);
            let (label, value, extra) = block.ax_summary(&self.root, self.raw);
            let key = ax::Key::new(area_id, raw_idx as u64 + 1);
            let mut node =
                ax::Node::new(key, ax::Role::Row, label, rect).place(Some((pos + 1, total)));
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                node = node.value(value);
            }
            if block.is_collapsible() {
                node = node.open(Some(block.detail().is_some()));
            }
            let mut children = Vec::new();
            let mut sub = 0u64;
            for chunk in extra {
                let sub_key = ax::Key::new(area_id, DETAIL_TAG | ((raw_idx as u64) << 12) | sub);
                sub += 1;
                children.push(ax::Node::new(sub_key, ax::Role::Text, chunk, rect));
            }
            if let Some((detail, _)) = block.detail() {
                for chunk in split_ax_text(&clean_ax_text(&detail)).into_iter().take(16) {
                    let sub_key =
                        ax::Key::new(area_id, DETAIL_TAG | ((raw_idx as u64) << 12) | sub);
                    sub += 1;
                    children.push(ax::Node::new(sub_key, ax::Role::Text, chunk, rect));
                }
            }
            if !children.is_empty() {
                node = node.children(children);
            }
            nodes.push(node);
        }
        Ok(nodes)
    }

    pub(crate) fn ax_toggle(&mut self, item: u64, want: Option<bool>) -> bool {
        const DETAIL_TAG: u64 = 1 << 40;
        if item == 0 || item >= DETAIL_TAG {
            return false;
        }
        let Some(block) = self.blocks.get_mut((item - 1) as usize) else {
            return false;
        };
        if block.joined || !block.is_collapsible() {
            return false;
        }
        let is_open = block.detail().is_some();
        let next = want.unwrap_or(!is_open);
        if next != is_open {
            block.open = Some(next);
            block.laid = None;
            self.held = true;
        }
        true
    }

    pub(crate) fn ax_reveal(&mut self, item: u64, area: Rect) -> Result<bool> {
        const DETAIL_TAG: u64 = 1 << 40;
        if item == 0 || item >= DETAIL_TAG {
            return Ok(false);
        }
        let Some(block) = self.blocks.get((item - 1) as usize) else {
            return Ok(false);
        };
        if block.joined {
            return Ok(false);
        }
        let height = block.laid.as_ref().map_or(HEAD, |(_, h)| *h);
        self.scroll.reveal(Rect::new(0.0, block.y, 0.0, height)?)?;
        self.settle(area);
        Ok(true)
    }
}

impl Block {
    const fn is_collapsible(&self) -> bool {
        matches!(
            self.moment.act,
            Act::Thought(_) | Act::Called { .. } | Act::Asked(_)
        )
    }

    fn ax_summary(&self, root: &str, raw: bool) -> (String, Option<String>, Vec<String>) {
        let (state, _) = self.state();
        let state = (!state.is_empty()).then_some(state);
        let chunked = |text: &str, kind: &str| {
            let chunks = split_ax_text(&clean_ax_text(text));
            let mut iter = chunks.into_iter().take(16);
            let first = iter.next().unwrap_or_default();
            (first, Some(kind.to_owned()), iter.collect())
        };
        match &self.moment.act {
            Act::Told(text) => chunked(text, "지시"),
            Act::Said(text) if raw => chunked(&exposed(text), "답"),
            Act::Said(text) => chunked(text, "답"),
            Act::Trouble(text) => chunked(text, "오류"),
            Act::Thought(text) => (
                clean_ax_text(&format!("생각 · {}", first_line(text))),
                state,
                Vec::new(),
            ),
            Act::Called {
                deed: kind,
                what,
                call,
            } => {
                let what = exposed(inside(root, *kind, what));
                let title = if *kind == Deed::Write && call.starts_with("note-") {
                    "쓰기"
                } else {
                    deed(*kind)
                };
                (
                    clean_ax_text(&format!("{title} · {}", first_line(&what))),
                    state,
                    Vec::new(),
                )
            }
            Act::Asked(ask) => {
                let what = exposed(inside(root, ask.deed, &ask.what));
                (
                    clean_ax_text(&format!("허용 요청 · {}", first_line(&what))),
                    state,
                    Vec::new(),
                )
            }
            Act::Returned { text, .. } => (
                clean_ax_text(&format!("결과 · {}", first_line(text))),
                state,
                Vec::new(),
            ),
            Act::Changed { path, .. } => (
                trim_ax(&clean_ax_text(&format!("변경 · {path}"))),
                state,
                Vec::new(),
            ),
            Act::Settled { .. } => ("허용 요청".to_owned(), state, Vec::new()),
            Act::Turned {
                end,
                input,
                output,
                took,
            } => {
                let tokens = match input.saturating_add(*output) {
                    0 => String::new(),
                    tokens => format!(" · 토큰 {}", counted(tokens)),
                };
                (
                    format!("{} · {}{tokens}", ended(*end), length(*took)),
                    None,
                    Vec::new(),
                )
            }
        }
    }
}

fn clean_ax_text(text: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if is_hidden(ch) && !matches!(ch, '\n' | '\t') {
            let _ = write!(out, "<U+{:04X}>", u32::from(ch));
        } else {
            out.push(ch);
        }
    }
    out
}

fn trim_ax(text: &str) -> String {
    if text.len() <= ax::MAX_LABEL_BYTES {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(ax::MAX_LABEL_BYTES);
    text.get(..end).unwrap_or_default().to_owned()
}

fn split_ax_text(text: &str) -> Vec<String> {
    let limit = ax::MAX_LABEL_BYTES;
    if text.len() <= limit {
        return vec![text.to_owned()];
    }
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.floor_char_boundary(limit.min(rest.len()));
        let end = if end == 0 {
            rest.chars().next().map_or(0, char::len_utf8)
        } else {
            end
        };
        if let Some(chunk) = rest.get(..end) {
            out.push(chunk.to_owned());
        }
        rest = rest.get(end..).unwrap_or_default();
    }
    out
}
