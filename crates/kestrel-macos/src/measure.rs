use crate::{
    Result,
    cache::{FontCache, LineCache, MAX_CACHE_BYTES, MAX_CACHE_FONTS, MAX_CACHE_LINES},
    render::to_sys_face,
};
use kestrel_sys::apple::{Font as SysFont, Line as SysLine, Metrics as SysMetrics};
use kestrel_text::{segment::grapheme_indices, utf16};
use kestrel_ui::{
    Error as UiError, Font as UiFont, MAX_TEXT_BYTES, Measure, Metrics as UiMetrics,
    Result as UiResult,
};
use std::{cell::RefCell, rc::Rc};

const LINE_HEIGHT_MULTIPLIER: f64 = 1.25;

trait MeasureBackend {
    type Font;
    type Line;

    fn font(&mut self, font: UiFont) -> std::result::Result<Self::Font, kestrel_sys::Error>;
    fn font_metrics(
        &self,
        font: &Self::Font,
    ) -> std::result::Result<SysMetrics, kestrel_sys::Error>;
    fn line(
        &mut self,
        font: &Self::Font,
        text: &str,
    ) -> std::result::Result<Self::Line, kestrel_sys::Error>;
    fn line_metrics(
        &self,
        line: &Self::Line,
    ) -> std::result::Result<SysMetrics, kestrel_sys::Error>;
    fn line_offset(
        &self,
        line: &Self::Line,
        unit: usize,
    ) -> std::result::Result<f64, kestrel_sys::Error>;
    fn line_index(
        &self,
        line: &Self::Line,
        x: f64,
    ) -> std::result::Result<Option<usize>, kestrel_sys::Error>;
}

struct SystemMeasureBackend;

impl MeasureBackend for SystemMeasureBackend {
    type Font = SysFont;
    type Line = SysLine;

    fn font(&mut self, font: UiFont) -> std::result::Result<Self::Font, kestrel_sys::Error> {
        SysFont::new(to_sys_face(font.face()), font.pt())
    }

    fn font_metrics(
        &self,
        font: &Self::Font,
    ) -> std::result::Result<SysMetrics, kestrel_sys::Error> {
        font.metrics()
    }

    fn line(
        &mut self,
        font: &Self::Font,
        text: &str,
    ) -> std::result::Result<Self::Line, kestrel_sys::Error> {
        SysLine::new(font, text)
    }

    fn line_metrics(
        &self,
        line: &Self::Line,
    ) -> std::result::Result<SysMetrics, kestrel_sys::Error> {
        line.metrics()
    }

    fn line_offset(
        &self,
        line: &Self::Line,
        unit: usize,
    ) -> std::result::Result<f64, kestrel_sys::Error> {
        line.offset(unit)
    }

    fn line_index(
        &self,
        line: &Self::Line,
        x: f64,
    ) -> std::result::Result<Option<usize>, kestrel_sys::Error> {
        line.index(x)
    }
}

struct CachedFont<F> {
    font: F,
    base: UiMetrics,
}

struct CoreMeasureInner<B: MeasureBackend> {
    backend: B,
    fonts: FontCache<CachedFont<B::Font>>,
    lines: LineCache<B::Line>,
}

impl<B: MeasureBackend> CoreMeasureInner<B> {
    fn new(backend: B) -> Self {
        Self {
            backend,
            fonts: FontCache::new(MAX_CACHE_FONTS),
            lines: LineCache::new(MAX_CACHE_LINES, MAX_CACHE_BYTES),
        }
    }

    fn clear_cache(&mut self) {
        self.fonts.clear();
        self.lines.clear();
    }

    fn cached_font(&mut self, font: UiFont) -> UiResult<Rc<CachedFont<B::Font>>> {
        let backend = &mut self.backend;
        self.fonts.get_or_try_insert(font, || {
            let sys_font = backend.font(font).map_err(map_sys_error)?;
            let raw = backend.font_metrics(&sys_font).map_err(map_sys_error)?;
            let base = fixed_line_metrics(raw)?;
            Ok(CachedFont {
                font: sys_font,
                base,
            })
        })
    }

    fn cached_line(&mut self, font: UiFont, text: &str) -> UiResult<Rc<B::Line>> {
        if let Some(existing) = self.lines.get(font, text) {
            return Ok(existing);
        }
        let cached_font = self.cached_font(font)?;
        let created = self
            .backend
            .line(&cached_font.font, text)
            .map_err(map_sys_error)?;
        let line = Rc::new(created);
        self.lines.insert(font, text, Rc::clone(&line));
        Ok(line)
    }

