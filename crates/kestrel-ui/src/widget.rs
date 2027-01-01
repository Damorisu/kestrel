use crate::{
    Builder, Command, Error, Event, Font, Id, Key, KeyState, MAX_TEXT_BYTES, Measure, Metrics,
    NamedKey, Point, PointerButton, PointerKind, Rect, Result, Rgba, Role, Theme, visible,
};
use kestrel_text::segment::graphemes;

pub(crate) const PADDING: f64 = 8.0;
pub(crate) const RADIUS: f64 = 6.0;
pub(crate) const EDGE: f64 = 1.0;
pub(crate) const FOCUS_EDGE: f64 = 2.0;
const CUT: &str = "…";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Activate(Id),
    Select(Id),
    Expand(Id, bool),
    Resize(Id, f64),
    Edit(Id),
}

pub trait Widget {
    fn event(&mut self, event: &Event, area: Rect, measure: &dyn Measure)
    -> Result<Option<Action>>;

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    text: String,
    tail: usize,
    font: Font,
}

impl Label {
    pub fn new(text: &str, font: Font) -> Result<Self> {
        Self::with_tail(text, "", font)
    }

    pub fn with_tail(text: &str, tail: &str, font: Font) -> Result<Self> {
        let tail = visible(tail)?;
        let text = visible(text)? + &tail;
        if text.len().max(CUT.len() + tail.len()) > MAX_TEXT_BYTES {
            return Err(Error::Limit("text bytes"));
        }
        Ok(Self {
            text,
            tail: tail.len(),
            font,
        })
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    pub(crate) const fn len(&self) -> usize {
        self.text.len()
    }

    pub(crate) fn width(&self, measure: &dyn Measure) -> Result<f64> {
        Ok(measure.metrics(self.font, &self.text)?.width)
    }

    fn cut(&self, room: f64, measure: &dyn Measure) -> Result<Option<String>> {
        let tail = self.text.split_at(self.text.len() - self.tail).1;
        let ending = format!("{CUT}{tail}");
        let room = room - measure.metrics(self.font, &ending)?.width;
        if room < 0.0 {
            return Ok(None);
        }
        let most = MAX_TEXT_BYTES - ending.len();
        let end = measure.hit(self.font, &self.text, room)?;
        let mut kept = self.text.get(..end).unwrap_or_default();
        while kept.len() > most || measure.x(self.font, &self.text, kept.len())? > room {
            let last = graphemes(kept).last().map_or(0, str::len);
            kept = kept.get(..kept.len() - last).unwrap_or_default();
        }
        Ok(Some(format!("{}{ending}", kept.trim_end())))
    }

    pub fn draw(
        &self,
        area: Rect,
        centered: bool,
        color: Rgba,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let metrics = measure.metrics(self.font, &self.text)?;
        let cut = if metrics.width > area.w() {
            self.cut(area.w(), measure)?
        } else {
            None
        };
        let slack = if centered {
            ((area.w() - metrics.width) / 2.0).max(0.0)
        } else {
            0.0
        };
        let origin = Point::new((area.x() + slack).round(), baseline(area, &metrics))?;
        out.push(Command::PushClip(area))?;
        out.push(Command::Text {
            origin,
            font: self.font,
            color,
            text: cut.unwrap_or_else(|| self.text.clone()),
        })?;
        out.push(Command::PopClip)
    }
}

impl Widget for Label {
    fn event(&mut self, _: &Event, _: Rect, _: &dyn Measure) -> Result<Option<Action>> {
        Ok(None)
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        self.draw(area, false, theme.color(Role::Text), measure, out)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    id: Id,
    label: Label,
    enabled: bool,
    focused: bool,
    pressed_inside: Option<bool>,
}

impl Button {
    pub const fn new(id: Id, label: Label, enabled: bool) -> Self {
        Self {
            id,
            label,
            enabled,
            focused: false,
            pressed_inside: None,
        }
    }

    pub fn relabel(&mut self, label: Label) {
        self.label = label;
    }

    pub fn label(&self) -> &str {
        self.label.text()
    }

    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn draw(
        &self,
        area: Rect,
        dim: bool,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let edge = if self.focused {
            (Role::Focus, FOCUS_EDGE)
        } else {
            (Role::Track, EDGE)
        };
        let face = if self.pressed_inside == Some(true) {
            Role::Selection
        } else {
            Role::Panel
        };
        let ink = if dim || !self.enabled {
            Role::Muted
        } else {
            Role::Text
        };
        let inner = surface(area, RADIUS, edge, face, theme, out)?;
        let gap = (PADDING / 2.0).min(inner.w() / 2.0);
        let inner = Rect::new(inner.x() + gap, inner.y(), inner.w() - gap * 2.0, inner.h())?;
        self.label.draw(inner, true, theme.color(ink), measure, out)
    }
}

impl Widget for Button {
    fn event(&mut self, event: &Event, area: Rect, _: &dyn Measure) -> Result<Option<Action>> {
        let activated = match event {
            _ if !self.enabled => false,
            Event::Key(key) => {
                key.state() == KeyState::Down
                    && !key.repeat()
                    && key.modifiers().is_empty()
                    && matches!(key.key(), Key::Named(NamedKey::Enter) | Key::Char(' '))
            }
            Event::Pointer(pointer) => {
                let inside = area.contains(pointer.position());
                match (pointer.kind(), pointer.button()) {
                    (PointerKind::Down, Some(PointerButton::Left)) => {
                        self.pressed_inside = inside.then_some(true);
                        false
                    }
                    (PointerKind::Drag, Some(PointerButton::Left)) => {
                        self.pressed_inside = self.pressed_inside.map(|_| inside);
                        false
                    }
                    (PointerKind::Up, Some(PointerButton::Left)) => {
                        self.pressed_inside.take().is_some() && inside
                    }
                    (PointerKind::Cancel, _) => {
                        self.pressed_inside = None;
                        false
                    }
                    _ => false,
                }
            }
            Event::Focus(focused) => {
                self.focused = *focused;
                self.pressed_inside = self.pressed_inside.filter(|_| *focused);
                false
            }
            _ => false,
        };
        Ok(activated.then_some(Action::Activate(self.id)))
    }

    fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        self.draw(area, false, theme, measure, out)
    }
}

pub fn baseline(area: Rect, metrics: &Metrics) -> f64 {
    let above = (area.h() - metrics.ascent - metrics.descent) / 2.0;
    (area.y() + above + metrics.ascent).round()
}

pub(crate) fn surface(
    area: Rect,
    radius: f64,
    (edge, width): (Role, f64),
    face: Role,
    theme: &Theme,
    out: &mut Builder,
) -> Result<Rect> {
    let (dx, dy) = (width.min(area.w() / 2.0), width.min(area.h() / 2.0));
    let (w, h) = (area.w() - dx * 2.0, area.h() - dy * 2.0);
    let inner = Rect::new(area.x() + dx, area.y() + dy, w, h)?;
    if width > 0.0 {
        fill(area, radius, theme.color(edge), out)?;
    }
    fill(inner, (radius - width).max(0.0), theme.color(face), out)?;
    Ok(inner)
}

pub(crate) fn fill(rect: Rect, radius: f64, color: Rgba, out: &mut Builder) -> Result<()> {
    out.push(Command::Fill {
        rect,
        radius: radius.min(rect.w().min(rect.h()) * 0.5),
        color,
    })
}
