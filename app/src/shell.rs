mod commands;
mod context;
mod daily;
mod find;
mod flow;
mod notes;
mod paint;
mod places;
mod projects;
mod regions;
mod spaces;
mod terminals;
#[cfg(test)]
mod tests;

use crate::args::View;
use crate::note::Notes;
use commands::{
    ARCHIVE_SPACE, DROP_PROJECT, FIND_TAG, GO_BODY, GO_TOOLBAR, MAKE_SPACE, OPEN_PALETTE,
    OPEN_TERMINAL, RESTORE_SPACE, RUN_COMMAND, SEARCH_NOTES, SHOW_FLOW, SHOW_TERMINAL, SWITCH_NOTE,
    TOGGLE_CONTEXT, TOGGLE_SIDEBAR,
};
use context::{Context, Goal};
use find::Finder;
use flow::FlowView;
use kestrel_base::time::{Date, DateTime};
use kestrel_macos::{Binding, Client, EditorSnapshot, Error, Result};
use kestrel_search::rank;
use kestrel_ui::{
    Action, Button, Capture, DisplayList, Edit, EditState, Event, Face, Field, FieldView, Font, Id,
    Key, KeyEvent, KeyState, Label, Measure, NamedKey, PointerKind, Rect, Role, Row, Size, Tabs,
    Target, Targets, Tree, Widget,
};
use places::Purpose;
use projects::Projects;
use regions::{Area, Body, Panes, Regions, regions};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const FONT_PT: f64 = 13.0;
const FLOW_TAB: Id = Id(1);
const START_TAB: Id = Id(2);
const SEARCH_TAB: Id = Id(3);
const START_TITLE: &str = "시작";
const DEMO_QUERY: &str = "조합";
const MAX_FOUND: usize = 200;
const LONGEST_MOVE: Duration = Duration::from_secs(60);
const FOCUS_ORDER: [Area; 13] = [
    Area::SidebarButton,
    Area::PaletteButton,
    Area::ContextButton,
    Area::Tree,
    Area::TerminalButton,
    Area::SidebarBar,
    Area::Tabs,
    Area::OpenButton,
    Area::Page,
    Area::SearchField,
    Area::Found,
    Area::ContextBar,
    Area::Records,
];
const OVERLAY: [Area; 3] = [Area::Scrim, Area::Field, Area::Results];

struct Palette {
    purpose: Purpose,
    field: Field,
    all: Vec<Row>,
    results: Tree,
    rows: usize,
}

impl Palette {
    fn new(all: Vec<Row>, hint: &str) -> kestrel_ui::Result<Self> {
        let field = Field::new(Area::Field.id(), EditState::default());
        let mut palette = Self {
            purpose: Purpose::Open,
            field: field.with_hint(hint)?,
            all,
            results: Tree::new(&[])?,
            rows: 0,
        };
        palette.list(palette.found())?;
        Ok(palette)
    }

    fn found(&self) -> Vec<Row> {
        let usable: Vec<&Row> = self.all.iter().filter(|row| row.enabled).collect();
        let (state, titles) = (self.field.state(), usable.iter().map(|row| &*row.title));
        let found = rank(state.text(), titles);
        let found = found.iter().filter_map(|at| usable.get(*at));
        found.take(MAX_FOUND).map(|row| (*row).clone()).collect()
    }

