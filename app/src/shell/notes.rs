use super::commands::{
    CLOSE_TAB, DISCARD, NEW_NOTE, READ_OR_EDIT, REDO, RELOCATE, RENAME, RESTORE, SAVE_NOTE,
    SWITCH_NOTE, TEMPLATE, TODAY, UNDO, Usable,
};
use super::{Palette, START_TAB, START_TITLE, Shell, regions::Area};
use super::{context::Goal, flow::Summary};
use crate::note::{Note, Notes, Pick, Saved, shorten};
use crate::state;
use kestrel_edit::Editor;
use kestrel_ui::{Id, Measure, Rect, Role, Row, Size};
use kestrel_vault::{Error, local};
use std::path::Path;
use std::time::{Duration, Instant};

const TOO_BIG: &str = "볼트가 너무 크거나 깊습니다";
const ATTACHMENTS: [&str; 22] = [
    "3gp", "avif", "base", "bmp", "canvas", "flac", "gif", "jpeg", "jpg", "m4a", "mkv", "mov",
    "mp3", "mp4", "ogg", "ogv", "pdf", "png", "svg", "wav", "webm", "webp",
];

pub(super) type Outcome<T> = Result<T, Failure>;

pub(super) enum Failure {
    Note(Error),
    Ui(kestrel_ui::Error),
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Note(error)
    }
}

impl From<kestrel_ui::Error> for Failure {
    fn from(error: kestrel_ui::Error) -> Self {
        Self::Ui(error)
    }
}

pub(super) fn reason(error: &Error) -> &'static str {
    match error {
        Error::Limit("note bytes") => "4 MiB를 넘는 노트는 다룰 수 없습니다",
        Error::Limit("open notes") => "열린 노트가 너무 많습니다. 탭을 닫고 다시 여세요",
        Error::Limit(_) => TOO_BIG,
        Error::NotText => "UTF-8 글이 아니어서 열 수 없습니다",
        Error::Missing => "노트를 찾을 수 없습니다",
        Error::ReadOnly => "쓸 권한이 없어 바꾸지 못했습니다",
        Error::Invalid("template") => "템플릿을 읽을 수 없습니다",
        Error::Invalid(_) => "쓸 수 없는 이름입니다",
        Error::Taken => "같은 이름의 파일이 이미 있습니다",
        Error::Stuck(_) => "링크를 고칠 수 없는 노트가 있어 그대로 두었습니다",
        Error::Torn(_) => "옮기다 멈췄습니다. 이 노트의 링크를 확인하세요",
        Error::Changed | Error::File(_) => "노트를 읽거나 쓰지 못했습니다",
    }
}

fn header(id: u64, title: String) -> Row {
    Row {
        id: Id(id),
        depth: 0,
        title,
        detail: String::new(),
        enabled: false,
    }
}

fn is_attachment(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_lowercase());
    kind.is_some_and(|kind| ATTACHMENTS.contains(&kind.as_str()))
}

impl Shell {
    pub(super) fn note(&self) -> Option<&Note> {
        self.notes.as_ref()?.get(self.tabs.selected())
    }

    pub(super) fn note_mut(&mut self) -> Option<&mut Note> {
        self.notes.as_mut()?.get_mut(self.tabs.selected())
    }

    pub(super) fn writing(&self) -> Option<&Note> {
        let shown = self.focus == Area::Page && self.palette.is_none() && !self.is_moving();
        self.note().filter(|note| shown && !note.reading)
    }

    pub(super) fn typing(&self) -> Option<&Editor> {
        let composer = self.composing().map(|talk| &talk.composer);
        composer.or_else(|| Some(&self.writing()?.editor))
    }

    pub(super) fn lay(
        &self,
        note: &Note,
        page: Rect,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        let notes = self.notes.as_ref();
        let known = |pick: &Pick| notes.is_some_and(|notes| notes.knows(&note.path, pick));
        note.lay(&known, page, measure)
    }

