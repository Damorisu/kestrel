use crate::page::{Hit, Item, Page, PageView, access_page, draw};
use kestrel_md::Document;
use kestrel_ui::{
    Builder, Command, Event, Face, Font, Id, Measure, Metrics, Point, PointerButton, PointerKind,
    Rect, Result, Scroll, Size, Theme, ax,
};

const SIDE: f64 = 32.0;
const COLUMN: f64 = 720.0;
const TOP: f64 = 24.0;
const BOTTOM: f64 = 96.0;
const STEP: f64 = 48.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Pick {
    Note { note: String, place: String },
    Address(String),
    Tag(String),
    Task(usize),
    Toggle(usize),
    Export(usize, crate::page::Format),
}

#[derive(Default)]
pub(super) struct Reader {
    pub(super) images: Option<super::Images>,
    pub(super) path: String,
    pictured: bool,
    anchor: Option<(usize, f64)>,
    raw: std::collections::HashSet<usize>,
    figures: std::collections::HashMap<usize, crate::page::Figure>,
    count: usize,
    items: Vec<Item>,
    hits: Vec<Hit>,
    picks: Vec<Pick>,
    tops: Vec<(usize, f64)>,
    height: f64,
    width: f64,
    metrics: Option<Metrics>,
    pressed: Option<usize>,
    scroll: Scroll,
}

