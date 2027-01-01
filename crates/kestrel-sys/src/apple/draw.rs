use super::{
    AffineTransform, CGFloat, Line, Point, Rect, Size,
    cf::{Cf, CfNonNull, CfRaw, CfType},
    text::CTLineDraw,
};
use crate::{Error, Result};
use std::{ffi::c_void, marker::PhantomData, ptr};

pub(super) type CgBitmapInfo = u32;

pub(super) const MIN_SIDE: u32 = 200;
pub(super) const MAX_SIDE: u32 = 4096;
pub(super) const MAX_PIXELS: usize = 40_000_000;
pub(super) const MAX_CLIP_DEPTH: usize = 65;
pub(super) const CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST: u32 = 2;
pub(super) const CG_IMAGE_BYTE_ORDER_32_LITTLE: u32 = 0x2000;
pub(super) const BITMAP_INFO_BGRA8_PREMULTIPLIED: CgBitmapInfo =
    CG_IMAGE_ALPHA_PREMULTIPLIED_FIRST | CG_IMAGE_BYTE_ORDER_32_LITTLE;

const BITS_PER_COMPONENT: usize = 8;
const BYTES_PER_PIXEL: usize = 4;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: CfRaw;
    fn CGColorSpaceCreateWithName(name: CfRaw) -> CfRaw;
    fn CGColorSpaceRelease(space: CfNonNull);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CfNonNull,
        bitmap_info: CgBitmapInfo,
    ) -> CfRaw;
    fn CGBitmapContextGetData(context: CfNonNull) -> *mut c_void;
    fn CGBitmapContextGetBytesPerRow(context: CfNonNull) -> usize;
    fn CGContextDrawImage(context: CfNonNull, rect: Rect, image: CfNonNull);
    fn CGContextRelease(context: CfNonNull);
    fn CGContextSetTextMatrix(context: CfNonNull, transform: AffineTransform);
    fn CGContextSaveGState(context: CfNonNull);
    fn CGContextRestoreGState(context: CfNonNull);
    fn CGContextScaleCTM(context: CfNonNull, sx: CGFloat, sy: CGFloat);
    fn CGContextTranslateCTM(context: CfNonNull, tx: CGFloat, ty: CGFloat);
    fn CGContextSetAllowsAntialiasing(context: CfNonNull, allows: bool);
    fn CGContextSetShouldAntialias(context: CfNonNull, should: bool);
    fn CGContextSetAllowsFontSmoothing(context: CfNonNull, allows: bool);
    fn CGContextSetShouldSmoothFonts(context: CfNonNull, should: bool);
    fn CGContextSetAllowsFontSubpixelPositioning(context: CfNonNull, allows: bool);
    fn CGContextSetShouldSubpixelPositionFonts(context: CfNonNull, should: bool);
    fn CGContextSetAllowsFontSubpixelQuantization(context: CfNonNull, allows: bool);
    fn CGContextSetShouldSubpixelQuantizeFonts(context: CfNonNull, should: bool);
    fn CGColorCreateSRGB(red: CGFloat, green: CGFloat, blue: CGFloat, alpha: CGFloat) -> CfRaw;
    fn CGColorRelease(color: CfNonNull);
    fn CGPathCreateWithRoundedRect(
        rect: Rect,
        corner_width: CGFloat,
        corner_height: CGFloat,
        transform: *const AffineTransform,
    ) -> CfRaw;
    fn CGPathRelease(path: CfNonNull);
    fn CGContextBeginPath(context: CfNonNull);
    fn CGContextSetFillColorWithColor(context: CfNonNull, color: CfNonNull);
    fn CGContextSetStrokeColorWithColor(context: CfNonNull, color: CfNonNull);
    fn CGContextSetLineWidth(context: CfNonNull, width: CGFloat);
    fn CGContextFillRect(context: CfNonNull, rect: Rect);
    fn CGContextAddPath(context: CfNonNull, path: CfNonNull);
    fn CGContextFillPath(context: CfNonNull);
    fn CGContextMoveToPoint(context: CfNonNull, x: CGFloat, y: CGFloat);
    fn CGContextAddLineToPoint(context: CfNonNull, x: CGFloat, y: CGFloat);
    fn CGContextStrokePath(context: CfNonNull);
    fn CGContextClipToRect(context: CfNonNull, rect: Rect);
}