    pub(super) fn usable(&self) -> Usable {
        if self.is_moving() {
            return Usable::default();
        }
        let (typing, (agent, busy)) = (self.typing(), self.has_agent());
        Usable {
            text: self.palette.is_some() || typing.is_some() || self.asking().is_some(),
            undo: typing.is_some_and(Editor::can_undo),
            redo: typing.is_some_and(Editor::can_redo),
            flow: self.flow.is_some(),
            folder: !self.demo,
            vault: self.notes.is_some(),
            note: self.note().is_some(),
            attach: self.can_attach(),
            tab: self.note().is_some() || self.finder().is_some() || self.talk().is_some(),
            edit: self.note().is_some_and(|note| !note.reading),
            entry: self.chosen().is_some(),
            name: self.agent_to_name().is_some()
                || self.chosen().is_some()
                || self.chosen_project().is_some(),
            link: self.projects.is_linked(),
            project: self.projects.current().is_some(),
            space: self.can_open(),
            terminal: self.chosen_terminal().is_some(),
            versioned: self.projects.is_versioned(),
            extra: self.extra_space().is_some(),
            archived: !self.projects.archived().is_empty(),
            talk: self.talk().is_some(),
            agent,
            asks: self.setup_here().is_some_and(|setup| !setup.is_plain()),
            profiles: !self.projects.profiles().is_empty(),
            busy,
            shelved: !self.projects.shelved().is_empty(),
            fresh: self.is_fresh(),
            ask: self.card.is_some(),
            noted: self.session_note().is_some(),
            near: self.has_near(),
            confirm: self.confirming().is_some(),
            organize: self.can_organize(),
            shelf: self.can_move_shelf(),
            helpers: self.can_allow_helpers(),
            consult: self.can_consult(),
            counsel: self.counsel().is_some(),
            reopen: self.can_reopen(),
            ledger: self.is_ledger(),
        }
    }

    pub(super) fn about(&self) -> Option<Summary> {
        if let Some(talk) = self.talk() {
            return Some(self.about_agent(talk));
        }
        let Some(note) = self.note() else {
            return self.open_flow().map(|view| {
                let mut summary = view.summary.clone();
                summary.relations.extend(view.near.iter().cloned());
                summary
            });
        };
        let state = if note.is_unsaved() {
            "저장 대기"
        } else {
            "저장됨"
        };
        let mode = if note.reading { "읽기" } else { "편집" };
        let gathered = self
            .gathered()
            .map(|one| format!("정리 · {} · {}", one.form, one.standing.title()));
        let told = [
            format!("{mode} · {state}"),
            format!("글자 {}자", note.study.letters),
        ];
        Some(Summary {
            title: shorten(&note.title),
            note: shorten(&note.path),
            relations: told.into_iter().chain(gathered).collect(),
            list: String::new(),
        })
    }

    pub(super) fn vault_rows(&self) -> Vec<Row> {
        let Some(notes) = &self.notes else {
            return vec![
                header(5, String::new()),
                header(3, "볼트".to_owned()),
                header(4, "볼트 없음 (⌘O로 열기)".to_owned()),
            ];
        };
        let title = format!("볼트 · {}", notes.name());
        let mut rows = vec![header(5, String::new()), header(3, title)];
        rows.extend(notes.rows());
        if rows.len() == 2 {
            rows.push(header(4, "노트 없음 (⌘N으로 만들기)".to_owned()));
        }
        rows
    }

    pub(super) fn list(&mut self) -> kestrel_ui::Result<()> {
        let mut rows = self.project_rows();
        rows.extend(self.vault_rows());
        self.tree.update(&rows, |id| self.projects.holds(id))
    }

    pub(super) fn tell(&mut self, outcome: Outcome<()>) -> kestrel_ui::Result<()> {
        match outcome {
            Ok(()) => Ok(()),
            Err(Failure::Note(error)) => {
                let why = reason(&error);
                match error {
                    Error::Stuck(path) | Error::Torn(path) => {
                        self.warn(format!("{why}: {}", shorten(&path)));
                    }
                    _ => self.warn(why),
                }
                Ok(())
            }
            Err(Failure::Ui(error)) => Err(error),
        }
    }

    pub(super) fn save_all(&mut self, ids: Vec<Id>) -> Outcome<()> {
        let mut outcome = Ok(());
        for id in ids {
            let saved = self.save(id);
            outcome = outcome.and(saved);
        }
        outcome
    }

    fn save(&mut self, id: Id) -> Outcome<()> {
        let saved = self.notes.as_mut().map(|notes| notes.save(id));
        match saved.transpose()? {
            Some(Saved::Moved(why)) => self.moved(id, why),
            Some(Saved::Kept) | None => Ok(()),
        }
    }

    fn moved(&mut self, id: Id, why: &str) -> Outcome<()> {
        self.list()?;
        let note = self.notes.as_ref().and_then(|notes| notes.get(Some(id)));
        let Some((title, path)) = note.map(|note| (shorten(&note.title), shorten(&note.path)))
        else {
            return Ok(());
        };
        self.tabs.put(id, &title)?;
        if self.tabs.selected() == Some(id) {
            self.tree.show(id)?;
        }
        self.warn(format!("{why} 내 글을 따로 저장했습니다: {path}"));
        Ok(())
    }

