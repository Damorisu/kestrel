mod commands;
mod flow;
mod paint;
mod regions;
#[cfg(test)]
mod tests;

use commands::{GO_BODY, GO_TOOLBAR, OPEN_PALETTE, SHOW_FLOW, TOGGLE_CONTEXT, TOGGLE_SIDEBAR};
use flow::FlowView;
use kestrel_macos::{Binding, Client, EditorSnapshot, Error, Result};
use kestrel_ui::{
    Action, Button, Capture, DisplayList, EditState, Event, Face, Field, FieldView, Font, Id, Key,
    KeyEvent, KeyState, Label, Measure, NamedKey, PointerKind, Rect, Row, Size, Tabs, Target,
    Targets, Tree, Widget, search,
};
use regions::{Area, Panes, Regions, regions};
use std::cell::Cell;

const FONT_PT: f64 = 13.0;
const FLOW_TAB: Id = Id(1);
const START_TAB: Id = Id(2);
const FOCUS_ORDER: [Area; 9] = [
    Area::SidebarButton,
    Area::PaletteButton,
    Area::ContextButton,
    Area::Tree,
    Area::SidebarBar,
    Area::Tabs,
    Area::Page,
    Area::ContextBar,
    Area::Records,
];
const OVERLAY: [Area; 3] = [Area::Scrim, Area::Field, Area::Results];

struct Palette {
    field: Field,
    results: Tree,
    rows: usize,
    flow: bool,
}

impl Palette {
    fn new(flow: bool) -> kestrel_ui::Result<Self> {
        let mut palette = Self {
            field: Field::new(Area::Field.id(), EditState::default()),
            results: Tree::new(&[])?,
            rows: 0,
            flow,
        };
        palette.search()?;
        Ok(palette)
    }

    fn search(&mut self) -> kestrel_ui::Result<()> {
        let rows = search(
            &commands::palette_rows(self.flow),
            self.field.state().text(),
        );
        self.results = Tree::new(&rows)?;
        self.rows = rows.len();
        Ok(())
    }
}

pub(crate) struct Shell {
    demo: bool,
    panes: Panes,
    sidebar_button: Button,
    palette_button: Button,
    context_button: Button,
    tree: Tree,
    tabs: Tabs,
    flow: Option<FlowView>,
    palette: Option<Palette>,
    focus: Area,
    active: bool,
    capture: Capture,
    notice: Option<&'static str>,
    size: Cell<Option<Size>>,
    editor: Cell<Option<FieldView>>,
}

fn empty_rows() -> Vec<Row> {
    let titles = ["프로젝트", "프로젝트 없음", "볼트", "볼트 없음"];
    let row = |(id, title): (u64, &str)| Row {
        id: Id(id),
        depth: 0,
        title: title.to_owned(),
        enabled: false,
    };
    (1..).zip(titles).map(row).collect()
}

impl Shell {
    pub(crate) fn new(demo: bool, palette: bool) -> kestrel_ui::Result<Self> {
        let font = Font::new(Face::System, FONT_PT)?;
        let button = |area: Area, text| Ok(Button::new(area.id(), Label::new(text, font)?, true));
        let flow = demo.then(|| FlowView::new(&flow::DEMO)).transpose()?;
        let (rows, tabs) = if demo {
            let tabs = vec![
                (FLOW_TAB, "흐름".to_owned()),
                (START_TAB, "시작".to_owned()),
            ];
            (flow::sidebar_rows(), tabs)
        } else {
            (empty_rows(), vec![(START_TAB, "시작".to_owned())])
        };
        let tree = Tree::new(&rows)?;
        Ok(Self {
            demo,
            panes: Panes::new()?,
            sidebar_button: button(Area::SidebarButton, "사이드바")?,
            palette_button: button(Area::PaletteButton, "명령 팔레트")?,
            context_button: button(Area::ContextButton, "맥락")?,
            focus: tree.selected().map_or(Area::Tabs, |_| Area::Tree),
            tree,
            tabs: Tabs::new(&tabs)?,
            flow,
            palette: palette.then(|| Palette::new(demo)).transpose()?,
            active: false,
            capture: Capture::default(),
            notice: None,
            size: Cell::new(None),
            editor: Cell::new(None),
        })
    }

