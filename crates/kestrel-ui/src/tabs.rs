use crate::{
    Action, Builder, Command, Error, Event, Face, Font, Id, Key, KeyState, Label, Measure,
    NamedKey, PointerButton, PointerKind, Rect, Result, Role, Scroll, Size, Theme, Widget, ax,
    widget::{FOCUS_EDGE, PADDING, fill, surface},
};
use std::collections::HashSet;

const MAX_TABS: usize = 256;
const MAX_TITLE_BYTES: usize = 256;
const MIN_WIDTH: f64 = 96.0;
const MAX_WIDTH: f64 = 200.0;
const MARK: f64 = 2.0;
const FONT_PT: f64 = 13.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Tabs {
    tabs: Vec<(Id, Label)>,
    selected: usize,
    focused: bool,
    follow: bool,
    scroll: Scroll,
}

impl Tabs {
    pub fn new(tabs: &[(Id, String)]) -> Result<Self> {
        if tabs.len() > MAX_TABS {
            return Err(Error::Limit("tabs"));
        }
        let font = Font::new(Face::System, FONT_PT)?;
        let mut ids = HashSet::new();
        let mut labels = Vec::with_capacity(tabs.len());
        for (id, title) in tabs {
            if title.len() > MAX_TITLE_BYTES {
                return Err(Error::Limit("tab title"));
            }
            if !ids.insert(*id) {
                return Err(Error::Invalid("duplicate tab id"));
            }
            labels.push((*id, Label::new(title, font)?));
        }
        Ok(Self {
            tabs: labels,
            selected: 0,
            focused: false,
            follow: true,
            scroll: Scroll::default(),
        })
    }

    pub fn selected(&self) -> Option<Id> {
        self.tabs.get(self.selected).map(|(id, _)| *id)
    }

    pub fn has(&self, id: Id) -> bool {
        self.position(id).is_ok()
    }

    pub fn select(&mut self, id: Id) -> Result<()> {
        self.selected = self.position(id)?;
        self.follow = true;
        Ok(())
    }

    pub fn put(&mut self, id: Id, title: &str) -> Result<()> {
        let mut tabs: Vec<_> = self
            .tabs
            .iter()
            .map(|(id, label)| (*id, label.text().to_owned()))
            .collect();
        match tabs.iter_mut().find(|(tab, _)| *tab == id) {
            Some((_, name)) => title.clone_into(name),
            None => tabs.push((id, title.to_owned())),
        }
        self.tabs = Self::new(&tabs)?.tabs;
        Ok(())
    }

    pub fn retitle(&mut self, id: Id, title: &str) -> Result<()> {
        if self.has(id) {
            self.put(id, title)?;
        }
        Ok(())
    }

    pub fn put_first(&mut self, id: Id, title: &str) -> Result<()> {
        let selected = self.selected();
        self.put(id, title)?;
        let at = self.position(id)?;
        if let Some(tabs) = self.tabs.get_mut(..=at) {
            tabs.rotate_right(1);
        }
        selected.map_or(Ok(()), |selected| self.select(selected))
    }

    pub fn close(&mut self, id: Id) -> Result<Option<Id>> {
        let at = self.position(id)?;
        self.tabs.remove(at);
        self.follow = true;
        if at < self.selected || self.selected == self.tabs.len() {
            self.selected = self.selected.saturating_sub(1);
        }
        Ok(self.selected())
    }

    pub fn reveal(&mut self, id: Id, area: Rect) -> Result<bool> {
        let Ok(at) = self.position(id) else {
            return Ok(false);
        };
        let (mut scroll, width) = self.fitted(area)?;
        scroll.reveal(Rect::new(at as f64 * width, 0.0, width, 0.0)?)?;
        self.scroll = scroll;
        self.follow = false;
        Ok(true)
    }

