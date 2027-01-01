use crate::{
    Error, Result,
    cache::{FontCache, LineCache, MAX_CACHE_BYTES, MAX_CACHE_FONTS, MAX_CACHE_LINES},
};
use kestrel_sys::apple::{
    Bitmap, Canvas, Face as SysFace, Font as SysFont, Line as SysLine, Point as SysPoint,
    Rect as SysRect, Rgba as SysRgba, Size as SysSize,
};
use kestrel_ui::{
    Command, DisplayList, Face as UiFace, Font as UiFont, Point as UiPoint, Rect as UiRect,
    Rgba as UiRgba, Size as UiSize,
};
use std::rc::Rc;

pub const MIN_PNG_SIDE: u32 = 200;
pub const MAX_PNG_SIDE: u32 = 4096;
pub const MAX_PNG_PIXELS: usize = 40_000_000;
pub const FALLBACK_TEXT: &str = "표시할 수 없는 글";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PngSpec {
    width: u32,
    height: u32,
    scale: u8,
}

const SLOPED_HAIRLINE: f64 = 1.01;

trait ShapeBackend {
    type Font;
    type Line;

    fn font(&mut self, font: UiFont) -> std::result::Result<Self::Font, kestrel_sys::Error>;
    fn line(
        &mut self,
        font: &Self::Font,
        text: &str,
    ) -> std::result::Result<Self::Line, kestrel_sys::Error>;
}

trait DrawTarget<L> {
    fn picture(&mut self, rect: SysRect, picture: &kestrel_ui::Picture) -> Result<()>;
    fn polygon(&mut self, points: &[SysPoint], color: SysRgba) -> Result<()>;
    fn fill(&mut self, rect: SysRect, radius: f64, color: SysRgba) -> Result<()>;
    fn line(&mut self, from: SysPoint, to: SysPoint, width: f64, color: SysRgba) -> Result<()>;
    fn push_clip(&mut self, rect: SysRect) -> Result<()>;
    fn pop_clip(&mut self) -> Result<()>;
    fn text(&mut self, line: &L, origin: SysPoint, area: SysRect, color: SysRgba) -> Result<()>;
}

struct SystemShapeBackend;

impl ShapeBackend for SystemShapeBackend {
    type Font = SysFont;
    type Line = SysLine;

    fn font(&mut self, font: UiFont) -> std::result::Result<Self::Font, kestrel_sys::Error> {
        SysFont::new(to_sys_face(font.face()), font.pt())
    }

    fn line(
        &mut self,
        font: &Self::Font,
        text: &str,
    ) -> std::result::Result<Self::Line, kestrel_sys::Error> {
        SysLine::new(font, text)
    }
}

impl DrawTarget<SysLine> for Canvas<'_> {
    fn picture(&mut self, rect: SysRect, picture: &kestrel_ui::Picture) -> Result<()> {
        let picture = picture.0.downcast_ref().ok_or(Error::Invalid("picture"))?;
        Canvas::picture(self, picture, rect).map_err(Error::Sys)
    }

    fn polygon(&mut self, points: &[SysPoint], color: SysRgba) -> Result<()> {
        Canvas::polygon(self, points, color).map_err(Error::Sys)
    }
    fn fill(&mut self, rect: SysRect, radius: f64, color: SysRgba) -> Result<()> {
        Canvas::fill(self, rect, radius, color).map_err(Error::Sys)
    }

    fn line(&mut self, from: SysPoint, to: SysPoint, width: f64, color: SysRgba) -> Result<()> {
        Canvas::line(self, from, to, width, color).map_err(Error::Sys)
    }

    fn push_clip(&mut self, rect: SysRect) -> Result<()> {
        Canvas::push_clip(self, rect).map_err(Error::Sys)
    }

    fn pop_clip(&mut self) -> Result<()> {
        Canvas::pop_clip(self).map_err(Error::Sys)
    }

    fn text(
        &mut self,
        line: &SysLine,
        origin: SysPoint,
        area: SysRect,
        color: SysRgba,
    ) -> Result<()> {
        Canvas::text(self, line, origin, area, color).map_err(Error::Sys)
    }
}

struct RendererInner<B: ShapeBackend> {
    backend: B,
    fonts: FontCache<B::Font>,
    lines: LineCache<B::Line>,
    rendering_png: bool,
    fallback_used: bool,
}

