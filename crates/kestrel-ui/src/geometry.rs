use crate::{Error, Result};

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Point {
    x: f64,
    y: f64,
}

impl Point {
    pub fn new(x: f64, y: f64) -> Result<Self> {
        if !x.is_finite() || !y.is_finite() {
            return Err(Error::Invalid("point"));
        }
        Ok(Self { x, y })
    }

    pub const fn x(self) -> f64 {
        self.x
    }

    pub const fn y(self) -> f64 {
        self.y
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Size {
    w: f64,
    h: f64,
}

impl Size {
    pub fn new(w: f64, h: f64) -> Result<Self> {
        if !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
            return Err(Error::Invalid("size"));
        }
        Ok(Self { w, h })
    }

    pub const fn w(self) -> f64 {
        self.w
    }

    pub const fn h(self) -> f64 {
        self.h
    }

    pub const fn rect(self) -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            w: self.w,
            h: self.h,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Result<Self> {
        if !x.is_finite()
            || !y.is_finite()
            || !w.is_finite()
            || !h.is_finite()
            || w < 0.0
            || h < 0.0
            || !(x + w).is_finite()
            || !(y + h).is_finite()
        {
            return Err(Error::Invalid("rect"));
        }
        Ok(Self { x, y, w, h })
    }

    pub fn from_origin_size(origin: Point, size: Size) -> Result<Self> {
        Self::new(origin.x, origin.y, size.w, size.h)
    }

    pub const fn x(self) -> f64 {
        self.x
    }

    pub const fn y(self) -> f64 {
        self.y
    }

    pub const fn w(self) -> f64 {
        self.w
    }

    pub const fn h(self) -> f64 {
        self.h
    }

    pub const fn origin(self) -> Point {
        Point {
            x: self.x,
            y: self.y,
        }
    }

    pub const fn size(self) -> Size {
        Size {
            w: self.w,
            h: self.h,
        }
    }

    pub fn right(self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    pub fn contains(self, point: Point) -> bool {
        point.x >= self.x && point.x < self.right() && point.y >= self.y && point.y < self.bottom()
    }

    pub fn intersect(self, other: Self) -> Option<Self> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= left || bottom <= top {
            return None;
        }
        let w = (right - left).min(self.w).min(other.w);
        let h = (bottom - top).min(self.h).min(other.h);
        Self::new(left, top, w, h).ok()
    }

    pub fn union(self, other: Self) -> Self {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let w = (self.right().max(other.right()) - x).min(f64::MAX);
        let h = (self.bottom().max(other.bottom()) - y).min(f64::MAX);
        Self { x, y, w, h }
    }
}
