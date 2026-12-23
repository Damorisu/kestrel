use crate::{Error, Result, display::MAX_TEXT_BYTES};
use kestrel_text::segment::{grapheme_indices, graphemes};

pub const MIN_FONT_PT: f64 = 1.0;
pub const MAX_FONT_PT: f64 = 256.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    System,
    Emphasis,
    Slanted,
    Mono,
}

impl Face {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Emphasis => "emphasis",
            Self::Slanted => "slanted",
            Self::Mono => "mono",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Font {
    face: Face,
    pt: f64,
}

impl Font {
    pub fn new(face: Face, pt: f64) -> Result<Self> {
        if !pt.is_finite() || !(MIN_FONT_PT..=MAX_FONT_PT).contains(&pt) {
            return Err(Error::Invalid("font size"));
        }
        Ok(Self { face, pt })
    }

    pub const fn face(self) -> Face {
        self.face
    }

    pub const fn pt(self) -> f64 {
        self.pt
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    pub leading: f64,
}

pub trait Measure {
    fn metrics(&self, font: Font, text: &str) -> Result<Metrics>;
    fn x(&self, font: Font, text: &str, offset: usize) -> Result<f64>;
    fn hit(&self, font: Font, text: &str, x: f64) -> Result<usize>;
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Fixed;

const FIXED_ADVANCE: f64 = 8.0;
const FIXED_ASCENT: f64 = 12.0;
const FIXED_DESCENT: f64 = 4.0;
const FIXED_LEADING: f64 = 0.0;

impl Measure for Fixed {
    fn metrics(&self, _font: Font, text: &str) -> Result<Metrics> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(Error::Limit("text bytes"));
        }
        Ok(Metrics {
            width: graphemes(text).count() as f64 * FIXED_ADVANCE,
            ascent: FIXED_ASCENT,
            descent: FIXED_DESCENT,
            leading: FIXED_LEADING,
        })
    }

    fn x(&self, _font: Font, text: &str, offset: usize) -> Result<f64> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(Error::Limit("text bytes"));
        }
        if offset > text.len() {
            return Err(Error::Invalid("text offset"));
        }
        if offset == 0 {
            return Ok(0.0);
        }
        let mut index = 0usize;
        for (start, _) in grapheme_indices(text) {
            if start == offset {
                return Ok(index as f64 * FIXED_ADVANCE);
            }
            if start > offset {
                return Err(Error::Invalid("text offset"));
            }
            index += 1;
        }
        if offset == text.len() {
            Ok(index as f64 * FIXED_ADVANCE)
        } else {
            Err(Error::Invalid("text offset"))
        }
    }

    fn hit(&self, _font: Font, text: &str, x: f64) -> Result<usize> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(Error::Limit("text bytes"));
        }
        if !x.is_finite() {
            return Err(Error::Invalid("x coordinate"));
        }
        if text.is_empty() || x <= 0.0 {
            return Ok(0);
        }
        for (index, (start, _)) in grapheme_indices(text).enumerate() {
            let midpoint = index as f64 * FIXED_ADVANCE + FIXED_ADVANCE * 0.5;
            if x <= midpoint {
                return Ok(start);
            }
        }
        Ok(text.len())
    }
}