    pub(super) fn unsaved(&self) -> Vec<Id> {
        self.notes.as_ref().map_or_else(Vec::new, Notes::unsaved)
    }

    pub(super) fn save_now(&mut self) -> kestrel_ui::Result<()> {
        let saved = self.save_all(self.unsaved());
        self.tell(saved)
    }

    pub(super) fn keep_unsaved(&self) {
        let Some((home, notes)) = self.home.as_ref().zip(self.notes.as_ref()) else {
            return;
        };
        for note in notes.unsaved() {
            if let Some(note) = notes.get(Some(note)) {
                state::keep_unsaved(home, &note.title, note.editor.text());
            }
        }
    }

    pub(super) fn open_note(&mut self, id: Id, measure: &dyn Measure) -> kestrel_ui::Result<bool> {
        let opened = self.notes.as_mut().map(|notes| notes.open(id)).transpose();
        let opened = opened.map(Option::unwrap_or_default);
        let opened = match opened {
            Ok(opened) => opened,
            Err(error) => {
                self.tell(Err(error.into()))?;
                return Ok(true);
            }
        };
        if !opened {
            return Ok(false);
        }
        self.signal(false, measure)?;
        let notes = self.notes.as_ref();
        let title = notes
            .and_then(|n| n.get(Some(id)))
            .map(|n| shorten(&n.title));
        self.tabs.put(id, &title.unwrap_or_default())?;
        if std::mem::take(&mut self.start) {
            self.tabs.close(START_TAB)?;
        }
        self.tabs.select(id)?;
        self.tree.show(id)?;
        self.focus = Area::Page;
        self.signal(self.active, measure)?;
        Ok(true)
    }

    pub(super) fn close_note(&mut self, id: Id, measure: &dyn Measure) -> Outcome<()> {
        self.save(id)?;
        if let Some(notes) = &mut self.notes {
            notes.close(id);
        }
        self.close_tab(id, measure)
    }

    pub(super) fn drop_tab(&mut self, id: Id) -> kestrel_ui::Result<()> {
        if !self.tabs.has(id) {
            return Ok(());
        }
        self.tabs.close(id)?;
        if self.tabs.selected().is_none() {
            self.tabs.put(START_TAB, START_TITLE)?;
            self.start = true;
        }
        Ok(())
    }

    fn close_tab(&mut self, id: Id, measure: &dyn Measure) -> Outcome<()> {
        self.drop_tab(id)?;
        if self.focus != Area::Tree {
            self.focus = Area::Tabs;
        }
        self.signal(self.active, measure)?;
        Ok(())
    }

    pub(super) fn note_command(
        &mut self,
        command: u16,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        let outcome = self.try_note_command(command, measure);
        self.tell(outcome)
    }

    fn try_note_command(&mut self, command: u16, measure: &dyn Measure) -> Outcome<()> {
        match command {
            NEW_NOTE => {
                let beside = self.tree.selected();
                let made = self.notes.as_mut().map(|n| n.create(beside)).transpose()?;
                self.list()?;
                if let Some(id) = made.flatten() {
                    self.open_note(id, measure)?;
                }
            }
            SWITCH_NOTE => {
                let rows = self.notes.as_ref().map_or_else(Vec::new, Notes::note_rows);
                self.set_palette(Some(Palette::new(rows, "노트 찾기")?), measure)?;
            }
            SAVE_NOTE => self.save_all(self.tabs.selected().into_iter().collect())?,
            RENAME => self.ask_name(measure)?,
            RELOCATE => self.ask_folder(measure)?,
            DISCARD => self.discard(measure)?,
            RESTORE => self.ask_discarded(measure)?,
            TODAY => self.open_today(measure)?,
            TEMPLATE => self.ask_template(measure)?,
            CLOSE_TAB => {
                if let Some(tab) = self.close_finder() {
                    self.close_tab(tab, measure)?;
                } else if let Some(id) = self.note().map(|note| note.id) {
                    self.close_note(id, measure)?;
                } else if let Some(id) = self.leave_talk() {
                    self.close_tab(id, measure)?;
                }
            }
            READ_OR_EDIT => {
                self.signal(false, measure)?;
                if let Some(note) = self.note_mut() {
                    note.read_or_edit()?;
                    self.focus = Area::Page;
                }
                self.signal(self.active, measure)?;
            }
            UNDO | REDO => {
                let page = self.page;
                let step = |editor: &mut Editor| {
                    if command == UNDO {
                        editor.undo()
                    } else {
                        editor.redo()
                    }
                };
                if let Some(talk) = self.talk_mut() {
                    step(&mut talk.composer)?;
                } else if let Some(note) = self.note_mut() {
                    step(&mut note.editor)?;
                    note.editor.reveal(page, measure)?;
                    note.touch();
                }
            }
            _ => {}
        }
        Ok(())
    }

