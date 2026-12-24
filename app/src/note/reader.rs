use super::page::{Hit, Item, Page};
use kestrel_md::Document;
use kestrel_ui::{
    Builder, Command, Event, Key, KeyState, Measure, NamedKey, Point, PointerButton, PointerKind,
    Rect, Result, Rgba, Scroll, Size, Theme,
};

const SIDE: f64 = 32.0;
const COLUMN: f64 = 720.0;
const TOP: f64 = 24.0;
const BOTTOM: f64 = 96.0;
const STEP: f64 = 48.0;
const TINT: u8 = 72;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    Note { note: String, place: String },
    Address(String),
    Tag(String),
    Task(usize),
}

#[derive(Debug, Default)]
pub(super) struct Reader {
    items: Vec<Item>,
    hits: Vec<Hit>,
    picks: Vec<Pick>,
    tops: Vec<(usize, f64)>,
    height: f64,
    width: f64,
    pressed: Option<usize>,
    scroll: Scroll,
}

impl Reader {
    pub(super) fn lay(
        &mut self,
        document: &Document,
        source: &str,
        known: &dyn Fn(&Pick) -> bool,
        area: Rect,
        measure: &dyn Measure,
    ) -> Result<()> {
        let column = column(area)?;
        if self.width == column.w() {
            return self.fit(area);
        }
        let mut page = Page::new(known, measure);
        page.document(document, source, column.w())?;
        (self.items, self.hits, self.picks) = (page.items, page.hits, page.picks);
        (self.tops, self.height) = (page.tops, page.y);
        self.width = column.w();
        self.pressed = None;
        self.fit(area)
    }

    pub(super) const fn stale(&mut self) {
        self.width = 0.0;
    }

    pub(super) fn show(&mut self, at: usize) -> Result<()> {
        let mut above = self.tops.iter().rev();
        let top = above.find(|(start, _)| *start <= at);
        let top = top.map_or(0.0, |(_, top)| *top);
        let by = top - self.scroll.position().y();
        self.scroll.move_by(0.0, by).map(drop)
    }

    fn fit(&mut self, area: Rect) -> Result<()> {
        let content = Size::new(0.0, TOP + self.height + BOTTOM)?;
        self.scroll.resize(content, area.size()).map(drop)
    }

    fn origin(&self, area: Rect) -> Result<Point> {
        let y = area.y() + TOP - self.scroll.position().y();
        Point::new(column(area)?.x(), y)
    }

    fn hit(&self, at: Point, area: Rect) -> Result<Option<usize>> {
        let origin = self.origin(area)?;
        let at = Point::new(at.x() - origin.x(), at.y() - origin.y())?;
        let hit = self.hits.iter().find(|hit| hit.area.contains(at));
        Ok(hit.map(|hit| hit.pick))
    }

    pub(super) fn event(&mut self, event: &Event, area: Rect) -> Result<Option<Pick>> {
        self.fit(area)?;
        let page = (area.h() - STEP).max(STEP);
        match event {
            Event::Wheel(wheel) => {
                self.scroll.wheel(wheel, STEP)?;
            }
            Event::Key(key) if key.state() == KeyState::Down && key.modifiers().is_empty() => {
                let by = match key.key() {
                    Key::Named(NamedKey::Up) => -STEP,
                    Key::Named(NamedKey::Down) => STEP,
                    Key::Named(NamedKey::PageUp) => -page,
                    Key::Named(NamedKey::PageDown) | Key::Char(' ') => page,
                    Key::Named(NamedKey::Home) => -self.height - TOP,
                    Key::Named(NamedKey::End) => self.height + BOTTOM,
                    _ => return Ok(None),
                };
                self.scroll.move_by(0.0, by)?;
            }
            Event::Pointer(pointer) => {
                let inside = area.contains(pointer.position());
                let under = if inside {
                    self.hit(pointer.position(), area)?
                } else {
                    None
                };
                match (pointer.kind(), pointer.button()) {
                    (PointerKind::Down, Some(PointerButton::Left)) => self.pressed = under,
                    (PointerKind::Up, Some(PointerButton::Left)) => {
                        let pressed = self.pressed.take();
                        let picked = under.filter(|_| pressed == under);
                        return Ok(picked.and_then(|at| self.picks.get(at)).cloned());
                    }
                    (PointerKind::Cancel, _) => self.pressed = None,
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(None)
    }

    pub(super) fn paint(&self, area: Rect, theme: &Theme, out: &mut Builder) -> Result<()> {
        let origin = self.origin(area)?;
        let shift = |rect: Rect| {
            Rect::new(
                rect.x() + origin.x(),
                rect.y() + origin.y(),
                rect.w(),
                rect.h(),
            )
        };
        let (left, top) = (area.x() - origin.x(), area.y() - origin.y());
        let view = Rect::new(left, top, area.w(), area.h())?;
        out.push(Command::PushClip(area))?;
        for item in self.items.iter().filter(|item| !item.is_outside(view)) {
            if out.is_crowded() {
                break;
            }
            out.push(match item {
                Item::Fill {
                    area,
                    radius,
                    role,
                    tint,
                } => Command::Fill {
                    rect: shift(*area)?,
                    radius: radius.min(area.w().min(area.h()) / 2.0),
                    color: tinted(theme.color(*role), *tint),
                },
                Item::Line {
                    from,
                    to,
                    width,
                    role,
                } => Command::Line {
                    from: Point::new(from.0 + origin.x(), from.1 + origin.y())?,
                    to: Point::new(to.0 + origin.x(), to.1 + origin.y())?,
                    width: *width,
                    color: theme.color(*role),
                },
                Item::Text {
                    x,
                    base,
                    font,
                    role,
                    text,
                } => Command::Text {
                    origin: Point::new(x + origin.x(), (base + origin.y()).round())?,
                    font: *font,
                    color: theme.color(*role),
                    text: text.clone(),
                },
            })?;
        }
        self.scroll.paint(area, theme, out)?;
        out.push(Command::PopClip)
    }
}

const fn tinted(color: Rgba, tint: bool) -> Rgba {
    if tint {
        Rgba::new(color.r, color.g, color.b, TINT)
    } else {
        color
    }
}

fn column(area: Rect) -> Result<Rect> {
    let width = (area.w() - SIDE * 2.0).clamp(1.0, COLUMN);
    let x = area.x() + ((area.w() - width) / 2.0).max(0.0).floor();
    Rect::new(x, area.y(), width, area.h())
}
