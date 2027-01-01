use super::Shell;
use super::paint::{Painter, line};
use super::regions::{ASK_LINE as LINE, Area, GAP, Panes, Regions};
use super::scripts::listing;
use crate::page::{Item, Page, draw};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Ask, Call, Deed, Scripts};
use kestrel_ui::{
    Button, Command, Event, Face, Font, Label, Measure, Point, Rect, Result, Role, Scroll, Size,
    exposed,
};
use std::cell::RefCell;
use std::time::{Duration, Instant};

const FONT_PT: f64 = 13.0;
const STEP: f64 = 40.0;
const CALM: Duration = Duration::from_millis(500);
pub(super) const UNSURE: &str = "마우스나 키보드로 직접 누른 것만 받습니다";
const SUDDEN: &str = "방금 나타난 요청입니다. 읽고 다시 누르세요";
const UNREAD: &str = "끝까지 내려 읽은 뒤에 허용할 수 있습니다";
const CUT: &str = "너무 길어 모두 보여 줄 수 없습니다. 거부하고 나눠서 하게 하세요";

#[derive(Default)]
struct Sheet {
    items: Vec<Item>,
    height: f64,
    width: f64,
    scroll: Scroll,
    since: Option<Instant>,
    seen: bool,
}

pub(super) struct Card {
    agent: Key,
    pub(super) ask: Ask,
    scripts: Option<Scripts>,
    sheet: RefCell<Sheet>,
    pub(super) allow: Button,
    pub(super) refuse: Button,
}

pub(super) const fn doing(deed: Deed) -> &'static str {
    match deed {
        Deed::Run => "명령 실행",
        Deed::Write => "파일 변경",
        Deed::Read => "파일 읽기",
        Deed::Search => "파일 찾기",
        Deed::Fetch => "웹 연결",
        Deed::Other => "도구 사용",
    }
}

impl Card {
    pub(super) fn is_append(&self) -> bool {
        self.ask.deed == Deed::Write && self.ask.what == "노트에 덧붙이기"
    }

    fn of_scripts(scripts: &Scripts) -> Result<Self> {
        let ask = Ask {
            id: u64::MAX,
            at: 0,
            deed: Deed::Run,
            what: listing(scripts),
            detail: String::new(),
            cut: false,
        };
        Self::new(scripts.space, ask, Some(scripts.clone()))
    }

    fn new(agent: Key, ask: Ask, scripts: Option<Scripts>) -> Result<Self> {
        let font = Font::new(Face::System, FONT_PT)?;
        let button = |area: Area, text: &str| -> Result<Button> {
            Ok(Button::new(area.id(), Label::new(text, font)?, true))
        };
        let (allow, refuse) = match scripts {
            Some(_) => ("신뢰", "닫기"),
            None => ("허용", "거부"),
        };
        Ok(Self {
            agent,
            ask,
            scripts,
            sheet: RefCell::default(),
            allow: button(Area::Allow, allow)?,
            refuse: button(Area::Refuse, refuse)?,
        })
    }

    pub(super) fn button(&mut self, area: Area) -> &mut Button {
        match area {
            Area::Allow => &mut self.allow,
            _ => &mut self.refuse,
        }
    }

    pub(super) fn height(&self) -> f64 {
        self.sheet.borrow().height
    }

    pub(super) fn read(&self, width: f64, measure: &dyn Measure) -> Result<()> {
        let mut sheet = self.sheet.borrow_mut();
        let width = width - GAP * 6.0;
        if sheet.width == width || width <= GAP {
            return Ok(());
        }
        let known = |_: &crate::note::Pick| true;
        let mut page = Page::new(&known, measure);
        page.y = GAP;
        if !self.is_append() {
            page.lines(&exposed(&self.ask.what), false, (GAP, width))?;
        }
        if !self.ask.detail.is_empty() {
            page.y += GAP;
            let is_patch = self.ask.deed == Deed::Write && !self.is_append();
            page.lines(&exposed(&self.ask.detail), is_patch, (GAP, width))?;
        }
        (sheet.items, sheet.height) = (page.items, page.y + GAP);
        sheet.width = width;
        Ok(())
    }

    pub(super) fn fit(&self, area: Rect) -> Result<()> {
        let mut sheet = self.sheet.borrow_mut();
        let content = Size::new(0.0, sheet.height)?;
        sheet.scroll.resize(content, area.size())?;
        let below = sheet.scroll.position().y() + area.h();
        if sheet.width > 0.0 && area.h() > 0.0 {
            sheet.since.get_or_insert_with(Instant::now);
            sheet.seen |= below >= sheet.height - 1.0;
        }
        Ok(())
    }

