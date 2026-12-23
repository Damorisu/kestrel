use crate::{
    Action, Builder, Error, Event, Id, Key, KeyState, Measure, NamedKey, PointerButton,
    PointerKind, Rect, Result, Role, Theme, Widget, widget::fill,
};

const STEP: f64 = 8.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Divider {
    id: Id,
    open_width: f64,
    min: f64,
    max: f64,
    closed: bool,
    before_right_panel: bool,
    focused: bool,
    grabbed: Option<(f64, f64)>,
}

impl Divider {
    pub fn new(id: Id, width: f64, min: f64, max: f64) -> Result<Self> {
        let mut divider = Self {
            id,
            open_width: 0.0,
            min: 0.0,
            max: 0.0,
            closed: false,
            before_right_panel: false,
            focused: false,
            grabbed: None,
        };
        divider.restore(width, false)?;
        divider.limit(min, max)?;
        Ok(divider)
    }

    #[must_use]
    pub const fn before_right_panel(mut self) -> Self {
        self.before_right_panel = true;
        self
    }

    pub const fn width(&self) -> f64 {
        if self.closed {
            0.0
        } else {
            self.open_width.clamp(self.min, self.max)
        }
    }

    pub fn limit(&mut self, min: f64, max: f64) -> Result<f64> {
        if !(0.0 <= min && min <= max && max.is_finite()) {
            return Err(Error::Invalid("divider range"));
        }
        self.min = min;
        self.max = max;
        Ok(self.width())
    }

    pub fn resize(&mut self, delta: f64) -> Result<f64> {
        if !delta.is_finite() {
            return Err(Error::Invalid("divider delta"));
        }
        if !self.closed {
            self.open_width = (self.width() + delta).clamp(self.min, self.max);
        }
        Ok(self.width())
    }

    pub const fn toggle(&mut self) -> f64 {
        self.closed = !self.closed;
        self.width()
    }

    pub const fn kept(&self) -> (f64, bool) {
        (self.open_width, self.closed)
    }

    pub fn restore(&mut self, width: f64, closed: bool) -> Result<f64> {
        if !width.is_finite() || width < 0.0 {
            return Err(Error::Invalid("divider width"));
        }
        self.open_width = width;
        self.closed = closed;
        Ok(self.width())
    }

    fn shift(&mut self, dx: f64) -> Result<f64> {
        self.resize(if self.before_right_panel { -dx } else { dx })
    }
}

impl Widget for Divider {
    fn event(&mut self, event: &Event, _: Rect, _: &dyn Measure) -> Result<Option<Action>> {
        let before = self.width();
        match event {
            Event::Key(key) if key.state() == KeyState::Down && key.modifiers().is_empty() => {
                match key.key() {
                    Key::Named(NamedKey::Left) => self.shift(-STEP)?,
                    Key::Named(NamedKey::Right) => self.shift(STEP)?,
                    Key::Named(NamedKey::Enter) if !key.repeat() => self.toggle(),
                    _ => before,
                };
            }
            Event::Pointer(pointer) => {
                let x = pointer.position().x();
                match (pointer.kind(), pointer.button()) {
                    (PointerKind::Down, Some(PointerButton::Left)) => {
                        self.grabbed = (!self.closed).then_some((x, before));
                    }
                    (PointerKind::Drag, Some(PointerButton::Left)) => {
                        if let Some((start, width)) = self.grabbed {
                            self.open_width = width;
                            self.shift(x - start)?;
                        }
                    }
                    (PointerKind::Up, Some(PointerButton::Left)) | (PointerKind::Cancel, _) => {
                        self.grabbed = None;
                    }
                    _ => {}
                }
            }
            Event::Focus(focused) => {
                self.focused = *focused;
                self.grabbed = self.grabbed.filter(|_| *focused);
            }
            _ => {}
        }
        let width = self.width();
        Ok((width != before).then_some(Action::Resize(self.id, width)))
    }

    fn paint(&self, area: Rect, theme: &Theme, _: &dyn Measure, out: &mut Builder) -> Result<()> {
        let color = if self.focused || self.grabbed.is_some() {
            Role::Focus
        } else {
            Role::Track
        };
        fill(area, 0.0, theme.color(color), out)
    }
}