    fn list(&mut self, rows: Vec<Row>) -> kestrel_ui::Result<()> {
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
    open_button: Button,
    terminal_button: Button,
    tree: Tree,
    tabs: Tabs,
    start: bool,
    flow: Option<FlowView>,
    shown: Option<kestrel_base::id::Id>,
    notes: Option<Notes>,
    context: Context,
    finder: Option<Finder>,
    pending: Option<Goal>,
    page: Rect,
    home: Option<PathBuf>,
    vault: Option<PathBuf>,
    projects: Projects,
    frame: Option<String>,
    palette: Option<Palette>,
    focus: Area,
    active: bool,
    capture: Capture,
    notice: Option<(Role, String)>,
    requested: Option<u16>,
    clock: fn() -> kestrel_base::Result<Date>,
    size: Cell<Option<Size>>,
    editor: Cell<Option<FieldView>>,
}

fn first_tabs(demo: bool) -> kestrel_ui::Result<Tabs> {
    let tabs = [(FLOW_TAB, "흐름"), (START_TAB, START_TITLE)];
    let tabs = tabs.map(|(id, title)| (id, title.to_owned()));
    Tabs::new(tabs.get(usize::from(!demo)..).unwrap_or_default())
}

impl Shell {
    pub(crate) fn new(demo: bool) -> kestrel_ui::Result<Self> {
        let font = Font::new(Face::System, FONT_PT)?;
        let button = |area: Area, text: &str| -> kestrel_ui::Result<Button> {
            Ok(Button::new(area.id(), Label::new(text, font)?, true))
        };
        let wide = |area: Area, command: u16| {
            let (key, title) = commands::hint(command).unwrap_or_default();
            button(area, &format!("{title}  {key}"))
        };
        let flow = demo.then(|| FlowView::new(flow::demo())).transpose()?;
        let notes = demo.then(Notes::demo).transpose();
        let notes = notes.map_err(|_| kestrel_ui::Error::Invalid("demo notes"))?;
        let mut shell = Self {
            demo,
            panes: Panes::new()?,
            sidebar_button: button(Area::SidebarButton, "사이드바")?,
            palette_button: button(Area::PaletteButton, "명령 팔레트")?,
            context_button: button(Area::ContextButton, "맥락")?,
            open_button: wide(Area::OpenButton, Binding::OPEN_FOLDER)?,
            terminal_button: wide(Area::TerminalButton, OPEN_TERMINAL)?,
            focus: Area::Tabs,
            tree: Tree::new(&[])?,
            tabs: first_tabs(demo)?,
            start: true,
            flow,
            shown: None,
            notes,
            context: Context::new()?,
            finder: None,
            pending: None,
            page: Rect::ZERO,
            home: None,
            vault: None,
            projects: Projects::default(),
            frame: None,
            palette: None,
            active: false,
            capture: Capture::default(),
            notice: None,
            requested: None,
            clock: || Ok(DateTime::now_local()?.date),
            size: Cell::new(None),
            editor: Cell::new(None),
        };
        let mut rows = shell.project_rows();
        rows.extend(shell.vault_rows());
        shell.tree = Tree::new(&rows)?;
        if shell.tree.selected().is_some() {
            shell.focus = Area::Tree;
        }
        Ok(shell)
    }

    pub(crate) fn at_home(mut self, home: PathBuf) -> kestrel_ui::Result<Self> {
        if let Some(vault) = crate::state::last_vault(&home) {
            self.open_vault(&vault)?;
        }
        if self.notes.is_none() {
            self.focus = Area::OpenButton;
        }
        if crate::state::has_unsaved(&home) {
            self.warn("저장하지 못했던 글이 ~/.kestrel/app/unsaved에 있습니다");
        }
        self.home = Some(home);
        self.recall_layout();
        Ok(self)
    }

    pub(crate) fn present(&mut self, view: View, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        match view {
            View::Shell => Ok(()),
            View::Palette => self.show_palette(true, measure),
            View::Search => {
                self.run(SEARCH_NOTES, measure)?;
                let text = DEMO_QUERY.to_owned();
                self.fill_search(
                    Edit::Insert {
                        text,
                        replace: None,
                    },
                    measure,
                )?;
                self.search(true)
            }
            View::Note | View::Edit => {
                let notes = self.notes.as_ref();
                if let Some(id) = notes.and_then(|notes| notes.find(flow::DEMO_NOTE)) {
                    self.open_note(id, measure)?;
                }
                if view == View::Edit {
                    self.run(commands::READ_OR_EDIT, measure)?;
                }
                self.list_context(measure)
            }
        }
    }

    fn project_rows(&self) -> Vec<Row> {
        if self.demo {
            flow::sidebar_rows()
        } else {
            self.projects.rows()
        }
    }

