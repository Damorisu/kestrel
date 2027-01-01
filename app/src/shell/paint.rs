use super::Shell;
use super::commands::{NEW_NOTE, OPEN_PALETTE, SEARCH_NOTES, SWITCH_NOTE, TODAY, hint};
use super::flow::Summary;
use super::regions::{Area, GAP, OPEN_HEIGHT};
use kestrel_ui::{
    Builder, Command, DisplayList, Face, Font, Label, Measure, Mode, Rect, Result, Role, Size,
    Theme, Widget,
};

const FONT_PT: f64 = 13.0;
const TITLE_PT: f64 = 15.0;
const LINE: f64 = 24.0;
const SECTION: f64 = 72.0;
const RELATION: f64 = 20.0;
const DOT: f64 = 6.0;
const RADIUS: f64 = 6.0;
const PALETTE_RADIUS: f64 = 10.0;

pub(super) struct Painter<'a> {
    pub(super) theme: Theme,
    pub(super) measure: &'a dyn Measure,
    pub(super) out: Builder,
}

impl Painter<'_> {
    pub(super) fn fill(&mut self, rect: Rect, radius: f64, role: Role) -> Result<()> {
        self.out.push(Command::Fill {
            rect,
            radius: radius.min(rect.w().min(rect.h()) * 0.5),
            color: self.theme.color(role),
        })
    }

    pub(super) fn framed(&mut self, rect: Rect, radius: f64, edge: Role, face: Role) -> Result<()> {
        self.fill(rect, radius, edge)?;
        let (w, h) = ((rect.w() - 2.0).max(0.0), (rect.h() - 2.0).max(0.0));
        let inner = Rect::new(rect.x() + 1.0, rect.y() + 1.0, w, h)?;
        self.fill(inner, radius - 1.0, face)
    }

    pub(super) fn rule(&mut self, area: Rect, y: f64) -> Result<()> {
        self.fill(Rect::new(area.x(), y, area.w(), 1.0)?, 0.0, Role::Track)
    }

    fn width(&self, text: &str, font: Font) -> Result<f64> {
        Ok(self.measure.metrics(font, text)?.width.ceil())
    }

    pub(super) fn text(
        &mut self,
        area: Rect,
        text: &str,
        font: Font,
        role: Role,
        centered: bool,
    ) -> Result<()> {
        let color = self.theme.color(role);
        Label::new(text, font)?.draw(area, centered, color, self.measure, &mut self.out)
    }

    pub(super) fn fitting<'t>(
        &self,
        area: Rect,
        [long, short]: [&'t str; 2],
        font: Font,
    ) -> Result<&'t str> {
        let fits = self.width(long, font)? <= area.w();
        Ok(if fits { long } else { short })
    }

    pub(super) fn marked(&mut self, area: Rect, text: &str, font: Font, tone: Role) -> Result<()> {
        if tone != Role::Warning {
            return self.text(area, text, font, tone, false);
        }
        let y = area.y() + (area.h() - DOT) / 2.0;
        let dot = Rect::new(area.x(), y, DOT.min(area.w()), DOT)?;
        self.fill(dot, DOT / 2.0, tone)?;
        let x = (area.x() + DOT + GAP).min(area.right());
        let area = Rect::new(x, area.y(), area.right() - x, area.h())?;
        self.text(area, text, font, Role::Text, false)
    }

    pub(super) fn centered(&self, area: Rect, text: &str, font: Font) -> Result<Rect> {
        let width = DOT + GAP + self.width(text, font)?.ceil();
        let width = width.min(area.w());
        let x = area.x() + ((area.w() - width) / 2.0).floor();
        Rect::new(x, area.y(), width, area.h())
    }

    fn inline(&mut self, area: Rect, parts: &[(&str, Face, Role)]) -> Result<()> {
        let mut x = area.x();
        for (text, face, role) in parts {
            let font = Font::new(*face, FONT_PT)?;
            let width = self.width(text, font)?.min(area.right() - x);
            self.text(
                Rect::new(x, area.y(), width, area.h())?,
                text,
                font,
                *role,
                false,
            )?;
            x = (x + width + GAP).min(area.right());
        }
        Ok(())
    }

    pub(super) fn widget(&mut self, widget: &dyn Widget, area: Rect) -> Result<()> {
        if area.w() <= 0.0 || area.h() <= 0.0 {
            return Ok(());
        }
        widget.paint(area, &self.theme, self.measure, &mut self.out)
    }
}