enum CgColorSpaceTag {}
impl CfType for CgColorSpaceTag {
    unsafe fn release(ptr: CfNonNull) {
        unsafe { CGColorSpaceRelease(ptr) }
    }
}

enum CgContextTag {}
impl CfType for CgContextTag {
    unsafe fn release(ptr: CfNonNull) {
        unsafe { CGContextRelease(ptr) }
    }
}

enum CgColorTag {}
impl CfType for CgColorTag {
    unsafe fn release(ptr: CfNonNull) {
        unsafe { CGColorRelease(ptr) }
    }
}

enum CgPathTag {}
impl CfType for CgPathTag {
    unsafe fn release(ptr: CfNonNull) {
        unsafe { CGPathRelease(ptr) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BitmapSpec {
    height: u32,
    scale: u8,
    px_width: usize,
    px_height: usize,
}

pub struct Bitmap {
    ctx: Cf<CgContextTag>,
    height: u32,
    scale: u8,
    #[cfg(test)]
    px_width: usize,
    #[cfg(test)]
    px_height: usize,
    #[cfg(test)]
    bytes_per_row: usize,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, scale: u8) -> Result<Self> {
        create_bitmap_with(w, h, scale, Self::allocate)
    }
    pub fn picture(w: u32, h: u32, scale: u8) -> Result<Self> {
        let spec = validate_bitmap(w, h, scale, 1, 10000 / u32::from(scale.max(1)))?;
        Self::allocate(spec)
    }
    fn allocate(spec: BitmapSpec) -> Result<Self> {
        let srgb_name = unsafe { kCGColorSpaceSRGB };
        if srgb_name.is_null() {
            return Err(Error::Framework("kCGColorSpaceSRGB"));
        }
        let raw_space = unsafe { CGColorSpaceCreateWithName(srgb_name) };
        let space =
            unsafe { Cf::<CgColorSpaceTag>::from_create(raw_space, "CGColorSpaceCreateWithName") }?;
        let raw_ctx = unsafe {
            CGBitmapContextCreate(
                ptr::null_mut(),
                spec.px_width,
                spec.px_height,
                BITS_PER_COMPONENT,
                0,
                space.as_ptr(),
                BITMAP_INFO_BGRA8_PREMULTIPLIED,
            )
        };
        let ctx = unsafe { Cf::<CgContextTag>::from_create(raw_ctx, "CGBitmapContextCreate") }?;
        let data = unsafe { CGBitmapContextGetData(ctx.as_ptr()) };
        let bytes_per_row = unsafe { CGBitmapContextGetBytesPerRow(ctx.as_ptr()) };
        let _ = validate_buffer(data, bytes_per_row, spec.px_width, spec.px_height)?;
        Ok(Self {
            ctx,
            height: spec.height,
            scale: spec.scale,
            #[cfg(test)]
            px_width: spec.px_width,
            #[cfg(test)]
            px_height: spec.px_height,
            #[cfg(test)]
            bytes_per_row,
        })
    }

    pub fn canvas(&mut self) -> Canvas<'_> {
        let ctx = self.ctx.as_ptr();
        let scale = CGFloat::from(self.scale);
        let height = CGFloat::from(self.height);
        unsafe { CGContextSaveGState(ctx) };
        unsafe { CGContextScaleCTM(ctx, scale, scale) };
        unsafe { CGContextTranslateCTM(ctx, 0.0, height) };
        unsafe { CGContextScaleCTM(ctx, 1.0, -1.0) };
        unsafe { CGContextSetAllowsAntialiasing(ctx, true) };
        unsafe { CGContextSetShouldAntialias(ctx, true) };
        unsafe { CGContextSetAllowsFontSmoothing(ctx, true) };
        unsafe { CGContextSetShouldSmoothFonts(ctx, true) };
        unsafe { CGContextSetAllowsFontSubpixelPositioning(ctx, true) };
        unsafe { CGContextSetShouldSubpixelPositionFonts(ctx, true) };
        unsafe { CGContextSetAllowsFontSubpixelQuantization(ctx, true) };
        unsafe { CGContextSetShouldSubpixelQuantizeFonts(ctx, true) };
        Canvas {
            ctx,
            clip_depth: 0,
            _marker: PhantomData,
        }
    }

    pub(super) fn context(&self) -> CfNonNull {
        self.ctx.as_ptr()
    }
}

#[cfg(test)]
impl Bitmap {
    pub(super) fn px_size(&self) -> (usize, usize) {
        (self.px_width, self.px_height)
    }