impl<B: ShapeBackend> RendererInner<B> {
    fn new(backend: B) -> Self {
        Self {
            backend,
            fonts: FontCache::new(MAX_CACHE_FONTS),
            lines: LineCache::new(MAX_CACHE_LINES, MAX_CACHE_BYTES),
            rendering_png: false,
            fallback_used: false,
        }
    }

    fn clear_cache(&mut self) {
        self.fonts.clear();
        self.lines.clear();
    }

    fn draw_into<T: DrawTarget<B::Line>>(
        &mut self,
        target: &mut T,
        list: &DisplayList,
        scale: f64,
        dirty: UiRect,
    ) -> Result<()> {
        self.fallback_used = false;
        validate_scale(scale)?;
        validate_background(list)?;
        precheck_lines(list, scale)?;
        let mut open_clips = 0usize;
        let result = self.execute_commands(target, list, scale, dirty, &mut open_clips);
        if result.is_err() {
            for _ in 0..open_clips {
                let _ = target.pop_clip();
            }
        }
        result
    }

    fn execute_commands<T: DrawTarget<B::Line>>(
        &mut self,
        target: &mut T,
        list: &DisplayList,
        scale: f64,
        dirty: UiRect,
        open_clips: &mut usize,
    ) -> Result<()> {
        let mut clips = vec![list.size().rect()];
        let mut hidden = 0usize;
        for command in list.commands() {
            if hidden > 0 {
                match command {
                    Command::PushClip(_) => hidden += 1,
                    Command::PopClip => hidden -= 1,
                    _ => {}
                }
                continue;
            }
            if matches!(command, Command::PopClip) {
                clips.pop();
                target.pop_clip()?;
                *open_clips = open_clips.saturating_sub(1);
                continue;
            }
            let area = clips.last().and_then(|&clip| command.area(clip));
            let Some(area) = area.filter(|area| area.intersect(dirty).is_some()) else {
                hidden += usize::from(matches!(command, Command::PushClip(_)));
                continue;
            };
            match command {
                Command::Picture { rect, picture } => {
                    target.picture(to_sys_rect(*rect), picture)?
                }
                Command::Fill {
                    rect,
                    radius,
                    color,
                } => {
                    target.fill(to_sys_rect(*rect), *radius, to_sys_rgba(*color))?;
                }
                Command::Polygon { points, color } => target.polygon(
                    &points.iter().copied().map(to_sys_point).collect::<Vec<_>>(),
                    to_sys_rgba(*color),
                )?,
                Command::Line {
                    from,
                    to,
                    width,
                    color,
                } => {
                    let (from, to, width) = resolve_line(*from, *to, *width, scale)?;
                    target.line(from, to, width, to_sys_rgba(*color))?;
                }
                Command::Text {
                    origin,
                    font,
                    color,
                    text,
                } => {
                    let line = self.resolve_text(*font, text)?;
                    let (origin, area) = (to_sys_point(*origin), to_sys_rect(area));
                    target.text(&line, origin, area, to_sys_rgba(*color))?;
                }
                Command::PushClip(rect) => {
                    clips.push(*rect);
                    target.push_clip(whole_pixels(*rect, scale))?;
                    *open_clips += 1;
                }
                Command::PopClip => {}
            }
        }
        Ok(())
    }

    fn cached_font(&mut self, font: UiFont) -> Result<Rc<B::Font>> {
        let backend = &mut self.backend;
        self.fonts
            .get_or_try_insert(font, || backend.font(font))
            .map_err(Error::Sys)
    }

    fn resolve_text(&mut self, font: UiFont, text: &str) -> Result<Rc<B::Line>> {
        if let Some(existing) = self.lines.get(font, text) {
            return Ok(existing);
        }
        let sys_font = self.cached_font(font)?;
        match self.backend.line(&sys_font, text) {
            Ok(created) => {
                let line = Rc::new(created);
                self.lines.insert(font, text, Rc::clone(&line));
                Ok(line)
            }
            Err(kestrel_sys::Error::Framework(call)) => {
                if self.rendering_png || text == FALLBACK_TEXT {
                    return Err(Error::Sys(kestrel_sys::Error::Framework(call)));
                }
                if let Some(existing) = self.lines.get(font, FALLBACK_TEXT) {
                    self.fallback_used = true;
                    return Ok(existing);
                }
                let created = self
                    .backend
                    .line(&sys_font, FALLBACK_TEXT)
                    .map_err(Error::Sys)?;
                let line = Rc::new(created);
                self.lines.insert(font, FALLBACK_TEXT, Rc::clone(&line));
                self.fallback_used = true;
                Ok(line)
            }
            Err(err) => Err(Error::Sys(err)),
        }
    }