impl super::Note {
    pub(crate) fn toggle(&mut self, n: usize) {
        let reader = self.reader.get_mut();
        if !reader.raw.insert(n) {
            reader.raw.remove(&n);
        }
        reader.stale();
    }
    pub(crate) fn figure(
        &self,
        n: usize,
        format: crate::page::Format,
    ) -> Option<crate::output::Export> {
        let reader = self.reader.borrow();
        let figure = reader.figures.get(&n)?;
        Some(crate::output::Export::new(
            &self.title,
            figure,
            (reader.count > 1).then_some(n),
            format,
        ))
    }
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
        let metrics = measure.metrics(Font::new(Face::System, 14.)?, "원문 PNG SVG")?;
        if self.metrics != Some(metrics) {
            self.figures.clear();
            self.stale();
            self.metrics = Some(metrics);
        }
        if self.width == column.w() {
            return self.fit(area);
        }
        let mut page = Page::new(known, measure);
        page.images = self
            .images
            .as_ref()
            .map(|images| (images, self.path.as_str()));
        page.raw.clone_from(&self.raw);
        page.figures = std::mem::take(&mut self.figures);
        page.document(document, source, column.w())?;
        self.pictured = page.image_count > 0;
        self.count = page.count;
        self.figures = page.figures;
        self.figures.retain(|n, _| *n <= self.count);
        (self.items, self.hits, self.picks) = (page.items, page.hits, page.picks);
        (self.tops, self.height) = (page.tops, page.y);
        self.width = column.w();
        self.pressed = None;
        self.fit(area)?;
        if let Some((start, offset)) = self.anchor.take()
            && let Some((_, top)) = self.tops.iter().find(|(n, _)| *n == start)
        {
            self.scroll
                .move_by(0., top + offset - self.scroll.position().y())?;
        }
        Ok(())
    }

    pub(super) fn reflow(&mut self) {
        if !self.pictured {
            return;
        }
        let y = self.scroll.position().y();
        self.anchor = self
            .tops
            .iter()
            .rev()
            .find(|(_, top)| *top <= y)
            .map(|(start, top)| (*start, y - top));
        self.stale();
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
        match event {
            Event::Wheel(wheel) => {
                self.scroll.wheel(wheel, STEP)?;
            }
            Event::Key(key) => {
                self.scroll.key(key, STEP)?;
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

    pub(super) fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> Result<()> {
        let origin = self.origin(area)?;
        let (left, top) = (area.x() - origin.x(), area.y() - origin.y());
        let view = Rect::new(left, top, area.w(), area.h())?;
        out.push(Command::PushClip(area))?;
        draw(&self.items, origin, view, theme, measure, out)?;
        self.scroll.paint(area, theme, out)?;
        out.push(Command::PopClip)
    }

    pub(super) fn access(
        &self,
        document: &Document,
        source: &str,
        area: Rect,
        area_id: Id,
    ) -> Result<Vec<ax::Node>> {
        let origin = self.origin(area)?;
        let view = PageView {
            document,
            source,
            area,
            area_id,
            origin,
            items: &self.items,
            hits: &self.hits,
            picks: &self.picks,
            tops: &self.tops,
            figures: &self.figures,
            raw: &self.raw,
            height: self.height,
            width: self.width,
        };
        access_page(&view)
    }

    pub(super) fn pick_at(&self, index: usize) -> Option<Pick> {
        self.picks.get(index).cloned()
    }

    pub(super) fn reveal_pick(&mut self, index: usize, area: Rect) -> Result<bool> {
        self.fit(area)?;
        let Some(hit) = self.hits.iter().find(|hit| hit.pick == index) else {
            return Ok(false);
        };
        self.scroll
            .reveal(Rect::new(0.0, TOP + hit.area.y(), 0.0, hit.area.h())?)?;
        Ok(true)
    }
}

pub(crate) fn column(area: Rect) -> Result<Rect> {
    let width = (area.w() - SIDE * 2.0).clamp(1.0, COLUMN);
    let x = area.x() + ((area.w() - width) / 2.0).max(0.0).floor();
    Rect::new(x, area.y(), width, area.h())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_ui::Fixed;
    use std::rc::Rc;

    #[test]
    fn reading_pictures_reflows() {
        use kestrel_ui::Mode;
        let temp = std::env::temp_dir().join(format!("kestrel-pictures-{}", std::process::id()));
        std::fs::create_dir(&temp).unwrap();
        let temp = temp.canonicalize().unwrap();
        std::fs::write(temp.join("steps.png"), include_bytes!("demo/steps.png")).unwrap();
        let store = super::super::Store::Folder(kestrel_vault::Vault::open(&temp).unwrap());
        let images = super::super::Images::new(&store).unwrap();
        let mut reader = Reader {
            images: Some(images.clone()),
            path: "n.md".into(),
            ..Reader::default()
        };
        let source = "![[steps.png|300x200]]\n\n![대체 글](steps.png)\n\n![[steps.png]]";
        let doc = kestrel_md::parse(source).unwrap();
        let paint = |reader: &mut Reader, width, mode| {
            let area = Rect::new(0., 0., width, 640.).unwrap();
            reader.lay(&doc, source, &|_| true, area, &Fixed).unwrap();
            let mut out = Builder::new(area.size()).unwrap();
            reader
                .paint(area, &Theme::new(mode), &Fixed, &mut out)
                .unwrap();
            out.finish().unwrap()
        };
        for (width, mode) in [(720., Mode::Light), (214., Mode::Dark)] {
            let mut list = paint(&mut reader, width, mode);
            assert_eq!(list.snapshot().contains("steps.png"), width > 300.);
            for _ in 0..3 {
                while images.is_busy() {
                    images.poll();
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                reader.reflow();
                list = paint(&mut reader, width, mode);
            }
            let widths: Vec<_> = list
                .commands()
                .iter()
                .filter_map(|c| {
                    if let Command::Picture { rect, .. } = c {
                        Some(rect.w().round())
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(
                widths,
                if width > 300. {
                    [300., 360., 360.]
                } else {
                    [150.; 3]
                }
            );
        }
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    fn two_hundred_pictures_and_the_next_name() {
        let images = super::super::Images::new(&super::super::Store::demo()).unwrap();
        let mut reader = Reader {
            images: Some(images),
            ..Reader::default()
        };
        let source = "![[steps.png|300]]\n\n".repeat(201);
        let doc = kestrel_md::parse(&source).unwrap();
        let area = Rect::new(0., 0., 600., 320.).unwrap();
        reader.lay(&doc, &source, &|_| false, area, &Fixed).unwrap();
        assert_eq!(
            reader
                .items
                .iter()
                .filter(|i| matches!(i, Item::Image { .. }))
                .count(),
            200
        );
        assert!(
            reader
                .items
                .iter()
                .any(|i| matches!(i,Item::Text{text,..} if text=="steps.png"))
        );
        reader.scroll.move_by(0., 500.).unwrap();
        let (start, top) = *reader.tops.iter().rev().find(|(_, y)| *y <= 500.).unwrap();
        reader.reflow();
        reader
            .lay(
                &doc,
                &source,
                &|_| false,
                Rect::new(0., 0., 214., 320.).unwrap(),
                &Fixed,
            )
            .unwrap();
        let new_top = reader.tops.iter().find(|(n, _)| *n == start).unwrap().1;
        assert!((reader.scroll.position().y() - new_top - (500. - top)).abs() < 0.01);
    }

    #[test]
    fn switching_to_core_remeasures_cached_figures() {
        let source = "~~~mermaid\ngraph;A[볼트를 연다]\n~~~";
        let doc = kestrel_md::parse(source).unwrap();
        let mut reader = Reader::default();
        let area = Rect::new(0., 0., 720., 480.).unwrap();
        reader.lay(&doc, source, &|_| false, area, &Fixed).unwrap();
        let core = kestrel_macos::CoreMeasure::new().unwrap();
        reader.lay(&doc, source, &|_| false, area, &core).unwrap();
        let width = core
            .metrics(Font::new(Face::System, 14.).unwrap(), "볼트를 연다")
            .unwrap()
            .width;
        assert!(reader.figures[&1].picture.size().w() >= width + 24. + 32.);
    }

    #[test]
    fn scrolling_keeps_the_same_picture_until_width_changes() {
        let source = format!(
            "~~~mermaid\nsequenceDiagram\n{}~~~\n",
            "A->>B: hi\n".repeat(100)
        );
        let document = kestrel_md::parse(&source).unwrap();
        let mut reader = Reader::default();
        let area = Rect::new(0., 0., 450., 320.).unwrap();
        let lay = |reader: &mut Reader, area| {
            reader
                .lay(&document, &source, &|_| false, area, &Fixed)
                .unwrap()
        };
        lay(&mut reader, area);
        let picture = Rc::clone(&reader.figures[&1].picture);
        reader.scroll.move_by(0., 800.).unwrap();
        lay(&mut reader, area);
        assert!(Rc::ptr_eq(&picture, &reader.figures[&1].picture));
        lay(&mut reader, Rect::new(0., 0., 520., 320.).unwrap());
        assert!(!Rc::ptr_eq(&picture, &reader.figures[&1].picture));
    }
}