    pub(super) fn bytes_per_row(&self) -> usize {
        self.bytes_per_row
    }

    pub(super) fn pixels(&self) -> &[u8] {
        let data = unsafe { CGBitmapContextGetData(self.ctx.as_ptr()) };
        let bytes_per_row = unsafe { CGBitmapContextGetBytesPerRow(self.ctx.as_ptr()) };
        assert_eq!(bytes_per_row, self.bytes_per_row);
        let len = validate_buffer(data, bytes_per_row, self.px_width, self.px_height).unwrap();
        unsafe { std::slice::from_raw_parts(data.cast::<u8>(), len) }
    }

    pub(super) fn pixel(&self, x: usize, y: usize) -> Option<[u8; 4]> {
        if x >= self.px_width || y >= self.px_height {
            return None;
        }
        let offset = y
            .checked_mul(self.bytes_per_row)?
            .checked_add(x.checked_mul(BYTES_PER_PIXEL)?)?;
        let end = offset.checked_add(BYTES_PER_PIXEL)?;
        let bytes = self.pixels().get(offset..end)?;
        bytes.try_into().ok()
    }
}

pub struct Canvas<'a> {
    ctx: CfNonNull,
    clip_depth: usize,
    _marker: PhantomData<&'a mut ()>,
}

impl Canvas<'_> {
    pub(super) unsafe fn with_context<R>(
        ctx: CfNonNull,
        bounds: Rect,
        draw: impl FnOnce(&mut Canvas<'_>) -> R,
    ) -> R {
        unsafe { CGContextSaveGState(ctx) };
        unsafe { CGContextClipToRect(ctx, bounds) };
        let mut canvas = Canvas {
            ctx,
            clip_depth: 0,
            _marker: PhantomData,
        };
        draw(&mut canvas)
    }

    pub fn picture(&mut self, picture: &super::picture::Picture, rect: Rect) -> Result<()> {
        let mut rect = validate_rect(rect)?;
        unsafe { CGContextSaveGState(self.ctx) };
        unsafe { CGContextTranslateCTM(self.ctx, rect.origin.x, rect.origin.y + rect.size.height) };
        unsafe { CGContextScaleCTM(self.ctx, 1., -1.) };
        rect.origin = Point::default();
        unsafe { CGContextDrawImage(self.ctx, rect, picture.image.as_ptr()) };
        unsafe { CGContextRestoreGState(self.ctx) };
        Ok(())
    }

    pub fn fill(&mut self, rect: Rect, radius: CGFloat, color: Rgba) -> Result<()> {
        let rect = validate_rect(rect)?;
        let radius = clamp_radius(rect, radius)?;
        if rect.size.width == 0.0 || rect.size.height == 0.0 {
            return Ok(());
        }
        let color = srgb_color(color)?;
        let path = if radius > 0.0 {
            let raw_path =
                unsafe { CGPathCreateWithRoundedRect(rect, radius, radius, ptr::null()) };
            Some(unsafe { Cf::<CgPathTag>::from_create(raw_path, "CGPathCreateWithRoundedRect") }?)
        } else {
            None
        };
        unsafe { CGContextBeginPath(self.ctx) };
        unsafe { CGContextSetFillColorWithColor(self.ctx, color.as_ptr()) };
        if let Some(path) = path {
            unsafe { CGContextAddPath(self.ctx, path.as_ptr()) };
            unsafe { CGContextFillPath(self.ctx) };
        } else {
            unsafe { CGContextFillRect(self.ctx, rect) };
        }
        Ok(())
    }

    pub fn polygon(&mut self, points: &[Point], color: Rgba) -> Result<()> {
        let [first, rest @ ..] = points else {
            return Err(Error::Limit("polygon points"));
        };
        if !(3..=16).contains(&points.len()) {
            return Err(Error::Limit("polygon points"));
        }
        for p in points {
            validate_point(*p)?;
        }
        let color = srgb_color(color)?;
        unsafe { CGContextBeginPath(self.ctx) };
        unsafe { CGContextSetFillColorWithColor(self.ctx, color.as_ptr()) };
        unsafe { CGContextMoveToPoint(self.ctx, first.x, first.y) };
        for p in rest {
            unsafe { CGContextAddLineToPoint(self.ctx, p.x, p.y) };
        }
        unsafe { CGContextFillPath(self.ctx) };
        Ok(())
    }
    pub fn line(&mut self, from: Point, to: Point, width: CGFloat, color: Rgba) -> Result<()> {
        let from = validate_point(from)?;
        let to = validate_point(to)?;
        let width = validate_line_width(width)?;
        let color = srgb_color(color)?;
        unsafe { CGContextBeginPath(self.ctx) };
        unsafe { CGContextSetStrokeColorWithColor(self.ctx, color.as_ptr()) };
        unsafe { CGContextSetLineWidth(self.ctx, width) };
        unsafe { CGContextMoveToPoint(self.ctx, from.x, from.y) };
        unsafe { CGContextAddLineToPoint(self.ctx, to.x, to.y) };
        unsafe { CGContextStrokePath(self.ctx) };
        Ok(())
    }

    pub fn push_clip(&mut self, rect: Rect) -> Result<()> {
        let rect = validate_rect(rect)?;
        if self.clip_depth >= MAX_CLIP_DEPTH {
            return Err(Error::Limit("clip depth"));
        }
        unsafe { CGContextSaveGState(self.ctx) };
        unsafe { CGContextBeginPath(self.ctx) };
        unsafe { CGContextClipToRect(self.ctx, rect) };
        self.clip_depth += 1;
        Ok(())
    }

    pub fn pop_clip(&mut self) -> Result<()> {
        if self.clip_depth == 0 {
            return Err(Error::Invalid("empty clip stack"));
        }
        self.clip_depth -= 1;
        unsafe { CGContextRestoreGState(self.ctx) };
        Ok(())
    }

    pub fn text(&mut self, line: &Line, origin: Point, area: Rect, color: Rgba) -> Result<()> {
        let origin = validate_point(origin)?;
        let area = validate_rect(area)?;
        let color = srgb_color(color)?;
        let ctx = self.ctx;
        let matrix = AffineTransform {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: -1.0,
            tx: origin.x,
            ty: origin.y,
        };
        unsafe { CGContextSaveGState(ctx) };
        unsafe { CGContextBeginPath(ctx) };
        unsafe { CGContextClipToRect(ctx, area) };
        unsafe { CGContextSetFillColorWithColor(ctx, color.as_ptr()) };
        unsafe { CGContextSetTextMatrix(ctx, matrix) };
        unsafe { CTLineDraw(line.as_ptr(), ctx) };
        unsafe { CGContextRestoreGState(ctx) };
        Ok(())
    }
}