    fn png_with<E>(
        &mut self,
        list: &DisplayList,
        scale: u8,
        run: impl FnOnce(PngSpec, &mut Self) -> Result<E>,
    ) -> Result<E> {
        let spec = validate_png_spec(list.size(), scale)?;
        self.encode(list, spec, run)
    }
    fn encode<E>(
        &mut self,
        list: &DisplayList,
        spec: PngSpec,
        run: impl FnOnce(PngSpec, &mut Self) -> Result<E>,
    ) -> Result<E> {
        validate_background(list)?;
        precheck_lines(list, f64::from(spec.scale))?;
        self.rendering_png = true;
        let result = run(spec, self);
        self.rendering_png = false;
        result
    }
}

impl RendererInner<SystemShapeBackend> {
    fn draw_png(&mut self, list: &DisplayList, mut bitmap: Bitmap, scale: u8) -> Result<Vec<u8>> {
        self.draw_into(
            &mut bitmap.canvas(),
            list,
            f64::from(scale),
            list.size().rect(),
        )?;
        bitmap.png().map_err(Error::Sys)
    }
}

pub struct Renderer {
    inner: RendererInner<SystemShapeBackend>,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        Ok(Self {
            inner: RendererInner::new(SystemShapeBackend),
        })
    }

    pub fn draw(
        &mut self,
        canvas: &mut Canvas<'_>,
        list: &DisplayList,
        scale: f64,
        dirty: UiRect,
    ) -> Result<()> {
        canvas.push_clip(to_sys_rect(dirty))?;
        let drawn = self.inner.draw_into(canvas, list, scale, dirty);
        canvas.pop_clip()?;
        drawn
    }

    pub fn png(&mut self, list: &DisplayList, scale: u8) -> Result<Vec<u8>> {
        self.inner.png_with(list, scale, |spec, renderer| {
            let bitmap = Bitmap::new(spec.width, spec.height, spec.scale)?;
            renderer.draw_png(list, bitmap, spec.scale)
        })
    }

    pub fn picture_scale(size: UiSize) -> Result<u8> {
        picture_spec(size).map(|spec| spec.scale)
    }

    pub fn picture_png(&mut self, list: &DisplayList) -> Result<Vec<u8>> {
        let spec = picture_spec(list.size())?;
        self.inner.encode(list, spec, |spec, renderer| {
            let bitmap = Bitmap::picture(spec.width, spec.height, spec.scale)?;
            renderer.draw_png(list, bitmap, spec.scale)
        })
    }

    pub fn fallback_used(&self) -> bool {
        self.inner.fallback_used
    }

    #[cfg(test)]
    pub(crate) fn cached_lines(&self) -> usize {
        self.inner.lines.len()
    }

    pub(crate) fn clear_cache(&mut self) {
        self.inner.clear_cache();
    }
}

pub(crate) const fn to_sys_face(face: UiFace) -> SysFace {
    match face {
        UiFace::System => SysFace::System,
        UiFace::Emphasis => SysFace::Emphasis,
        UiFace::Slanted => SysFace::Slanted,
        UiFace::Mono => SysFace::Mono,
    }
}

fn to_sys_point(point: UiPoint) -> SysPoint {
    SysPoint {
        x: point.x(),
        y: point.y(),
    }
}

pub(crate) fn to_sys_rect(rect: UiRect) -> SysRect {
    SysRect {
        origin: SysPoint {
            x: rect.x(),
            y: rect.y(),
        },
        size: SysSize {
            width: rect.w(),
            height: rect.h(),
        },
    }
}

const fn to_sys_rgba(color: UiRgba) -> SysRgba {
    SysRgba {
        r: color.r,
        g: color.g,
        b: color.b,
        a: color.a,
    }
}

fn validate_scale(scale: f64) -> Result<()> {
    if !scale.is_finite() || scale <= 0.0 || !(1.0 / scale).is_finite() {
        return Err(Error::Invalid("scale"));
    }
    Ok(())
}

