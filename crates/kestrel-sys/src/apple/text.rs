use super::{
    AffineTransform, CF_NOT_FOUND, CFIndex, CFRange, CGFloat, Point,
    cf::{Cf, CfNonNull, CfRaw, CfString, CfType},
    draw::normalize_zero,
};
use crate::{Error, Result};
use std::{ffi::c_void, ptr};

pub(super) type CtFontUiFontType = u32;

pub(super) const MIN_FONT_PT: CGFloat = 1.0;
pub(super) const MAX_FONT_PT: CGFloat = 256.0;
pub(super) const MAX_LINE_BYTES: usize = 65_536;
pub(super) const CT_FONT_UI_FONT_USER_FIXED_PITCH: CtFontUiFontType = 1;
pub(super) const CT_FONT_UI_FONT_SYSTEM: CtFontUiFontType = 2;
pub(super) const CT_FONT_UI_FONT_EMPHASIZED_SYSTEM: CtFontUiFontType = 3;
const SLANT: AffineTransform = AffineTransform {
    a: 1.0,
    b: 0.0,
    c: -0.2,
    d: 1.0,
    tx: 0.0,
    ty: 0.0,
};

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: CfRaw;
    static kCFBooleanFalse: CfRaw;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFDictionaryCreate(
        allocator: CfRaw,
        keys: *const CfRaw,
        values: *const CfRaw,
        num_values: CFIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CfRaw;
    fn CFAttributedStringCreate(alloc: CfRaw, string: CfNonNull, attributes: CfNonNull) -> CfRaw;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: CfRaw;
    static kCTForegroundColorFromContextAttributeName: CfRaw;
    static kCTTypesetterOptionAllowUnboundedLayout: CfRaw;
    fn CTFontCreateUIFontForLanguage(
        ui_type: CtFontUiFontType,
        size: CGFloat,
        language: CfRaw,
    ) -> CfRaw;
    fn CTFontCreateCopyWithAttributes(
        font: CfNonNull,
        size: CGFloat,
        matrix: *const AffineTransform,
        attributes: CfRaw,
    ) -> CfRaw;
    fn CTFontGetAscent(font: CfNonNull) -> CGFloat;
    fn CTFontGetDescent(font: CfNonNull) -> CGFloat;
    fn CTFontGetLeading(font: CfNonNull) -> CGFloat;
    fn CTTypesetterCreateWithAttributedStringAndOptions(
        string: CfNonNull,
        options: CfNonNull,
    ) -> CfRaw;
    fn CTTypesetterCreateLine(typesetter: CfNonNull, range: CFRange) -> CfRaw;
    fn CTLineGetTypographicBounds(
        line: CfNonNull,
        ascent: *mut CGFloat,
        descent: *mut CGFloat,
        leading: *mut CGFloat,
    ) -> f64;
    fn CTLineGetOffsetForStringIndex(
        line: CfNonNull,
        char_index: CFIndex,
        secondary_offset: *mut CGFloat,
    ) -> CGFloat;
    fn CTLineGetStringIndexForPosition(line: CfNonNull, position: Point) -> CFIndex;
    pub(super) fn CTLineDraw(line: CfNonNull, context: CfNonNull);
}

enum CfDictionaryTag {}
impl CfType for CfDictionaryTag {}

enum CfAttributedStringTag {}
impl CfType for CfAttributedStringTag {}

enum CtFontTag {}
impl CfType for CtFontTag {}

enum CtTypesetterTag {}
impl CfType for CtTypesetterTag {}

enum CtLineTag {}
impl CfType for CtLineTag {}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    System,
    Emphasis,
    Slanted,
    Mono,
}

