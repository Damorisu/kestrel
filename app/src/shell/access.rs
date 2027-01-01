use super::agents::HINT as COMPOSER_HINT;
use super::asks::doing;
use super::choice::{self, rules};
use super::commands::{
    ADD_PLAIN, CAP, CHOOSE, ERASE, FORGET_PROFILE, HALT, HELPERS, JOURNAL, KEEP_PROFILE, MANNER,
    NEW_AGENT, NEW_NOTE, OPEN_PALETTE, OPEN_TERMINAL, SEARCH_NOTES, SEND, SWITCH_NOTE, TODAY,
    TOGGLE_CONTEXT, TOGGLE_SIDEBAR, hint,
};
use super::places::{self, Purpose};
use super::regions::{Area, Regions};
use super::{ORGANIZED_TAB, Shell, TASKS_TAB, agents};
use crate::note::shorten;
use crate::page::PAGE_PICK_TAG;
use crate::talk::Talk;
use kestrel_macos::{Binding, Client};
use kestrel_ui::ax::{
    Action as AxAction, Key, MAX_LABEL_BYTES, Node, Role as AxRole, Tree, Written,
};
use kestrel_ui::{Button, Id, Measure, Result, Role, Size, exposed, is_hidden};
use std::fmt::Write as _;

const DIRECT: &str = "직접 눌러야 합니다";

impl Shell {
    pub(crate) fn access(&mut self, size: Size, measure: &dyn Measure) -> Result<Tree> {
        self.size.set(Some(size));
        let regions = self.arrange(size, measure)?;
        if let Some(talk) = self.talk() {
            talk.feed
                .borrow_mut()
                .lay(regions.get(Area::Feed), measure)?;
        }
        if let Some(card) = &self.card {
            card.fit(regions.get(Area::AskText))?;
        }
        let children = if self.palette.is_some() {
            vec![self.ax_palette(&regions)?]
        } else {
            self.ax_window_children(&regions, measure)?
        };
        let root = Node::new(
            Key::area(Area::Window.id()),
            AxRole::Window,
            "Kestrel",
            size.rect(),
        )
        .children(children);
        Tree::new(root)
    }