impl Drop for Canvas<'_> {
    fn drop(&mut self) {
        for _ in 0..=self.clip_depth {
            unsafe { CGContextRestoreGState(self.ctx) };
        }
    }
}

fn srgb_color(color: Rgba) -> Result<Cf<CgColorTag>> {
    let r = CGFloat::from(color.r) / 255.0;
    let g = CGFloat::from(color.g) / 255.0;
    let b = CGFloat::from(color.b) / 255.0;
    let a = CGFloat::from(color.a) / 255.0;
    let raw = unsafe { CGColorCreateSRGB(r, g, b, a) };
    unsafe { Cf::<CgColorTag>::from_create(raw, "CGColorCreateSRGB") }
}

fn validate_bitmap(w: u32, h: u32, scale: u8, min: u32, max: u32) -> Result<BitmapSpec> {
    if !matches!(scale, 1 | 2) {
        return Err(Error::Invalid("bitmap scale"));
    }
    if w < min || h < min {
        return Err(Error::Invalid("bitmap size"));
    }
    if w > max || h > max {
        return Err(Error::Limit("bitmap size"));
    }
    let scale_usize = usize::from(scale);
    let px_width = usize::try_from(w)
        .ok()
        .and_then(|v| v.checked_mul(scale_usize))
        .ok_or(Error::Limit("bitmap pixels"))?;
    let px_height = usize::try_from(h)
        .ok()
        .and_then(|v| v.checked_mul(scale_usize))
        .ok_or(Error::Limit("bitmap pixels"))?;
    let pixels = px_width
        .checked_mul(px_height)
        .ok_or(Error::Limit("bitmap pixels"))?;
    if pixels > MAX_PIXELS {
        return Err(Error::Limit("bitmap pixels"));
    }
    Ok(BitmapSpec {
        height: h,
        scale,
        px_width,
        px_height,
    })
}