    fn widget(&mut self, area: Area) -> Option<&mut dyn Widget> {
        Some(match area {
            Area::SidebarButton => &mut self.sidebar_button,
            Area::PaletteButton => &mut self.palette_button,
            Area::ContextButton => &mut self.context_button,
            Area::Tree => &mut self.tree,
            Area::SidebarBar => &mut self.panes.sidebar,
            Area::Tabs => &mut self.tabs,
            Area::Page => &mut self.flow.as_mut()?.flow,
            Area::ContextBar => &mut self.panes.context,
            Area::Records => &mut self.flow.as_mut()?.records,
            Area::Field => &mut self.palette.as_mut()?.field,
            Area::Results => &mut self.palette.as_mut()?.results,
            _ => return None,
        })
    }

    fn open_flow(&self) -> Option<&FlowView> {
        self.flow
            .as_ref()
            .filter(|_| self.tabs.selected() == Some(FLOW_TAB))
    }

    fn regions(&self, panes: &Panes, size: Size) -> kestrel_ui::Result<Regions> {
        let rows = self.palette.as_ref().map(|palette| palette.rows);
        let summary = self
            .open_flow()
            .map(|view| paint::summary_height(&view.summary));
        regions(panes, rows, summary, size)
    }

    fn arrange(&mut self, size: Size, measure: &dyn Measure) -> kestrel_ui::Result<Regions> {
        self.panes.fit(size.w())?;
        let regions = self.regions(&self.panes, size)?;
        let closed = self.focus == Area::Page && self.open_flow().is_none();
        if closed || !regions.shows(self.focus) {
            self.move_focus(Area::Tabs, measure)?;
        }
        Ok(regions)
    }

    fn targets(&self, regions: &Regions) -> kestrel_ui::Result<Targets> {
        let areas: &[Area] = if self.palette.is_some() {
            &OVERLAY
        } else {
            &FOCUS_ORDER
        };
        let target = |area: &Area| Target {
            id: area.id(),
            area: regions.get(*area),
            clip: regions.get(*area),
            enabled: *area != Area::Page || self.open_flow().is_some(),
            focusable: *area != Area::Tree || self.tree.selected().is_some(),
        };
        Targets::new(&areas.iter().map(target).collect::<Vec<_>>())
    }

    fn signal(&mut self, focused: bool, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        let areas = if self.palette.is_some() {
            [Some(Area::Field), Some(Area::Results)]
        } else {
            [Some(self.focus), None]
        };
        for area in areas.into_iter().flatten() {
            let event = Event::Focus(focused && area != Area::Results);
            if let Some(widget) = self.widget(area) {
                widget.event(&event, Rect::ZERO, measure)?;
            }
        }
        Ok(())
    }

    fn move_focus(&mut self, to: Area, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        self.show_palette(false, measure)?;
        self.signal(false, measure)?;
        self.focus = to;
        self.signal(self.active, measure)
    }

    fn show_palette(&mut self, open: bool, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        if open == self.palette.is_some() {
            return Ok(());
        }
        let flow = self.flow.is_some();
        let palette = open.then(|| Palette::new(flow)).transpose()?;
        self.signal(false, measure)?;
        self.capture = Capture::default();
        self.palette = palette;
        self.signal(self.active, measure)
    }

    fn run(&mut self, command: u16, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        match command {
            OPEN_PALETTE => self.show_palette(self.palette.is_none(), measure)?,
            TOGGLE_SIDEBAR => {
                self.panes.sidebar.toggle();
            }
            TOGGLE_CONTEXT => {
                self.panes.context.toggle();
            }
            GO_BODY if self.open_flow().is_some() => self.move_focus(Area::Page, measure)?,
            GO_BODY => self.move_focus(Area::Tabs, measure)?,
            SHOW_FLOW if self.flow.is_some() => {
                self.tabs.select(FLOW_TAB)?;
                self.move_focus(Area::Page, measure)?;
            }
            GO_TOOLBAR => self.move_focus(Area::SidebarButton, measure)?,
            _ => {}
        }
        Ok(())
    }