    pub fn ax_tabs(&self, area: Rect, area_id: Id, focused: bool) -> Result<Vec<ax::Node>> {
        const BUFFER: usize = 32;
        if self.tabs.is_empty() {
            return Ok(Vec::new());
        }
        let (scroll, width) = self.fitted(area)?;
        let total = self.tabs.len();
        let first = (scroll.position().x() / width).floor().max(0.0) as usize;
        let last = ((scroll.position().x() + area.w()) / width).ceil().max(0.0) as usize;
        let start = first.saturating_sub(BUFFER).min(total);
        let end = (last + BUFFER).min(total);
        let mut indices = Vec::with_capacity(end - start + 1);
        if self.selected < start && self.selected < total {
            indices.push(self.selected);
        }
        indices.extend(start..end);
        if self.selected >= end && self.selected < total {
            indices.push(self.selected);
        }
        let mut nodes = Vec::with_capacity(indices.len());
        for index in indices {
            let Some((id, title)) = self.tabs.get(index) else {
                continue;
            };
            let x = area.x() + index as f64 * width - scroll.position().x();
            let rect = Rect::new(x, area.y(), width, area.h())?
                .intersect(area)
                .unwrap_or(Rect::ZERO);
            let key = ax::Key::new(area_id, id.0.checked_add(1).ok_or(Error::Limit("ax key"))?);
            let selected = index == self.selected;
            let node = ax::Node::new(key, ax::Role::Tab, ax::trim_label(title.text()), rect)
                .selected(selected)
                .focused(focused && selected)
                .place(Some((index + 1, total)));
            nodes.push(node);
        }
        Ok(nodes)
    }

    fn position(&self, id: Id) -> Result<usize> {
        let mut tabs = self.tabs.iter();
        tabs.position(|(tab, _)| *tab == id)
            .ok_or(Error::Invalid("tab"))
    }

    fn fitted(&self, area: Rect) -> Result<(Scroll, f64)> {
        let count = self.tabs.len() as f64;
        let width = (area.w() / count.max(1.0))
            .clamp(MIN_WIDTH, MAX_WIDTH)
            .floor();
        let mut scroll = self.scroll;
        scroll.resize(Size::new(width * count, area.h())?, area.size())?;
        if self.follow {
            scroll.reveal(Rect::new(self.selected as f64 * width, 0.0, width, 0.0)?)?;
        }
        Ok((scroll, width))
    }
}

impl Widget for Tabs {
    fn event(&mut self, event: &Event, area: Rect, _: &dyn Measure) -> Result<Option<Action>> {
        let (scroll, width) = self.fitted(area)?;
        self.scroll = scroll;
        self.follow = false;
        let last = self.tabs.len().saturating_sub(1);
        let target = match event {
            Event::Key(key) if key.state() == KeyState::Down && key.modifiers().is_empty() => {
                match key.key() {
                    Key::Named(NamedKey::Left) => self.selected.checked_sub(1).unwrap_or(last),
                    Key::Named(NamedKey::Right) if self.selected < last => self.selected + 1,
                    Key::Named(NamedKey::Right) => 0,
                    _ => return Ok(None),
                }
            }
            Event::Pointer(pointer)
                if pointer.kind() == PointerKind::Down
                    && pointer.button() == Some(PointerButton::Left)
                    && area.contains(pointer.position()) =>
            {
                ((pointer.position().x() - area.x() + scroll.position().x()) / width) as usize
            }
            Event::Wheel(wheel) => {
                self.scroll.wheel(wheel, width)?;
                return Ok(None);
            }
            Event::Focus(focused) => {
                self.focused = *focused;
                return Ok(None);
            }
            _ => return Ok(None),
        };
        if target == self.selected || target >= self.tabs.len() {
            return Ok(None);
        }
        self.selected = target;
        self.follow = true;
        Ok(self.selected().map(Action::Select))
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let (scroll, width) = self.fitted(area)?;
        fill(area, 0.0, theme.color(Role::Bar), out)?;
        out.push(Command::PushClip(area))?;
        for (index, (_, title)) in self.tabs.iter().enumerate() {
            let x = area.x() + index as f64 * width - scroll.position().x();
            let tab = Rect::new(x, area.y(), width, area.h())?;
            if tab.intersect(area).is_none() {
                continue;
            }
            let ink = if index == self.selected {
                let ring = if self.focused { FOCUS_EDGE } else { 0.0 };
                let edge = (Role::Focus, ring);
                surface(tab, 0.0, edge, Role::Background, theme, out)?;
                let mark = Rect::new(x, area.y(), width, MARK.min(area.h()))?;
                fill(mark, 0.0, theme.color(Role::Focus), out)?;
                Role::Text
            } else {
                Role::Muted
            };
            let text = Rect::new(x + PADDING, area.y(), width - PADDING * 2.0, area.h())?;
            title.draw(text, true, theme.color(ink), measure, out)?;
        }
        out.push(Command::PopClip)
    }
}