fn create_bitmap_with<T>(
    w: u32,
    h: u32,
    scale: u8,
    create: impl FnOnce(BitmapSpec) -> Result<T>,
) -> Result<T> {
    let spec = validate_bitmap(w, h, scale, MIN_SIDE, MAX_SIDE)?;
    create(spec)
}

fn validate_buffer(
    data: *mut c_void,
    bytes_per_row: usize,
    px_width: usize,
    px_height: usize,
) -> Result<usize> {
    if data.is_null() {
        return Err(Error::Framework("CGBitmapContextGetData"));
    }
    let min_row_bytes = px_width
        .checked_mul(BYTES_PER_PIXEL)
        .ok_or(Error::Framework("CGBitmapContextGetBytesPerRow"))?;
    if bytes_per_row < min_row_bytes {
        return Err(Error::Framework("CGBitmapContextGetBytesPerRow"));
    }
    let total_bytes = bytes_per_row
        .checked_mul(px_height)
        .ok_or(Error::Framework("CGBitmapContextGetBytesPerRow"))?;
    if total_bytes > isize::MAX as usize {
        return Err(Error::Framework("CGBitmapContextGetBytesPerRow"));
    }
    Ok(total_bytes)
}

pub(super) fn normalize_zero(value: CGFloat) -> CGFloat {
    if value == 0.0 { 0.0 } else { value }
}

fn validate_point(point: Point) -> Result<Point> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return Err(Error::Invalid("point"));
    }
    Ok(Point {
        x: normalize_zero(point.x),
        y: normalize_zero(point.y),
    })
}

fn validate_rect(rect: Rect) -> Result<Rect> {
    if !rect.origin.x.is_finite()
        || !rect.origin.y.is_finite()
        || !rect.size.width.is_finite()
        || !rect.size.height.is_finite()
        || rect.size.width < 0.0
        || rect.size.height < 0.0
        || !(rect.origin.x + rect.size.width).is_finite()
        || !(rect.origin.y + rect.size.height).is_finite()
    {
        return Err(Error::Invalid("rect"));
    }
    Ok(Rect {
        origin: Point {
            x: normalize_zero(rect.origin.x),
            y: normalize_zero(rect.origin.y),
        },
        size: Size {
            width: normalize_zero(rect.size.width),
            height: normalize_zero(rect.size.height),
        },
    })
}

fn clamp_radius(rect: Rect, radius: CGFloat) -> Result<CGFloat> {
    if !radius.is_finite() {
        return Err(Error::Invalid("radius"));
    }
    let min_side = rect.size.width.min(rect.size.height);
    let half = min_side * 0.5;
    let max_radius = if half + half > min_side { 0.0 } else { half };
    Ok(normalize_zero(radius.clamp(0.0, max_radius)))
}

fn validate_line_width(width: CGFloat) -> Result<CGFloat> {
    if !width.is_finite() || width <= 0.0 {
        return Err(Error::Invalid("line width"));
    }
    Ok(width)
}

#[cfg(test)]
mod tests;