    pub(super) fn follow(
        &mut self,
        pick: Option<Pick>,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        match pick {
            None => Ok(()),
            Some(Pick::Toggle(n)) => {
                if let Some(note) = self.note_mut() {
                    note.toggle(n);
                }
                Ok(())
            }
            Some(Pick::Export(n, format)) => {
                if self.export.is_none() {
                    self.export = self.note().and_then(|note| note.figure(n, format));
                }
                Ok(())
            }
            Some(Pick::Tag(tag)) => self.show_tagged(&tag, measure),
            Some(Pick::Task(at)) => {
                let checked = self.note_mut().map_or(Ok(()), |note| note.check(at));
                self.tell(checked.map_err(Failure::Note))
            }
            Some(Pick::Address(address)) => {
                let from = self.note().map_or("", |note| &note.path);
                let Some((path, place)) = local(from, &address) else {
                    if self.reveal_linked(&address, false) {
                        return Ok(());
                    }
                    let notice = format!("바깥 주소: {}", shorten(&address));
                    self.notice = Some((Role::Focus, notice));
                    return Ok(());
                };
                let here = self.tabs.selected().filter(|_| path == from);
                let placed = || self.notes.as_ref()?.placed(&path);
                match here.or_else(placed) {
                    Some(id) => self.visit(id, Some(Goal::Place(place)), measure),
                    None => {
                        self.warn(format!("없는 노트입니다: {}", shorten(&path)));
                        Ok(())
                    }
                }
            }
            Some(Pick::Note { note, place }) => {
                let here = self.tabs.selected().filter(|_| note.is_empty());
                let mut found = here.or_else(|| self.find(&note));
                if found.is_none() {
                    self.rescan()?;
                    found = self.find(&note);
                }
                match found {
                    Some(id) => self.visit(id, Some(Goal::Place(place)), measure),
                    None if self.reveal_linked(&note, true) => Ok(()),
                    None if is_attachment(&note) => {
                        self.warn(format!("없는 파일입니다: {}", shorten(&note)));
                        Ok(())
                    }
                    None => {
                        let made = self.make_linked(&note, measure);
                        self.tell(made)
                    }
                }
            }
        }
    }

    fn find(&self, name: &str) -> Option<Id> {
        self.notes.as_ref()?.find(name)
    }

    fn make_linked(&mut self, name: &str, measure: &dyn Measure) -> Outcome<()> {
        let from = self.note().map_or_else(String::new, |n| n.path.clone());
        let made = self.notes.as_mut().map(|n| n.create_named(&from, name));
        self.list()?;
        let id = match made.transpose() {
            Err(Error::Missing) => {
                self.warn(format!("없는 폴더입니다: {}", shorten(name)));
                return Ok(());
            }
            made => made?.flatten(),
        };
        if let Some(id) = id {
            self.open_note(id, measure)?;
            let path = self.note().map(|note| shorten(&note.path));
            let notice = format!("새 노트를 만들었습니다: {}", path.unwrap_or_default());
            self.notice = Some((Role::Focus, notice));
        }
        Ok(())
    }

    pub(super) fn visit(
        &mut self,
        id: Id,
        goal: Option<Goal>,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        self.open_note(id, measure)?;
        self.pending = goal.filter(|_| self.tabs.selected() == Some(id));
        Ok(())
    }

    pub(super) fn settle(&mut self, size: Size, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        self.list_context(measure)?;
        let page = self.regions(&self.panes, size)?.get(Area::Page);
        self.page = page;
        if let Some(note) = self.note().filter(|note| note.reading) {
            self.lay(note, page, measure)?;
        }
        match self.pending.take() {
            Some(Goal::At(at)) => self.go(at, measure),
            Some(Goal::Place(place)) if !place.is_empty() => {
                match self.note_mut().and_then(|note| note.place(&place)) {
                    Some(at) => self.go(at, measure),
                    None => {
                        self.warn(format!("없는 제목입니다: {}", shorten(&place)));
                        Ok(())
                    }
                }
            }
            _ => Ok(()),
        }
    }

