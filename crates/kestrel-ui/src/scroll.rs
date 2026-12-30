use crate::{
    Builder, Command, Error, Key, KeyEvent, KeyState, NamedKey, Point, Rect, Result, Rgba, Role,
    ScrollUnit, Size, Theme, WheelEvent,
};
use std::ops::Range;

const MAX_ROWS: usize = 100_000;
const THUMB: f64 = 4.0;
const THUMB_GAP: f64 = 2.0;
const THUMB_LEAST: f64 = 24.0;
const THUMB_ALPHA: u8 = 0xC0;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Scroll {
    content: Size,
    viewport: Size,
    position: Point,
}

impl Scroll {
    pub(crate) const BAR: f64 = THUMB + THUMB_GAP * 2.0;
    pub fn new(content: Size, viewport: Size) -> Self {
        Self {
            content,
            viewport,
            position: Point::default(),
        }
    }

    pub const fn position(&self) -> Point {
        self.position
    }

    pub fn resize(&mut self, content: Size, viewport: Size) -> Result<Point> {
        self.content = content;
        self.viewport = viewport;
        self.settle(self.position.x(), self.position.y())
    }

    pub fn move_by(&mut self, dx: f64, dy: f64) -> Result<Point> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(Error::Invalid("scroll delta"));
        }
        self.settle(self.position.x() + dx, self.position.y() + dy)
    }

    pub fn wheel(&mut self, event: &WheelEvent, row_height: f64) -> Result<Point> {
        let row_height = positive(row_height)?;
        let scale = match event.unit() {
            ScrollUnit::Points => 1.0,
            ScrollUnit::Lines => row_height,
        };
        self.settle(
            self.position.x() - event.dx() * scale,
            self.position.y() - event.dy() * scale,
        )
    }

    pub fn key(&mut self, event: &KeyEvent, step: f64) -> Result<Point> {
        let step = positive(step)?;
        let (page, whole) = ((self.viewport.h() - step).max(step), self.content.h());
        let is_plain = event.state() == KeyState::Down && event.modifiers().is_empty();
        let by = match event.key() {
            _ if !is_plain => 0.0,
            Key::Named(NamedKey::Up) => -step,
            Key::Named(NamedKey::Down) => step,
            Key::Named(NamedKey::PageUp) => -page,
            Key::Named(NamedKey::PageDown) | Key::Char(' ') => page,
            Key::Named(NamedKey::Home) => -whole,
            Key::Named(NamedKey::End) => whole,
            _ => 0.0,
        };
        self.move_by(0.0, by)
    }

    pub fn reveal(&mut self, part: Rect) -> Result<Point> {
        let axis = |at: f64, view: f64, start: f64, end: f64| at.max(end - view).min(start);
        self.settle(
            axis(self.position.x(), self.viewport.w(), part.x(), part.right()),
            axis(
                self.position.y(),
                self.viewport.h(),
                part.y(),
                part.bottom(),
            ),
        )
    }

    pub fn rows(&self, height: f64, count: usize) -> Result<Range<usize>> {
        let height = positive(height)?;
        if count > MAX_ROWS {
            return Err(Error::Limit("rows"));
        }
        let top = self.position.y();
        let first = (top / height).floor() as usize;
        let last = if self.viewport.h() > 0.0 {
            ((top + self.viewport.h()) / height).ceil() as usize
        } else {
            first
        };
        Ok(first.min(count)..last.min(count))
    }

    pub fn paint(&self, area: Rect, theme: &Theme, out: &mut Builder) -> Result<()> {
        let Rgba { r, g, b, .. } = theme.color(Role::Muted);
        let mut thumb = |rect: Rect| {
            out.push(Command::Fill {
                rect,
                radius: THUMB / 2.0,
                color: Rgba::new(r, g, b, THUMB_ALPHA),
            })
        };
        let (content, view, at) = (self.content, self.viewport, self.position);
        if let Some((start, length)) = thumb_span(content.h(), view.h(), at.y()) {
            let x = area.right() - THUMB - THUMB_GAP;
            thumb(Rect::new(x, area.y() + start, THUMB, length)?)?;
        }
        if let Some((start, length)) = thumb_span(content.w(), view.w(), at.x()) {
            let y = area.bottom() - THUMB - THUMB_GAP;
            thumb(Rect::new(area.x() + start, y, length, THUMB)?)?;
        }
        Ok(())
    }

    pub fn bar_room(&self) -> f64 {
        let shown = thumb_span(self.content.h(), self.viewport.h(), 0.0);
        shown.map_or(0.0, |_| Self::BAR)
    }

    fn settle(&mut self, x: f64, y: f64) -> Result<Point> {
        let limit = |content: f64, viewport: f64| (content - viewport).max(0.0);
        self.position = Point::new(
            x.clamp(0.0, limit(self.content.w(), self.viewport.w())),
            y.clamp(0.0, limit(self.content.h(), self.viewport.h())),
        )?;
        Ok(self.position)
    }
}

fn thumb_span(content: f64, view: f64, at: f64) -> Option<(f64, f64)> {
    let track = view - THUMB_GAP * 2.0;
    if content <= view || track < THUMB_LEAST {
        return None;
    }
    let length = (track * view / content).max(THUMB_LEAST);
    Some((THUMB_GAP + (track - length) * at / (content - view), length))
}

fn positive(height: f64) -> Result<f64> {
    if height.is_finite() && height > 0.0 {
        Ok(height)
    } else {
        Err(Error::Invalid("row height"))
    }
}