impl Face {
    const fn ui_font_type(self) -> CtFontUiFontType {
        match self {
            Self::System | Self::Slanted => CT_FONT_UI_FONT_SYSTEM,
            Self::Emphasis => CT_FONT_UI_FONT_EMPHASIZED_SYSTEM,
            Self::Mono => CT_FONT_UI_FONT_USER_FIXED_PITCH,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub width: CGFloat,
    pub ascent: CGFloat,
    pub descent: CGFloat,
    pub leading: CGFloat,
}

pub struct Font(Cf<CtFontTag>);

impl Font {
    pub fn new(face: Face, pt: CGFloat) -> Result<Self> {
        create_font_with(face, pt, |ui_type, pt| {
            let create = || unsafe { CTFontCreateUIFontForLanguage(ui_type, pt, ptr::null()) };
            #[cfg(test)]
            let create = tests::inject_null("font", create);
            let raw = create();
            let font = unsafe { Cf::from_create(raw, "CTFontCreateUIFontForLanguage") }?;
            let font = if face == Face::Slanted {
                let copy = || unsafe {
                    CTFontCreateCopyWithAttributes(font.as_ptr(), 0.0, &SLANT, ptr::null())
                };
                #[cfg(test)]
                let copy = tests::inject_null("slant", copy);
                let raw = copy();
                unsafe { Cf::from_create(raw, "CTFontCreateCopyWithAttributes") }?
            } else {
                font
            };
            Ok(Self(font))
        })
    }

    pub fn metrics(&self) -> Result<Metrics> {
        let ascent = validate_metric(
            unsafe { CTFontGetAscent(self.0.as_ptr()) },
            "CTFontGetAscent",
        )?;
        let descent = validate_metric(
            unsafe { CTFontGetDescent(self.0.as_ptr()) },
            "CTFontGetDescent",
        )?;
        let leading = validate_metric(
            unsafe { CTFontGetLeading(self.0.as_ptr()) },
            "CTFontGetLeading",
        )?;
        Ok(Metrics {
            width: 0.0,
            ascent,
            descent,
            leading,
        })
    }
}

struct LineLayout {
    utf16_len: usize,
    surrogate_mids: Vec<usize>,
}

pub struct Line {
    line: Cf<CtLineTag>,
    utf16_len: usize,
    surrogate_mids: Vec<usize>,
}

impl Line {
    pub(super) fn as_ptr(&self) -> CfNonNull {
        self.line.as_ptr()
    }
    pub fn new(font: &Font, text: &str) -> Result<Self> {
        create_line_with(text, |checked, layout| {
            let cf_str = CfString::new(checked)?;
            let attrs = create_attributes(font)?;
            let raw =
                unsafe { CFAttributedStringCreate(ptr::null(), cf_str.as_ptr(), attrs.as_ptr()) };
            let attr_str = unsafe {
                Cf::<CfAttributedStringTag>::from_create(raw, "CFAttributedStringCreate")
            }?;
            let opts = create_typesetter_options()?;
            let create = || unsafe {
                CTTypesetterCreateWithAttributedStringAndOptions(attr_str.as_ptr(), opts.as_ptr())
            };
            #[cfg(test)]
            let create = tests::inject_null("typesetter", create);
            let raw = create();
            let typesetter = unsafe {
                Cf::<CtTypesetterTag>::from_create(
                    raw,
                    "CTTypesetterCreateWithAttributedStringAndOptions",
                )
            }?;
            let range = CFRange {
                location: 0,
                length: layout.utf16_len as CFIndex,
            };
            let create = || unsafe { CTTypesetterCreateLine(typesetter.as_ptr(), range) };
            #[cfg(test)]
            let create = tests::inject_null("line", create);
            let raw = create();
            let line = unsafe { Cf::from_create(raw, "CTTypesetterCreateLine") }?;
            Ok(Self {
                line,
                utf16_len: layout.utf16_len,
                surrogate_mids: layout.surrogate_mids,
            })
        })
    }

    pub fn metrics(&self) -> Result<Metrics> {
        let mut ascent: CGFloat = 0.0;
        let mut descent: CGFloat = 0.0;
        let mut leading: CGFloat = 0.0;
        let width = unsafe {
            CTLineGetTypographicBounds(self.line.as_ptr(), &mut ascent, &mut descent, &mut leading)
        };
        validate_metrics(
            width,
            ascent,
            descent,
            leading,
            "CTLineGetTypographicBounds",
        )
    }

    pub fn offset(&self, unit: usize) -> Result<CGFloat> {
        let index = self.validate_unit(unit)?;
        let x =
            unsafe { CTLineGetOffsetForStringIndex(self.line.as_ptr(), index, ptr::null_mut()) };
        validate_offset(x)
    }

    pub fn index(&self, x: CGFloat) -> Result<Option<usize>> {
        let pos = validate_hit_x(x)?;
        let raw = unsafe { CTLineGetStringIndexForPosition(self.line.as_ptr(), pos) };
        parse_hit_index(raw, self.utf16_len)
    }

    fn validate_unit(&self, unit: usize) -> Result<CFIndex> {
        if unit > self.utf16_len || self.surrogate_mids.binary_search(&unit).is_ok() {
            return Err(Error::Invalid("utf16 offset"));
        }
        Ok(unit as CFIndex)
    }
}

fn create_font_with<T>(
    face: Face,
    pt: CGFloat,
    create: impl FnOnce(CtFontUiFontType, CGFloat) -> Result<T>,
) -> Result<T> {
    let pt = validate_pt(pt)?;
    create(face.ui_font_type(), pt)
}

fn create_line_with<T>(
    text: &str,
    create: impl FnOnce(&str, LineLayout) -> Result<T>,
) -> Result<T> {
    let layout = scan_utf16(text)?;
    create(text, layout)
}

fn create_attributes(font: &Font) -> Result<Cf<CfDictionaryTag>> {
    let font_key = unsafe { kCTFontAttributeName };
    if font_key.is_null() {
        return Err(Error::Framework("kCTFontAttributeName"));
    }
    let color_key = unsafe { kCTForegroundColorFromContextAttributeName };
    if color_key.is_null() {
        return Err(Error::Framework(
            "kCTForegroundColorFromContextAttributeName",
        ));
    }
    let cf_true = unsafe { kCFBooleanTrue };
    if cf_true.is_null() {
        return Err(Error::Framework("kCFBooleanTrue"));
    }
    let keys = [font_key, color_key];
    let values = [font.0.as_ptr().as_ptr().cast_const(), cf_true];
    let key_callbacks = ptr::addr_of!(kCFTypeDictionaryKeyCallBacks).cast();
    let value_callbacks = ptr::addr_of!(kCFTypeDictionaryValueCallBacks).cast();
    let raw = unsafe {
        CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            2,
            key_callbacks,
            value_callbacks,
        )
    };
    unsafe { Cf::<CfDictionaryTag>::from_create(raw, "CFDictionaryCreate") }
}

fn create_typesetter_options() -> Result<Cf<CfDictionaryTag>> {
    let unbounded_key = unsafe { kCTTypesetterOptionAllowUnboundedLayout };
    if unbounded_key.is_null() {
        return Err(Error::Framework("kCTTypesetterOptionAllowUnboundedLayout"));
    }
    let cf_false = unsafe { kCFBooleanFalse };
    if cf_false.is_null() {
        return Err(Error::Framework("kCFBooleanFalse"));
    }
    let keys = [unbounded_key];
    let values = [cf_false];
    let key_callbacks = ptr::addr_of!(kCFTypeDictionaryKeyCallBacks).cast();
    let value_callbacks = ptr::addr_of!(kCFTypeDictionaryValueCallBacks).cast();
    let raw = unsafe {
        CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            key_callbacks,
            value_callbacks,
        )
    };
    unsafe { Cf::<CfDictionaryTag>::from_create(raw, "CFDictionaryCreate") }
}

