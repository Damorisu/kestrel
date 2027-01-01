use crate::note::{Image, Images, Pick, is_picture};
use kestrel_diagram::{Kind as DiagramKind, Picture, Trouble};
use kestrel_md::{Align, Block, Document, Inline, Kind, Part, Property, Span as Mark};
use kestrel_md::{Task, parse, plain};
use kestrel_ui::{
    Builder, Command, Face, Font, Measure, PieceKind, Point, Rect, Result, Rgba, Role, Span, Theme,
    Widths, WrappedRow, baseline, mark_label, wrap,
};
use kestrel_vault::tags_of;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

const FIGURE_BYTES: usize = 256 * 1024;
const FIGURE_PARTS: usize = 10_000;
const LINK_GAP: f64 = 12.;
const CONTROL_GAP: f64 = 4.;
const BODY_PT: f64 = 15.0;
const BODY_LINE: f64 = 26.0;
const CODE_PT: f64 = 13.0;
const CODE_LINE: f64 = 20.0;
const SMALL_PT: f64 = 13.0;
const SMALL_LINE: f64 = 22.0;
const GAP: f64 = 14.0;
const INDENT: f64 = 28.0;
const PAD: f64 = 14.0;
const CELL_X: f64 = 10.0;
const CELL_Y: f64 = 5.0;
const NARROW: f64 = 40.0;
const ROOM: f64 = 120.0;
const BOX: f64 = 16.0;
const BAR: f64 = 3.0;
const CORNER: f64 = 8.0;
const CHIP: f64 = 4.0;
const LABEL: f64 = 64.0;
const STATE: f64 = 128.0;
const SIGN: f64 = 14.0;
const TINT: u8 = 72;