pub(super) fn line(area: Rect, y: f64, height: f64) -> Result<Rect> {
    let y = y.clamp(area.y(), area.bottom());
    Rect::new(area.x(), y, area.w(), height.min(area.bottom() - y))
}

pub(super) fn inset(area: Rect, x: f64) -> Result<Rect> {
    let x = x.min(area.w() / 2.0);
    Rect::new(area.x() + x, area.y(), area.w() - x * 2.0, area.h())
}

impl Shell {
    pub(super) fn paint(
        &self,
        size: Size,
        dark: bool,
        measure: &dyn Measure,
    ) -> Result<DisplayList> {
        let mut panes = self.panes;
        panes.fit(size.w())?;
        self.read_ask(&panes, measure)?;
        let regions = self.regions(&panes, size)?;
        let area = |area| regions.get(area);
        let mut p = Painter {
            theme: Theme::new(if dark { Mode::Dark } else { Mode::Light }),
            measure,
            out: Builder::new(size)?,
        };
        p.fill(area(Area::Window), 0.0, Role::Background)?;
        for (part, role) in [
            (Area::Sidebar, Role::Panel),
            (Area::Context, Role::Panel),
            (Area::Toolbar, Role::Bar),
            (Area::Status, Role::Bar),
        ] {
            p.fill(area(part), 0.0, role)?;
        }
        p.rule(area(Area::Toolbar), area(Area::Toolbar).bottom() - 1.0)?;
        p.rule(area(Area::Status), area(Area::Status).y())?;
        self.paint_ask(&mut p, &regions)?;
        let title = if self.demo {
            vec![
                ("솔개", Face::Emphasis, Role::Text),
                ("연습 공간", Face::System, Role::Text),
                ("sample", Face::Mono, Role::Muted),
            ]
        } else if let Some(project) = self.projects.current() {
            let branch = self.here().and_then(|space| space.branch.as_deref());
            let name = (&*project.name, Face::Emphasis, Role::Text);
            let branch = branch.map(|branch| (branch, Face::Mono, Role::Muted));
            [name].into_iter().chain(branch).collect()
        } else {
            vec![("프로젝트 없음", Face::System, Role::Muted)]
        };
        p.inline(area(Area::Title), &title)?;
        self.crew(&mut p, area(Area::ToolbarSpace))?;
        p.widget(&self.sidebar_button, area(Area::SidebarButton))?;
        p.widget(&self.palette_button, area(Area::PaletteButton))?;
        p.widget(&self.context_button, area(Area::ContextButton))?;
        p.widget(&self.tree, area(Area::Tree))?;
        p.widget(&self.agent_button, area(Area::AgentButton))?;
        p.widget(&self.terminal_button, area(Area::TerminalButton))?;
        p.widget(&panes.sidebar, area(Area::SidebarBar))?;
        p.widget(&panes.context, area(Area::ContextBar))?;
        p.widget(&self.tabs, area(Area::Tabs))?;
        if let Some(note) = self.note() {
            let page = area(Area::Page);
            if note.reading {
                self.lay(note, page, measure)?;
            } else {
                self.editor.set(note.editor.view(page, measure)?);
            }
            note.paint(page, &p.theme, measure, &mut p.out)?;
            p.widget(&self.context.tree, area(Area::Records))?;
        } else if let Some(talk) = self.talk() {
            self.paint_talk(&mut p, talk, &regions)?;
            if self.has_context() {
                p.widget(&self.context.tree, area(Area::Records))?;
            }
        } else if let Some(view) = self.open_flow() {
            p.widget(&view.flow, area(Area::Page))?;
            p.widget(&view.records, area(Area::Records))?;
        } else if let Some(finder) = self.finder() {
            p.widget(&finder.field, area(Area::SearchField))?;
            p.widget(&finder.tree, area(Area::Found))?;
            context(&mut p, area(Area::Rest), self.card.is_some())?;
            if self.asking().is_some() {
                let view = finder.field.view(area(Area::SearchField), measure)?;
                self.editor.set(Some(view));
            }
        } else {
            self.start_page(&mut p, area(Area::Page))?;
            p.widget(&self.open_button, area(Area::OpenButton))?;
            context(&mut p, area(Area::Rest), self.card.is_some())?;
        }
        if let Some(about) = self.about() {
            summary(&mut p, area(Area::Summary), &about)?;
        }
        self.status(&mut p, inset(area(Area::Status), GAP * 1.5)?)?;
        if let Some(palette) = &self.palette {
            p.out.push(Command::Fill {
                rect: area(Area::Scrim),
                radius: 0.0,
                color: p.theme.shade(),
            })?;
            p.framed(
                area(Area::Palette),
                PALETTE_RADIUS,
                Role::Track,
                Role::Panel,
            )?;
            p.widget(&palette.field, area(Area::Field))?;
            p.widget(&palette.results, area(Area::Results))?;
            if palette.rows == 0 {
                let font = Font::new(Face::System, FONT_PT)?;
                let row = inset(area(Area::Results), GAP)?;
                p.text(row, "찾은 것이 없습니다", font, Role::Muted, false)?;
            }
            self.editor
                .set(Some(palette.field.view(area(Area::Field), measure)?));
        }
        p.out.finish()
    }