    fn go(&mut self, at: usize, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        let page = self.page;
        if let Some(note) = self.note_mut() {
            note.show(at)?;
            if !note.reading {
                note.editor.reveal(page, measure)?;
            }
        }
        Ok(())
    }

    pub(super) fn go_heading(
        &mut self,
        heading: usize,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        let at = self.note_mut().map(|note| note.heading(heading));
        match at.transpose()?.flatten() {
            Some(at) => self.go(at, measure),
            None => Ok(()),
        }
    }

    pub(super) fn open_vault(&mut self, path: &Path) -> kestrel_ui::Result<()> {
        let opened = self.try_open_vault(path);
        self.tell(opened)
    }

    fn try_open_vault(&mut self, path: &Path) -> Outcome<()> {
        self.save_all(self.unsaved())?;
        let name = shorten(&path.to_string_lossy());
        let notes = match Notes::folder(path) {
            Ok(notes) => notes,
            Err(error) => {
                let why = match error {
                    Error::Limit(_) => reason(&error),
                    _ => "볼트 폴더를 열 수 없습니다",
                };
                self.warn(format!("{why}: {name}"));
                return Ok(());
            }
        };
        let before = self.notes.replace(notes);
        self.copying = None;
        if let Err(error) = self.list() {
            self.notes = before;
            self.list()?;
            let kestrel_ui::Error::Limit(_) = error else {
                return Err(error.into());
            };
            self.warn(format!("{TOO_BIG}: {name}"));
            return Ok(());
        }
        self.notice = None;
        let old = std::mem::replace(&mut self.tabs, super::first_tabs(false)?);
        self.keep_talks(&old)?;
        self.flow = None;
        self.show_project()?;
        self.finders.clear();
        self.start = true;
        if let Some(home) = &self.home
            && state::remember_vault(home, path).is_none()
        {
            self.warn("다음에 다시 열 수 있게 기억하지 못했습니다");
        }
        self.vault = Some(path.to_owned());
        self.recall_layout();
        Ok(())
    }

    pub(super) fn recall_layout(&mut self) {
        self.frame = None;
        let Some((home, vault)) = self.home.as_ref().zip(self.vault.as_ref()) else {
            return;
        };
        let layout = state::layout(home, vault);
        if let Some((frame, widths)) = layout.as_deref().and_then(|text| text.split_once('\n')) {
            self.frame = Some(frame.to_owned());
            self.panes.restore(widths);
        }
    }

    pub(super) fn remember_layout(&self) {
        if let Some((home, vault)) = self.home.as_ref().zip(self.vault.as_ref()) {
            let frame = self.frame.as_deref().unwrap_or_default();
            let layout = format!("{frame}\n{}\n", self.panes.widths());
            state::remember_layout(home, vault, &layout);
        }
    }

    pub(super) fn rescan(&mut self) -> kestrel_ui::Result<()> {
        let listed = self.notes.as_mut().map_or(Ok(false), Notes::scan);
        self.relist(listed)
    }

    fn relist(&mut self, listed: Result<bool, Error>) -> kestrel_ui::Result<()> {
        match listed {
            Ok(true) => self.list(),
            Ok(false) => Ok(()),
            Err(error) => self.tell(Err(error.into())),
        }
    }

    fn version(&self) -> Option<u64> {
        self.notes.as_ref().map(|notes| notes.version)
    }

    pub(super) fn on_tick(&mut self, now: Instant) -> kestrel_ui::Result<bool> {
        if self.is_moving() {
            return self.finish_move(Duration::ZERO);
        }
        let (version, active) = (self.version(), self.active);
        let due = self
            .notes
            .as_ref()
            .map_or_else(Vec::new, |notes| notes.due(now));
        let copied = self.finish_copy(Duration::ZERO)?;
        let mut changed = self.hear(now)? || copied || !due.is_empty();
        let saved = self.save_all(due);
        self.tell(saved)?;
        if let Some((notes, id)) = self.notes.as_mut().zip(self.tabs.selected()) {
            match notes.look(id) {
                Ok(reloaded) => changed |= reloaded,
                Err(Error::Missing) => {}
                Err(error) => {
                    let notice = self.notice.take();
                    self.tell(Err(error.into()))?;
                    changed |= self.notice != notice;
                }
            }
        }
        let notes = self.notes.as_mut();
        let listed = notes.map_or(Ok(false), |notes| notes.watch(now, active));
        self.relist(listed)?;
        self.keep_found(now)?;
        changed |= self.list_found()?;
        Ok(changed || self.version() != version)
    }
}