#[derive(Debug)]
pub(crate) struct Figure {
    pub(crate) kind: &'static str,
    pub(crate) picture: Rc<Picture>,
    parts: usize,
    width: f64,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Svg,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Item {
    Image {
        area: Rect,
        image: Image,
        name: String,
    },
    Figure {
        area: Rect,
        picture: Rc<Picture>,
    },
    Fill {
        area: Rect,
        radius: f64,
        role: Role,
        tint: bool,
    },
    Line {
        from: (f64, f64),
        to: (f64, f64),
        width: f64,
        role: Role,
    },
    Text {
        x: f64,
        base: f64,
        font: Font,
        role: Role,
        text: String,
    },
}

impl Item {
    pub(crate) fn is_outside(&self, view: Rect) -> bool {
        let (left, top, bottom) = match self {
            Self::Image { area, .. } | Self::Figure { area, .. } | Self::Fill { area, .. } => {
                (area.x(), area.y(), area.bottom())
            }
            Self::Line { from, to, .. } => (from.0, from.1.min(to.1), from.1.max(to.1)),
            Self::Text { x, base, font, .. } => (*x, base - font.pt() * 2.0, base + font.pt()),
        };
        left > view.right() || bottom < view.y() || top > view.bottom()
    }
}

pub(crate) fn draw(
    items: &[Item],
    origin: Point,
    view: Rect,
    theme: &Theme,
    measure: &dyn Measure,
    out: &mut Builder,
) -> Result<()> {
    let at = |x: f64, y: f64| Point::new(x + origin.x(), y + origin.y());
    let tinted = |color: Rgba| Rgba::new(color.r, color.g, color.b, TINT);
    for item in items.iter().filter(|item| !item.is_outside(view)) {
        if out.is_crowded() {
            break;
        }
        let command = match item {
            Item::Image { area, image, name } => {
                let p = at(area.x(), area.y())?;
                if let Some(picture) = image.visible(area.w()) {
                    Command::Picture {
                        rect: Rect::new(p.x(), p.y(), area.w(), area.h())?,
                        picture,
                    }
                } else {
                    Command::Text {
                        origin: at(area.x(), area.y() + SMALL_PT)?,
                        font: Font::new(Face::System, SMALL_PT)?,
                        color: theme.color(Role::Muted),
                        text: name.clone(),
                    }
                }
            }
            Item::Figure { area, picture } => {
                let shift = |rect: Rect| {
                    Rect::new(
                        rect.x() + origin.x(),
                        rect.y() + origin.y(),
                        rect.w(),
                        rect.h(),
                    )
                };
                picture.draw(shift(*area)?, shift(view)?, *theme, measure, out)?;
                continue;
            }

            Item::Fill {
                area,
                radius,
                role,
                tint,
            } => {
                let place = at(area.x(), area.y())?;
                let color = theme.color(*role);
                Command::Fill {
                    rect: Rect::new(place.x(), place.y(), area.w(), area.h())?,
                    radius: radius.min(area.w().min(area.h()) / 2.0),
                    color: if *tint { tinted(color) } else { color },
                }
            }
            Item::Line {
                from,
                to,
                width,
                role,
            } => Command::Line {
                from: at(from.0, from.1)?,
                to: at(to.0, to.1)?,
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
        };
        out.push(command)?;
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Hit {
    pub(crate) area: Rect,
    pub(crate) pick: usize,
}

#[derive(Clone, Copy)]
struct Look {
    font: Font,
    line: f64,
    role: Role,
}

#[derive(Clone, Copy, Default)]
struct Dress {
    strong: bool,
    slanted: bool,
    code: bool,
    strike: bool,
    under: bool,
    glow: bool,
    pick: Option<usize>,
    role: Option<Role>,
}

struct Embed {
    target: String,
    wiki: bool,
    width: Option<u32>,
    start: usize,
}

struct Run {
    image: Option<Embed>,
    text: String,
    font: Font,
    dress: Dress,
}

pub(crate) struct Page<'a> {
    known: &'a dyn Fn(&Pick) -> bool,
    measure: &'a dyn Measure,
    widths: Widths,
    pub(crate) raw: HashSet<usize>,
    note: bool,
    pub(crate) images: Option<(&'a Images, &'a str)>,
    pub(crate) image_count: usize,
    pub(crate) figures: HashMap<usize, Figure>,
    pub(crate) count: usize,
    bytes: usize,
    parts: usize,
    pub(crate) y: f64,
    pub(crate) items: Vec<Item>,
    pub(crate) hits: Vec<Hit>,
    pub(crate) picks: Vec<Pick>,
    pub(crate) tops: Vec<(usize, f64)>,
}

impl<'a> Page<'a> {
    pub(crate) fn new(known: &'a dyn Fn(&Pick) -> bool, measure: &'a dyn Measure) -> Self {
        Self {
            known,
            measure,
            widths: Widths::default(),
            raw: HashSet::new(),
            note: false,
            images: None,
            image_count: 0,
            figures: HashMap::new(),
            count: 0,
            bytes: 0,
            parts: 0,
            y: 0.0,
            items: Vec::new(),
            hits: Vec::new(),
            picks: Vec::new(),
            tops: Vec::new(),
        }
    }

    pub(crate) fn document(&mut self, document: &Document, source: &str, width: f64) -> Result<()> {
        self.note = true;
        let properties = document.properties(source);
        if !properties.is_empty() {
            self.front(&properties, width)?;
        }
        self.blocks(&document.blocks, 0.0, width, GAP, Role::Text)
    }

    pub(crate) fn markdown(&mut self, text: &str, width: f64) -> Result<()> {
        match parse(text) {
            Ok(document) => self.blocks(&document.blocks, 0.0, width, GAP, Role::Text),
            Err(_) => self.small(text, Role::Text, width),
        }
    }

    pub(crate) fn small(&mut self, text: &str, role: Role, width: f64) -> Result<()> {
        self.text(text, small(role)?, 0.0, width)
    }

    pub(crate) fn quote(&mut self, text: &str, width: f64) -> Result<()> {
        let plate = self.plate(0.0, width)?;
        let look = Look {
            font: Font::new(Face::System, BODY_PT)?,
            line: BODY_LINE,
            role: Role::Text,
        };
        self.y += PAD - CELL_Y;
        self.text(text, look, PAD, width - PAD * 2.0)?;
        self.y += PAD - CELL_Y;
        self.stretch(plate)
    }

    pub(crate) fn row(
        &mut self,
        label: &str,
        what: &str,
        (state, tone): (&str, Role),
        width: f64,
    ) -> Result<()> {
        let top = self.y;
        self.text(label, small(Role::Muted)?, 0.0, LABEL)?;
        let mut below = std::mem::replace(&mut self.y, top);
        let room = (width - LABEL - STATE).max(NARROW);
        let look = Look {
            line: SMALL_LINE,
            ..mono()?
        };
        self.text(what, look, LABEL, room)?;
        below = below.max(std::mem::replace(&mut self.y, top));
        let run = Run {
            image: None,
            text: state.to_owned(),
            font: Font::new(Face::System, SMALL_PT)?,
            dress: Dress::default(),
        };
        let place = (width - STATE).max(0.0);
        self.paragraph(&[run], small(tone)?, place, STATE, Align::Right)?;
        self.y = self.y.max(below);
        Ok(())
    }

    pub(crate) fn sheet(&mut self, text: &str, is_patch: bool, width: f64) -> Result<()> {
        let plate = self.plate(0.0, width)?;
        self.y += PAD / 2.0;
        self.lines(text, is_patch, (PAD, width - PAD * 2.0))?;
        self.y += PAD / 2.0;
        self.stretch(plate)
    }

    pub(crate) fn lines(
        &mut self,
        text: &str,
        is_patch: bool,
        (x, width): (f64, f64),
    ) -> Result<()> {
        if !is_patch {
            return self.text(text, mono()?, x, width);
        }
        for line in text.split('\n') {
            let (sign, rest) = match line.as_bytes().first() {
                Some(b'+' | b'-' | b' ') => line.split_at(1),
                _ => ("", line),
            };
            let role = match sign {
                "+" => Some(Role::Focus),
                "-" => Some(Role::Danger),
                _ => None,
            };
            let (top, at) = (self.y, self.items.len());
            self.text(sign, mono()?, x, SIGN)?;
            self.y = top;
            self.text(rest, mono()?, x + SIGN, (width - SIGN).max(NARROW))?;
            if let Some(role) = role {
                let area = Rect::new(x - CELL_Y, top, width + CELL_Y * 2.0, self.y - top)?;
                let back = Item::Fill {
                    area,
                    radius: 0.0,
                    role,
                    tint: true,
                };
                self.items.insert(at, back);
            }
        }
        Ok(())
    }

    fn front(&mut self, properties: &[Property], width: f64) -> Result<()> {
        let plate = self.plate(0.0, width)?;
        self.y += PAD - CELL_Y;
        let font = Font::new(Face::System, SMALL_PT)?;
        let look = |role| Look {
            font,
            line: SMALL_LINE,
            role,
        };
        let quarter = (width - PAD * 2.0) / 4.0;
        for property in properties {
            let top = self.y;
            self.tops.push((property.source.start, top));
            self.text(&property.name, look(Role::Muted), PAD, quarter)?;
            let below = self.y;
            self.y = top;
            let place = (PAD + quarter, quarter * 3.0);
            self.inline(
                &value(property),
                look(Role::Text),
                place.0,
                place.1,
                Align::None,
            )?;
            self.y = self.y.max(below);
        }
        self.y += PAD - CELL_Y;
        self.stretch(plate)?;
        self.y += GAP;
        Ok(())
    }

    fn plate(&mut self, x: f64, width: f64) -> Result<usize> {
        self.fill(Rect::new(x, self.y, width, 0.0)?, CORNER, Role::Panel);
        Ok(self.items.len() - 1)
    }

    fn stretch(&mut self, plate: usize) -> Result<()> {
        if let Some(Item::Fill { area, .. }) = self.items.get_mut(plate) {
            *area = Rect::new(area.x(), area.y(), area.w(), self.y - area.y())?;
        }
        Ok(())
    }

    fn fill(&mut self, area: Rect, radius: f64, role: Role) {
        self.items.push(Item::Fill {
            area,
            radius,
            role,
            tint: false,
        });
    }

    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, role: Role) {
        self.items.push(Item::Line {
            from,
            to,
            width,
            role,
        });
    }

    fn text(&mut self, text: &str, look: Look, x: f64, width: f64) -> Result<()> {
        let run = Run {
            image: None,
            text: text.to_owned(),
            font: look.font,
            dress: Dress::default(),
        };
        self.paragraph(&[run], look, x, width, Align::None)
    }

    fn blocks(&mut self, blocks: &[Block], x: f64, width: f64, gap: f64, role: Role) -> Result<()> {
        for (index, block) in blocks.iter().enumerate() {
            if index > 0 {
                self.y += gap;
            }
            self.block(block, x, width, role)?;
        }
        Ok(())
    }

    fn block(&mut self, block: &Block, x: f64, width: f64, role: Role) -> Result<()> {
        self.tops.push((block.source.start, self.y));
        let body = Look {
            font: Font::new(Face::System, BODY_PT)?,
            line: BODY_LINE,
            role,
        };
        match &block.kind {
            Kind::Paragraph(text) => self.inline(text, body, x, width, Align::None),
            Kind::Heading { level, text } => self.heading(*level, text, x, width),
            Kind::Code { info, text } => self.code(info, text, x, width),
            Kind::Quote(blocks) => {
                let top = self.y;
                let (inner, room) = inside(x, width, INDENT * 0.7);
                self.blocks(blocks, inner, room, GAP, role)?;
                self.bar(x, top, Role::Track)
            }
            Kind::Callout {
                name, title, body, ..
            } => self.callout(name, title, body, x, width),
            Kind::List {
                start,
                tight,
                items,
            } => {
                let gap = if *tight { 4.0 } else { GAP };
                let (inner, room) = inside(x, width, INDENT);
                let mut number = *start;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        self.y += gap;
                    }
                    self.marker(number, item.task, x)?;
                    number = number.map(|n| n.saturating_add(1));
                    let done = item.task.is_some_and(|task| task.done);
                    let role = if done { Role::Muted } else { role };
                    let top = self.y;
                    self.blocks(&item.blocks, inner, room, gap, role)?;
                    self.y = self.y.max(top + BODY_LINE);
                }
                Ok(())
            }
            Kind::Table { align, head, rows } => self.table(align, head, rows, x, width),
            Kind::Rule => {
                let y = self.y + GAP / 2.0;
                self.line((x, y), (x + width, y), 1.0, Role::Track);
                self.y += GAP;
                Ok(())
            }
        }
    }