    fn act(
        &mut self,
        area: Area,
        action: Action,
        regions: &Regions,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        let is = |id: Id, area: Area| id == area.id();
        match action {
            Action::Activate(id) if is(id, Area::SidebarButton) => {
                self.run(TOGGLE_SIDEBAR, measure)
            }
            Action::Activate(id) if is(id, Area::ContextButton) => {
                self.run(TOGGLE_CONTEXT, measure)
            }
            Action::Activate(id) if is(id, Area::PaletteButton) => self.run(OPEN_PALETTE, measure),
            Action::Activate(Id(command)) if self.palette.is_some() => {
                self.show_palette(false, measure)?;
                u16::try_from(command).map_or(Ok(()), |command| self.run(command, measure))
            }
            Action::Edit(_) => self.palette.as_mut().map_or(Ok(()), Palette::search),
            Action::Select(id) if area == Area::Tree => {
                if let Some(view) = &mut self.flow
                    && view.pick(id)?
                {
                    self.tabs.select(FLOW_TAB)?;
                }
                Ok(())
            }
            Action::Resize(id, width) if width > 0.0 => {
                let (other, bar) = if is(id, Area::SidebarBar) {
                    (&mut self.panes.context, Area::ContextBar)
                } else {
                    (&mut self.panes.sidebar, Area::SidebarBar)
                };
                if regions.shows(bar) {
                    other.resize(0.0)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn key(
        &mut self,
        key: KeyEvent,
        targets: &Targets,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<Option<Area>> {
        let down = key.state() == KeyState::Down;
        match key.key() {
            Key::Named(NamedKey::Escape) if self.palette.is_some() => {
                if down {
                    self.show_palette(false, measure)?;
                }
                Ok(None)
            }
            _ if self.palette.is_some() => Ok(Some(Area::Results)),
            Key::Named(NamedKey::Tab) => {
                let next = targets.step(Some(self.focus.id()), key.modifiers().shift());
                let next = FOCUS_ORDER.into_iter().find(|area| Some(area.id()) == next);
                if let Some(next) = next.filter(|_| down) {
                    self.move_focus(next, measure)?;
                }
                Ok(None)
            }
            _ => Ok(Some(self.focus)),
        }
    }
}

impl Client for Shell {
    fn event(&mut self, event: Event, measure: &dyn Measure) -> Result<bool> {
        if let Event::Focus(active) = event {
            self.active = active;
            self.capture = Capture::default();
            self.signal(active, measure)?;
            return Ok(true);
        }
        let moved = matches!(&event, Event::Pointer(p) if p.kind() == PointerKind::Move);
        let Some(size) = self.size.get().filter(|_| !moved) else {
            return Ok(false);
        };
        let regions = self.arrange(size, measure)?;
        let targets = self.targets(&regions)?;
        let area = match &event {
            Event::Key(key) => self.key(*key, &targets, measure)?,
            Event::Edit(_) => Some(Area::Field),
            Event::Pointer(_) | Event::Wheel(_) => {
                let id = self.capture.route(&targets, &event);
                let areas = OVERLAY.into_iter().chain(FOCUS_ORDER);
                let hit = areas.into_iter().find(|area| Some(area.id()) == id);
                let down = matches!(&event, Event::Pointer(p) if p.kind() == PointerKind::Down);
                match hit.filter(|_| down) {
                    Some(Area::Scrim) => self.show_palette(false, measure)?,
                    Some(area) if self.palette.is_none() => self.move_focus(area, measure)?,
                    _ => {}
                }
                hit
            }
            Event::Focus(_) | Event::Modifiers(_) | Event::Command(_) => return Ok(false),
        };
        self.notice = None;
        let Some(area) = area else {
            return Ok(true);
        };
        let action = match self.widget(area) {
            Some(widget) => widget.event(&event, regions.get(area), measure)?,
            None => None,
        };
        if let Some(action) = action {
            self.act(area, action, &regions, measure)?;
        }
        if let Some(view) = self.flow.as_mut().filter(|_| area == Area::Page) {
            view.follow()?;
        }
        self.arrange(size, measure)?;
        Ok(true)
    }

    fn rejected(&mut self, error: &Error) {
        self.notice = Some(match error {
            Error::Limit(_) | Error::Ui(kestrel_ui::Error::Limit(_)) => "글이 너무 깁니다",
            Error::Clipboard(_) => "클립보드를 쓸 수 없습니다",
            _ => "넣을 수 없는 글자가 있습니다",
        });
    }

    fn editor(&self) -> Option<EditorSnapshot> {
        let palette = self.palette.as_ref().filter(|_| self.active)?;
        let view = self.editor.get()?;
        let state = palette.field.state();
        EditorSnapshot::new(state, view.font, view.text, view.baseline, view.offset).ok()
    }

    fn bindings(&self) -> Vec<Binding> {
        commands::bindings(self.palette.is_some(), self.flow.is_some())
    }

    fn command(&mut self, id: u16, measure: &dyn Measure) -> Result<()> {
        self.run(id, measure)?;
        if let Some(size) = self.size.get() {
            self.arrange(size, measure)?;
        }
        Ok(())
    }

    fn frame(&self, size: Size, dark: bool, measure: &dyn Measure) -> Result<DisplayList> {
        let list = self.paint(size, dark, measure)?;
        self.size.set(Some(size));
        Ok(list)
    }
}
