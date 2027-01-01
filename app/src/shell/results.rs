use super::agents::shared;
use super::flow::{Kind, Part, Record};
use super::places::{FIRST, NEW, Purpose, row};
use super::{Palette, Shell, asks::UNSURE, terminals::clock};
use crate::note::{Form, shorten};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Agent, Call, Organized};
use kestrel_ui::{Id, Measure, Result, Role, Row};
use kestrel_vault::{split, stem};

const MAX_SHOWN: usize = 12;

pub(super) struct Made {
    at: u64,
    part: Part,
    record: Record,
}

fn made(at: u64, from: Id, kind: Kind, text: String, part: Part) -> Made {
    let record = Record {
        at: clock(at),
        from: from.0,
        to: part.id,
        kind,
        text,
        tone: Role::Muted,
        count: 1,
    };
    Made { at, part, record }
}

pub(super) fn results(
    crew: &[&Agent],
    organized: &[Organized],
    column: usize,
    id: impl Fn(Key) -> Option<Id>,
) -> Vec<Made> {
    let notes = organized.iter().filter_map(|one| {
        let agent = crew.iter().find(|agent| agent.id == one.agent)?;
        let state = if one.kept.is_some() {
            "확정함"
        } else {
            "초안"
        };
        let part = Part {
            id: id(one.id)?.0,
            column,
            title: shorten(stem(split(&one.path).1)),
            kind: "결과 · 노트".to_owned(),
            state: state.to_owned(),
            tone: Role::Muted,
        };
        let form = Form::named(&one.form).map_or("정리", Form::title);
        let text = form.to_owned();
        Some(made(one.created, id(agent.id)?, Kind::Save, text, part))
    });
    let pulls = crew.iter().flat_map(|agent| {
        let from = id(agent.id);
        let pulls = agent.pulls.iter().enumerate();
        pulls.filter_map(move |(at, pull)| {
            let from = from?;
            let part = Part {
                id: shared(from, at).0,
                column,
                title: format!("PR #{}", pull.number),
                kind: "결과 · PR".to_owned(),
                state: "제출함".to_owned(),
                tone: Role::Muted,
            };
            let text = shorten(&pull.repository);
            Some(made(pull.at, from, Kind::Submit, text, part))
        })
    });
    let mut all: Vec<_> = notes.chain(pulls).collect();
    all.sort_by_key(|made| made.at);
    let old = all.len().saturating_sub(MAX_SHOWN);
    all.split_off(old)
}

impl Made {
    pub(super) fn apart(self) -> (Part, (u64, Record)) {
        (self.part, (self.at, self.record))
    }
}

impl Shell {
    pub(super) fn open_result(&mut self, id: Id, measure: &dyn Measure) -> Result<bool> {
        let key = self.projects.key(id);
        let all = self.projects.organized().unwrap_or_default();
        let Some(one) = all.iter().find(|one| Some(one.id) == key) else {
            return Ok(false);
        };
        let (path, name) = (one.path.clone(), shorten(&one.path));
        let placed = |shell: &Self| shell.notes.as_ref()?.placed(&path);
        let mut found = placed(self);
        if found.is_none() {
            self.rescan()?;
            found = placed(self);
        }
        match found {
            Some(note) => self.visit(note, None, measure)?,
            None => self.warn(format!("옮기거나 지운 노트입니다: {name}")),
        }
        Ok(true)
    }

    pub(super) fn can_move_shelf(&self) -> bool {
        self.projects.is_linked() && self.projects.shelf().is_some()
    }

    pub(super) fn ask_shelf(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some((now, notes)) = self.projects.shelf().zip(self.notes.as_ref()) else {
            return Ok(());
        };
        let folders = notes.folders().filter(|folder| *folder != now);
        let folders: Vec<_> = folders.map(str::to_owned).collect();
        let mut rows = vec![Row {
            detail: "지금".to_owned(),
            ..row(Id(1), shorten(now), false)
        }];
        let listed = folders.iter().zip(FIRST..);
        rows.extend(listed.map(|(folder, id)| row(Id(id), shorten(folder), true)));
        let palette = Palette::new(rows, "정리 노트를 모을 폴더 찾기")?;
        self.ask(Purpose::Shelf(folders), palette, measure)
    }

    pub(super) fn new_shelf(&self, written: &str) -> Option<Row> {
        let known = self.notes.as_ref()?.folder_at(written).is_some();
        if known || self.projects.shelf() == Some(written) {
            return None;
        }
        let (title, usable) = match written {
            "" => ("새 폴더에 모으려면 이름을 적으세요".to_owned(), false),
            _ => super::places::can_make(written).map_or_else(
                |why| (why.to_owned(), false),
                |()| (format!("‘{}’ 폴더에 모으기", shorten(written)), true),
            ),
        };
        Some(row(NEW, title, usable))
    }

    pub(super) fn move_shelf(&mut self, folder: String) {
        let vault = self.vault.as_ref().and_then(|vault| vault.to_str());
        match vault.map(str::to_owned) {
            Some(vault) if self.is_pressed() => self.projects.ask(Call::Shelf { vault, folder }),
            _ => self.warn(UNSURE),
        }
    }
}