    fn heading(&mut self, level: u8, text: &[Inline], x: f64, width: f64) -> Result<()> {
        let (pt, line, role) = match level {
            1 => (28.0, 38.0, Role::Text),
            2 => (22.0, 32.0, Role::Text),
            3 => (18.0, 28.0, Role::Text),
            4 => (16.0, BODY_LINE, Role::Text),
            _ => (BODY_PT, BODY_LINE, Role::Muted),
        };
        if self.y > 0.0 {
            self.y += GAP;
        }
        let font = Font::new(Face::Emphasis, pt)?;
        let look = Look { font, line, role };
        self.inline(text, look, x, width, Align::None)
    }

    fn code(&mut self, info: &str, text: &str, x: f64, width: f64) -> Result<()> {
        if !info
            .split_whitespace()
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("mermaid"))
        {
            return self.source(info, text, x, width, None);
        }
        self.count += 1;
        let index = self.count;
        self.bytes += text.len();
        let crowded = Some(("그림이 너무 많아 원문으로 보입니다", Role::Muted));
        if self.bytes > FIGURE_BYTES {
            return self.source(info, text, x, width, crowded);
        }
        let known = self.figures.remove(&index);
        let known = known.filter(|f| f.width == width && f.text == text);
        let drawn = known.map_or_else(|| self.figure(text, width), |figure| Ok(Some(figure)));
        let figure = match drawn {
            Ok(Some(figure)) if self.parts + figure.parts <= FIGURE_PARTS => figure,
            Ok(_) => {
                self.parts = FIGURE_PARTS;
                return self.source(info, text, x, width, crowded);
            }
            Err(err) => {
                let why = format!("그림으로 보이지 못합니다 · {err}");
                return self.source(info, text, x, width, Some((&why, Role::Danger)));
            }
        };
        self.parts += figure.parts;
        let (kind, picture) = (figure.kind, Rc::clone(&figure.picture));
        self.figures.insert(index, figure);
        if self.note {
            let show = self.raw.contains(&index);
            self.controls(kind, x, width, show)?;
            if show {
                return self.source(info, text, x, width, None);
            }
        }
        let size = picture.size();
        let scale = (width / size.w()).min(1.);
        let area = Rect::new(x, self.y, size.w() * scale, size.h() * scale)?;
        self.items.push(Item::Figure { area, picture });
        self.y = area.bottom();
        Ok(())
    }

    fn figure(&self, text: &str, width: f64) -> std::result::Result<Option<Figure>, Trouble> {
        let diagram = kestrel_diagram::read(text)?;
        let parts = diagram.count();
        if self.parts + parts > FIGURE_PARTS {
            return Ok(None);
        }
        let kind = match diagram.kind() {
            DiagramKind::Flowchart => "흐름도",
            DiagramKind::Sequence => "시퀀스",
            DiagramKind::Timeline => "연표",
            DiagramKind::Mindmap => "마인드맵",
        };
        let picture = Rc::new(diagram.lay_out(width, self.measure)?);
        let text = text.to_owned();
        Ok(Some(Figure {
            kind,
            picture,
            parts,
            width,
            text,
        }))
    }

    fn controls(&mut self, kind: &str, x: f64, width: f64, raw: bool) -> Result<()> {
        let n = self.count;
        let mut links = vec![];
        if !raw {
            links.push(("SVG", Pick::Export(n, Format::Svg)));
            links.push(("PNG", Pick::Export(n, Format::Png)));
        }
        links.push((if raw { "그림" } else { "원문" }, Pick::Toggle(n)));
        let font = Font::new(Face::System, SMALL_PT)?;
        let mut right = x + width;
        let top = self.y;
        for (label, action) in links {
            let w = self.measure.metrics(font, label)?.width;
            right -= w;
            let pick = self.pick(action);
            self.hits.push(Hit {
                area: Rect::new(right, top, w, SMALL_LINE)?,
                pick,
            });
            self.text(label, small(Role::Focus)?, right, w)?;
            self.y = top;
            right -= LINK_GAP;
        }
        if right - x < self.measure.metrics(font, kind)?.width {
            self.y += SMALL_LINE
        }
        self.text(kind, small(Role::Muted)?, x, width)?;
        self.y += CONTROL_GAP;
        Ok(())
    }

    fn source(
        &mut self,
        info: &str,
        text: &str,
        x: f64,
        width: f64,
        why: Option<(&str, Role)>,
    ) -> Result<()> {
        let plate = self.plate(x, width)?;
        let mono = Font::new(Face::Mono, CODE_PT)?;
        self.y += PAD;
        if let Some(name) = info.split_whitespace().next() {
            let small = Look {
                font: Font::new(Face::System, SMALL_PT - 1.0)?,
                line: CODE_LINE,
                role: Role::Muted,
            };
            self.text(name, small, x + PAD, width - PAD * 2.0)?;
        }
        if let Some((why, role)) = why {
            self.text(why, small(role)?, x + PAD, width - 2. * PAD)?;
        }
        let look = Look {
            font: mono,
            line: CODE_LINE,
            role: Role::Text,
        };
        let text = text.strip_suffix('\n').unwrap_or(text);
        self.text(text, look, x + PAD, width - PAD * 2.0)?;
        self.y += PAD;
        self.stretch(plate)
    }

    fn bar(&mut self, x: f64, top: f64, role: Role) -> Result<()> {
        let area = Rect::new(x, top, BAR, self.y - top)?;
        self.fill(area, BAR / 2.0, role);
        Ok(())
    }

    fn callout(
        &mut self,
        name: &str,
        title: &[Inline],
        body: &[Block],
        x: f64,
        width: f64,
    ) -> Result<()> {
        let role = match name {
            "warning" | "caution" | "attention" | "question" | "help" | "faq" => Role::Warning,
            "danger" | "error" | "bug" | "failure" | "fail" | "missing" => Role::Danger,
            "success" | "check" | "done" => Role::Provider3,
            "quote" | "cite" => Role::Muted,
            "example" => Role::Provider1,
            _ => Role::Focus,
        };
        let plate = self.plate(x, width)?;
        let top = self.y;
        let (inner, room) = inside(x, width, PAD + BAR);
        let room = (room - PAD).max(1.0);
        self.y += PAD - 4.0;
        let look = Look {
            font: Font::new(Face::Emphasis, BODY_PT)?,
            line: BODY_LINE,
            role: Role::Text,
        };
        if title.is_empty() {
            let mut letters = name.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string());
            let name = first.unwrap_or_default() + letters.as_str();
            self.text(&name, look, inner, room)?;
        } else {
            self.inline(title, look, inner, room, Align::None)?;
        }
        if !body.is_empty() {
            self.y += 4.0;
            self.blocks(body, inner, room, GAP, Role::Text)?;
        }
        self.y += PAD - 4.0;
        self.stretch(plate)?;
        self.bar(x, top, role)
    }

    fn marker(&mut self, number: Option<u32>, task: Option<Task>, x: f64) -> Result<()> {
        let middle = self.y + BODY_LINE / 2.0;
        if let Some(task) = task {
            let area = Rect::new(x + 4.0, middle - BOX / 2.0, BOX, BOX)?;
            self.fill(
                area,
                CHIP,
                if task.done { Role::Focus } else { Role::Muted },
            );
            if task.done {
                let (left, top) = (area.x(), area.y());
                let turn = (left + 7.0, top + 11.5);
                self.line((left + 3.8, top + 8.2), turn, 2.0, Role::Background);
                self.line(turn, (left + 12.2, top + 4.8), 2.0, Role::Background);
            } else {
                let inner = Rect::new(area.x() + 1.5, area.y() + 1.5, BOX - 3.0, BOX - 3.0)?;
                self.fill(inner, CHIP - 1.5, Role::Background);
            }
            let pick = self.pick(Pick::Task(task.at));
            self.hits.push(Hit {
                area: Rect::new(x, self.y, INDENT, BODY_LINE)?,
                pick,
            });
            return Ok(());
        }
        let Some(number) = number else {
            let dot = Rect::new(x + 10.0, middle - 2.5, 5.0, 5.0)?;
            self.fill(dot, 2.5, Role::Muted);
            return Ok(());
        };
        let font = Font::new(Face::System, BODY_PT)?;
        let text = format!("{number}.");
        let metrics = self.measure.metrics(font, &text)?;
        let row = Rect::new(x, self.y, INDENT, BODY_LINE)?;
        self.items.push(Item::Text {
            x: x + INDENT - 8.0 - metrics.width,
            base: baseline(row, &metrics),
            font,
            role: Role::Muted,
            text,
        });
        Ok(())
    }

    fn table(
        &mut self,
        align: &[Align],
        head: &[Vec<Inline>],
        rows: &[Vec<Vec<Inline>>],
        x: f64,
        width: f64,
    ) -> Result<()> {
        let body = Look {
            font: Font::new(Face::System, BODY_PT - 1.0)?,
            line: SMALL_LINE,
            role: Role::Text,
        };
        let bold = Look {
            font: Font::new(Face::Emphasis, BODY_PT - 1.0)?,
            ..body
        };
        let all = || std::iter::once((head, bold)).chain(rows.iter().map(|row| (&**row, body)));
        let mut sizes = vec![0.0_f64; align.len()];
        for (row, look) in all() {
            for (size, cell) in sizes.iter_mut().zip(row) {
                let runs = self.runs(cell, look)?;
                let rows = self.wrapped(&runs, f64::INFINITY)?;
                *size = rows.iter().fold(*size, |size, row| size.max(row.width));
            }
        }
        share(&mut sizes, width - align.len() as f64 * CELL_X * 2.0);
        let total: f64 = sizes.iter().map(|size| size + CELL_X * 2.0).sum();
        let top = self.y;
        let plate = self.plate(x, total)?;
        for (index, (row, look)) in all().enumerate() {
            let start = self.y;
            if let Some(first) = row.iter().flatten().next() {
                self.tops.push((first.source.start, start));
            }
            let mut bottom = start + look.line;
            let mut left = x + CELL_X;
            for ((size, align), cell) in sizes.iter().zip(align).zip(row) {
                self.y = start + CELL_Y;
                self.inline(cell, look, left, *size, *align)?;
                bottom = bottom.max(self.y);
                left += size + CELL_X * 2.0;
            }
            self.y = bottom + CELL_Y;
            if index == 0 {
                self.stretch(plate)?;
            }
            self.line((x, self.y), (x + total, self.y), 1.0, Role::Track);
        }
        self.line((x, top), (x + total, top), 1.0, Role::Track);
        let mut edge = x;
        for size in std::iter::once(0.0).chain(sizes.iter().map(|size| size + CELL_X * 2.0)) {
            edge += size;
            self.line((edge, top), (edge, self.y), 1.0, Role::Track);
        }
        Ok(())
    }

    fn inline(
        &mut self,
        text: &[Inline],
        look: Look,
        x: f64,
        width: f64,
        align: Align,
    ) -> Result<()> {
        let runs = self.runs(text, look)?;
        let mut rest = runs.as_slice();
        while let Some(i) = rest.iter().position(|run| run.image.is_some()) {
            let (before, after) = rest.split_at(i);
            if !before.is_empty() {
                self.paragraph(before, look, x, width, align)?;
            }
            let Some((run, next)) = after.split_first() else {
                break;
            };
            if let Some(embed) = &run.image {
                self.embed(embed, &run.text, x, width.max(1.))?;
            }
            rest = next;
        }
        if !rest.is_empty() {
            self.paragraph(rest, look, x, width, align)?;
        }
        Ok(())
    }

    fn embed(&mut self, embed: &Embed, name: &str, x: f64, room: f64) -> Result<()> {
        self.tops.push((embed.start, self.y));
        self.image_count += 1;
        let muted = small(Role::Muted)?;
        let Some((images, from)) = self.images.filter(|_| self.image_count <= 200) else {
            return self.text(name, muted, x, room);
        };
        if embed.target.len() > 3 * 1023 {
            return self.text(&format!("{name} · 읽을 수 없습니다"), muted, x, room);
        }
        let limit = embed.width.map_or(room, f64::from).min(room);
        let image = images.image(from, &embed.target, embed.wiki);
        let (w, h) = match image.size(limit) {
            Some(Err(why)) => return self.text(&format!("{name} · {why}"), muted, x, room),
            None => (limit, SMALL_LINE),
            Some(Ok((w, h))) => {
                let (w, h) = (f64::from(w), f64::from(h));
                let width = if embed.width.is_some() {
                    limit
                } else {
                    limit.min(w)
                };
                let scale = (width / w).min(2000. / h);
                (w * scale, h * scale)
            }
        };
        self.items.push(Item::Image {
            area: Rect::new(x, self.y, w, h)?,
            image,
            name: name.to_owned(),
        });
        self.y += h;
        Ok(())
    }

    fn runs(&mut self, text: &[Inline], look: Look) -> Result<Vec<Run>> {
        let mut runs = Vec::new();
        self.collect(text, look, Dress::default(), &mut runs)?;
        Ok(runs)
    }

    fn pick(&mut self, pick: Pick) -> usize {
        self.picks.push(pick);
        self.picks.len() - 1
    }

    fn collect(
        &mut self,
        text: &[Inline],
        look: Look,
        dress: Dress,
        runs: &mut Vec<Run>,
    ) -> Result<()> {
        for inline in text {
            let mut push = |text: &str, dress: Dress| {
                let face = match (dress.code, dress.strong, dress.slanted) {
                    (true, _, _) => Face::Mono,
                    (_, true, _) => Face::Emphasis,
                    (_, _, true) => Face::Slanted,
                    _ => look.font.face(),
                };
                let pt = look.font.pt() - if dress.code { 1.5 } else { 0.0 };
                runs.push(Run {
                    image: None,
                    text: text.to_owned(),
                    font: Font::new(face, pt)?,
                    dress,
                });
                Ok(())
            };
            if self.images.is_some() {
                let image = match &inline.span {
                    Mark::Image { target, .. } if !target.contains(':') => {
                        Some((target, false, None))
                    }
                    Mark::Wiki {
                        note,
                        alias,
                        embed: true,
                        ..
                    } if is_picture(note) => {
                        let width = alias
                            .as_deref()
                            .and_then(|s| s.split('x').next()?.parse::<u32>().ok())
                            .filter(|w| *w > 0);
                        Some((note, true, width))
                    }
                    _ => None,
                };
                if let Some((target, wiki, width)) = image {
                    runs.push(Run {
                        image: Some(Embed {
                            target: target.clone(),
                            wiki,
                            width,
                            start: inline.source.start,
                        }),
                        text: kestrel_ui::visible(&crate::note::shorten(target))?,
                        font: look.font,
                        dress,
                    });
                    continue;
                }
            }
            match &inline.span {
                Mark::Text(text) => push(text, dress)?,
                Mark::Soft => push(" ", dress)?,
                Mark::Break => push("\n", dress)?,
                Mark::Code(text) => push(
                    text,
                    Dress {
                        code: true,
                        ..dress
                    },
                )?,
                Mark::Tag(name) => {
                    let tag = Dress {
                        role: Some(Role::Focus),
                        pick: Some(self.pick(Pick::Tag(name.clone()))),
                        ..dress
                    };
                    push(&format!("#{name}"), tag)?;
                }
                Mark::Emphasis(text) => {
                    let slanted = Dress {
                        slanted: true,
                        ..dress
                    };
                    self.collect(text, look, slanted, runs)?;
                }
                Mark::Strong(text) => {
                    let strong = Dress {
                        strong: true,
                        ..dress
                    };
                    self.collect(text, look, strong, runs)?;
                }
                Mark::Strike(text) => {
                    let strike = Dress {
                        strike: true,
                        role: Some(Role::Muted),
                        ..dress
                    };
                    self.collect(text, look, strike, runs)?;
                }
                Mark::Highlight(text) => {
                    let glow = Dress {
                        glow: true,
                        ..dress
                    };
                    self.collect(text, look, glow, runs)?;
                }
                Mark::Link { target, text, .. } => {
                    let pick = Pick::Address(target.clone());
                    let known = (self.known)(&pick);
                    let link = Dress {
                        role: Some(if known { Role::Focus } else { Role::Muted }),
                        under: true,
                        pick: Some(self.pick(pick)),
                        ..dress
                    };
                    self.collect(text, look, link, runs)?;
                }
                Mark::Image { target, alt, .. } => {
                    let name = plain(alt);
                    let name = if name.is_empty() { target } else { &name };
                    let muted = Dress {
                        role: Some(Role::Muted),
                        ..dress
                    };
                    push(&format!("[그림: {name}]"), muted)?;
                }
                Mark::Wiki {
                    note,
                    place,
                    alias,
                    embed,
                } => {
                    let place = place.as_deref().unwrap_or_default();
                    let label = match (alias, note.is_empty(), place.is_empty()) {
                        (Some(alias), _, _) => alias.clone(),
                        (None, false, true) => note.clone(),
                        (None, true, _) => place.to_owned(),
                        (None, false, false) => format!("{note} > {place}"),
                    };
                    let label = if *embed {
                        format!("[끼움: {label}]")
                    } else {
                        label
                    };
                    let pick = Pick::Note {
                        note: note.clone(),
                        place: place.to_owned(),
                    };
                    let known = (self.known)(&pick);
                    let wiki = Dress {
                        role: Some(if known { Role::Focus } else { Role::Muted }),
                        under: !known,
                        pick: Some(self.pick(pick)),
                        ..dress
                    };
                    push(&label, wiki)?;
                }
            }
        }
        Ok(())
    }

    fn wrapped(&mut self, runs: &[Run], width: f64) -> Result<Vec<WrappedRow>> {
        let spans: Vec<_> = runs
            .iter()
            .map(|run| Span {
                text: &run.text,
                font: run.font,
            })
            .collect();
        wrap(&spans, width, self.measure, &mut self.widths)
    }

    fn paragraph(
        &mut self,
        runs: &[Run],
        look: Look,
        x: f64,
        width: f64,
        align: Align,
    ) -> Result<()> {
        let metrics = self.measure.metrics(look.font, "")?;
        for row in self.wrapped(runs, width.max(1.0))? {
            let area = Rect::new(x, self.y, width.max(1.0), look.line)?;
            let base = baseline(area, &metrics);
            let slack = (width - row.width).max(0.0);
            let left = x + match align {
                Align::Right => slack,
                Align::Center => slack / 2.0,
                Align::None | Align::Left => 0.0,
            };
            for piece in &row.pieces {
                let Some(run) = runs.get(piece.span) else {
                    continue;
                };
                let text = run.text.get(piece.range.clone()).unwrap_or_default();
                let place = (left + piece.x, base, piece.width);
                let dress = run.dress;
                let (text, role, back) = match piece.kind {
                    PieceKind::Text => {
                        let role = dress.role.unwrap_or(look.role);
                        let role = if dress.glow { Role::Text } else { role };
                        (text.to_owned(), role, dress.code.then_some(Role::Track))
                    }
                    PieceKind::Mark => {
                        (mark_label(text)?, Role::KeyText, Some(Role::KeyBackground))
                    }
                    PieceKind::Tab => continue,
                };
                self.piece(run, text, (role, back), place, area)?;
            }
            self.y += look.line;
        }
        Ok(())
    }

    fn piece(
        &mut self,
        run: &Run,
        text: String,
        (role, back): (Role, Option<Role>),
        (x, base, width): (f64, f64, f64),
        row: Rect,
    ) -> Result<()> {
        let dress = run.dress;
        let area = Rect::new(x, row.y() + 2.0, width, row.h() - 4.0)?;
        if dress.glow {
            self.items.push(Item::Fill {
                area,
                radius: 2.0,
                role: Role::Warning,
                tint: true,
            });
        }
        if let Some(back) = back {
            self.fill(area, CHIP, back);
        }
        if let Some(pick) = dress.pick {
            self.hits.push(Hit {
                area: Rect::new(x, row.y(), width, row.h())?,
                pick,
            });
        }
        self.items.push(Item::Text {
            x,
            base,
            font: run.font,
            role,
            text,
        });
        for (wanted, y) in [
            (
                dress.under || dress.glow && dress.pick.is_some(),
                base + 3.0,
            ),
            (dress.strike, base - run.font.pt() * 0.3),
        ] {
            if wanted {
                self.fill(Rect::new(x, y.round(), width, 1.0)?, 0.0, role);
            }
        }
        Ok(())
    }
}