    pub(super) fn warning(&self) -> Option<&'static str> {
        let sheet = self.sheet.borrow();
        match () {
            () if self.ask.cut => Some("모두 보여 줄 수 없어 허용할 수 없습니다"),
            () if sheet.seen => None,
            () if self.scripts.is_some() => Some("끝까지 내려 읽어야 신뢰할 수 있습니다"),
            () => Some("끝까지 내려 읽어야 허용됩니다"),
        }
    }

    pub(super) fn event(&mut self, event: &Event) -> Result<()> {
        let sheet = self.sheet.get_mut();
        match event {
            Event::Wheel(wheel) => {
                sheet.scroll.wheel(wheel, STEP)?;
            }
            Event::Key(key) => {
                sheet.scroll.key(key, STEP)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn barrier(&self) -> Option<&'static str> {
        let sheet = self.sheet.borrow();
        let sudden = sheet.since.is_none_or(|since| since.elapsed() < CALM);
        match () {
            () if self.ask.cut => Some(CUT),
            () if !sheet.seen => Some(UNREAD),
            () if sudden => Some(SUDDEN),
            () => None,
        }
    }
}

impl Shell {
    pub(super) fn show_ask(&mut self) -> Result<()> {
        let next = self.projects.asks();
        let next = next.first().map(|(agent, ask)| (agent.id, (*ask).clone()));
        let shown = self.card.as_ref().map(|card| (card.agent, card.ask.id));
        let trusting = self.bench.trusting.as_ref().filter(|_| next.is_none());
        let wanted = next.as_ref().map(|(agent, ask)| (*agent, ask.id));
        let wanted = wanted.or(trusting.map(|one| (one.space, u64::MAX)));
        if wanted != shown {
            let card = match next {
                Some((agent, ask)) => Some(Card::new(agent, ask, None)),
                None => trusting.map(Card::of_scripts),
            };
            self.card = card.transpose()?;
            if matches!(self.focus, Area::Allow | Area::Refuse) {
                self.focus = Area::AskText;
            }
        }
        Ok(())
    }

    pub(super) fn settle_ask(&mut self, allowed: bool) {
        let Some(card) = &self.card else {
            return;
        };
        if !self.is_pressed() {
            return self.warn(UNSURE);
        }
        if let Some(barrier) = card.barrier().filter(|_| allowed) {
            return self.warn(barrier);
        }
        if let Some(Scripts { space, digest, .. }) = &card.scripts {
            if allowed {
                let (space, digest) = (*space, digest.clone());
                self.projects.ask(Call::Trust { space, digest });
            }
            (self.bench.trusting, self.card) = (None, None);
            return;
        }
        let (id, ask) = (card.agent, card.ask.id);
        self.projects.ask(Call::Settle { id, ask, allowed });
    }

    pub(super) fn ask_head(&self, card: &Card) -> [String; 3] {
        if let Some(scripts) = &card.scripts {
            let place = self.projects.place(scripts.space);
            let what = "kestrel.json이 실행할 것".to_owned();
            return ["스크립트 신뢰".to_owned(), place, what];
        }
        let agent = self.projects.agent_by(card.agent);
        let who = agent.map(|agent| self.projects.known_as(agent));
        let place = agent.map(|agent| self.projects.place(agent.space));
        let title = if card.is_append() {
            &card.ask.what
        } else {
            doing(card.ask.deed)
        };
        [
            format!("허용 요청 {}", self.projects.asks().len()),
            who.unwrap_or_default(),
            format!("{title} · {}", place.unwrap_or_default()),
        ]
    }

    pub(super) fn read_ask(&self, panes: &Panes, measure: &dyn Measure) -> Result<()> {
        let width = panes.context.width();
        let card = self.card.as_ref();
        card.map_or(Ok(()), |card| card.read(width, measure))
    }

    pub(super) fn go_to_ask(&mut self, measure: &dyn Measure) -> Result<()> {
        if self.card.is_none() {
            return Ok(());
        }
        if self.panes.context.width() <= 0.0 {
            self.panes.context.toggle();
        }
        self.move_focus(Area::AskText, measure)
    }

    pub(super) fn paint_ask(&self, p: &mut Painter<'_>, regions: &Regions) -> Result<()> {
        let (area, Some(card)) = (regions.get(Area::Ask), &self.card) else {
            return Ok(());
        };
        if area.w() <= 0.0 {
            return Ok(());
        }
        let inner = super::paint::inset(area, GAP * 2.0)?;
        let (strong, plain) = (
            Font::new(Face::Emphasis, FONT_PT)?,
            Font::new(Face::System, FONT_PT - 1.0)?,
        );
        let [heading, who, what] = self.ask_head(card);
        let mut y = area.y() + GAP;
        p.text(line(inner, y, LINE)?, &heading, strong, Role::Text, false)?;
        y += LINE;
        p.text(line(inner, y, LINE)?, &who, plain, Role::Muted, false)?;
        y += LINE;
        p.text(line(inner, y, LINE)?, &what, plain, Role::Text, false)?;
        let place = regions.get(Area::AskText);
        card.fit(place)?;
        let focused = self.active && self.focus == Area::AskText && self.palette.is_none();
        let edge = if focused { Role::Focus } else { Role::Track };
        p.framed(place, GAP / 2.0, edge, Role::Background)?;
        let sheet = card.sheet.borrow();
        let top = sheet.scroll.position().y();
        p.out.push(Command::PushClip(place))?;
        let origin = Point::new(place.x(), place.y() - top)?;
        let view = Rect::new(0.0, top, place.w(), place.h())?;
        draw(&sheet.items, origin, view, &p.theme, p.measure, &mut p.out)?;
        sheet.scroll.paint(place, &p.theme, &mut p.out)?;
        p.out.push(Command::PopClip)?;
        p.widget(&card.refuse, regions.get(Area::Refuse))?;
        let told = card.warning();
        let (allow, dim) = (regions.get(Area::Allow), told.is_some());
        card.allow
            .draw(allow, dim, &p.theme, p.measure, &mut p.out)?;
        let below = allow.bottom() + GAP / 2.0;
        if let Some(told) = told {
            p.marked(line(inner, below, LINE)?, told, plain, Role::Warning)?;
        }
        p.rule(area, area.bottom() - 1.0)
    }
}
