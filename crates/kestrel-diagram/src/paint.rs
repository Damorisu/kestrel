use super::{Measure, Picture, Shape, Tip, layout};
use kestrel_ui::{Builder, Command, Face, Font, Point, Rect, Result, Role, Theme};
use layout::{Card, Pt};
use std::{
    fmt::Write,
    ops::ControlFlow::{self, Break, Continue},
};
fn polygon(c: &Card) -> Vec<Pt> {
    let (w, h) = (c.w / 2., c.h / 2.);
    let d = 12_f64.min(w);
    let pts = match c.shape {
        Shape::Diamond => vec![(0., -h), (w, 0.), (0., h), (-w, 0.)],
        Shape::Hex => vec![
            (-w + d, -h),
            (w - d, -h),
            (w, 0.),
            (w - d, h),
            (-w + d, h),
            (-w, 0.),
        ],
        Shape::Flag => vec![(-w, -h), (w, -h), (w, h), (-w, h), (-w + d, 0.)],
        Shape::LeanR => vec![(-w + d, -h), (w, -h), (w - d, h), (-w, h)],
        Shape::LeanL => vec![(-w, -h), (w - d, -h), (w, h), (-w + d, h)],
        Shape::TrapB => vec![(-w + d, -h), (w - d, -h), (w, h), (-w, h)],
        Shape::TrapT => vec![(-w, -h), (w, -h), (w - d, h), (-w + d, h)],
        Shape::Cylinder => vec![
            (-w, -h + 6.),
            (-w * 0.7, -h + 2.),
            (0., -h),
            (w * 0.7, -h + 2.),
            (w, -h + 6.),
            (w, h - 6.),
            (w * 0.7, h - 2.),
            (0., h),
            (-w * 0.7, h - 2.),
            (-w, h - 6.),
        ],
        _ => return vec![],
    };
    pts.into_iter().map(|(x, y)| (x + c.x, y + c.y)).collect()
}
fn radius(c: &Card) -> f64 {
    let r = c.w.min(c.h) / 2.;
    match c.shape {
        Shape::Circle | Shape::Ring | Shape::Pill => r,
        Shape::Round | Shape::Group => r.min(8.),
        _ => 0.,
    }
}
pub(crate) fn boundary(c: &Card, p: Pt) -> Pt {
    let (dx, dy) = (p.0 - c.x, p.1 - c.y);
    let mut t = f64::INFINITY;
    let pts = polygon(c);
    if pts.is_empty() {
        let (w, h) = (c.w / 2., c.h / 2.);
        let r = radius(c);
        t = (w / dx.abs()).min(h / dy.abs());
        if r > 0. && dx.abs() * t > w - r && dy.abs() * t > h - r {
            let mut lo = 0.;
            for _ in 0..40 {
                let mid = (lo + t) / 2.;
                if (dx.abs() * mid - w + r)
                    .max(0.)
                    .hypot((dy.abs() * mid - h + r).max(0.))
                    <= r
                {
                    lo = mid
                } else {
                    t = mid
                }
            }
        }
    } else {
        for (&a, &b) in pts.iter().zip(pts.iter().cycle().skip(1)) {
            let (ex, ey) = (b.0 - a.0, b.1 - a.1);
            let det = dx * ey - dy * ex;
            let (x, y) = (a.0 - c.x, a.1 - c.y);
            let u = (x * dy - y * dx) / det;
            let v = (x * ey - y * ex) / det;
            if (0.0..=1.).contains(&u) && v >= 0. {
                t = t.min(v)
            }
        }
    }
    if t.is_finite() {
        (c.x + t * dx, c.y + t * dy)
    } else {
        (c.x, c.y)
    }
}
enum Mark<'a> {
    Rect(f64, f64, f64, f64, f64, Role),
    Poly(Vec<Pt>, Role),
    Path(Vec<Pt>, f64, bool, Role),
    Text(&'a Card),
}
fn arrow(tip: Tip, (x, y): Pt, (a, b): Pt) -> Option<Mark<'static>> {
    let len = (x - a).hypot(y - b);
    if len == 0. {
        return None;
    }
    let (u, v) = ((x - a) / len, (y - b) / len);
    let p = |s: f64, t: f64| (x - u * s - v * t, y - v * s + u * t);
    let role = Role::Muted;
    Some(match tip {
        Tip::None => return None,
        Tip::Dot => Mark::Rect(x - 4., y - 4., 8., 8., 4., role),
        Tip::Cross => Mark::Path(
            vec![p(8., 4.), p(0., -4.), p(4., 0.), p(8., -4.), p(0., 4.)],
            1.25,
            false,
            role,
        ),
        Tip::Arrow => Mark::Poly(vec![p(9., 4.), (x, y), p(9., -4.)], role),
        Tip::Open => Mark::Path(vec![p(9., 4.), (x, y), p(9., -4.)], 1.25, false, role),
    })
}
fn visible(a: Point, b: Point, view: Rect, pad: f64) -> Option<(f64, f64)> {
    let mut lo = 0_f64;
    let mut hi = 1_f64;
    for (start, end, min, max) in [
        (a.x(), b.x(), view.x() - pad, view.right() + pad),
        (a.y(), b.y(), view.y() - pad, view.bottom() + pad),
    ] {
        let span = end - start;
        if span == 0. {
            if start < min || start > max {
                return None;
            }
            continue;
        }
        let first = (min - start) / span;
        let last = (max - start) / span;
        lo = lo.max(first.min(last));
        hi = hi.min(first.max(last));
    }
    (lo <= hi).then_some((lo, hi))
}
impl Picture {
    fn marks(
        &self,
        mut emit: impl FnMut(Mark) -> ControlFlow<Result<()>>,
    ) -> ControlFlow<Result<()>> {
        let frames = self.scene.cards.iter().rev();
        let frames = frames.filter(|card| matches!(card.shape, Shape::Group | Shape::Band));
        let frames: Vec<_> = frames.collect();
        for layer in 0..2 {
            if layer == 1 {
                for (path, stroke) in &self.scene.paths {
                    emit(Mark::Path(
                        path.clone(),
                        if stroke.bold { 2.5 } else { 1.25 },
                        stroke.dash,
                        Role::Muted,
                    ))?;
                    if let [start, next, ..] = path.as_slice()
                        && let Some(arrowhead) = arrow(stroke.start, *start, *next)
                    {
                        emit(arrowhead)?
                    }
                    if let [.., previous, end] = path.as_slice()
                        && let Some(arrowhead) = arrow(stroke.end, *end, *previous)
                    {
                        emit(arrowhead)?
                    }
                }
            }
            for card in &self.scene.cards {
                let group = matches!(card.shape, Shape::Group | Shape::Band);
                if group != (layer == 0) {
                    continue;
                }
                let (x, y) = (card.x - card.w / 2., card.y - card.h / 2.);
                let mut rect = |inset: f64, role| {
                    emit(Mark::Rect(
                        x + inset,
                        y + inset,
                        card.w - 2. * inset,
                        card.h - 2. * inset,
                        (radius(card) - inset).max(0.),
                        role,
                    ))
                };
                let mut pts = polygon(card);
                if card.shape == Shape::Band {
                    rect(0., Role::Panel)?
                } else if card.shape == Shape::Plain {
                    if card.mask && !card.lines.is_empty() {
                        let under = frames.iter().find(|frame| {
                            (frame.x - card.x).abs() <= frame.w / 2.
                                && (frame.y - card.y).abs() <= frame.h / 2.
                        });
                        let role = match under.map(|frame| frame.shape) {
                            Some(Shape::Group) => Role::Bar,
                            Some(Shape::Band) => Role::Panel,
                            _ => Role::Background,
                        };
                        rect(0., role)?
                    }
                } else if pts.is_empty() {
                    rect(0., Role::Track)?;
                    rect(1., if group { Role::Bar } else { Role::Panel })?;
                    if matches!(card.shape, Shape::Ring | Shape::Double) {
                        rect(4., Role::Track)?;
                        rect(5., Role::Panel)?
                    }
                } else {
                    emit(Mark::Poly(pts.clone(), Role::Panel))?;
                    if let Some(&first) = pts.first() {
                        pts.push(first)
                    }
                    emit(Mark::Path(pts, 1.25, false, Role::Track))?;
                    if card.shape == Shape::Cylinder {
                        emit(Mark::Path(
                            vec![
                                (x, y + 6.),
                                (x + card.w * 0.15, y + 10.),
                                (card.x, y + 12.),
                                (x + card.w * 0.85, y + 10.),
                                (x + card.w, y + 6.),
                            ],
                            1.25,
                            false,
                            Role::Track,
                        ))?
                    }
                }
                if !card.lines.is_empty() {
                    emit(Mark::Text(card))?
                }
            }
        }
        Continue(())
    }
    pub fn draw(
        &self,
        area: Rect,
        view: Rect,
        theme: Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let scale = (area.w() / self.size.w()).min(1.);
        if scale == 0. || view.w() == 0. || view.h() == 0. || out.is_crowded() {
            return Ok(());
        }
        let readable = 14. * scale >= 1.;
        let font = readable.then(|| Font::new(Face::System, 14. * scale));
        let font = font.transpose()?;
        let mut pen = Pen {
            area,
            view,
            theme,
            measure,
            out,
            font,
            scale,
        };
        match self.marks(|mark| match pen.paint(mark) {
            Ok(()) if !pen.out.is_crowded() => Continue(()),
            result => Break(result),
        }) {
            Break(result) => result,
            Continue(()) => Ok(()),
        }
    }
    pub fn svg(&self, theme: Theme) -> String {
        let color = |role| {
            let c = theme.color(role);
            format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
        };
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="{0:.2}" height="{1:.2}" viewBox="0 0 {0:.2} {1:.2}"><rect width="100%" height="100%" fill="{2}"/>"#,
            self.size.w(),
            self.size.h(),
            color(Role::Background)
        );
        let points = |p: Vec<Pt>| {
            p.into_iter()
                .map(|(x, y)| format!("{x:.2},{y:.2}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let _ = self.marks(|mark| {
            match mark {
                Mark::Rect(x, y, w, h, r, role) => {
                    let fill = color(role);
                    let _ = write!(out, r#"<rect x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" rx="{r:.2}" fill="{fill}"/>"#);
                }
                Mark::Poly(p, role) => {
                    let _ = write!(out, r#"<polygon points="{}" fill="{}"/>"#, points(p), color(role));
                }
                Mark::Path(p, w, dashed, role) => {
                    let dash = if dashed { r#" stroke-dasharray="6 4""# } else { "" };
                    let _ = write!(out, r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{w:.2}"{dash}/>"#, points(p), color(role));
                }
                Mark::Text(c) => {
                    let fill = color(Role::Text);
                    let _ = write!(out, r#"<text font-family="system-ui, sans-serif" font-size="14" text-anchor="middle" xml:space="preserve" fill="{fill}">"#);
                    let mut y = c.y - c.lines.iter().map(|v| v.1).sum::<f64>() / 2.;
                    for (s, h, a, _) in &c.lines {
                        let _ = write!(out, r#"<tspan x="{:.2}" y="{:.2}">"#, c.x, y+a);
                        for ch in s.chars() {
                            match ch {
                                '&' => out.push_str("&amp;"),
                                '<' => out.push_str("&lt;"),
                                '>' => out.push_str("&gt;"),
                                '"' => out.push_str("&quot;"),
                                '\'' => out.push_str("&apos;"),
                                _ => out.push(ch)
                            }
                        }
                        out.push_str("</tspan>");
                        y += h;
                    }
                    out.push_str("</text>");
                }
            }
            Continue(())
        });
        out.push_str("</svg>");
        out
    }
}

struct Pen<'a> {
    area: Rect,
    view: Rect,
    theme: Theme,
    measure: &'a dyn Measure,
    out: &'a mut Builder,
    font: Option<Font>,
    scale: f64,
}
impl Pen<'_> {
    fn point(&self, (x, y): Pt) -> Result<Point> {
        Point::new(
            self.area.x() + x * self.scale,
            self.area.y() + y * self.scale,
        )
    }
    fn paint(&mut self, mark: Mark<'_>) -> Result<()> {
        let (view, scale, theme) = (self.view, self.scale, self.theme);
        match mark {
            Mark::Rect(x, y, w, h, r, role) => {
                let start = self.point((x, y))?;
                let rect = Rect::new(start.x(), start.y(), w * scale, h * scale)?;
                if rect.intersect(view).is_some() {
                    self.out.push(Command::Fill {
                        rect,
                        radius: r * scale,
                        color: theme.color(role),
                    })?
                }
            }
            Mark::Poly(path, role) => {
                let points = path
                    .into_iter()
                    .map(|p| self.point(p))
                    .collect::<Result<Vec<_>>>()?;
                if points.iter().any(|p| p.x() >= view.x())
                    && points.iter().any(|p| p.x() <= view.right())
                    && points.iter().any(|p| p.y() >= view.y())
                    && points.iter().any(|p| p.y() <= view.bottom())
                {
                    self.out.push(Command::Polygon {
                        points,
                        color: theme.color(role),
                    })?
                }
            }

            Mark::Path(path, width, dash, role) => self.path(&path, width, dash, role)?,
            Mark::Text(card) => self.text(card)?,
        }
        Ok(())
    }
    fn path(&mut self, path: &[Pt], width: f64, dash: bool, role: Role) -> Result<()> {
        let (view, scale, theme) = (self.view, self.scale, self.theme);
        let mut phase = 0.;
        for (&a, &b) in path.iter().zip(path.iter().skip(1)) {
            if self.out.is_crowded() {
                break;
            }
            let length = (b.0 - a.0).hypot(b.1 - a.1);
            let start = self.point(a)?;
            let end = self.point(b)?;
            let offset = phase;
            phase = (phase + length) % 10.;
            let Some((lo, hi)) = visible(start, end, view, width * scale / 2.) else {
                continue;
            };
            let at = |dist: f64| {
                Point::new(
                    start.x() + (end.x() - start.x()) * dist / length,
                    start.y() + (end.y() - start.y()) * dist / length,
                )
            };
            let mut pos = if dash {
                ((lo * length + offset) / 10.).floor() * 10. - offset
            } else {
                0.
            };
            while pos < length && pos <= hi * length && !self.out.is_crowded() {
                let stop = if dash { (pos + 6.).min(length) } else { length };
                if stop >= lo * length && stop > 0. {
                    self.out.push(Command::Line {
                        from: at(pos.max(0.))?,
                        to: at(stop)?,
                        width: width * scale,
                        color: theme.color(role),
                    })?;
                }
                if !dash {
                    break;
                }
                pos += 10.;
            }
        }

        Ok(())
    }
    fn text(&mut self, card: &Card) -> Result<()> {
        let Some(font) = self.font else {
            return Ok(());
        };
        let (view, theme) = (self.view, self.theme);
        let center = self.point((card.x, card.y))?;
        let ratio = font.pt() / 14.;
        let height = card.lines.iter().map(|line| line.1).sum::<f64>() * ratio;
        let mut y = center.y() - height / 2.;
        for (text, h, _, width) in &card.lines {
            if self.out.is_crowded() || y >= view.bottom() {
                break;
            }
            let row = h * ratio;
            let half = width * ratio / 2.;
            if y + row > view.y()
                && center.x() + half >= view.x()
                && center.x() - half <= view.right()
            {
                let metrics = self.measure.metrics(font, text)?;
                let origin = Point::new(center.x() - metrics.width / 2., y + metrics.ascent)?;
                self.out.push(Command::Text {
                    origin,
                    font,
                    color: theme.color(Role::Text),
                    text: text.clone(),
                })?;
            }
            y += row;
        }

        Ok(())
    }
}