fn mono() -> Result<Look> {
    Ok(Look {
        font: Font::new(Face::Mono, CODE_PT)?,
        line: CODE_LINE,
        role: Role::Text,
    })
}

fn small(role: Role) -> Result<Look> {
    Ok(Look {
        font: Font::new(Face::System, SMALL_PT)?,
        line: SMALL_LINE,
        role,
    })
}

fn value(property: &Property) -> Vec<Inline> {
    let inline = |span: Mark| Inline { source: 0..0, span };
    if let Some(tags) = tags_of(property) {
        let marked = |tag| [Mark::Tag(tag), Mark::Soft].map(inline);
        return tags.into_iter().flat_map(marked).collect();
    }
    let text = property.value.to_string();
    let plain = |start: usize, end: usize| {
        inline(Mark::Text(
            text.get(start..end).unwrap_or_default().to_owned(),
        ))
    };
    let (mut parts, mut start) = (Vec::new(), 0);
    parse(&text).unwrap_or_default().visit(&mut |part| {
        if let Part::Inline(link) = part
            && matches!(link.span, Mark::Wiki { .. })
        {
            parts.extend([plain(start, link.source.start), link.clone()]);
            start = link.source.end;
        }
    });
    parts.push(plain(start, text.len()));
    parts
}

fn inside(x: f64, width: f64, by: f64) -> (f64, f64) {
    let by = by.min((width - ROOM).max(0.0));
    (x + by, width - by)
}

