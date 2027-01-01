use crate::{
    buffer::Buffer,
    history::{Change, History, Place},
    layout::{Layout, RowView, Spot, floor},
    list::{self, Next},
};
use kestrel_text::segment::{grapheme_indices, word_indices};
use kestrel_ui::{
    Action, Builder, Command, Edit, EditState, Error, Event, FieldView, Id, Key, KeyEvent,
    KeyState, Measure, Modifiers, Motion, NamedKey, PieceKind, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Result, Role, Scroll, Size, Theme, Widget, baseline, is_hidden, mark_label,
    word_edge,
};
use std::{cell::RefCell, ops::Range};

const ROW: f64 = 24.0;
const TOP: f64 = 24.0;
const BOTTOM: f64 = 96.0;
const SNUG: f64 = 12.0;
const SIDE: f64 = 32.0;
const COLUMN: f64 = 720.0;
const CARET: f64 = 2.0;
const LINE_END: f64 = 6.0;
const UNDERLINE_OFFSET: f64 = 3.0;
const WINDOW: usize = 8192;
const TAB_SPACES: usize = 4;

#[derive(Debug)]
struct Composing {
    span: Range<usize>,
    removed: String,
    before: Place,
}

#[derive(Debug)]
pub struct Editor {
    id: Id,
    buffer: Buffer,
    newline: &'static str,
    anchor: usize,
    cursor: usize,
    hang: bool,
    goal: Option<f64>,
    marked: Option<Range<usize>>,
    composing: Option<Composing>,
    history: History,
    version: u64,
    focused: bool,
    dragging: bool,
    margins: (f64, f64),
    scroll: Scroll,
    layout: RefCell<Layout>,
}