    pub(crate) fn act(
        &mut self,
        key: Key,
        action: AxAction,
        measure: &dyn Measure,
    ) -> Result<Option<&'static str>> {
        self.touched(false);
        self.armed = None;
        self.pressed = false;
        if self.is_moving() {
            return Ok(None);
        }
        let Some(area) = Area::from_id(key.area) else {
            return Ok(None);
        };
        if self.palette.is_some() {
            return self.act_palette(area, key.item, action, measure);
        }
        if action == AxAction::Press && self.is_area_guarded(area) {
            return Ok(Some(DIRECT));
        }
        self.act_main(area, key.item, action, measure)?;
        if let Some(size) = self.size.get() {
            self.arrange(size, measure)?;
        }
        Ok(None)
    }

    fn send_is_guarded(&self) -> bool {
        let agent = self.talking_to().map(|agent| agent.setup.clone());
        let setup = agent.unwrap_or_else(|| self.projects.choice());
        setup.is_plain() || !setup.grant().is_empty()
    }

    fn is_area_guarded(&self, area: Area) -> bool {
        match area {
            Area::Allow | Area::Refuse | Area::Manner | Area::Scope | Area::Cap => true,
            Area::Send => self.send_is_guarded(),
            _ => false,
        }
    }

    fn is_palette_row_guarded(&self, id: Id) -> bool {
        let Some(palette) = &self.palette else {
            return false;
        };
        match &palette.purpose {
            Purpose::Open => match u16::try_from(id.0) {
                Ok(
                    MANNER | CAP | HELPERS | KEEP_PROFILE | ADD_PLAIN | FORGET_PROFILE | JOURNAL
                    | ERASE,
                ) => true,
                Ok(SEND) => self.send_is_guarded(),
                _ => false,
            },
            Purpose::Manner(_)
            | Purpose::Helpers(_)
            | Purpose::Question(_)
            | Purpose::Judge(_)
            | Purpose::Scope(..)
            | Purpose::Cap(_)
            | Purpose::Draft(_)
            | Purpose::Forget(_)
            | Purpose::Journal(_)
            | Purpose::Schedule(_)
            | Purpose::Doomed => true,
            Purpose::Confirm(_) | Purpose::Forms(_) => id == places::NEW,
            Purpose::Erase(_) | Purpose::Reopen(_) => id == places::NEW,
            Purpose::Choice(choices) => {
                let at =
                    id.0.checked_sub(places::FIRST)
                        .and_then(|n| usize::try_from(n).ok());
                let Some(choice) = at.and_then(|at| choices.get(at)) else {
                    return false;
                };
                matches!(choice.source, choice::Source::Profile(_))
                    || choice.setup.as_ref().is_some_and(|setup| {
                        setup.is_plain()
                            || setup.notes.is_some()
                            || self.projects.is_signed_out(setup.provider)
                    })
            }
            _ => false,
        }
    }

    fn ax_window_children(&self, regions: &Regions, measure: &dyn Measure) -> Result<Vec<Node>> {
        let mut children = Vec::new();
        if regions.shows(Area::Toolbar) {
            children.push(self.ax_toolbar(regions));
        }
        if regions.shows(Area::Sidebar) {
            children.push(self.ax_sidebar(regions)?);
        }
        if regions.shows(Area::SidebarBar) {
            children.push(self.ax_splitter(
                Area::SidebarBar,
                "사이드바 경계",
                self.panes.sidebar.width(),
                regions,
            ));
        }
        if regions.shows(Area::Body) {
            children.push(self.ax_body(regions, measure)?);
        }
        if regions.shows(Area::ContextBar) {
            children.push(self.ax_splitter(
                Area::ContextBar,
                "맥락 경계",
                self.panes.context.width(),
                regions,
            ));
        }
        if regions.shows(Area::Context) {
            children.push(self.ax_context(regions)?);
        }
        if regions.shows(Area::Status) {
            children.push(self.ax_status(regions));
        }
        Ok(children)
    }

    fn ax_button(&self, area: Area, button: &Button, regions: &Regions) -> Node {
        Node::new(
            Key::area(area.id()),
            AxRole::Button,
            trim_label(button.label()),
            regions.get(area),
        )
        .enabled(button.is_enabled())
        .focused(self.focus == area)
        .guarded(self.is_area_guarded(area))
    }

    fn ax_splitter(&self, area: Area, label: &str, width: f64, regions: &Regions) -> Node {
        Node::new(
            Key::area(area.id()),
            AxRole::Splitter,
            label,
            regions.get(area),
        )
        .value(format!("{}pt", width.round() as i64))
        .open(Some(width > 0.0))
        .focused(self.focus == area)
    }

    fn ax_toolbar(&self, regions: &Regions) -> Node {
        let mut children = Vec::new();
        let sidebar_open = self.panes.sidebar.width() > 0.0;
        children.push(
            self.ax_button(Area::SidebarButton, &self.sidebar_button, regions)
                .value(if sidebar_open { "열림" } else { "닫힘" })
                .open(Some(sidebar_open)),
        );
        let title = if self.demo {
            "솔개 · 연습 공간 · sample".to_owned()
        } else if let Some(project) = self.projects.current() {
            let branch = self.here().and_then(|space| space.branch.as_deref());
            match branch {
                Some(branch) => format!("{} · {branch}", project.name),
                None => project.name.clone(),
            }
        } else {
            "프로젝트 없음".to_owned()
        };
        children.push(Node::new(
            Key::area(Area::Title.id()),
            AxRole::Text,
            trim_label(&clean_text(&title)),
            regions.get(Area::Title),
        ));
        children.push(self.ax_button(Area::PaletteButton, &self.palette_button, regions));
        let busy = self
            .projects
            .agents()
            .iter()
            .filter(|one| one.condition.is_busy())
            .count();
        let asks = self.projects.asks().len();
        if busy + asks > 0 {
            children.push(Node::new(
                Key::area(Area::ToolbarSpace.id()),
                AxRole::Text,
                format!("에이전트 {busy} · 허용 대기 {asks}"),
                regions.get(Area::ToolbarSpace),
            ));
        }
        let context_open = self.panes.context.width() > 0.0;
        children.push(
            self.ax_button(Area::ContextButton, &self.context_button, regions)
                .value(if context_open { "열림" } else { "닫힘" })
                .open(Some(context_open)),
        );
        Node::new(
            Key::area(Area::Toolbar.id()),
            AxRole::Toolbar,
            "도구 막대",
            regions.get(Area::Toolbar),
        )
        .children(children)
    }

    fn ax_sidebar(&self, regions: &Regions) -> Result<Node> {
        let mut children = Vec::new();
        let tree_area = regions.get(Area::Tree);
        let tree_focused = self.focus == Area::Tree;
        let rows = self
            .tree
            .ax_rows(tree_area, Area::Tree.id(), tree_focused)?;
        children.push(
            Node::new(
                Key::area(Area::Tree.id()),
                AxRole::List,
                "프로젝트와 볼트",
                tree_area,
            )
            .focused(tree_focused && self.tree.selected().is_none())
            .children(rows),
        );
        if regions.shows(Area::AgentButton) {
            children.push(self.ax_button(Area::AgentButton, &self.agent_button, regions));
        }
        if regions.shows(Area::TerminalButton) {
            children.push(self.ax_button(Area::TerminalButton, &self.terminal_button, regions));
        }
        Ok(Node::new(
            Key::area(Area::Sidebar.id()),
            AxRole::Group,
            "사이드바",
            regions.get(Area::Sidebar),
        )
        .children(children))
    }

    fn ax_body(&self, regions: &Regions, measure: &dyn Measure) -> Result<Node> {
        let mut children = Vec::new();
        if regions.shows(Area::Tabs) {
            let tabs_area = regions.get(Area::Tabs);
            let tabs_focused = self.focus == Area::Tabs;
            let tabs = self
                .tabs
                .ax_tabs(tabs_area, Area::Tabs.id(), tabs_focused)?;
            children.push(
                Node::new(
                    Key::area(Area::Tabs.id()),
                    AxRole::Tabs,
                    "열린 탭",
                    tabs_area,
                )
                .focused(tabs_focused && self.tabs.selected().is_none())
                .children(tabs),
            );
        }
        if let Some(note) = self.note() {
            let page_area = regions.get(Area::Page);
            if note.reading {
                let items = note.access_reading(page_area, Area::Page.id())?;
                children.push(
                    Node::new(
                        Key::area(Area::Page.id()),
                        AxRole::Group,
                        trim_label(&clean_text(&shorten(&note.title))),
                        page_area,
                    )
                    .focused(self.focus == Area::Page)
                    .children(items),
                );
            } else {
                let (written, place) = note.editor.ax_written(page_area, measure)?;
                children.push(
                    Node::new(
                        Key::area(Area::Page.id()),
                        AxRole::Editor,
                        trim_label(&clean_text(&format!("{} 편집", shorten(&note.title)))),
                        page_area,
                    )
                    .focused(self.focus == Area::Page)
                    .place(Some(place))
                    .written(written),
                );
            }
        } else if let Some(talk) = self.talk() {
            children.extend(self.ax_talk(talk, regions, measure)?);
        } else if let Some(view) = self.open_flow() {
            let page_area = regions.get(Area::Page);
            let focused = self.focus == Area::Page;
            let flow_children = view.flow.ax_children(page_area, Area::Page.id(), focused)?;
            children.push(
                Node::new(Key::area(Area::Page.id()), AxRole::Group, "흐름", page_area)
                    .focused(focused && view.flow.picked().is_none())
                    .children(flow_children),
            );
        } else if let Some(finder) = self.finder() {
            let field_area = regions.get(Area::SearchField);
            let is_tasks = self.tabs.selected() == Some(TASKS_TAB);
            let field_label = if finder.field.hint().is_empty() {
                if is_tasks {
                    "할 일 거르기"
                } else {
                    "검색"
                }
            } else {
                finder.field.hint()
            };
            let state = finder.field.state();
            children.push(
                Node::new(
                    Key::area(Area::SearchField.id()),
                    AxRole::Field,
                    trim_label(field_label),
                    field_area,
                )
                .focused(self.focus == Area::SearchField)
                .written(Written {
                    text: state.text().to_owned(),
                    selected: state.selection(),
                }),
            );
            let list_area = regions.get(Area::Found);
            let list_focused = self.focus == Area::Found;
            let rows = finder
                .tree
                .ax_rows(list_area, Area::Found.id(), list_focused)?;
            let list_label = match self.tabs.selected() {
                Some(TASKS_TAB) => "할 일 목록",
                Some(ORGANIZED_TAB) => "정리 노트 목록",
                _ => "검색 결과",
            };
            children.push(
                Node::new(
                    Key::area(Area::Found.id()),
                    AxRole::List,
                    list_label,
                    list_area,
                )
                .focused(list_focused && finder.tree.selected().is_none())
                .children(rows),
            );
        } else {
            children.push(self.ax_start(regions));
        }
        Ok(Node::new(
            Key::area(Area::Body.id()),
            AxRole::Group,
            "본문",
            regions.get(Area::Body),
        )
        .children(children))
    }

    fn ax_start(&self, regions: &Regions) -> Node {
        let page_area = regions.get(Area::Page);
        let (title, hints): (&str, &[u16]) = if self.notes.is_some() {
            (
                "열린 노트가 없습니다",
                &[SWITCH_NOTE, SEARCH_NOTES, NEW_NOTE, TODAY, OPEN_PALETTE],
            )
        } else {
            ("노트가 있는 폴더를 볼트로 엽니다", &[OPEN_PALETTE])
        };
        let mut children = vec![Node::new(
            Key::new(Area::Page.id(), 1),
            AxRole::Text,
            title,
            page_area,
        )];
        for (idx, id) in hints.iter().enumerate() {
            if let Some((key, label)) = hint(*id) {
                children.push(Node::new(
                    Key::new(Area::Page.id(), idx as u64 + 2),
                    AxRole::Text,
                    format!("{key} {label}"),
                    page_area,
                ));
            }
        }
        if regions.shows(Area::OpenButton) {
            children.push(self.ax_button(Area::OpenButton, &self.open_button, regions));
        }
        Node::new(Key::area(Area::Page.id()), AxRole::Group, "시작", page_area)
            .focused(self.focus == Area::Page)
            .children(children)
    }

    fn ax_talk(&self, talk: &Talk, regions: &Regions, measure: &dyn Measure) -> Result<Vec<Node>> {
        let mut out = Vec::new();
        let feed_area = regions.get(Area::Feed);
        let mut feed_children = Vec::new();
        if talk.agent.is_none() {
            let choice = self.projects.choice();
            let told = match &choice.command {
                Some(command) => format!("‘{}’ 명령을 실행합니다", shorten(command)),
                None => format!("{}에게 일을 시킵니다", choice.provider.name()),
            };
            let [changes, rest] = rules(&choice);
            let mut intro = vec![told, changes.to_owned(), rest.to_owned()];
            let (diag, tone) = self.projects.diagnosis(choice.provider);
            if matches!(tone, Role::Danger | Role::Warning) {
                intro.push(diag);
            }
            for (idx, line) in intro.into_iter().enumerate() {
                feed_children.push(Node::new(
                    Key::new(Area::Feed.id(), (1 << 50) | idx as u64),
                    AxRole::Text,
                    trim_label(&clean_text(&line)),
                    feed_area,
                ));
            }
        }
        feed_children.extend(talk.feed.borrow().ax_rows(feed_area, Area::Feed.id())?);
        out.push(
            Node::new(
                Key::area(Area::Feed.id()),
                AxRole::List,
                "대화 기록",
                feed_area,
            )
            .focused(self.focus == Area::Feed)
            .children(feed_children),
        );
        if !talk.cited.is_empty() && regions.shows(Area::Cited) {
            let names: Vec<&str> = talk.cited.iter().map(|cited| &*cited.name).collect();
            let told = format!("붙이는 노트  {}", names.join(" · "));
            out.push(Node::new(
                Key::area(Area::Cited.id()),
                AxRole::Text,
                trim_label(&clean_text(&told)),
                regions.get(Area::Cited),
            ));
        }
        let composer_area = regions.get(Area::Composer);
        let (written, place) = talk.composer.ax_written(composer_area, measure)?;
        let mut composer = Node::new(
            Key::area(Area::Composer.id()),
            AxRole::Editor,
            "지시 칸",
            composer_area,
        )
        .focused(self.focus == Area::Composer)
        .place(Some(place))
        .written(written);
        if talk.composer.text().is_empty() {
            composer = composer.value(COMPOSER_HINT);
        }
        out.push(composer);
        for (area, button) in [
            (Area::Choice, &self.choice_button),
            (Area::Manner, &self.manner_button),
            (Area::Scope, &self.scope_button),
            (Area::Cap, &self.cap_button),
        ] {
            if regions.shows(area) {
                out.push(self.ax_button(area, button, regions));
            }
        }
        let foot_area = regions.get(Area::Foot);
        let (foot_text, _) = self.talk_foot(talk, foot_area, measure)?;
        if !foot_text.is_empty() && regions.shows(Area::Foot) {
            out.push(Node::new(
                Key::area(Area::Foot.id()),
                AxRole::Text,
                trim_label(&clean_text(&foot_text)),
                foot_area,
            ));
        }
        if regions.shows(Area::Halt) {
            out.push(self.ax_button(Area::Halt, &self.halt_button, regions));
        }
        if regions.shows(Area::Send) {
            out.push(self.ax_button(Area::Send, &self.send_button, regions));
        }
        Ok(out)
    }

    fn ax_context(&self, regions: &Regions) -> Result<Node> {
        let mut children = Vec::new();
        if self.card.is_some() && regions.shows(Area::Ask) {
            children.push(self.ax_ask(regions));
        }
        if let Some(about) = self.about()
            && regions.shows(Area::Summary)
        {
            let area = regions.get(Area::Summary);
            let mut lines = vec![Node::new(
                Key::new(Area::Summary.id(), 1),
                AxRole::Text,
                trim_label(&clean_text(&about.title)),
                area,
            )];
            let mut item = 2u64;
            if !about.note.is_empty() {
                lines.push(Node::new(
                    Key::new(Area::Summary.id(), item),
                    AxRole::Text,
                    trim_label(&clean_text(&about.note)),
                    area,
                ));
                item += 1;
            }
            for relation in about.relations.iter().take(64) {
                lines.push(Node::new(
                    Key::new(Area::Summary.id(), item),
                    AxRole::Text,
                    trim_label(&clean_text(relation)),
                    area,
                ));
                item += 1;
            }
            if !about.list.is_empty() {
                lines.push(Node::new(
                    Key::new(Area::Summary.id(), item),
                    AxRole::Text,
                    trim_label(&clean_text(&about.list)),
                    area,
                ));
            }
            children.push(
                Node::new(Key::area(Area::Summary.id()), AxRole::Group, "요약", area)
                    .children(lines),
            );
        }
        if regions.shows(Area::Records) {
            let area = regions.get(Area::Records);
            let focused = self.focus == Area::Records;
            if self.has_context() {
                let rows = self
                    .context
                    .tree
                    .ax_rows(area, Area::Records.id(), focused)?;
                children.push(
                    Node::new(
                        Key::area(Area::Records.id()),
                        AxRole::List,
                        "맥락 목록",
                        area,
                    )
                    .focused(focused && self.context.tree.selected().is_none())
                    .children(rows),
                );
            } else if let Some(view) = self.open_flow() {
                let rows = view.records.ax_rows(area, Area::Records.id(), focused)?;
                children.push(
                    Node::new(
                        Key::area(Area::Records.id()),
                        AxRole::List,
                        "명령 기록",
                        area,
                    )
                    .focused(focused && view.records.selected().is_none())
                    .children(rows),
                );
            }
        } else if regions.shows(Area::Rest) {
            let area = regions.get(Area::Rest);
            let mut rest = Vec::new();
            if self.card.is_none() {
                rest.push(
                    Node::new(
                        Key::new(Area::Rest.id(), 1),
                        AxRole::Text,
                        "허용 요청",
                        area,
                    )
                    .value("없음"),
                );
            }
            rest.push(
                Node::new(
                    Key::new(Area::Rest.id(), 2),
                    AxRole::Text,
                    "백링크 · 개요 · 태그 · 속성",
                    area,
                )
                .value("노트를 열면 보입니다"),
            );
            children.push(
                Node::new(Key::area(Area::Rest.id()), AxRole::Group, "안내", area).children(rest),
            );
        }
        Ok(Node::new(
            Key::area(Area::Context.id()),
            AxRole::Group,
            "맥락",
            regions.get(Area::Context),
        )
        .children(children))
    }

    fn ax_ask(&self, regions: &Regions) -> Node {
        let area = regions.get(Area::Ask);
        let Some(card) = &self.card else {
            return Node::new(Key::area(Area::Ask.id()), AxRole::Group, "허용 요청", area);
        };
        let count = self.projects.asks().len();
        let heading = format!("허용 요청 {count}");
        let agent = self.projects.agent_by(card.agent);
        let who = agent.map_or("", |agent| agent.title.as_str());
        let place = agent
            .map(|agent| self.projects.place(agent.space))
            .unwrap_or_default();
        let title = if card.is_append() {
            &card.ask.what
        } else {
            doing(card.ask.deed)
        };
        let what = format!("{title} · {place}");
        let mut children = vec![
            Node::new(
                Key::new(Area::Ask.id(), 1),
                AxRole::Text,
                trim_label(&clean_text(who)),
                area,
            ),
            Node::new(
                Key::new(Area::Ask.id(), 2),
                AxRole::Text,
                trim_label(&clean_text(&what)),
                area,
            ),
        ];
        let text_area = regions.get(Area::AskText);
        let mut raw_nodes = Vec::new();
        let mut raw_item = 1u64;
        if !card.is_append() {
            for chunk in split_label(&clean_exposed(&card.ask.what)) {
                raw_nodes.push(Node::new(
                    Key::new(Area::AskText.id(), raw_item),
                    AxRole::Text,
                    chunk,
                    text_area,
                ));
                raw_item += 1;
            }
        }
        if !card.ask.detail.is_empty() {
            for chunk in split_label(&clean_exposed(&card.ask.detail)) {
                raw_nodes.push(Node::new(
                    Key::new(Area::AskText.id(), raw_item),
                    AxRole::Text,
                    chunk,
                    text_area,
                ));
                raw_item += 1;
            }
        }
        children.push(
            Node::new(
                Key::area(Area::AskText.id()),
                AxRole::Group,
                "요청 원문",
                text_area,
            )
            .focused(self.focus == Area::AskText)
            .children(raw_nodes),
        );
        if let Some(warning) = card.warning() {
            children.push(Node::new(
                Key::new(Area::Ask.id(), 3),
                AxRole::Text,
                warning,
                area,
            ));
        }
        children.push(self.ax_button(Area::Allow, &card.allow, regions));
        children.push(self.ax_button(Area::Refuse, &card.refuse, regions));
        Node::new(Key::area(Area::Ask.id()), AxRole::Group, heading, area).children(children)
    }

    fn ax_status(&self, regions: &Regions) -> Node {
        let area = regions.get(Area::Status);
        let mut parts = Vec::new();
        if self.demo {
            parts.push("데모".to_owned());
        }
        parts.push(self.projects.tie().to_owned());
        if let Some(notes) = &self.notes {
            let looking = if notes.indexed {
                ""
            } else {
                " · 연결 찾는 중"
            };
            parts.push(format!("노트 {}개{looking}", notes.count()));
        }
        if let Some((_, notice)) = &self.notice {
            parts.push(clean_text(notice));
        }
        let children: Vec<_> = parts
            .into_iter()
            .enumerate()
            .map(|(idx, text)| {
                Node::new(
                    Key::new(Area::Status.id(), idx as u64 + 1),
                    AxRole::Text,
                    trim_label(&text),
                    area,
                )
            })
            .collect();
        Node::new(
            Key::area(Area::Status.id()),
            AxRole::Group,
            "상태 막대",
            area,
        )
        .children(children)
    }

    fn ax_palette(&self, regions: &Regions) -> Result<Node> {
        let palette_area = regions.get(Area::Palette);
        let Some(palette) = &self.palette else {
            return Ok(Node::new(
                Key::area(Area::Palette.id()),
                AxRole::Group,
                "명령 팔레트",
                palette_area,
            )
            .modal(true));
        };
        let field_area = regions.get(Area::Field);
        let hint = palette.field.hint();
        let field_label = if hint.is_empty() { "입력" } else { hint };
        let state = palette.field.state();
        let field = Node::new(
            Key::area(Area::Field.id()),
            AxRole::Field,
            trim_label(field_label),
            field_area,
        )
        .focused(true)
        .written(Written {
            text: state.text().to_owned(),
            selected: state.selection(),
        });
        let results_area = regions.get(Area::Results);
        let results = if palette.rows == 0 {
            Node::new(
                Key::area(Area::Results.id()),
                AxRole::Text,
                "찾은 것이 없습니다",
                results_area,
            )
        } else {
            let mut rows = palette
                .results
                .ax_rows(results_area, Area::Results.id(), false)?;
            for row in &mut rows {
                if row.key.item > 0 && self.is_palette_row_guarded(Id(row.key.item - 1)) {
                    row.state.guarded = true;
                }
            }
            Node::new(
                Key::area(Area::Results.id()),
                AxRole::List,
                "검색 결과",
                results_area,
            )
            .children(rows)
        };
        Ok(Node::new(
            Key::area(Area::Palette.id()),
            AxRole::Group,
            "명령 팔레트",
            palette_area,
        )
        .modal(true)
        .children(vec![field, results]))
    }

    fn act_palette(
        &mut self,
        area: Area,
        item: u64,
        action: AxAction,
        measure: &dyn Measure,
    ) -> Result<Option<&'static str>> {
        match area {
            Area::Palette if action == AxAction::Open(false) => {
                self.show_palette(false, measure)?;
            }
            Area::Results if item > 0 => {
                let row_id = Id(item - 1);
                if action == AxAction::Press && self.is_palette_row_guarded(row_id) {
                    return Ok(Some(DIRECT));
                }
                let enabled = self
                    .palette
                    .as_ref()
                    .is_some_and(|p| p.results.is_enabled(row_id));
                match action {
                    AxAction::Press if enabled => {
                        self.choose(row_id, measure)?;
                    }
                    AxAction::Focus if enabled => {
                        if let Some(palette) = &mut self.palette {
                            let _ = palette.results.show(row_id);
                        }
                    }
                    AxAction::Show => {
                        if let Some(size) = self.size.get() {
                            let rect = self.regions(&self.panes, size)?.get(Area::Results);
                            if let Some(palette) = &mut self.palette {
                                palette.results.reveal(row_id, rect)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if let Some(size) = self.size.get() {
            self.arrange(size, measure)?;
        }
        Ok(None)
    }

    fn act_main(
        &mut self,
        area: Area,
        item: u64,
        action: AxAction,
        measure: &dyn Measure,
    ) -> Result<()> {
        match area {
            Area::SidebarButton => match action {
                AxAction::Press => self.run(TOGGLE_SIDEBAR, measure)?,
                AxAction::Open(want) if (self.panes.sidebar.width() > 0.0) != want => {
                    self.run(TOGGLE_SIDEBAR, measure)?;
                }
                AxAction::Focus => self.place_focus(Area::SidebarButton, measure)?,
                _ => {}
            },
            Area::ContextButton => match action {
                AxAction::Press => self.run(TOGGLE_CONTEXT, measure)?,
                AxAction::Open(want) if (self.panes.context.width() > 0.0) != want => {
                    self.run(TOGGLE_CONTEXT, measure)?;
                }
                AxAction::Focus => self.place_focus(Area::ContextButton, measure)?,
                _ => {}
            },
            Area::PaletteButton => match action {
                AxAction::Press => self.run(OPEN_PALETTE, measure)?,
                AxAction::Focus => self.place_focus(Area::PaletteButton, measure)?,
                _ => {}
            },
            Area::OpenButton => match action {
                AxAction::Press if self.notes.is_none() && self.open_flow().is_none() => {
                    self.run(Binding::OPEN_FOLDER, measure)?;
                }
                AxAction::Focus => self.place_focus(Area::OpenButton, measure)?,
                _ => {}
            },
            Area::AgentButton => match action {
                AxAction::Press => self.run(NEW_AGENT, measure)?,
                AxAction::Focus => self.place_focus(Area::AgentButton, measure)?,
                _ => {}
            },
            Area::TerminalButton => match action {
                AxAction::Press => self.run(OPEN_TERMINAL, measure)?,
                AxAction::Focus => self.place_focus(Area::TerminalButton, measure)?,
                _ => {}
            },
            Area::Choice => match action {
                AxAction::Press => self.run(CHOOSE, measure)?,
                AxAction::Focus => self.place_focus(Area::Choice, measure)?,
                _ => {}
            },
            Area::Halt => match action {
                AxAction::Press => self.run(HALT, measure)?,
                AxAction::Focus => self.place_focus(Area::Halt, measure)?,
                _ => {}
            },
            Area::Send => match action {
                AxAction::Press => {
                    self.run(SEND, measure)?;
                    self.place_focus(Area::Composer, measure)?;
                }
                AxAction::Focus => self.place_focus(Area::Send, measure)?,
                _ => {}
            },
            Area::Allow | Area::Refuse | Area::Manner | Area::Scope | Area::Cap => {
                if action == AxAction::Focus {
                    self.place_focus(area, measure)?;
                }
            }
            Area::SidebarBar => match action {
                AxAction::Press => self.run(TOGGLE_SIDEBAR, measure)?,
                AxAction::Open(want) if (self.panes.sidebar.width() > 0.0) != want => {
                    self.run(TOGGLE_SIDEBAR, measure)?;
                }
                AxAction::Focus => self.place_focus(Area::SidebarBar, measure)?,
                _ => {}
            },
            Area::ContextBar => match action {
                AxAction::Press => self.run(TOGGLE_CONTEXT, measure)?,
                AxAction::Open(want) if (self.panes.context.width() > 0.0) != want => {
                    self.run(TOGGLE_CONTEXT, measure)?;
                }
                AxAction::Focus => self.place_focus(Area::ContextBar, measure)?,
                _ => {}
            },
            Area::Tabs => self.act_tabs(item, action, measure)?,
            Area::Tree => self.act_sidebar_tree(item, action, measure)?,
            Area::Records => self.act_records(item, action, measure)?,
            Area::SearchField => {
                if matches!(action, AxAction::Focus | AxAction::Press | AxAction::Show) {
                    self.place_focus(Area::SearchField, measure)?;
                }
            }
            Area::Found => self.act_found(item, action, measure)?,
            Area::Page => self.act_page(item, action, measure)?,
            Area::Feed => self.act_feed(item, action, measure)?,
            Area::Composer => {
                if matches!(action, AxAction::Focus | AxAction::Press | AxAction::Show) {
                    self.place_focus(Area::Composer, measure)?;
                }
            }
            Area::AskText => {
                if matches!(action, AxAction::Focus | AxAction::Show) {
                    self.place_focus(Area::AskText, measure)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn act_tabs(&mut self, item: u64, action: AxAction, measure: &dyn Measure) -> Result<()> {
        if item == 0 {
            if action == AxAction::Focus {
                self.place_focus(Area::Tabs, measure)?;
            }
            return Ok(());
        }
        let tab_id = Id(item - 1);
        if !self.tabs.has(tab_id) {
            return Ok(());
        }
        match action {
            AxAction::Press | AxAction::Focus => {
                self.tabs.select(tab_id)?;
                self.place_focus(Area::Tabs, measure)?;
            }
            AxAction::Show => {
                if let Some(size) = self.size.get() {
                    let rect = self.regions(&self.panes, size)?.get(Area::Tabs);
                    self.tabs.reveal(tab_id, rect)?;
                }
            }
            AxAction::Open(_) => {}
        }
        Ok(())
    }

    fn act_sidebar_tree(
        &mut self,
        item: u64,
        action: AxAction,
        measure: &dyn Measure,
    ) -> Result<()> {
        if item == 0 {
            if action == AxAction::Focus {
                self.place_focus(Area::Tree, measure)?;
            }
            return Ok(());
        }
        let row_id = Id(item - 1);
        match action {
            AxAction::Press => {
                if !self.tree.is_enabled(row_id) {
                    return Ok(());
                }
                self.place_focus(Area::Tree, measure)?;
                let _ = self.tree.show(row_id);
                if !self.open_note(row_id, measure)? && !self.open_agent(row_id, measure)? {
                    self.pick(row_id)?;
                    let _ = self.tree.toggle(row_id);
                }
            }
            AxAction::Focus => {
                if !self.tree.is_enabled(row_id) {
                    return Ok(());
                }
                self.place_focus(Area::Tree, measure)?;
                if self.tree.show(row_id).is_ok() {
                    self.pick(row_id)?;
                }
            }
            AxAction::Open(want) => {
                if self.tree.is_open(row_id) == Some(!want) {
                    self.tree.toggle(row_id)?;
                }
            }
            AxAction::Show => {
                if let Some(size) = self.size.get() {
                    let rect = self.regions(&self.panes, size)?.get(Area::Tree);
                    self.tree.reveal(row_id, rect)?;
                }
            }
        }
        Ok(())
    }

    fn act_records(&mut self, item: u64, action: AxAction, measure: &dyn Measure) -> Result<()> {
        if item == 0 {
            if action == AxAction::Focus {
                self.place_focus(Area::Records, measure)?;
            }
            return Ok(());
        }
        let row_id = Id(item - 1);
        if self.has_context() {
            match action {
                AxAction::Press if self.context.tree.is_enabled(row_id) => {
                    self.open_spot(row_id, measure)?;
                }
                AxAction::Focus if self.context.tree.is_enabled(row_id) => {
                    self.place_focus(Area::Records, measure)?;
                    let _ = self.context.tree.show(row_id);
                    if self.note().is_some() {
                        self.show_spot(row_id, measure)?;
                    }
                }
                AxAction::Open(want) if self.context.tree.is_open(row_id) == Some(!want) => {
                    self.context.tree.toggle(row_id)?;
                }
                AxAction::Show => {
                    if let Some(size) = self.size.get() {
                        let rect = self.regions(&self.panes, size)?.get(Area::Records);
                        self.context.tree.reveal(row_id, rect)?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        if self.open_flow().is_some() {
            match action {
                AxAction::Press => {
                    if let Some(view) = self.flow.as_mut()
                        && view.records.is_enabled(row_id)
                    {
                        let _ = view.records.show(row_id);
                        let _ = view.records.toggle(row_id);
                    }
                }
                AxAction::Focus => {
                    self.place_focus(Area::Records, measure)?;
                    if let Some(view) = self.flow.as_mut()
                        && view.records.is_enabled(row_id)
                    {
                        let _ = view.records.show(row_id);
                    }
                }
                AxAction::Open(want) => {
                    if let Some(view) = self.flow.as_mut()
                        && view.records.is_open(row_id) == Some(!want)
                    {
                        view.records.toggle(row_id)?;
                    }
                }
                AxAction::Show => {
                    if let Some(size) = self.size.get() {
                        let rect = self.regions(&self.panes, size)?.get(Area::Records);
                        if let Some(view) = self.flow.as_mut() {
                            view.records.reveal(row_id, rect)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn act_found(&mut self, item: u64, action: AxAction, measure: &dyn Measure) -> Result<()> {
        if item == 0 {
            if action == AxAction::Focus {
                self.place_focus(Area::Found, measure)?;
            }
            return Ok(());
        }
        let row_id = Id(item - 1);
        match action {
            AxAction::Press => {
                let enabled = self
                    .finder()
                    .is_some_and(|finder| finder.tree.is_enabled(row_id));
                if enabled {
                    self.open_found(row_id, measure)?;
                }
            }
            AxAction::Focus => {
                self.place_focus(Area::Found, measure)?;
                if let Some(finder) = self.finder_mut()
                    && finder.tree.is_enabled(row_id)
                {
                    let _ = finder.tree.show(row_id);
                }
            }
            AxAction::Open(want) => {
                if let Some(finder) = self.finder_mut()
                    && finder.tree.is_open(row_id) == Some(!want)
                {
                    finder.tree.toggle(row_id)?;
                }
            }
            AxAction::Show => {
                if let Some(size) = self.size.get() {
                    let rect = self.regions(&self.panes, size)?.get(Area::Found);
                    if let Some(finder) = self.finder_mut() {
                        finder.tree.reveal(row_id, rect)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn act_page(&mut self, item: u64, action: AxAction, measure: &dyn Measure) -> Result<()> {
        if self.note().is_some() {
            if item & PAGE_PICK_TAG != 0 {
                let index = (item & !PAGE_PICK_TAG) as usize;
                match action {
                    AxAction::Press => {
                        let pick = self.note().and_then(|note| note.pick_at(index));
                        self.follow(pick, measure)?;
                    }
                    AxAction::Show => {
                        if let Some(size) = self.size.get() {
                            let rect = self.regions(&self.panes, size)?.get(Area::Page);
                            if let Some(note) = self.note_mut() {
                                note.reveal_pick(index, rect)?;
                            }
                        }
                    }
                    AxAction::Focus => self.place_focus(Area::Page, measure)?,
                    AxAction::Open(_) => {}
                }
            } else if matches!(action, AxAction::Focus | AxAction::Press | AxAction::Show) {
                self.place_focus(Area::Page, measure)?;
            }
            return Ok(());
        }
        if self.open_flow().is_some() {
            if item == 0 {
                if action == AxAction::Focus {
                    self.place_focus(Area::Page, measure)?;
                }
                return Ok(());
            }
            let activate = action == AxAction::Press;
            if matches!(action, AxAction::Press | AxAction::Focus | AxAction::Show) {
                let activated = match self.flow.as_mut() {
                    Some(view) => {
                        let res = view.flow.ax_pick(item, activate)?;
                        view.follow()?;
                        res
                    }
                    None => None,
                };
                self.place_focus(Area::Page, measure)?;
                if let Some(kestrel_ui::Action::Activate(id)) = activated
                    && !self.open_agent(agents::owner(id), measure)?
                {
                    self.show_terminal(id);
                }
            }
            return Ok(());
        }
        if action == AxAction::Focus {
            self.place_focus(Area::Page, measure)?;
        }
        Ok(())
    }

    fn act_feed(&mut self, item: u64, action: AxAction, measure: &dyn Measure) -> Result<()> {
        if item == 0 {
            if action == AxAction::Focus {
                self.place_focus(Area::Feed, measure)?;
            }
            return Ok(());
        }
        match action {
            AxAction::Press => {
                if let Some(talk) = self.talk_mut() {
                    talk.feed.get_mut().ax_toggle(item, None);
                }
            }
            AxAction::Open(want) => {
                if let Some(talk) = self.talk_mut() {
                    talk.feed.get_mut().ax_toggle(item, Some(want));
                }
            }
            AxAction::Show => {
                if let Some(size) = self.size.get() {
                    let rect = self.regions(&self.panes, size)?.get(Area::Feed);
                    if let Some(talk) = self.talk_mut() {
                        talk.feed.get_mut().ax_reveal(item, rect)?;
                    }
                }
            }
            AxAction::Focus => self.place_focus(Area::Feed, measure)?,
        }
        Ok(())
    }
}

fn clean_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if is_hidden(ch) && !matches!(ch, '\n' | '\t') {
            let _ = write!(out, "<U+{:04X}>", u32::from(ch));
        } else {
            out.push(ch);
        }
    }
    out
}

fn clean_exposed(text: &str) -> String {
    clean_text(&exposed(text))
}

fn trim_label(text: &str) -> String {
    if text.len() <= MAX_LABEL_BYTES {
        return text.to_owned();
    }
    let end = text.floor_char_boundary(MAX_LABEL_BYTES);
    text.get(..end).unwrap_or_default().to_owned()
}

fn split_label(text: &str) -> Vec<String> {
    if text.len() <= MAX_LABEL_BYTES {
        return vec![text.to_owned()];
    }
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.floor_char_boundary(MAX_LABEL_BYTES.min(rest.len()));
        let end = if end == 0 {
            rest.chars().next().map_or(0, char::len_utf8)
        } else {
            end
        };
        if let Some(chunk) = rest.get(..end) {
            out.push(chunk.to_owned());
        }
        rest = rest.get(end..).unwrap_or_default();
    }
    out
}