    fn metrics(&mut self, font: UiFont, text: &str) -> UiResult<UiMetrics> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(UiError::Limit("text bytes"));
        }
        let cached_font = self.cached_font(font)?;
        let mut metrics = cached_font.base;
        if text.is_empty() {
            return Ok(metrics);
        }
        let line = self.cached_line(font, text)?;
        let raw = self.backend.line_metrics(&line).map_err(map_sys_error)?;
        metrics.width = raw.width;
        Ok(metrics)
    }

    fn x(&mut self, font: UiFont, text: &str, offset: usize) -> UiResult<f64> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(UiError::Limit("text bytes"));
        }
        if !is_grapheme_boundary(text, offset) {
            return Err(UiError::Invalid("text offset"));
        }
        if text.is_empty() {
            return Ok(0.0);
        }
        let unit = utf16::from_utf8_offset(text, offset).ok_or(UiError::Invalid("text offset"))?;
        let line = self.cached_line(font, text)?;
        self.backend
            .line_offset(&line, unit)
            .map_err(map_query_error)
    }

    fn hit(&mut self, font: UiFont, text: &str, x: f64) -> UiResult<usize> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(UiError::Limit("text bytes"));
        }
        if !x.is_finite() {
            return Err(UiError::Invalid("x coordinate"));
        }
        if text.is_empty() {
            return Ok(0);
        }
        let line = self.cached_line(font, text)?;
        let Some(unit) = self.backend.line_index(&line, x).map_err(map_query_error)? else {
            return Err(UiError::Measure("CTLineGetStringIndexForPosition"));
        };
        let exact = utf16::to_utf8_offset(text, unit);
        let byte = exact.unwrap_or_else(|| utf16::to_utf8_offset_floor(text, unit));
        let mut previous = None;
        for (start, piece) in grapheme_indices(text) {
            let end = start + piece.len();
            if exact == Some(start) {
                return self.closest_neighbor(&line, text, x, start, previous, Some(end));
            }
            if byte < end {
                let left = start;
                let right = end;
                let left_x = self.offset_for_byte(&line, text, left)?;
                let right_x = self.offset_for_byte(&line, text, right)?;
                return Ok(pick_closer_boundary(x, left, left_x, right, right_x));
            }
            previous = Some(start);
        }
        self.closest_neighbor(&line, text, x, byte, previous, None)
    }

    fn closest_neighbor(
        &self,
        line: &B::Line,
        text: &str,
        x: f64,
        byte: usize,
        previous: Option<usize>,
        next: Option<usize>,
    ) -> UiResult<usize> {
        let mut best = byte;
        let mut pos = self.offset_for_byte(line, text, byte)?;
        if let Some(left) = previous {
            let left_x = self.offset_for_byte(line, text, left)?;
            best = pick_closer_boundary(x, left, left_x, byte, pos);
            if best == left {
                pos = left_x;
            }
        }
        if let Some(right) = next {
            let right_x = self.offset_for_byte(line, text, right)?;
            best = pick_closer_boundary(x, best, pos, right, right_x);
        }
        Ok(best)
    }

    fn offset_for_byte(&self, line: &B::Line, text: &str, byte: usize) -> UiResult<f64> {
        let unit = utf16::from_utf8_offset(text, byte).ok_or(UiError::Measure("utf16 offset"))?;
        self.backend
            .line_offset(line, unit)
            .map_err(map_query_error)
    }
}

pub struct CoreMeasure {
    inner: RefCell<CoreMeasureInner<SystemMeasureBackend>>,
}

impl CoreMeasure {
    pub fn new() -> Result<Self> {
        Ok(Self {
            inner: RefCell::new(CoreMeasureInner::new(SystemMeasureBackend)),
        })
    }

    #[cfg(test)]
    pub(crate) fn cached_lines(&self) -> usize {
        self.inner.borrow().lines.len()
    }

    pub(crate) fn clear_cache(&self) {
        self.inner.borrow_mut().clear_cache();
    }
}

impl Measure for CoreMeasure {
    fn metrics(&self, font: UiFont, text: &str) -> UiResult<UiMetrics> {
        self.inner.borrow_mut().metrics(font, text)
    }

    fn x(&self, font: UiFont, text: &str, offset: usize) -> UiResult<f64> {
        self.inner.borrow_mut().x(font, text, offset)
    }

    fn hit(&self, font: UiFont, text: &str, x: f64) -> UiResult<usize> {
        self.inner.borrow_mut().hit(font, text, x)
    }
}

fn fixed_line_metrics(raw: SysMetrics) -> UiResult<UiMetrics> {
    let ascent = raw.ascent;
    let descent = raw.descent;
    let base_sum = ascent + descent + raw.leading;
    let scaled = base_sum * LINE_HEIGHT_MULTIPLIER;
    if !base_sum.is_finite() || !scaled.is_finite() {
        return Err(UiError::Measure("font metrics"));
    }
    let line_height = scaled.ceil();
    let leading = line_height - (ascent + descent);
    Ok(UiMetrics {
        width: 0.0,
        ascent,
        descent,
        leading,
    })
}

pub(crate) fn is_grapheme_boundary(text: &str, offset: usize) -> bool {
    if offset == 0 || offset == text.len() {
        return true;
    }
    if offset > text.len() || !text.is_char_boundary(offset) {
        return false;
    }
    for (start, _) in grapheme_indices(text) {
        if start == offset {
            return true;
        }
        if start > offset {
            return false;
        }
    }
    false
}

fn pick_closer_boundary(x: f64, left: usize, left_x: f64, right: usize, right_x: f64) -> usize {
    if left_x == right_x {
        return left;
    }
    if left_x < right_x {
        if x <= left_x {
            return left;
        }
        if x >= right_x {
            return right;
        }
        if (x - left_x) <= (right_x - x) {
            left
        } else {
            right
        }
    } else {
        if x >= left_x {
            return left;
        }
        if x <= right_x {
            return right;
        }
        if (left_x - x) <= (x - right_x) {
            left
        } else {
            right
        }
    }
}

fn map_sys_error(err: kestrel_sys::Error) -> UiError {
    match err {
        kestrel_sys::Error::Limit(kind) => UiError::Limit(kind),
        kestrel_sys::Error::Invalid(kind) => UiError::Invalid(kind),
        kestrel_sys::Error::Framework(call)
        | kestrel_sys::Error::Unsupported(call)
        | kestrel_sys::Error::Os { call, .. } => UiError::Measure(call),
    }
}

fn map_query_error(err: kestrel_sys::Error) -> UiError {
    match err {
        kestrel_sys::Error::Limit(kind) => UiError::Limit(kind),
        kestrel_sys::Error::Invalid(kind)
        | kestrel_sys::Error::Framework(kind)
        | kestrel_sys::Error::Unsupported(kind)
        | kestrel_sys::Error::Os { call: kind, .. } => UiError::Measure(kind),
    }
}

#[cfg(test)]
mod tests;
