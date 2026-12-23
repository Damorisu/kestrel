use super::commands::{
    CLOSE_TAB, NEW_NOTE, READ_OR_EDIT, REDO, SAVE_NOTE, SWITCH_NOTE, UNDO, Usable,
};
use super::flow::Summary;
use super::{Palette, START_TAB, START_TITLE, Shell, regions::Area};
use crate::note::{Heading, Note, Notes, Pick, Saved, shorten};
use crate::state;
use kestrel_ui::{Event, Id, Measure, Rect, Role, Row, Size, Tree, Widget};
use kestrel_vault::Error;
use std::path::Path;
use std::time::Instant;

const TOO_BIG: &str = "볼트가 너무 크거나 깊습니다";

type Outcome<T> = Result<T, Failure>;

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

fn reason(error: &Error) -> &'static str {
    match error {
        Error::Limit("note bytes") => "4 MiB를 넘는 노트는 다룰 수 없습니다",
        Error::Limit("open notes") => "열린 노트가 너무 많습니다. 탭을 닫고 다시 여세요",
        Error::Limit(_) => TOO_BIG,
        Error::NotText => "UTF-8 글이 아니어서 열 수 없습니다",
        Error::Missing => "노트를 찾을 수 없습니다",
        Error::ReadOnly => "쓸 권한이 없어 저장하지 못했습니다",
        Error::Invalid(_) => "쓸 수 없는 이름입니다",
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

fn outline(headings: &[Heading]) -> Vec<Row> {
    let mut levels: Vec<usize> = Vec::new();
    let row = |(id, heading): (u64, &Heading)| {
        levels.retain(|level| *level < heading.level);
        levels.push(heading.level);
        Row {
            id: Id(id),
            depth: levels.len() - 1,
            title: heading.title.clone(),
            detail: String::new(),
            enabled: true,
        }
    };
    (0..).zip(headings).map(row).collect()
}

impl Shell {
    pub(super) fn note(&self) -> Option<&Note> {
        self.notes.as_ref()?.get(self.tabs.selected())
    }

    pub(super) fn note_mut(&mut self) -> Option<&mut Note> {
        self.notes.as_mut()?.get_mut(self.tabs.selected())
    }

    pub(super) fn writing(&self) -> Option<&Note> {
        let shown = self.focus == Area::Page && self.palette.is_none();
        self.note().filter(|note| shown && !note.reading)
    }

    pub(super) fn knows(&self, name: &str) -> bool {
        self.notes
            .as_ref()
            .is_some_and(|notes| notes.find(name).is_some())
    }

    pub(super) fn usable(&self) -> Usable {
        let writing = self.writing();
        Usable {
            text: self.palette.is_some() || writing.is_some(),
            undo: writing.is_some_and(|note| note.editor.can_undo()),
            redo: writing.is_some_and(|note| note.editor.can_redo()),
            flow: self.flow.is_some(),
            folder: !self.demo,
            vault: self.notes.is_some(),
            note: self.note().is_some(),
        }
    }

    pub(super) fn about(&self) -> Option<Summary> {
        let Some(note) = self.note() else {
            return self.open_flow().map(|view| view.summary.clone());
        };
        let state = if note.is_unsaved() {
            "저장 대기"
        } else {
            "저장됨"
        };
        let mode = if note.reading { "읽기" } else { "편집" };
        Some(Summary {
            title: shorten(&note.title),
            note: shorten(&note.path),
            relations: vec![
                format!("{mode} · {state}"),
                format!("글자 {}자", note.letters),
            ],
            list: format!("개요 {}개", note.outline.len()),
        })
    }

    pub(super) fn vault_rows(&self) -> Vec<Row> {
        let Some(notes) = &self.notes else {
            return vec![
                header(3, "볼트".to_owned()),
                header(4, "볼트 없음 (⌘O로 열기)".to_owned()),
            ];
        };
        let mut rows = vec![header(3, format!("볼트 · {}", notes.name()))];
        rows.extend(notes.rows());
        if rows.len() == 1 {
            rows.push(header(4, "노트 없음 (⌘N으로 만들기)".to_owned()));
        }
        rows
    }

    pub(super) fn list(&mut self) -> kestrel_ui::Result<()> {
        let mut rows = self.project_rows();
        rows.extend(self.vault_rows());
        self.tree.update(&rows, false)
    }

    pub(super) fn tell(&mut self, outcome: Outcome<()>) -> kestrel_ui::Result<()> {
        match outcome {
            Ok(()) => Ok(()),
            Err(Failure::Note(error)) => {
                self.warn(reason(&error));
                Ok(())
            }
            Err(Failure::Ui(error)) => Err(error),
        }
    }

    fn save_all(&mut self, ids: Vec<Id>) -> Outcome<()> {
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

    fn unsaved(&self) -> Vec<Id> {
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

    fn close_note(&mut self, id: Id, measure: &dyn Measure) -> Outcome<()> {
        self.save(id)?;
        if let Some(notes) = &mut self.notes {
            notes.close(id);
        }
        self.tabs.close(id)?;
        if self.tabs.selected().is_none() {
            self.tabs.put(START_TAB, START_TITLE)?;
            self.start = true;
        }
        self.focus = Area::Tabs;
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
            CLOSE_TAB => {
                if let Some(id) = self.note().map(|note| note.id) {
                    self.close_note(id, measure)?;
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
                if let Some(note) = self.note_mut() {
                    let step = if command == UNDO {
                        note.editor.undo()
                    } else {
                        note.editor.redo()
                    };
                    step?;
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
            Some(Pick::Address(address)) => {
                let notice = format!("바깥 주소: {}", shorten(&address));
                self.notice = Some((Role::Focus, notice));
                Ok(())
            }
            Some(Pick::Task(at)) => {
                let checked = self.note_mut().map_or(Ok(()), |note| note.check(at));
                self.tell(checked.map_err(Failure::Note))
            }
            Some(Pick::Note { note, place }) => {
                let found = self.notes.as_ref().and_then(|notes| notes.find(&note));
                match found {
                    Some(id) => self.open_note(id, measure).map(drop)?,
                    None if note.is_empty() => {}
                    None => {
                        self.warn(format!("없는 노트입니다: {}", shorten(&note)));
                        return Ok(());
                    }
                }
                let place = shorten(place.trim_start_matches('#').trim());
                self.pending = Some(place).filter(|place| !place.is_empty());
                Ok(())
            }
        }
    }

    pub(super) fn list_headings(&mut self, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        let shape = self.note().map(Note::shape);
        if shape != self.outlined {
            let known = self.outlined.map(|(id, _)| id);
            self.outlined = shape;
            let rows = self
                .note()
                .map_or_else(Vec::new, |note| outline(&note.outline));
            if known == shape.map(|(id, _)| id) {
                return self.outline.update(&rows, true);
            }
            let focused = Event::Focus(self.active && self.focus == Area::Records);
            self.outline = Tree::new(&rows)?;
            self.outline.event(&focused, Rect::ZERO, measure)?;
        }
        Ok(())
    }

    pub(super) fn settle(&mut self, size: Size, measure: &dyn Measure) -> kestrel_ui::Result<()> {
        self.list_headings(measure)?;
        let page = self.regions(&self.panes, size)?.get(Area::Page);
        self.page = page;
        if let Some(note) = self.note().filter(|note| note.reading) {
            note.lay(&|name| self.knows(name), page, measure)?;
        }
        if let Some(place) = self.pending.take() {
            let mut headings = self.note().into_iter().flat_map(|note| &note.outline);
            if let Some(at) = headings.position(|heading| heading.title == place) {
                self.go_heading(at, measure)?;
            }
        }
        Ok(())
    }

    pub(super) fn go_heading(
        &mut self,
        heading: usize,
        measure: &dyn Measure,
    ) -> kestrel_ui::Result<()> {
        let page = self.page;
        if let Some(note) = self.note_mut() {
            note.go(heading)?;
            if !note.reading {
                note.editor.reveal(page, measure)?;
            }
        }
        Ok(())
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
        self.tabs = super::first_tabs(false)?;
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
        let changed = self.notes.as_mut().map(Notes::scan).transpose();
        match changed {
            Ok(Some(true)) => self.list(),
            Ok(_) => Ok(()),
            Err(error) => self.tell(Err(error.into())),
        }
    }

    pub(super) fn on_tick(&mut self, now: Instant) -> kestrel_ui::Result<bool> {
        let due = self
            .notes
            .as_ref()
            .map_or_else(Vec::new, |notes| notes.due(now));
        let mut changed = !due.is_empty();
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
        Ok(changed)
    }
}