fn validate_pt(pt: CGFloat) -> Result<CGFloat> {
    if !pt.is_finite() || !(MIN_FONT_PT..=MAX_FONT_PT).contains(&pt) {
        return Err(Error::Invalid("font size"));
    }
    Ok(pt)
}

fn validate_metric(value: CGFloat, call: &'static str) -> Result<CGFloat> {
    if !value.is_finite() || value < 0.0 {
        return Err(Error::Framework(call));
    }
    Ok(normalize_zero(value))
}

fn validate_metrics(
    width: CGFloat,
    ascent: CGFloat,
    descent: CGFloat,
    leading: CGFloat,
    call: &'static str,
) -> Result<Metrics> {
    Ok(Metrics {
        width: validate_metric(width, call)?,
        ascent: validate_metric(ascent, call)?,
        descent: validate_metric(descent, call)?,
        leading: validate_metric(leading, call)?,
    })
}

fn scan_utf16(text: &str) -> Result<LineLayout> {
    if text.len() > MAX_LINE_BYTES {
        return Err(Error::Limit("line bytes"));
    }
    let mut utf16_len = 0usize;
    let mut surrogate_mids = Vec::new();
    for ch in text.chars() {
        let units = ch.len_utf16();
        if units == 2 {
            surrogate_mids.push(utf16_len + 1);
        }
        utf16_len += units;
    }
    Ok(LineLayout {
        utf16_len,
        surrogate_mids,
    })
}

fn validate_offset(x: CGFloat) -> Result<CGFloat> {
    if !x.is_finite() {
        return Err(Error::Framework("CTLineGetOffsetForStringIndex"));
    }
    Ok(normalize_zero(x))
}

fn validate_hit_x(x: CGFloat) -> Result<Point> {
    if !x.is_finite() {
        return Err(Error::Invalid("x coordinate"));
    }
    Ok(Point {
        x: normalize_zero(x),
        y: 0.0,
    })
}

fn parse_hit_index(raw: CFIndex, utf16_len: usize) -> Result<Option<usize>> {
    if raw == CF_NOT_FOUND {
        return Ok(None);
    }
    let index = usize::try_from(raw)
        .ok()
        .filter(|&idx| idx <= utf16_len)
        .ok_or(Error::Framework("CTLineGetStringIndexForPosition"))?;
    Ok(Some(index))
}

#[cfg(test)]
mod tests;