    fn crew(&self, p: &mut Painter<'_>, area: Rect) -> Result<()> {
        let busy = self
            .projects
            .agents()
            .iter()
            .filter(|one| one.condition.is_busy());
        let (busy, asks) = (busy.count(), self.projects.asks().len());
        let count = self
            .projects
            .schedules
            .iter()
            .filter(|s| s.state == kestrel_proto::ScheduleState::Active)
            .count();
        if busy + asks + count == 0 {
            return Ok(());
        }
        let font = Font::new(Face::System, FONT_PT)?;
        let schedules = if count == 0 {
            String::new()
        } else {
            format!(" · 일정 {count}")
        };
        let told = format!("에이전트 {busy}{schedules} · 허용 대기 {asks}");
        let area = inset(area, GAP)?;
        let (role, mark) = if asks > 0 {
            (Role::Warning, DOT + GAP)
        } else {
            (Role::Muted, 0.0)
        };
        let width = (p.width(&told, font)? + mark).min(area.w());
        let place = Rect::new(area.right() - width, area.y(), width, area.h())?;
        p.marked(place, &told, font, role)
    }

    fn status(&self, p: &mut Painter<'_>, area: Rect) -> Result<()> {
        let font = Font::new(Face::System, FONT_PT - 1.0)?;
        let notes = self.notes.as_ref().map(|notes| {
            let looking = if notes.indexed {
                ""
            } else {
                " · 연결 찾는 중"
            };
            format!("노트 {}개{looking}", notes.count())
        });
        let states = ["데모".to_owned(), self.projects.tie().to_owned()];
        let states = states.into_iter().skip(usize::from(!self.demo));
        let mut x = area.x();
        for text in &states.chain(notes).collect::<Vec<_>>() {
            let y = area.y() + (area.h() - DOT) / 2.0;
            let width = p.width(text, font)?;
            if x + DOT + GAP + width > area.right() {
                return Ok(());
            }
            p.fill(Rect::new(x, y, DOT, DOT)?, DOT / 2.0, Role::Muted)?;
            x += DOT + GAP;
            p.text(
                Rect::new(x, area.y(), width, area.h())?,
                text,
                font,
                Role::Text,
                false,
            )?;
            x += width + GAP * 2.0;
        }
        let Some((mark, notice)) = &self.notice else {
            return Ok(());
        };
        let font = Font::new(Face::Emphasis, FONT_PT - 1.0)?;
        let room = area.right() - x - DOT - GAP;
        if room > 0.0 {
            let width = p.width(notice, font)?.min(room);
            let place = Rect::new(area.right() - width, area.y(), width, area.h())?;
            let y = area.y() + (area.h() - DOT) / 2.0;
            let dot = Rect::new(place.x() - DOT - GAP, y, DOT, DOT)?;
            p.fill(dot, DOT / 2.0, *mark)?;
            p.text(place, notice, font, Role::Text, false)?;
        }
        Ok(())
    }

