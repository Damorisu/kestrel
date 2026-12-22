use crate::{Error, Point, Rect, Result, ScrollUnit, Size, WheelEvent};
use std::ops::Range;

const MAX_ROWS: usize = 100_000;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Scroll {
    content: Size,
    viewport: Size,
    position: Point,
}

impl Scroll {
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

    fn settle(&mut self, x: f64, y: f64) -> Result<Point> {
        let limit = |content: f64, viewport: f64| (content - viewport).max(0.0);
        self.position = Point::new(
            x.clamp(0.0, limit(self.content.w(), self.viewport.w())),
            y.clamp(0.0, limit(self.content.h(), self.viewport.h())),
        )?;
        Ok(self.position)
    }
}

fn positive(height: f64) -> Result<f64> {
    if height.is_finite() && height > 0.0 {
        Ok(height)
    } else {
        Err(Error::Invalid("row height"))
    }
}