fn picture_spec(size: UiSize) -> Result<PngSpec> {
    png_size(size, 2, 1, 5000).or_else(|_| png_size(size, 1, 1, 10000))
}

fn validate_png_spec(size: UiSize, scale: u8) -> Result<PngSpec> {
    png_size(size, scale, MIN_PNG_SIDE, MAX_PNG_SIDE)
}
fn png_size(size: UiSize, scale: u8, min: u32, max: u32) -> Result<PngSpec> {
    if !matches!(scale, 1 | 2) {
        return Err(Error::Invalid("scale"));
    }
    let w = size.w();
    let h = size.h();
    if w.fract() != 0.0 || h.fract() != 0.0 {
        return Err(Error::Invalid("png size"));
    }
    let min_side = f64::from(min);
    let max_side = f64::from(max);
    if w < min_side || h < min_side {
        return Err(Error::Invalid("png size"));
    }
    if w > max_side || h > max_side {
        return Err(Error::Limit("png size"));
    }
    let width = w as u32;
    let height = h as u32;
    let scale_usize = usize::from(scale);
    let px_width = usize::try_from(width)
        .ok()
        .and_then(|v| v.checked_mul(scale_usize))
        .ok_or(Error::Limit("png pixels"))?;
    let px_height = usize::try_from(height)
        .ok()
        .and_then(|v| v.checked_mul(scale_usize))
        .ok_or(Error::Limit("png pixels"))?;
    let pixels = px_width
        .checked_mul(px_height)
        .ok_or(Error::Limit("png pixels"))?;
    if pixels > MAX_PNG_PIXELS {
        return Err(Error::Limit("png pixels"));
    }
    Ok(PngSpec {
        width,
        height,
        scale,
    })
}

fn validate_background(list: &DisplayList) -> Result<()> {
    let size = list.size();
    let Some(Command::Fill {
        rect,
        radius,
        color,
    }) = list.commands().first()
    else {
        return Err(Error::Invalid("background"));
    };
    if *radius != 0.0 || color.a != 255 {
        return Err(Error::Invalid("background"));
    }
    if rect.x() > 0.0 || rect.y() > 0.0 || rect.right() < size.w() || rect.bottom() < size.h() {
        return Err(Error::Invalid("background"));
    }
    Ok(())
}

fn precheck_lines(list: &DisplayList, scale: f64) -> Result<()> {
    for command in list.commands() {
        if let Command::Line {
            from, to, width, ..
        } = command
        {
            let _ = resolve_line(*from, *to, *width, scale)?;
        }
    }
    Ok(())
}

fn resolve_line(
    from: UiPoint,
    to: UiPoint,
    width: f64,
    scale: f64,
) -> Result<(SysPoint, SysPoint, f64)> {
    if width != 1.0 {
        return Ok((to_sys_point(from), to_sys_point(to), width));
    }
    let is_straight = from.x() == to.x() || from.y() == to.y();
    let pixels = if is_straight { 1.0 } else { SLOPED_HAIRLINE };
    let stroke_width = pixels / scale;
    let mut fx = from.x();
    let mut fy = from.y();
    let mut tx = to.x();
    let mut ty = to.y();
    if fy == ty {
        let y = snap_pixel_center(fy, scale)?;
        fy = y;
        ty = y;
    }
    if fx == tx {
        let x = snap_pixel_center(fx, scale)?;
        fx = x;
        tx = x;
    }
    Ok((
        SysPoint { x: fx, y: fy },
        SysPoint { x: tx, y: ty },
        stroke_width,
    ))
}

fn whole_pixels(rect: UiRect, scale: f64) -> SysRect {
    let snap = |edge: f64| (edge * scale).round() / scale;
    let (x, y) = (snap(rect.x()), snap(rect.y()));
    SysRect {
        origin: SysPoint { x, y },
        size: SysSize {
            width: snap(rect.right()) - x,
            height: snap(rect.bottom()) - y,
        },
    }
}

fn snap_pixel_center(coord: f64, scale: f64) -> Result<f64> {
    let scaled = coord * scale;
    if !scaled.is_finite() {
        return Err(Error::Invalid("line"));
    }
    let snapped = (scaled.floor() + 0.5) / scale;
    if !snapped.is_finite() {
        return Err(Error::Invalid("line"));
    }
    Ok(snapped)
}

#[cfg(test)]
pub(crate) mod tests;