    fn widget(&mut self, area: Area) -> Option<&mut dyn Widget> {
        Some(match area {
            Area::SidebarButton => &mut self.sidebar_button,
            Area::PaletteButton => &mut self.palette_button,
            Area::ContextButton => &mut self.context_button,
            Area::OpenButton => &mut self.open_button,
            Area::TerminalButton => &mut self.terminal_button,
            Area::Tree => &mut self.tree,
            Area::SidebarBar => &mut self.panes.sidebar,
            Area::Tabs => &mut self.tabs,
            Area::Page if self.note().is_some() => {
                let note = self.note_mut().filter(|note| !note.reading)?;
                &mut note.editor
            }
            Area::Page => &mut self.flow.as_mut()?.flow,
            Area::SearchField => &mut self.finder.as_mut()?.field,
            Area::Found => &mut self.finder.as_mut()?.tree,
            Area::ContextBar => &mut self.panes.context,
            Area::Records if self.note().is_some() => &mut self.context.tree,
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
        let summary = self.about().as_ref().map(paint::summary_height);
        let body = match self.notes {
            None if self.open_flow().is_none() => Body::Start,
            _ if self.finder().is_some() => Body::Search,
            _ => Body::Page,
        };
        regions(panes, rows, summary, self.can_open(), body, size)
    }

    fn warn(&mut self, notice: impl Into<String>) {
        self.notice = Some((Role::Danger, notice.into()));
    }

    fn has_page(&self) -> bool {
        self.note().is_some() || self.open_flow().is_some()
    }

    fn arrange(&mut self, size: Size, measure: &dyn Measure) -> kestrel_ui::Result<Regions> {
        self.panes.fit(size.w())?;
        self.settle(size, measure)?;
        self.keep_found(Instant::now())?;
        let regions = self.regions(&self.panes, size)?;
        let closed = self.focus == Area::Page && !self.has_page();
        if closed || !regions.shows(self.focus) {
            self.place_focus(Area::Tabs, measure)?;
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
            enabled: *area != Area::Page || self.has_page(),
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
        self.place_focus(to, measure)
    }

    fn place_focus(&mut self, to: Area, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        if self.palette.is_some() {
            self.focus = to;
            return Ok(());
        }
        self.signal(false, measure)?;
        self.focus = to;
        self.signal(self.active, measure)
    }

    fn show_palette(&mut self, open: bool, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        if open == self.palette.is_some() {
            return Ok(());
        }
        let palette = open
            .then(|| Palette::new(commands::palette_rows(self.usable()), "명령 찾기"))
            .transpose()?;
        self.set_palette(palette, measure)
    }

    fn set_palette(
        &mut self,
        palette: Option<Palette>,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        self.signal(false, measure)?;
        self.capture = Capture::default();
        self.palette = palette;
        self.signal(self.active, measure)
    }

    fn run(&mut self, command: u16, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        if !matches!(command, OPEN_PALETTE | SWITCH_NOTE | FIND_TAG) {
            self.show_palette(false, measure)?;
        }
        match command {
            Binding::OPEN_FOLDER | Binding::OPEN_PROJECT | Binding::CLONE_INTO => {
                self.requested = Some(command);
            }
            DROP_PROJECT => self.drop_project(),
            MAKE_SPACE => self.ask_branch(measure)?,
            ARCHIVE_SPACE => self.archive_space(),
            RESTORE_SPACE => self.ask_archived(measure)?,
            OPEN_TERMINAL => self.start_terminal(None),
            RUN_COMMAND => self.ask_command(measure)?,
            SHOW_TERMINAL => {
                if let Some(id) = self.chosen_terminal() {
                    self.show_terminal(id);
                }
            }
            OPEN_PALETTE => self.show_palette(self.palette.is_none(), measure)?,
            TOGGLE_SIDEBAR => {
                self.panes.sidebar.toggle();
            }
            TOGGLE_CONTEXT => {
                self.panes.context.toggle();
            }
            GO_BODY if self.has_page() => self.move_focus(Area::Page, measure)?,
            GO_BODY => self.move_focus(Area::Tabs, measure)?,
            SHOW_FLOW if self.flow.is_some() => {
                self.tabs.select(FLOW_TAB)?;
                self.move_focus(Area::Page, measure)?;
            }
            GO_TOOLBAR => self.move_focus(Area::SidebarButton, measure)?,
            FIND_TAG => self.show_tags(measure)?,
            SEARCH_NOTES if self.notes.is_some() => self.open_search(measure)?,
            _ => self.note_command(command, measure)?,
        }
        Ok(())
    }

    fn pick(&mut self, id: Id) -> kestrel_ui::Result<()> {
        self.projects.choose(id);
        self.show_project()?;
        if let Some(view) = &mut self.flow
            && (view.pick(id)? || self.projects.holds(id))
        {
            self.tabs.select(FLOW_TAB)?;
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
            Action::Activate(id) if is(id, Area::OpenButton) => {
                self.run(Binding::OPEN_FOLDER, measure)
            }
            Action::Activate(id) if is(id, Area::TerminalButton) => {
                self.run(OPEN_TERMINAL, measure)
            }
            Action::Activate(id) if self.palette.is_some() => self.choose(id, measure),
            Action::Activate(id) if area == Area::Page => {
                self.show_terminal(id);
                Ok(())
            }
            Action::Activate(id) if area == Area::Tree => {
                if !self.open_note(id, measure)? {
                    self.pick(id)?;
                    let _ = self.tree.toggle(id);
                }
                Ok(())
            }
            Action::Activate(id) if area == Area::Records && self.note().is_some() => {
                self.open_spot(id, measure)
            }
            Action::Edit(_) if area == Area::Page => {
                if let Some(note) = self.note_mut() {
                    note.touch();
                }
                Ok(())
            }
            Action::Edit(_) if area == Area::SearchField => self.search(true),
            Action::Edit(_) => self.search_palette(),
            Action::Activate(id) if area == Area::Found => self.open_found(id, measure),
            Action::Select(id) if area == Area::Records && self.note().is_some() => {
                self.show_spot(id, measure)
            }
            Action::Select(id) if area == Area::Tree => self.pick(id),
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
            Key::Named(NamedKey::Tab) if self.writing().is_none() => {
                let next = targets.step(Some(self.focus.id()), key.modifiers().shift());
                let next = FOCUS_ORDER.into_iter().find(|area| Some(area.id()) == next);
                if let Some(next) = next.filter(|_| down) {
                    self.move_focus(next, measure)?;
                }
                Ok(None)
            }
            _ if self.focus == Area::SearchField => Ok(Some(Area::Found)),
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
            if active && !self.is_moving() {
                self.rescan()?;
                self.notes.iter_mut().for_each(Notes::hurry);
                self.projects.look(Instant::now());
                self.on_tick(Instant::now())?;
            } else {
                self.save_now()?;
            }
            self.list_context(measure)?;
            return Ok(true);
        }
        let moved = matches!(&event, Event::Pointer(p) if p.kind() == PointerKind::Move);
        let ignored = moved || self.is_moving();
        let Some(size) = self.size.get().filter(|_| !ignored) else {
            return Ok(false);
        };
        let regions = self.arrange(size, measure)?;
        let targets = self.targets(&regions)?;
        let area = match &event {
            Event::Key(key) => self.key(*key, &targets, measure)?,
            Event::Edit(_) if self.palette.is_some() => Some(Area::Field),
            Event::Edit(_) if self.asking().is_some() => Some(Area::SearchField),
            Event::Edit(_) => self.writing().map(|_| Area::Page),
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
        let released = match &event {
            Event::Key(key) => key.state() != KeyState::Down,
            Event::Pointer(pointer) => pointer.kind() == PointerKind::Up,
            _ => false,
        };
        if !released {
            self.notice = None;
        }
        let Some(area) = area else {
            return Ok(true);
        };
        let place = regions.get(area);
        let action = match self.widget(area) {
            Some(widget) => widget.event(&event, place, measure)?,
            None => {
                let page = self.note_mut().filter(|_| area == Area::Page);
                let pick = page.map(|note| note.event(&event, place)).transpose()?;
                self.follow(pick.flatten(), measure)?;
                None
            }
        };
        if let Some(action) = action {
            let once = matches!(&event, Event::Pointer(pointer) if pointer.clicks() < 2);
            let opened = match action {
                Action::Activate(id) if area == Area::Tree && !once => Some(id),
                _ => None,
            };
            self.act(area, action, &regions, measure)?;
            if let Some(id) = opened {
                self.show_terminal(id);
            }
        }
        if let Some(view) = self.flow.as_mut().filter(|_| area == Area::Page) {
            view.follow()?;
        }
        self.arrange(size, measure)?;
        Ok(true)
    }

    fn placement(&self) -> Option<String> {
        self.frame.clone()
    }

    fn placed(&mut self, frame: Option<String>) {
        self.frame = frame.or_else(|| self.frame.take());
        self.remember_layout();
    }

    fn rejected(&mut self, error: &Error) {
        let reason = match error {
            Error::Limit(_) | Error::Ui(kestrel_ui::Error::Limit(_)) => "글이 너무 깁니다",
            Error::Clipboard(_) => "클립보드를 쓸 수 없습니다",
            Error::Sys(kestrel_sys::Error::Invalid("folder")) => "고른 폴더를 쓸 수 없습니다",
            _ => "넣을 수 없는 글자가 있습니다",
        };
        self.warn(reason);
    }

    fn editor(&self) -> Option<EditorSnapshot> {
        let view = self.editor.get().filter(|_| self.active)?;
        let snapshot = |state: &EditState| {
            EditorSnapshot::new(state, view.font, view.text, view.baseline, view.offset).ok()
        };
        if let Some(palette) = &self.palette {
            return snapshot(palette.field.state());
        }
        if let Some(finder) = self.asking() {
            return snapshot(finder.field.state());
        }
        let state = self.writing()?.editor.state().ok()?;
        snapshot(&state).map(EditorSnapshot::lines)
    }

    fn copied(&self) -> Option<String> {
        let palette = self.palette.as_ref().map(|palette| &palette.field);
        let field = palette.or_else(|| Some(&self.asking()?.field));
        let selected = match field.map(Field::state) {
            Some(state) => state.text().get(state.selection()),
            None => self.writing()?.editor.selected(),
        };
        selected.filter(|text| !text.is_empty()).map(str::to_owned)
    }

    fn bindings(&self) -> Vec<Binding> {
        commands::bindings(self.usable())
    }

    fn requested(&mut self) -> Option<u16> {
        self.requested.take()
    }

    fn folder(&mut self, id: u16, path: PathBuf, measure: &dyn Measure) -> Result<()> {
        if self.is_moving() {
            return Ok(());
        }
        self.show_palette(false, measure)?;
        match id {
            Binding::OPEN_PROJECT => self.open_project(path),
            Binding::CLONE_INTO => self.ask_repository(path, measure)?,
            _ => self.open_vault(&path)?,
        }
        if let Some(size) = self.size.get() {
            self.arrange(size, measure)?;
        }
        Ok(())
    }

    fn wake(&self) -> Option<Duration> {
        let notes = self.notes.as_ref();
        let notes = notes.and_then(|notes| notes.wake(Instant::now(), self.active));
        let projects = self.projects.pace(self.active);
        notes.into_iter().chain(projects).min()
    }

    fn tick(&mut self, measure: &dyn Measure) -> Result<bool> {
        let changed = self.on_tick(Instant::now())?;
        self.list_context(measure)?;
        Ok(changed)
    }

    fn closing(&mut self) {
        let _ = self.finish_move(LONGEST_MOVE);
        let _ = self.save_now();
        self.keep_unsaved();
    }

    fn command(&mut self, id: u16, measure: &dyn Measure) -> Result<()> {
        if self.is_moving() {
            return Ok(());
        }
        self.notice = None;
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