    fn start_page(&self, p: &mut Painter<'_>, area: Rect) -> Result<()> {
        let (title, below, hints): (_, _, &[u16]) = if self.notes.is_some() {
            let hints = &[SWITCH_NOTE, SEARCH_NOTES, NEW_NOTE, TODAY, OPEN_PALETTE];
            ("열린 노트가 없습니다", 0.0, hints)
        } else {
            let below = OPEN_HEIGHT + GAP * 2.0;
            ("노트가 있는 폴더를 볼트로 엽니다", below, &[OPEN_PALETTE])
        };
        let middle = (area.y() + area.h() / 2.0).floor();
        let font = Font::new(Face::System, TITLE_PT)?;
        let heading = line(area, middle - LINE - GAP, LINE)?;
        p.text(heading, title, font, Role::Text, true)?;
        let font = Font::new(Face::System, FONT_PT)?;
        let hints: Vec<_> = hints.iter().filter_map(|id| hint(*id)).collect();
        let (mut cap, mut words) = (0.0_f64, 0.0_f64);
        for (key, hint) in &hints {
            cap = cap.max(p.width(key, font)? + GAP * 1.5);
            words = words.max(p.width(hint, font)?);
        }
        let x = (area.x() + (area.w() - cap - GAP - words) / 2.0).round();
        let mut y = middle + below;
        for (key, hint) in &hints {
            if x < area.x() || y + LINE > area.bottom() {
                return Ok(());
            }
            let place = Rect::new(x, y, cap, LINE)?;
            p.fill(place, RADIUS, Role::KeyBackground)?;
            p.text(place, key, font, Role::KeyText, true)?;
            let place = Rect::new(x + cap + GAP, y, words, LINE)?;
            p.text(place, hint, font, Role::Muted, false)?;
            y += LINE + GAP;
        }
        Ok(())
    }
}

fn context(p: &mut Painter<'_>, area: Rect, asking: bool) -> Result<()> {
    let inner = inset(area, GAP * 2.0)?;
    let sections = [
        ("허용 요청", "없음"),
        ("백링크 · 개요 · 태그 · 속성", "노트를 열면 보입니다"),
    ];
    let sections = sections.into_iter().skip(usize::from(asking));
    let mut y = area.y() + GAP;
    for (index, (title, told)) in sections.enumerate() {
        if area.w() <= 0.0 || y + SECTION > area.bottom() {
            return Ok(());
        }
        if index > 0 {
            p.rule(inner, y)?;
        }
        let heading = Font::new(Face::Emphasis, FONT_PT)?;
        p.text(
            line(inner, y + GAP, LINE)?,
            title,
            heading,
            Role::Text,
            false,
        )?;
        let font = Font::new(Face::System, FONT_PT)?;
        p.text(
            line(inner, y + GAP + LINE, LINE)?,
            told,
            font,
            Role::Muted,
            false,
        )?;
        y += SECTION;
    }
    Ok(())
}

const fn caption(summary: &Summary) -> f64 {
    if summary.list.is_empty() {
        1.0
    } else {
        GAP * 2.0 + LINE
    }
}

pub(super) fn summary_height(summary: &Summary) -> f64 {
    let relations = summary.relations.len() as f64;
    GAP * 2.0 + LINE * 2.0 + relations * RELATION + caption(summary)
}

fn summary(p: &mut Painter<'_>, area: Rect, summary: &Summary) -> Result<()> {
    let inner = inset(area, GAP * 2.0)?;
    if inner.w() <= 0.0 {
        return Ok(());
    }
    let (strong, plain) = (
        Font::new(Face::Emphasis, FONT_PT)?,
        Font::new(Face::System, FONT_PT - 1.0)?,
    );
    let mut y = area.y() + GAP;
    p.text(
        line(inner, y, LINE)?,
        &summary.title,
        strong,
        Role::Text,
        false,
    )?;
    y += LINE;
    p.text(
        line(inner, y, LINE)?,
        &summary.note,
        plain,
        Role::Muted,
        false,
    )?;
    y += LINE;
    let rows = ((area.bottom() - caption(summary) - y) / RELATION).max(0.0) as usize;
    let all = summary.relations.len();
    let shown = if all > rows {
        rows.saturating_sub(1)
    } else {
        all
    };
    let hidden = (shown < all && rows > 0).then(|| format!("그 밖에 {}개", all - shown));
    for relation in summary.relations.iter().take(shown).chain(&hidden) {
        p.text(
            line(inner, y, RELATION)?,
            relation,
            plain,
            Role::Text,
            false,
        )?;
        y += RELATION;
    }
    p.fill(line(inner, y + GAP, 1.0)?, 0.0, Role::Track)?;
    p.text(
        line(inner, y + GAP * 2.0, LINE)?,
        &summary.list,
        strong,
        Role::Text,
        false,
    )
}