fn share(sizes: &mut [f64], room: f64) {
    if sizes.iter().sum::<f64>() <= room {
        return;
    }
    let (mut room, mut open, mut fair) = (room, sizes.len(), 0.0);
    let mut settled = vec![false; sizes.len()];
    loop {
        let next = (room / open.max(1) as f64).max(NARROW);
        if next == fair || open == 0 {
            break;
        }
        fair = next;
        for (size, settled) in sizes.iter().zip(&mut settled) {
            if !*settled && *size <= fair {
                *settled = true;
                room -= size;
                open -= 1;
            }
        }
    }
    for (size, settled) in sizes.iter_mut().zip(settled) {
        if !settled {
            *size = fair;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_ui::Fixed;

    #[test]
    fn a_link_keeps_one_address_however_many_pieces_it_takes() {
        let text = format!("[{}](주소)", "*가*나".repeat(200));
        let document = kestrel_md::parse(&text).unwrap();
        let mut page = Page::new(&|_| false, &Fixed);
        page.document(&document, &text, 320.0).unwrap();
        assert_eq!(page.hits.len(), 400);
        assert_eq!(page.picks, [Pick::Address("주소".to_owned())]);
    }

    #[test]
    fn deep_blocks_stay_inside_the_column() {
        let quotes = "> ".repeat(40);
        let text = format!("{quotes}~~~\n{quotes}글\n{quotes}~~~\n");
        let document = kestrel_md::parse(&text).unwrap();
        let mut page = Page::new(&|_| false, &Fixed);
        page.document(&document, &text, 320.0).unwrap();
        let texts = page.items.iter().filter_map(|item| match item {
            Item::Text { x, text, .. } => Some((*x, text.as_str())),
            _ => None,
        });
        let texts: Vec<_> = texts.collect();
        assert!(
            matches!(texts[..], [(x, "글")] if x < 320.0 - PAD),
            "{texts:?}"
        );
    }

    #[test]
    fn mermaid_answer_has_only_the_picture() {
        let mut page = Page::new(&|_| false, &Fixed);
        page.markdown("~~~mermaid\ngraph;A-->B\n~~~", 80.).unwrap();
        assert!(matches!(&page.items[..],[Item::Figure{area,..}] if area.w()<=80.));
        assert!(page.hits.is_empty() && page.picks.is_empty());
    }

    #[test]
    fn mermaid_budget_stops_at_the_first_excess_byte() {
        let mut page = Page::new(&|_| false, &Fixed);
        let source = format!("graph;A\n%%{}\n", "x".repeat(65536 - 11));
        assert_eq!(source.len(), 65536);
        let text = format!(
            "{}~~~mermaid\ngraph;B\n~~~\n",
            format!("~~~mermaid\n{source}~~~\n").repeat(4)
        );
        page.document(&parse(&text).unwrap(), &text, 720.).unwrap();
        assert_eq!(page.figures.len(), 4);
        let words: String = page
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            words.contains("그림이 너무 많아 원문으로 보입니다") && words.contains("graph;B"),
            "{words}"
        );
    }

    #[test]
    fn mermaid_parts_are_counted_across_the_page() {
        let many = |from: usize| {
            (0..500)
                .map(|n| format!("n{}", from + n))
                .collect::<Vec<_>>()
        };
        let block = |names: &[String]| format!("~~~mermaid\ngraph;{}\n~~~\n", names.join(";"));
        let text = block(&many(0)).repeat(21) + "~~~mermaid\ngraph;A\n~~~\n";
        let mut page = Page::new(&|_| false, &Fixed);
        for _ in 0..2 {
            (page.count, page.bytes, page.parts) = (0, 0, 0);
            page.items.clear();
            page.document(&parse(&text).unwrap(), &text, 720.).unwrap();
            assert_eq!(page.figures.len(), 20);
            let is_drawn = |item: &&Item| matches!(item, Item::Figure { .. });
            assert_eq!(page.items.iter().filter(is_drawn).count(), 20);
        }
    }

    #[test]
    fn mermaid_controls_use_core_widths() {
        let measure = kestrel_macos::CoreMeasure::new().unwrap();
        let mut page = Page::new(&|_| false, &measure);
        page.controls("흐름도", 0., 720., false).unwrap();
        let mut edge = 720.;
        for (item, label) in page.items.iter().zip(["SVG", "PNG", "원문"]) {
            let Item::Text { x, text, font, .. } = item else {
                panic!()
            };
            assert_eq!(text, label);
            let width = measure.metrics(*font, label).unwrap().width;
            assert!((edge - x - width).abs() < 0.001);
            edge = x - 12.;
        }
        assert_eq!(page.hits.len(), 3);
    }

    #[test]
    fn mermaid_failure_roles() {
        let mut page = Page::new(&|_| false, &Fixed);
        for (bytes, role, word) in [
            (0, Role::Danger, "그림으로"),
            (FIGURE_BYTES, Role::Muted, "그림이"),
        ] {
            page.bytes = bytes;
            page.code("mermaid", "unknown", 0., 720.).unwrap();
            assert!(page.items.iter().any(|item|matches!(item,Item::Text{text,role:ink,..} if text.starts_with(word)&&*ink==role)));
        }
    }

    #[test]
    fn mermaid_demo_contains_all_four_kinds() {
        let text = include_str!("note/demo/diagrams.md");
        let mut page = Page::new(&|_| false, &Fixed);
        page.document(&parse(text).unwrap(), text, 720.).unwrap();
        assert_eq!(page.figures.len(), 4);
        for name in ["시퀀스", "흐름도", "마인드맵", "연표"] {
            assert!(page.figures.values().any(|f| f.kind == name));
        }
    }
}