impl Editor {
    pub fn new(id: Id, text: String) -> Result<Self> {
        let first = text.split_inclusive('\n').next().unwrap_or_default();
        let newline = if first.ends_with("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        Ok(Self {
            id,
            buffer: Buffer::new(text)?,
            newline,
            anchor: 0,
            cursor: 0,
            hang: false,
            goal: None,
            marked: None,
            composing: None,
            history: History::default(),
            version: 0,
            focused: false,
            dragging: false,
            margins: (TOP, BOTTOM),
            scroll: Scroll::default(),
            layout: RefCell::default(),
        })
    }

    pub const fn snug(mut self) -> Self {
        self.margins = (SNUG, SNUG);
        self
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub const fn version(&self) -> u64 {
        self.version
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    pub fn selected(&self) -> Option<&str> {
        Some(self.buffer.slice(self.selection())).filter(|text| !text.is_empty())
    }

    pub fn can_undo(&self) -> bool {
        self.composing.is_some() || self.history.can(true)
    }

    pub fn can_redo(&self) -> bool {
        self.history.can(false)
    }

    pub fn undo(&mut self) -> Result<()> {
        self.step(true)
    }

    pub fn redo(&mut self) -> Result<()> {
        self.step(false)
    }

    pub fn replace(&mut self, range: Range<usize>, with: &str) -> Result<()> {
        let moved = |at: usize| {
            if at <= range.start {
                at
            } else if at >= range.end {
                at - range.len() + with.len()
            } else {
                range.start + with.len()
            }
        };
        let after = Place {
            anchor: moved(self.anchor),
            cursor: moved(self.cursor),
        };
        self.change_alone(range, with, after)
    }

    fn change_alone(&mut self, range: Range<usize>, with: &str, after: Place) -> Result<()> {
        self.history.close();
        self.change(range, with, Some(after))?;
        self.history.close();
        Ok(())
    }

    pub fn show(&mut self, at: usize) -> Result<()> {
        if !self.buffer.text().is_char_boundary(at) {
            return Err(Error::Invalid("caret"));
        }
        self.finish();
        self.select(at..at);
        Ok(())
    }

    pub fn reveal(&mut self, area: Rect, measure: &dyn Measure) -> Result<()> {
        self.settle(area, measure, true)
    }

    pub fn reload(&mut self, text: &str) -> Result<()> {
        let old = self.buffer.text();
        let same = |(a, b): &(char, char)| a == b;
        let bytes = |(c, _): (char, char)| c.len_utf8();
        let pairs = old.chars().zip(text.chars());
        let start: usize = pairs.take_while(same).map(bytes).sum();
        let (old_tail, new_tail) = (old.get(start..), text.get(start..));
        let (old_tail, new_tail) = (old_tail.unwrap_or_default(), new_tail.unwrap_or_default());
        let pairs = old_tail.chars().rev().zip(new_tail.chars().rev());
        let end: usize = pairs.take_while(same).map(bytes).sum();
        let with = new_tail.get(..new_tail.len() - end).unwrap_or_default();
        self.replace(start..old.len() - end, with)
    }

    pub fn state(&self) -> Result<EditState> {
        let window = self.window();
        let inside = |at: usize| at.clamp(window.start, window.end) - window.start;
        EditState::view(
            blanked(self.buffer.slice(window.clone())),
            inside(self.anchor),
            inside(self.cursor),
            self.marked.as_ref().map(|m| inside(m.start)..inside(m.end)),
        )
    }

    pub fn view(&self, area: Rect, measure: &dyn Measure) -> Result<Option<FieldView>> {
        let column = column(area)?;
        let mut layout = self.layout.borrow_mut();
        layout.refresh(&self.buffer, column.w(), measure)?;
        let at = self.marked.as_ref().map_or(self.cursor, |m| m.start);
        let hang = self.hang && self.marked.is_none();
        let Some(row) = layout.row_of(&self.buffer, Spot { at, hang }) else {
            return Ok(None);
        };
        let window = self.window();
        let text = blanked(self.buffer.slice(window.clone()));
        let before = measure.x(row.font, &text, floor(&text, at - window.start))?;
        let text = self.row_area(column, row.index)?;
        Ok(Some(FieldView {
            font: row.font,
            text,
            baseline: baseline(text, &measure.metrics(row.font, "")?),
            offset: before - row.x(at, measure)?,
        }))
    }

    pub fn ax_written(
        &self,
        area: Rect,
        measure: &dyn Measure,
    ) -> Result<(kestrel_ui::ax::Written, (usize, usize))> {
        const BUFFER_LINES: usize = 32;
        const MAX_BYTES: usize = 256 << 10;
        let column = column(area)?;
        let mut layout = self.layout.borrow_mut();
        layout.refresh(&self.buffer, column.w(), measure)?;
        let mut scroll = self.scroll;
        scroll.resize(content(self.margins, &layout)?, area.size())?;
        let top = (scroll.position().y() - self.margins.0).max(0.0);
        let first_row = (top / ROW) as usize;
        let last_row = ((top + area.h()) / ROW) as usize;
        let first_line = layout.line_of_row(first_row);
        let last_line = layout.line_of_row(last_row);
        let total_lines = self.buffer.lines();
        let start_line = first_line.saturating_sub(BUFFER_LINES);
        let end_line = (last_line + BUFFER_LINES + 1).min(total_lines);
        let mut start = self.buffer.full_line(start_line).start;
        let mut end = self.buffer.full_line(end_line.saturating_sub(1)).end;
        let full = self.buffer.text();
        if end.saturating_sub(start) > MAX_BYTES {
            let center = self.cursor.clamp(start, end);
            start = center.saturating_sub(MAX_BYTES / 2).max(start);
            end = (start + MAX_BYTES).min(end);
            start = full.ceil_char_boundary(start);
            end = full.floor_char_boundary(end);
            if start > end {
                start = end;
            }
        }
        let text = self.buffer.slice(start..end).to_owned();
        let sel = self.selection();
        let sel_start = sel.start.clamp(start, end) - start;
        let sel_end = sel.end.clamp(start, end) - start;
        let cursor_line = self.buffer.line_at(self.cursor) + 1;
        Ok((
            kestrel_ui::ax::Written {
                text,
                selected: sel_start..sel_end,
            },
            (cursor_line, total_lines),
        ))
    }

    fn window(&self) -> Range<usize> {
        let line = self.buffer.line(self.buffer.line_at(self.cursor));
        let near = self.marked.clone().unwrap_or(self.cursor..self.cursor);
        let text = self.buffer.text();
        let mut start = near.start.saturating_sub(WINDOW).max(line.start);
        let mut end = (near.end + WINDOW).min(line.end);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        start..end
    }

    const fn place(&self) -> Place {
        Place {
            anchor: self.anchor,
            cursor: self.cursor,
        }
    }

    fn put(&mut self, place: Place) {
        (self.anchor, self.cursor) = (place.anchor, place.cursor);
        self.hang = false;
        self.goal = None;
    }

    fn go(&mut self, spot: Spot, extend: bool) {
        self.finish();
        self.history.close();
        self.cursor = spot.at;
        self.hang = spot.hang;
        self.goal = None;
        if !extend {
            self.anchor = spot.at;
        }
    }

    fn splice(&mut self, range: Range<usize>, with: &str) -> Result<()> {
        let first = self.buffer.line_at(range.start);
        let last = self.buffer.line_at(range.end);
        self.buffer.replace(&range, with)?;
        let end = self.buffer.line_at(range.start + with.len());
        let layout = self.layout.get_mut();
        layout.changed(first..last + 1, end + 1 - first);
        self.version += 1;
        Ok(())
    }

    fn change(&mut self, range: Range<usize>, with: &str, after: Option<Place>) -> Result<()> {
        self.finish();
        let before = self.place();
        let removed = self.buffer.slice(range.clone()).to_owned();
        if removed == with {
            return Ok(());
        }
        self.splice(range.clone(), with)?;
        let end = range.start + with.len();
        let after = after.unwrap_or(Place {
            anchor: end,
            cursor: end,
        });
        let after = Place {
            anchor: self.snap(after.anchor),
            cursor: self.snap(after.cursor),
        };
        self.put(after);
        self.history.record(Change {
            at: range.start,
            removed,
            inserted: with.to_owned(),
            before,
            after,
        });
        Ok(())
    }

    fn snap(&self, at: usize) -> usize {
        let line = self.buffer.full_line(self.buffer.line_at(at));
        let mut edges = grapheme_indices(self.buffer.slice(line.clone())).map(|(i, _)| i);
        let edge = edges.find(|&i| line.start + i >= at);
        edge.map_or(line.end, |i| line.start + i)
    }

    fn step(&mut self, back: bool) -> Result<()> {
        self.finish();
        let Some(change) = self.history.step(back) else {
            return Ok(());
        };
        let (old, new, place) = if back {
            (change.inserted.len(), &change.removed, change.before)
        } else {
            (change.removed.len(), &change.inserted, change.after)
        };
        self.splice(change.at..change.at + old, new)?;
        self.put(place);
        Ok(())
    }

    fn finish(&mut self) {
        self.marked = None;
        let Some(done) = self.composing.take() else {
            return;
        };
        let inserted = self.buffer.slice(done.span.clone()).to_owned();
        if inserted != done.removed {
            self.history.record(Change {
                at: done.span.start,
                removed: done.removed,
                inserted,
                before: done.before,
                after: self.place(),
            });
        }
    }

    fn target(&self, replace: Option<Range<usize>>) -> (Range<usize>, bool) {
        let chosen = replace.or_else(|| self.marked.clone());
        let target = chosen.unwrap_or_else(|| self.selection());
        let inside = self.composing.as_ref().is_some_and(|composing| {
            composing.span.start <= target.start && target.end <= composing.span.end
        });
        (target, inside)
    }

    fn compose(&mut self, target: Range<usize>, text: &str) -> Result<()> {
        self.splice(target.clone(), text)?;
        if let Some(composing) = &mut self.composing {
            composing.span.end = composing.span.end - target.len() + text.len();
        }
        Ok(())
    }

    fn mark(
        &mut self,
        text: &str,
        selected: Range<usize>,
        replace: Option<Range<usize>>,
    ) -> Result<()> {
        if text.get(selected.clone()).is_none() || text.contains(is_hidden) {
            return Err(Error::Invalid("marked text"));
        }
        let (target, inside) = self.target(replace);
        if !inside {
            self.finish();
            self.composing = Some(Composing {
                span: target.clone(),
                removed: self.buffer.slice(target.clone()).to_owned(),
                before: self.place(),
            });
        }
        let start = target.start;
        let composed = self.compose(target, text);
        if composed.is_ok() {
            self.put(Place {
                anchor: start + selected.start,
                cursor: start + selected.end,
            });
            self.marked = Some(start..start + text.len()).filter(|marked| !marked.is_empty());
        }
        if self.marked.is_none() {
            self.finish();
        }
        composed
    }

    fn insert(&mut self, text: &str, replace: Option<Range<usize>>) -> Result<()> {
        let lines = text.replace("\r\n", "\n").replace('\r', "\n");
        let text = lines.replace('\n', self.newline);
        let (target, inside) = self.target(replace);
        if !inside {
            return self.change(target, &text, None);
        }
        let end = target.start + text.len();
        self.compose(target, &text)?;
        let end = self.snap(end);
        self.put(Place {
            anchor: end,
            cursor: end,
        });
        self.finish();
        Ok(())
    }

    fn cancel(&mut self) -> Result<()> {
        self.marked = None;
        if let Some(composing) = self.composing.take() {
            self.splice(composing.span, &composing.removed)?;
            self.put(composing.before);
        }
        Ok(())
    }

    fn sideways(&self, forward: bool) -> usize {
        let line = self.buffer.line_at(self.cursor);
        let full = self.buffer.full_line(line);
        if !forward && self.cursor == full.start {
            return match line.checked_sub(1) {
                Some(above) => self.buffer.line(above).end,
                None => 0,
            };
        }
        let mut edges = grapheme_indices(self.buffer.slice(full.clone()))
            .map(|(at, piece)| (full.start + at, full.start + at + piece.len()));
        let edge = if forward {
            edges.find(|&(start, _)| start >= self.cursor).map(|e| e.1)
        } else {
            edges
                .take_while(|&(start, _)| start < self.cursor)
                .last()
                .map(|e| e.0)
        };
        edge.unwrap_or(self.cursor)
    }

    fn word(&self, forward: bool) -> usize {
        let mut line = self.buffer.line_at(self.cursor);
        let mut from = self.cursor;
        loop {
            let range = self.buffer.line(line);
            let text = self.buffer.slice(range.clone());
            if let Some(edge) = word_edge(text, from.saturating_sub(range.start), forward) {
                return range.start + edge;
            }
            let next = if forward {
                Some(line + 1).filter(|&next| next < self.buffer.lines())
            } else {
                line.checked_sub(1)
            };
            let Some(next) = next else {
                return if forward { self.buffer.text().len() } else { 0 };
            };
            line = next;
            let range = self.buffer.line(line);
            from = if forward { range.start } else { range.end + 1 };
        }
    }

    fn motion(&self, to: Motion) -> Spot {
        let spot = |at| Spot { at, hang: false };
        let row_edge = |pick: fn(&RowView<'_>) -> Spot| {
            let layout = self.layout.borrow();
            let here = Spot {
                at: self.cursor,
                hang: self.hang,
            };
            let row = layout.row_of(&self.buffer, here);
            row.map_or(here, |row| pick(&row))
        };
        match to {
            Motion::WordLeft => spot(self.word(false)),
            Motion::WordRight => spot(self.word(true)),
            Motion::LineStart => row_edge(|row| row.spot(row.range.start)),
            Motion::LineEnd => row_edge(|row| row.spot(row.range.end)),
            Motion::TextStart => spot(0),
            Motion::TextEnd => spot(self.buffer.text().len()),
        }
    }

    fn vertical(&mut self, by: isize, extend: bool, measure: &dyn Measure) -> Result<()> {
        let here = Spot {
            at: self.cursor,
            hang: self.hang,
        };
        let layout = self.layout.borrow();
        let Some(row) = layout.row_of(&self.buffer, here) else {
            return Ok(());
        };
        let x = match self.goal {
            Some(x) => x,
            None => row.x(self.cursor, measure)?,
        };
        let last = layout.rows() - 1;
        let step = by.unsigned_abs();
        let target = match (by < 0, step > 1) {
            (true, true) => Some(row.index.saturating_sub(step)),
            (true, false) => row.index.checked_sub(1),
            (false, true) => Some((row.index + step).min(last)),
            (false, false) => Some(row.index + 1),
        };
        let spot = match target.and_then(|index| layout.row(&self.buffer, index)) {
            Some(row) => row.hit(x, measure)?,
            None => Spot {
                at: if by < 0 { 0 } else { self.buffer.text().len() },
                hang: false,
            },
        };
        drop(layout);
        self.go(spot, extend);
        self.goal = Some(x);
        Ok(())
    }

    fn enter(&mut self) -> Result<()> {
        let selection = self.selection();
        let at = self.buffer.line_at(selection.start);
        let line = self.buffer.line(at);
        let end = self.buffer.line(self.buffer.line_at(selection.end)).end;
        let before = self.buffer.slice(line.start..selection.start);
        let after = self.buffer.slice(selection.end.min(end)..end);
        let next = if self.layout.borrow().is_code(at) {
            Next::Break
        } else {
            list::next(before, after)
        };
        let lead = match next {
            Next::End(marker) => {
                return self.change(selection.start - marker..selection.end, "", None);
            }
            Next::Continue(lead) => lead,
            Next::Break => {
                let rest = before.trim_start_matches([' ', '\t']);
                before.strip_suffix(rest).unwrap_or_default().to_owned()
            }
        };
        self.change(selection, &format!("{}{lead}", self.newline), None)
    }

    fn tab(&mut self, back: bool) -> Result<()> {
        let selection = self.selection();
        let first = self.buffer.line_at(selection.start);
        let last = self.buffer.line_at(selection.end);
        let line = self.buffer.line(first);
        let item = list::is_item(self.buffer.slice(line.clone()));
        if !back && first == last && !(item && selection.is_empty()) {
            return self.change(selection, "\t", None);
        }
        let untouched = first < last && self.buffer.line(last).start == selection.end;
        let range = line.start..self.buffer.line(last - usize::from(untouched)).end;
        let shifted = |line: &str| {
            if !back {
                let indent = if line.trim().is_empty() { "" } else { "\t" };
                return format!("{indent}{line}");
            }
            let spaces = line.len() - line.trim_start_matches(' ').len();
            let rest = line
                .strip_prefix('\t')
                .or_else(|| line.get(spaces.min(TAB_SPACES)..));
            rest.unwrap_or(line).to_owned()
        };
        let old = self.buffer.slice(range.clone());
        let new = old.split('\n').map(shifted).collect::<Vec<_>>().join("\n");
        let moved = |at: usize| {
            let kept = (range.end - at).min(new.len());
            range.start + new.len() - kept
        };
        let after = if first == last {
            Place {
                anchor: moved(selection.start),
                cursor: moved(selection.end),
            }
        } else {
            Place {
                anchor: range.start,
                cursor: range.start + new.len() + selection.end.saturating_sub(range.end),
            }
        };
        self.change_alone(range, &new, after)
    }

    fn apply(&mut self, edit: &Edit) -> Result<()> {
        let window = self.window();
        let global = |range: &Range<usize>| {
            let range = window.start + range.start..window.start + range.end;
            let inside = range.start <= range.end && range.end <= window.end;
            let text = self.buffer.text();
            let edges = text.is_char_boundary(range.start) && text.is_char_boundary(range.end);
            (inside && edges)
                .then_some(range)
                .ok_or(Error::Invalid("edit range"))
        };
        match edit {
            Edit::Mark {
                text,
                selected,
                replace,
            } => {
                let replace = replace.as_ref().map(global).transpose()?;
                self.mark(text, selected.clone(), replace)
            }
            Edit::Insert { text, replace } => {
                let replace = replace.as_ref().map(global).transpose()?;
                self.insert(text, replace)
            }
            Edit::Unmark => {
                self.finish();
                Ok(())
            }
            Edit::Cancel => self.cancel(),
            Edit::Select(range) => {
                let range = global(range)?;
                self.select(range);
                Ok(())
            }
            Edit::Extend(at) => {
                let at = global(&(*at..*at))?.start;
                self.go(Spot { at, hang: false }, true);
                Ok(())
            }
            Edit::SelectAll => {
                self.select(0..self.buffer.text().len());
                Ok(())
            }
            Edit::Left { shift } | Edit::Right { shift } => {
                let forward = matches!(edit, Edit::Right { .. });
                let selection = self.selection();
                let at = match (selection.is_empty() || *shift, forward) {
                    (true, _) => self.sideways(forward),
                    (false, true) => selection.end,
                    (false, false) => selection.start,
                };
                self.go(Spot { at, hang: false }, *shift);
                Ok(())
            }
            Edit::Move { to, shift } => {
                self.go(self.motion(*to), *shift);
                Ok(())
            }
            Edit::Backspace => self.erase(self.sideways(false)),
            Edit::Delete => self.erase(self.sideways(true)),
            Edit::DeleteTo(to) => self.erase(self.motion(*to).at),
        }
    }

    fn select(&mut self, range: Range<usize>) {
        self.go(
            Spot {
                at: range.start,
                hang: false,
            },
            false,
        );
        self.cursor = range.end;
    }

    fn erase(&mut self, to: usize) -> Result<()> {
        let mut range = self.selection();
        if range.is_empty() {
            range = self.cursor.min(to)..self.cursor.max(to);
        }
        self.change(range, "", None)
    }

    fn key(&mut self, key: KeyEvent, area: Rect, measure: &dyn Measure) -> Result<()> {
        let shift = key.modifiers() == Modifiers::SHIFT;
        let Key::Named(named) = key.key() else {
            return Ok(());
        };
        if key.state() != KeyState::Down || !(shift || key.modifiers().is_empty()) {
            return Ok(());
        }
        let page = ((area.h() / ROW) as isize - 2).max(2);
        match named {
            NamedKey::Enter => self.enter(),
            NamedKey::Tab => self.tab(shift),
            NamedKey::Up => self.vertical(-1, shift, measure),
            NamedKey::Down => self.vertical(1, shift, measure),
            NamedKey::PageUp => self.vertical(-page, shift, measure),
            NamedKey::PageDown => self.vertical(page, shift, measure),
            _ => Ok(()),
        }
    }

    fn hit(&self, position: Point, area: Rect, measure: &dyn Measure) -> Result<Option<Spot>> {
        let column = column(area)?;
        let layout = self.layout.borrow();
        let y = position.y() - area.y() + self.scroll.position().y() - self.margins.0;
        let index = ((y / ROW).max(0.0) as usize).min(layout.rows().saturating_sub(1));
        let row = layout.row(&self.buffer, index);
        row.map(|row| row.hit(position.x() - column.x(), measure))
            .transpose()
    }

    fn pointer(&mut self, pointer: PointerEvent, area: Rect, measure: &dyn Measure) -> Result<()> {
        let position = pointer.position();
        match (pointer.kind(), pointer.button()) {
            (PointerKind::Down, Some(PointerButton::Left)) if area.contains(position) => {
                let Some(spot) = self.hit(position, area, measure)? else {
                    return Ok(());
                };
                match pointer.clicks() {
                    1 => {
                        self.dragging = true;
                        self.go(spot, false);
                    }
                    2 => self.select(self.word_around(spot.at)),
                    _ => self.select(self.buffer.full_line(self.buffer.line_at(spot.at))),
                }
            }
            (PointerKind::Drag, Some(PointerButton::Left)) if self.dragging => {
                if let Some(spot) = self.hit(position, area, measure)? {
                    self.go(spot, true);
                }
            }
            (PointerKind::Up, Some(PointerButton::Left)) | (PointerKind::Cancel, _) => {
                self.dragging = false;
            }
            _ => {}
        }
        Ok(())
    }

    fn word_around(&self, at: usize) -> Range<usize> {
        let line = self.buffer.line(self.buffer.line_at(at));
        let words = word_indices(self.buffer.slice(line.clone()))
            .map(|(start, word)| line.start + start..line.start + start + word.len());
        let found = words.take_while(|word| word.start <= at).last();
        found.unwrap_or(at..at)
    }

    fn settle(&mut self, area: Rect, measure: &dyn Measure, reveal: bool) -> Result<()> {
        let column = column(area)?;
        let layout = self.layout.get_mut();
        layout.refresh(&self.buffer, column.w(), measure)?;
        self.scroll
            .resize(content(self.margins, layout)?, area.size())?;
        let here = Spot {
            at: self.cursor,
            hang: self.hang,
        };
        if reveal && let Some(row) = layout.row_of(&self.buffer, here) {
            let top = row.index as f64 * ROW;
            self.scroll
                .reveal(Rect::new(0.0, top, 0.0, self.margins.0 + ROW * 2.0)?)?;
        }
        Ok(())
    }

    fn row_area(&self, column: Rect, index: usize) -> Result<Rect> {
        let top = column.y() + self.margins.0 + index as f64 * ROW - self.scroll.position().y();
        Rect::new(column.x(), top, column.w(), ROW)
    }

    fn paint_row(
        &self,
        row: &RowView<'_>,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let selection = self.selection();
        let from = selection.start.max(row.range.start);
        let to = selection.end.min(row.range.end);
        let past = selection.end > row.line.end && !row.wrapped();
        if !selection.is_empty() && (from < to || past && selection.start <= row.range.end) {
            let (from, to) = (row.x(from, measure)?, row.x(to, measure)?);
            let width = (to - from).abs() + if past { LINE_END } else { 0.0 };
            out.push(Command::Fill {
                rect: Rect::new(area.x() + from.min(to), area.y(), width, area.h())?,
                radius: 0.0,
                color: theme.color(Role::Selection),
            })?;
        }
        let base = baseline(area, &measure.metrics(row.font, "")?);
        for (kind, range, x, width) in row.pieces() {
            let text = self.buffer.slice(range);
            let (text, role) = match kind {
                PieceKind::Text => (text.to_owned(), Role::Text),
                PieceKind::Mark => (mark_label(text)?, Role::KeyText),
                PieceKind::Tab => continue,
            };
            if kind == PieceKind::Mark {
                out.push(Command::Fill {
                    rect: Rect::new(area.x() + x, area.y() + 2.0, width, area.h() - 4.0)?,
                    radius: 4.0,
                    color: theme.color(Role::KeyBackground),
                })?;
            }
            out.push(Command::Text {
                origin: Point::new(area.x() + x, base)?,
                font: row.font,
                color: theme.color(role),
                text,
            })?;
        }
        if let Some(marked) = &self.marked {
            let from = marked.start.max(row.range.start);
            let to = marked.end.min(row.range.end);
            if from < to {
                let y = base + UNDERLINE_OFFSET;
                out.push(Command::Line {
                    from: Point::new(area.x() + row.x(from, measure)?, y)?,
                    to: Point::new(area.x() + row.x(to, measure)?, y)?,
                    width: 1.0,
                    color: theme.color(Role::Focus),
                })?;
            }
        }
        Ok(())
    }
}

impl Widget for Editor {
    fn event(
        &mut self,
        event: &Event,
        area: Rect,
        measure: &dyn Measure,
    ) -> Result<Option<Action>> {
        if let Event::Focus(focused) = event {
            self.finish();
            self.focused = *focused;
            self.dragging &= *focused;
            return Ok(None);
        }
        self.settle(area, measure, false)?;
        let version = self.version;
        let mut reveal = true;
        match event {
            Event::Edit(edit) => self.apply(edit)?,
            Event::Key(key) => self.key(*key, area, measure)?,
            Event::Pointer(pointer) => {
                reveal = pointer.kind() == PointerKind::Drag && self.dragging;
                self.pointer(*pointer, area, measure)?;
            }
            Event::Wheel(wheel) => {
                self.scroll.wheel(wheel, ROW)?;
                return Ok(None);
            }
            _ => return Ok(None),
        }
        self.settle(area, measure, reveal)?;
        Ok((self.version != version).then_some(Action::Edit(self.id)))
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let column = column(area)?;
        let mut layout = self.layout.borrow_mut();
        layout.refresh(&self.buffer, column.w(), measure)?;
        let top = (self.scroll.position().y() - self.margins.0).max(0.0);
        let first = (top / ROW) as usize;
        let last = ((top + area.h()) / ROW) as usize + 1;
        out.push(Command::PushClip(area))?;
        for index in first..=last {
            let Some(row) = layout.row(&self.buffer, index) else {
                break;
            };
            self.paint_row(&row, self.row_area(column, index)?, theme, measure, out)?;
        }
        let here = Spot {
            at: self.cursor,
            hang: self.hang,
        };
        if self.focused
            && self.anchor == self.cursor
            && let Some(row) = layout.row_of(&self.buffer, here)
        {
            let area = self.row_area(column, row.index)?;
            let x = area.x() + row.x(self.cursor, measure)?.min(column.w());
            out.push(Command::Fill {
                rect: Rect::new(x, area.y() + 2.0, CARET, ROW - 4.0)?,
                radius: 0.0,
                color: theme.color(Role::Focus),
            })?;
        }
        let mut scroll = self.scroll;
        scroll.resize(content(self.margins, &layout)?, area.size())?;
        scroll.paint(area, theme, out)?;
        out.push(Command::PopClip)
    }
}

fn column(area: Rect) -> Result<Rect> {
    let width = (area.w() - SIDE * 2.0).clamp(1.0, COLUMN);
    let x = area.x() + ((area.w() - width) / 2.0).max(0.0).floor();
    Rect::new(x, area.y(), width, area.h())
}

fn content((top, bottom): (f64, f64), layout: &Layout) -> Result<Size> {
    Size::new(0.0, top + layout.rows() as f64 * ROW + bottom)
}

fn blanked(text: &str) -> String {
    let blank = |c: char| match c.len_utf8() {
        _ if !is_hidden(c) => c,
        1 => ' ',
        2 => '\u{A0}',
        _ => '\u{3000}',
    };
    text.chars().map(blank).collect()
}
