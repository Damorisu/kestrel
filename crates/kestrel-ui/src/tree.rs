use crate::{
    Action, Builder, Command, Error, Event, Face, Font, Id, Key, KeyEvent, KeyState, Label,
    Measure, NamedKey, Point, PointerButton, PointerEvent, PointerKind, Rect, Result, Rgba, Role,
    Scroll, Size, Theme, Widget, ax,
    widget::{FOCUS_EDGE, PADDING, RADIUS, surface},
};
use std::collections::{HashMap, HashSet};

const MAX_ROWS: usize = 100_000;
const MAX_DEPTH: usize = 64;
const MAX_TITLE_BYTES: usize = 4_194_304;
const INDENT: f64 = 16.0;
const CHEVRON: f64 = 20.0;
const CHEVRON_REACH: f64 = 4.0;
const CHEVRON_WIDTH: f64 = 1.5;
const FONT_PT: f64 = 13.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub id: Id,
    pub depth: usize,
    pub title: String,
    pub detail: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Item {
    id: Id,
    depth: usize,
    title: Label,
    detail: Label,
    enabled: bool,
    open: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tree {
    items: Vec<Item>,
    shown: Vec<usize>,
    selected: Option<usize>,
    pressed: Option<usize>,
    focused: bool,
    scroll: Scroll,
}

impl Tree {
    pub const ROW_HEIGHT: f64 = 28.0;

    pub fn new(rows: &[Row]) -> Result<Self> {
        if rows.len() > MAX_ROWS {
            return Err(Error::Limit("tree rows"));
        }
        let font = Font::new(Face::System, FONT_PT)?;
        let mut ids = HashSet::new();
        let mut items: Vec<Item> = Vec::with_capacity(rows.len());
        let mut title_bytes = 0;
        for row in rows {
            if row.depth >= MAX_DEPTH {
                return Err(Error::Limit("tree depth"));
            }
            if let Some(above) = items.last_mut().filter(|above| row.depth > above.depth) {
                if row.depth > above.depth + 1 {
                    return Err(Error::Invalid("tree depth"));
                }
                above.open = Some(true);
            } else if items.is_empty() && row.depth > 0 {
                return Err(Error::Invalid("tree depth"));
            }
            if !ids.insert(row.id) {
                return Err(Error::Invalid("duplicate tree id"));
            }
            let title = Label::new(&row.title, font)?;
            let detail = Label::new(&row.detail, font)?;
            title_bytes += title.len() + detail.len();
            if title_bytes > MAX_TITLE_BYTES {
                return Err(Error::Limit("tree titles"));
            }
            items.push(Item {
                id: row.id,
                depth: row.depth,
                title,
                detail,
                enabled: row.enabled,
                open: None,
            });
        }
        Ok(Self {
            shown: (0..items.len()).collect(),
            selected: items.iter().position(|item| item.enabled),
            items,
            pressed: None,
            focused: false,
            scroll: Scroll::default(),
        })
    }

    pub fn selected(&self) -> Option<Id> {
        self.selected_item().map(|(_, item)| item.id)
    }

    pub fn is_open(&self, id: Id) -> Option<bool> {
        self.items.iter().find(|item| item.id == id)?.open
    }

    pub fn is_enabled(&self, id: Id) -> bool {
        self.items
            .iter()
            .find(|item| item.id == id)
            .is_some_and(|item| item.enabled)
    }

    pub fn reveal(&mut self, id: Id, area: Rect) -> Result<bool> {
        self.scroll = self.fitted(area)?;
        let Some(at) = self.items.iter().position(|item| item.id == id) else {
            return Ok(false);
        };
        let Some(index) = self.shown_index(at) else {
            return Ok(false);
        };
        let top = index as f64 * Self::ROW_HEIGHT;
        self.scroll
            .reveal(Rect::new(0.0, top, 0.0, Self::ROW_HEIGHT)?)?;
        Ok(true)
    }

    pub fn ax_rows(&self, area: Rect, area_id: Id, focused: bool) -> Result<Vec<ax::Node>> {
        const BUFFER: usize = 32;
        if self.shown.is_empty() {
            return Ok(Vec::new());
        }
        let scroll = self.fitted(area)?;
        let visible = scroll.rows(Self::ROW_HEIGHT, self.shown.len())?;
        let total = self.shown.len();
        let start = visible.start.saturating_sub(BUFFER);
        let end = (visible.end + BUFFER).min(total);
        let selected_shown = self.selected.and_then(|at| self.shown_index(at));
        let mut indices = Vec::with_capacity(end - start + 1);
        if let Some(sel) = selected_shown.filter(|&sel| sel < start) {
            indices.push(sel);
        }
        indices.extend(start..end);
        if let Some(sel) = selected_shown.filter(|&sel| sel >= end) {
            indices.push(sel);
        }
        let row_width = (area.w() - scroll.bar_room()).max(0.0);
        let mut nodes = Vec::with_capacity(indices.len());
        for index in indices {
            let Some((&at, item)) = self
                .shown
                .get(index)
                .and_then(|at| Some((at, self.items.get(*at)?)))
            else {
                continue;
            };
            let top = area.y() + index as f64 * Self::ROW_HEIGHT - scroll.position().y();
            let rect = Rect::new(area.x(), top, row_width, Self::ROW_HEIGHT)?
                .intersect(area)
                .unwrap_or(Rect::ZERO);
            let key = ax::Key::new(
                area_id,
                item.id.0.checked_add(1).ok_or(Error::Limit("ax key"))?,
            );
            let selected = self.selected == Some(at);
            let mut node =
                ax::Node::new(key, ax::Role::Row, ax::trim_label(item.title.text()), rect)
                    .enabled(item.enabled)
                    .selected(selected)
                    .focused(focused && selected)
                    .open(item.open)
                    .level(u16::try_from(item.depth).unwrap_or(u16::MAX))
                    .place(Some((index + 1, total)));
            if item.detail.len() > 0 {
                node = node.value(item.detail.text());
            }
            nodes.push(node);
        }
        Ok(nodes)
    }

    pub fn toggle(&mut self, id: Id) -> Result<()> {
        let (at, open) = self
            .items
            .iter_mut()
            .enumerate()
            .find(|(_, item)| item.id == id && item.enabled)
            .and_then(|(at, item)| Some((at, item.open.as_mut()?)))
            .ok_or(Error::Invalid("tree row"))?;
        *open = !*open;
        self.unfold();
        self.selected = self
            .selected
            .map(|selected| self.shown_index(selected).map_or(at, |_| selected));
        Ok(())
    }

    pub fn update(&mut self, rows: &[Row], opens: impl Fn(Id) -> bool) -> Result<()> {
        let mut next = Self::new(rows)?;
        let known: HashMap<Id, Option<bool>> =
            self.items.iter().map(|item| (item.id, item.open)).collect();
        for item in &mut next.items {
            if let Some(open) = &mut item.open {
                let before = known.get(&item.id).copied().flatten();
                *open = before.unwrap_or_else(|| opens(item.id));
            }
        }
        next.unfold();
        let shown = next.shown.iter().filter_map(|&at| {
            let item = next.items.get(at).filter(|item| item.enabled)?;
            Some((item.id, at))
        });
        let shown: HashMap<Id, usize> = shown.collect();
        let still = |at: usize| shown.get(&self.items.get(at)?.id).copied();
        let near = |at: usize| (at..self.items.len()).chain((0..at).rev());
        let selected = self.selected.and_then(|at| near(at).find_map(still));
        let pressed = self.pressed.and_then(still);
        next.selected = selected.or(next.selected);
        next.pressed = pressed;
        next.focused = self.focused;
        next.scroll = self.scroll;
        *self = next;
        Ok(())
    }

    pub fn show(&mut self, id: Id) -> Result<()> {
        let mut items = self.items.iter();
        let at = items
            .position(|item| item.id == id && item.enabled)
            .ok_or(Error::Invalid("tree row"))?;
        let mut depth = usize::MAX;
        for item in self.items.iter_mut().take(at + 1).rev() {
            if item.depth < depth {
                if depth != usize::MAX {
                    item.open = Some(true);
                }
                depth = item.depth;
            }
        }
        self.unfold();
        self.select(Some(at)).map(drop)
    }

    fn unfold(&mut self) {
        let mut closed_at = usize::MAX;
        self.shown.clear();
        for (index, item) in self.items.iter().enumerate() {
            if item.depth <= closed_at {
                self.shown.push(index);
                closed_at = if item.open == Some(false) {
                    item.depth
                } else {
                    usize::MAX
                };
            }
        }
    }

    fn selected_item(&self) -> Option<(usize, &Item)> {
        let at = self.selected?;
        Some((at, self.items.get(at)?))
    }

    fn shown_index(&self, at: usize) -> Option<usize> {
        self.shown.binary_search(&at).ok()
    }

    fn enabled(&self, at: usize) -> bool {
        self.items.get(at).is_some_and(|item| item.enabled)
    }

    fn fitted(&self, area: Rect) -> Result<Scroll> {
        let mut scroll = self.scroll;
        let height = self.shown.len() as f64 * Self::ROW_HEIGHT;
        scroll.resize(Size::new(area.w(), height)?, area.size())?;
        Ok(scroll)
    }

    fn select(&mut self, target: Option<usize>) -> Result<Option<Action>> {
        let Some(at) = target.filter(|_| target != self.selected) else {
            return Ok(None);
        };
        self.selected = target;
        if let Some(index) = self.shown_index(at) {
            let top = index as f64 * Self::ROW_HEIGHT;
            self.scroll
                .reveal(Rect::new(0.0, top, 0.0, Self::ROW_HEIGHT)?)?;
        }
        Ok(self.selected().map(Action::Select))
    }

    fn flip(&mut self, id: Id, open: bool) -> Result<Option<Action>> {
        self.toggle(id)?;
        Ok(Some(Action::Expand(id, open)))
    }

    fn key(&mut self, key: KeyEvent) -> Result<Option<Action>> {
        let Some((at, item)) = self.selected_item() else {
            return Ok(None);
        };
        let (id, depth) = (item.id, item.depth);
        let mut shown = self.shown.iter().copied();
        let target = match (key.key(), item.open) {
            (Key::Named(NamedKey::Enter) | Key::Char(' '), _) => {
                return Ok((!key.repeat()).then_some(Action::Activate(id)));
            }
            (Key::Named(NamedKey::Left), Some(true)) => return self.flip(id, false),
            (Key::Named(NamedKey::Right), Some(false)) => return self.flip(id, true),
            (Key::Named(NamedKey::Up), _) => shown.rfind(|&i| i < at && self.enabled(i)),
            (Key::Named(NamedKey::Down), _) => shown.find(|&i| i > at && self.enabled(i)),
            (Key::Named(NamedKey::Left), _) => self.ancestor(at, depth),
            (Key::Named(NamedKey::Right), Some(true)) => shown
                .skip_while(|&i| i <= at)
                .take_while(|&i| self.items.get(i).is_some_and(|item| item.depth > depth))
                .find(|&i| self.enabled(i)),
            _ => None,
        };
        self.select(target)
    }

    fn ancestor(&self, at: usize, mut depth: usize) -> Option<usize> {
        let mut above = self.items.iter().enumerate().take(at).rev();
        above
            .find(|(_, item)| {
                let outer = item.depth < depth;
                depth = depth.min(item.depth);
                outer && item.enabled
            })
            .map(|(index, _)| index)
    }

    fn pointer(&mut self, pointer: PointerEvent, area: Rect) -> Result<Option<Action>> {
        let position = pointer.position();
        let row = (position.y() - area.y() + self.scroll.position().y()) / Self::ROW_HEIGHT;
        let under = area
            .contains(position)
            .then(|| self.shown.get(row as usize).copied())
            .flatten()
            .filter(|&at| self.enabled(at));
        match (pointer.kind(), pointer.button()) {
            (PointerKind::Down, Some(PointerButton::Left)) => {
                self.pressed = None;
                let Some((at, item)) = under.and_then(|at| Some((at, self.items.get(at)?))) else {
                    return Ok(None);
                };
                let (id, title) = (item.id, title_x(area, item.depth));
                if let Some(open) = item.open
                    && (title - CHEVRON..title).contains(&position.x())
                {
                    return self.flip(id, !open);
                }
                self.pressed = under;
                self.select(Some(at))
            }
            (PointerKind::Up, Some(PointerButton::Left)) => {
                let pressed = self.pressed.take();
                Ok(under
                    .filter(|_| pressed == under)
                    .and_then(|at| self.items.get(at))
                    .map(|item| Action::Activate(item.id)))
            }
            (PointerKind::Cancel, _) => {
                self.pressed = None;
                Ok(None)
            }
            _ => Ok(None),
        }
    }
}

impl Widget for Tree {
    fn event(&mut self, event: &Event, area: Rect, _: &dyn Measure) -> Result<Option<Action>> {
        self.scroll = self.fitted(area)?;
        match event {
            Event::Key(key) if key.state() == KeyState::Down && key.modifiers().is_empty() => {
                self.key(*key)
            }
            Event::Pointer(pointer) => self.pointer(*pointer, area),
            Event::Wheel(wheel) => self.scroll.wheel(wheel, Self::ROW_HEIGHT).map(|_| None),
            Event::Focus(focused) => {
                self.focused = *focused;
                self.pressed = self.pressed.filter(|_| *focused);
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let scroll = self.fitted(area)?;
        let rows = scroll.rows(Self::ROW_HEIGHT, self.shown.len())?;
        let row_width = (area.w() - scroll.bar_room()).max(0.0);
        out.push(Command::PushClip(area))?;
        for index in rows {
            let Some((&at, item)) = self
                .shown
                .get(index)
                .and_then(|at| Some((at, self.items.get(*at)?)))
            else {
                break;
            };
            let top = area.y() + index as f64 * Self::ROW_HEIGHT - scroll.position().y();
            let row = Rect::new(area.x(), top, row_width, Self::ROW_HEIGHT)?;
            if self.selected == Some(at) {
                let ring = if self.focused { FOCUS_EDGE } else { 0.0 };
                surface(
                    row,
                    RADIUS,
                    (Role::Focus, ring),
                    Role::Selection,
                    theme,
                    out,
                )?;
            }
            let ink = theme.color(if item.enabled {
                Role::Text
            } else {
                Role::Muted
            });
            let x = title_x(area, item.depth);
            if let Some(open) = item.open {
                chevron(
                    x - CHEVRON / 2.0,
                    top + Self::ROW_HEIGHT / 2.0,
                    open,
                    ink,
                    out,
                )?;
            }
            let mut right = row.right() - PADDING;
            if item.detail.len() > 0 {
                let width = item.detail.width(measure)?.ceil().min(area.w() / 2.0);
                let start = (right - width).max(area.x());
                let place = Rect::new(start, top, width, Self::ROW_HEIGHT)?;
                let faint = if self.selected == Some(at) {
                    ink
                } else {
                    theme.color(Role::Muted)
                };
                item.detail.draw(place, false, faint, measure, out)?;
                right = start - PADDING;
            }
            let title = Rect::new(x, top, (right - x).max(0.0), Self::ROW_HEIGHT)?;
            item.title.draw(title, false, ink, measure, out)?;
        }
        scroll.paint(area, theme, out)?;
        out.push(Command::PopClip)
    }
}

fn title_x(area: Rect, depth: usize) -> f64 {
    area.x() + CHEVRON + (depth as f64 * INDENT).min(area.w() / 2.0)
}

fn chevron(x: f64, y: f64, open: bool, color: Rgba, out: &mut Builder) -> Result<()> {
    let (near, far) = (CHEVRON_REACH, CHEVRON_REACH / 2.0);
    let [from, tip, to] = if open {
        [(x - near, y - far), (x, y + far), (x + near, y - far)]
    } else {
        [(x - far, y - near), (x + far, y), (x - far, y + near)]
    };
    for (a, b) in [(from, tip), (tip, to)] {
        out.push(Command::Line {
            from: Point::new(a.0, a.1)?,
            to: Point::new(b.0, b.1)?,
            width: CHEVRON_WIDTH,
            color,
        })?;
    }
    Ok(())
}
