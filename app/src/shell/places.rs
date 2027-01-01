use super::choice::{Choice, cap_at, manner_at};
use super::ledger::Docket;
use super::notes::{Outcome, reason};
use super::organize::Plan;
use super::profiles::Draft;
use super::recipes::Question;
use super::schedules::Prompt;
use super::{Palette, Shell, helpers, regions::Area, spaces, terminals};
use crate::note::{Notes, is_entry, shorten};
use kestrel_base::id::Id as Key;
use kestrel_proto::{
    Bond, Call, Manner, Scripts, Session, Setup, Source, clean_name, clean_repository,
};
use kestrel_ui::{Edit, EditState, Field, Id, Measure, Result, Role, Row};
use kestrel_vault::{Entry, Error, Kind, Moved, clean_title, join, split};
use std::time::Duration;

const QUICK: Duration = Duration::from_millis(150);
const TOP: Id = Id(1);
pub(super) const NEW: Id = Id(2);
pub(super) const FIRST: u64 = 3;

#[derive(Default)]
pub(super) enum Purpose {
    #[default]
    Open,
    Name(Id),
    Folder(Id),
    Restore(Vec<Entry>),
    Template,
    Command(Vec<String>),
    Branch(Key, Option<Vec<String>>),
    Clone(String),
    Archived,
    Shelved,
    Title(Key),
    Doomed,
    Erase(Key),
    Choice(Vec<Choice>),
    Manner(Option<Key>),
    Helpers(Option<Key>),
    Consult(Key, Bond, Vec<Option<Setup>>),
    Question(Question),
    Reopen(Key),
    Items(Vec<Docket>),
    Scripts(Key, Option<Box<Scripts>>),
    Judge(Box<Docket>),
    Adopt(Key, Vec<Session>),
    Scope(Option<Key>, Vec<Option<kestrel_proto::Notes>>),
    Cap(Option<Key>),
    Schedule(Prompt),
    Draft(Draft),
    Forget(Vec<String>),
    Cite,
    Part(Id, Vec<String>),
    Journal(Vec<Option<String>>),
    Confirm(Call),
    Source(Vec<Plan>),
    Forms(Plan),
    Shelf(Vec<String>),
}

pub(super) enum Place {
    Named(Id, String),
    Within(Id, Id, String),
    Back(Entry),
    Filled(Id),
    Run(String),
    Space(Key, Source),
    Clone(String, String),
    Archived(Id),
    Shelved(Id),
    Titled(Key, String),
    Doomed(Id),
    Erased(Key),
    Chosen(Setup, bool),
    Adapted(Option<Key>, Manner),
    Helpers(Option<Key>, bool),
    Consult(Key, Bond, Setup),
    Question(Question, String),
    Reopen(Key),
    Item(usize),
    Script(Box<Scripts>, Id),
    Judged(Box<Docket>, Id, String),
    Adopt(Key, String),
    Scoped(Option<Key>, Option<kestrel_proto::Notes>),
    Capped(Option<Key>, Option<u64>),
    Scheduled(Prompt, Id, String),
    Drafted(Draft, String),
    Forgotten(String),
    Cited(Id),
    Part(Id, String),
    Journal(Option<String>),
    Confirm(Call),
    Source(Plan),
    Form(Plan, Id),
    Shelf(String),
}

pub(super) fn row(id: Id, title: impl Into<String>, enabled: bool) -> Row {
    Row {
        id,
        depth: 0,
        title: title.into(),
        detail: String::new(),
        enabled,
    }
}

pub(super) fn can_make(folder: &str) -> std::result::Result<(), &'static str> {
    let mut parts = folder.split('/');
    let named = parts.try_for_each(|part| clean_title(part).map(drop));
    named.map_err(|error| reason(&error))
}

impl Palette {
    fn written(&self) -> String {
        self.field.state().text().trim().to_owned()
    }

    pub(super) fn place(&mut self, chosen: Id) -> Option<Place> {
        let written = self.written();
        match std::mem::take(&mut self.purpose) {
            Purpose::Open => None,
            Purpose::Name(id) => Some(Place::Named(id, written)),
            Purpose::Folder(id) => Some(Place::Within(id, chosen, written)),
            Purpose::Restore(entries) => {
                let entry = entries.into_iter().zip(1..);
                let mut entry = entry.filter(|(_, id)| Id(*id) == chosen);
                entry.next().map(|(entry, _)| Place::Back(entry))
            }
            Purpose::Template => Some(Place::Filled(chosen)),
            Purpose::Command(_) if chosen == NEW => Some(Place::Run(written)),
            Purpose::Command(recent) => {
                let mut recent = recent.into_iter().zip(FIRST..);
                let recent = recent.find(|(_, id)| Id(*id) == chosen);
                recent.map(|(command, _)| Place::Run(command))
            }
            Purpose::Branch(project, names) => {
                let mut names = names.into_iter().flatten().zip(FIRST..);
                let name = names.find(|(_, id)| Id(*id) == chosen);
                let source = match name {
                    Some((name, _)) => Some(Source::Branch(name)),
                    None => spaces::source(&written),
                };
                source.map(|source| Place::Space(project, source))
            }
            Purpose::Clone(folder) => {
                let repository = clean_repository(&written);
                repository.map(|repository| Place::Clone(repository, folder))
            }
            Purpose::Archived => Some(Place::Archived(chosen)),
            Purpose::Shelved => Some(Place::Shelved(chosen)),
            Purpose::Title(id) => Some(Place::Titled(id, written)),
            Purpose::Doomed => Some(Place::Doomed(chosen)),
            Purpose::Erase(id) => (chosen == NEW).then_some(Place::Erased(id)),
            Purpose::Choice(choices) => {
                let mut choices = choices.into_iter().zip(FIRST..);
                let choice = choices.find(|(_, id)| Id(*id) == chosen)?.0;
                let profile = matches!(choice.source, super::choice::Source::Profile(_));
                choice.setup.map(|setup| Place::Chosen(setup, profile))
            }
            Purpose::Scope(agent, choices) => choices
                .into_iter()
                .zip(FIRST..)
                .find(|(_, id)| Id(*id) == chosen)
                .map(|(notes, _)| Place::Scoped(agent, notes)),
            Purpose::Manner(agent) => manner_at(chosen).map(|manner| Place::Adapted(agent, manner)),
            Purpose::Cap(agent) => cap_at(chosen).map(|cap| Place::Capped(agent, cap)),
            Purpose::Schedule(prompt) => Some(Place::Scheduled(prompt, chosen, written)),
            Purpose::Draft(draft) => Some(Place::Drafted(draft, written)),
            Purpose::Forget(names) => {
                let mut names = names.into_iter().zip(FIRST..);
                let name = names.find(|(_, id)| Id(*id) == chosen);
                name.map(|(name, _)| Place::Forgotten(name))
            }
            Purpose::Shelf(_) if chosen == NEW => Some(Place::Shelf(written)),
            Purpose::Shelf(folders) => {
                let mut folders = folders.into_iter().zip(FIRST..);
                let folder = folders.find(|(_, id)| Id(*id) == chosen);
                folder.map(|(folder, _)| Place::Shelf(folder))
            }
            Purpose::Cite => Some(Place::Cited(chosen)),
            Purpose::Part(note, places) => {
                let mut places = places.into_iter().zip(FIRST..);
                let place = places.find(|(_, id)| Id(*id) == chosen);
                place.map(|(place, _)| Place::Part(note, place))
            }
            Purpose::Journal(vaults) => {
                let mut vaults = vaults.into_iter().zip(FIRST..);
                let vault = vaults.find(|(_, id)| Id(*id) == chosen);
                vault.map(|(vault, _)| Place::Journal(vault))
            }
            Purpose::Confirm(call) => (chosen == NEW).then_some(Place::Confirm(call)),
            Purpose::Consult(of, bond, setups) => setups
                .into_iter()
                .zip(FIRST..)
                .find(|(_, id)| Id(*id) == chosen)?
                .0
                .map(|setup| Place::Consult(of, bond, setup)),
            Purpose::Question(question) => Some(Place::Question(question, written)),
            Purpose::Reopen(id) => (chosen == NEW).then_some(Place::Reopen(id)),
            Purpose::Items(all) => {
                let mut all = all.iter().zip(FIRST..);
                let item = all.find(|(_, id)| Id(*id) == chosen);
                item.map(|(one, _)| Place::Item(one.start()))
            }
            Purpose::Scripts(_, scripts) => scripts.map(|one| Place::Script(one, chosen)),
            Purpose::Judge(docket) => Some(Place::Judged(docket, chosen, written)),
            Purpose::Adopt(space, sessions) => {
                let mut sessions = sessions.into_iter().zip(FIRST..);
                let session = sessions.find(|(_, id)| Id(*id) == chosen);
                session.map(|(session, _)| Place::Adopt(space, session.id))
            }
            Purpose::Helpers(agent) => {
                let allowed = helpers::is_allowing(chosen);
                allowed.map(|allowed| Place::Helpers(agent, allowed))
            }
            Purpose::Source(plans) => {
                let mut plans = plans.into_iter().zip(FIRST..);
                let plan = plans.find(|(_, id)| Id(*id) == chosen);
                plan.map(|(plan, _)| Place::Source(plan))
            }
            Purpose::Forms(plan) => Some(Place::Form(plan, chosen)),
        }
    }
}

impl Shell {
    pub(super) fn is_moving(&self) -> bool {
        self.notes.as_ref().is_some_and(Notes::is_moving)
    }

    pub(super) fn chosen_project(&self) -> Option<Id> {
        let row = self.tree.selected().filter(|_| self.focus == Area::Tree);
        row.filter(|id| self.projects.at(*id).is_some())
    }

    pub(super) fn chosen(&self) -> Option<Id> {
        if self.chosen_project().is_some() {
            return None;
        }
        let row = self.tree.selected().filter(|_| self.focus == Area::Tree);
        let row = row.filter(|id| is_entry(*id));
        row.or_else(|| self.note().map(|note| note.id))
    }

    fn name_of(&self, id: Id) -> Option<&str> {
        let project = self.projects.at(id).map(|project| &*project.name);
        project.or_else(|| self.entry(id).map(|entry| &*entry.title))
    }

    fn entry(&self, id: Id) -> Option<&Entry> {
        self.notes.as_ref()?.entry(id)
    }

    pub(super) fn ask(
        &mut self,
        purpose: Purpose,
        mut palette: Palette,
        m: &dyn Measure,
    ) -> Result<()> {
        palette.purpose = purpose;
        self.set_palette(Some(palette), m)?;
        self.search_palette()
    }

    pub(super) fn search_palette(&mut self) -> Result<()> {
        let Some(palette) = &self.palette else {
            return Ok(());
        };
        let mut rows = palette.found();
        match palette.purpose {
            Purpose::Name(id) => rows = vec![self.naming(id, &palette.written())],
            Purpose::Title(id) => rows = vec![self.describing(id, &palette.written())],
            Purpose::Folder(_) => rows.extend(self.new_folder(&palette.written())),
            Purpose::Shelf(_) => rows.extend(self.new_shelf(&palette.written())),
            Purpose::Command(ref recent) => {
                let typed = terminals::typed(&palette.written(), !recent.is_empty());
                rows.splice(0..0, typed);
            }
            Purpose::Branch(_, ref known) => {
                let base = self.projects.base().unwrap_or_default();
                let typed = spaces::typed_branch(&palette.written(), known.as_deref(), base);
                rows.splice(0..0, typed);
            }
            Purpose::Clone(ref folder) => {
                rows = vec![spaces::typed_repository(&palette.written(), folder)];
            }
            Purpose::Schedule(ref prompt) => prompt.search(&palette.written(), &mut rows),
            Purpose::Judge(ref docket) => rows = docket.rows(&palette.written()),
            Purpose::Question(ref question) => rows = vec![question.row(&palette.written())],
            Purpose::Draft(ref draft) => rows = vec![self.drafted(draft, &palette.written())],
            Purpose::Open
            | Purpose::Restore(_)
            | Purpose::Template
            | Purpose::Archived
            | Purpose::Shelved
            | Purpose::Doomed
            | Purpose::Erase(_)
            | Purpose::Manner(_)
            | Purpose::Scope(..)
            | Purpose::Cap(_)
            | Purpose::Cite
            | Purpose::Part(..)
            | Purpose::Journal(_)
            | Purpose::Confirm(_)
            | Purpose::Source(_)
            | Purpose::Helpers(_)
            | Purpose::Consult(..)
            | Purpose::Reopen(_)
            | Purpose::Items(_)
            | Purpose::Forms(_)
            | Purpose::Forget(_) => {}
            Purpose::Choice(_) | Purpose::Adopt(..) | Purpose::Scripts(..) => {
                let unusable = palette.all.iter().filter(|row| !row.enabled);
                rows.extend(unusable.cloned());
            }
        }
        self.palette.as_mut().map_or(Ok(()), |p| p.list(rows))
    }

    fn naming(&self, id: Id, title: &str) -> Row {
        let usable = match (self.projects.at(id), &self.notes) {
            (Some(_), _) => clean_name(title).map(drop).ok_or(Error::Invalid("name")),
            (None, Some(notes)) => notes.can_name(id, title),
            (None, None) => Ok(()),
        };
        let refused = match usable {
            _ if title.is_empty() => "새 이름을 적으세요",
            _ if self.name_of(id) == Some(title) => "지금 이름과 같습니다",
            Err(error) => reason(&error),
            _ => return row(NEW, format!("‘{}’ 이름으로 바꾸기", shorten(title)), true),
        };
        row(NEW, refused, false)
    }

    fn new_folder(&self, path: &str) -> Option<Row> {
        if path.is_empty() {
            return Some(row(NEW, "새 폴더로 옮기려면 이름을 적으세요", false));
        }
        if self.notes.as_ref()?.folder_at(path).is_some() {
            return None;
        }
        let usable = can_make(path);
        let title = match usable {
            Ok(()) => &format!("‘{}’ 폴더를 만들어 옮기기", shorten(path)),
            Err(why) => why,
        };
        Some(row(NEW, title, usable.is_ok()))
    }

    pub(super) fn ask_name(&mut self, measure: &dyn Measure) -> Outcome<()> {
        if let Some(agent) = self.agent_to_name().map(|agent| agent.id) {
            return Ok(self.ask_title(agent, measure)?);
        }
        let Some(id) = self.chosen_project().or_else(|| self.chosen()) else {
            return Ok(());
        };
        let title = self.name_of(id).unwrap_or_default();
        let mut state = EditState::new(title).unwrap_or_default();
        state.apply(Edit::SelectAll)?;
        let mut palette = Palette::new(Vec::new(), "")?;
        palette.field = Field::new(Area::Field.id(), state).with_hint("새 이름")?;
        Ok(self.ask(Purpose::Name(id), palette, measure)?)
    }

    pub(super) fn ask_folder(&mut self, measure: &dyn Measure) -> Outcome<()> {
        let Some((id, notes)) = self.chosen().zip(self.notes.as_ref()) else {
            return Ok(());
        };
        let entry = notes.entry(id);
        let inside = entry.is_some_and(|entry| entry.path.contains('/'));
        let mut rows = vec![row(TOP, "볼트 맨 위", inside)];
        rows.extend(notes.folders_for(id));
        let title = entry.map_or("", |entry| &entry.title);
        let hint = format!("{} · 옮길 폴더 찾기", shorten(title));
        let palette = Palette::new(rows, &hint)?;
        Ok(self.ask(Purpose::Folder(id), palette, measure)?)
    }

    pub(super) fn ask_discarded(&mut self, measure: &dyn Measure) -> Outcome<()> {
        let entries = self.notes.as_ref().map(Notes::discarded).transpose()?;
        let entries = entries.unwrap_or_default();
        if entries.is_empty() {
            self.notice = Some((Role::Focus, "휴지통이 비었습니다".to_owned()));
            return Ok(());
        }
        let listed = |(entry, id): (&Entry, u64)| {
            let folder = split(&entry.path).0;
            let detail = match entry.kind {
                Kind::Note => shorten(folder),
                Kind::Folder if folder.is_empty() => "폴더".to_owned(),
                Kind::Folder => format!("{} · 폴더", shorten(folder)),
            };
            Row {
                detail,
                ..row(Id(id), shorten(&entry.title), true)
            }
        };
        let rows = entries.iter().zip(1..).map(listed).collect();
        let palette = Palette::new(rows, "되살릴 노트 찾기")?;
        Ok(self.ask(Purpose::Restore(entries), palette, measure)?)
    }

    pub(super) fn put(&mut self, place: Place, measure: &dyn Measure) -> Result<()> {
        let outcome = match place {
            Place::Named(id, title) if self.projects.at(id).is_some() => {
                self.projects.rename(id, title);
                Ok(())
            }
            Place::Named(id, title) => self.relocate(id, |path| join(split(path).0, &title)),
            Place::Within(id, chosen, written) => {
                let folder = match chosen {
                    TOP => Some(String::new()),
                    NEW => Some(written),
                    _ => self.entry(chosen).map(|entry| entry.path.clone()),
                };
                folder.map_or(Ok(()), |folder| {
                    self.relocate(id, |path| join(&folder, split(path).1))
                })
            }
            Place::Back(entry) => self.restore(&entry, measure),
            Place::Filled(template) => self.insert(template, measure),
            Place::Run(command) => {
                self.start_terminal(Some(command));
                Ok(())
            }
            Place::Space(project, source) => {
                self.make_space(project, source);
                Ok(())
            }
            Place::Clone(repository, folder) => {
                self.clone_repository(repository, folder);
                Ok(())
            }
            Place::Archived(id) => {
                self.restore_space(id);
                Ok(())
            }
            Place::Shelved(id) => {
                self.shelve(false, Some(id));
                Ok(())
            }
            Place::Titled(id, written) => {
                self.describe(id, &written);
                Ok(())
            }
            Place::Doomed(id) => return self.ask_sure(id, measure),
            Place::Erased(id) => {
                self.erase(id);
                return Ok(());
            }
            Place::Chosen(choice, profile) => return self.settle_on(choice, profile, measure),
            Place::Scoped(agent, notes) => return self.set_scope(agent, notes, measure),
            Place::Adapted(agent, manner) => return self.set_manner(agent, manner, measure),
            Place::Capped(agent, cap) => return self.set_cap(agent, cap, measure),
            Place::Scheduled(prompt, id, written) => {
                return self.schedule_step(prompt, id, &written, measure);
            }
            Place::Drafted(draft, written) => return self.go_on(draft, &written, measure),
            Place::Forgotten(name) => {
                self.forget(name);
                return Ok(());
            }
            Place::Cited(note) => return self.ask_part(note, measure),
            Place::Part(note, place) => return self.cite(note, &place, measure),
            Place::Journal(vault) => {
                self.keep_journal(vault);
                return Ok(());
            }
            Place::Confirm(call) => {
                self.confirm(call);
                return Ok(());
            }
            Place::Consult(of, bond, setup) => {
                return self.ask_question(of, bond, vec![setup], measure);
            }
            Place::Script(scripts, chosen) => return self.run_script(*scripts, chosen),
            Place::Item(start) => return self.ask_judge(start, measure),
            Place::Judged(docket, chosen, written) => {
                return self.judge(&docket, chosen, &written);
            }
            Place::Reopen(id) => {
                self.reopen(id);
                return Ok(());
            }
            Place::Adopt(space, session) => {
                self.projects.ask(Call::Adopt { space, session });
                return Ok(());
            }
            Place::Question(question, written) => {
                self.consult(question, &written);
                return Ok(());
            }
            Place::Helpers(agent, allowed) => {
                self.allow_helpers(agent, allowed);
                return Ok(());
            }
            Place::Source(plan) => return self.ask_forms(plan, measure),
            Place::Form(plan, chosen) => return self.choose_form(plan, chosen, measure),
            Place::Shelf(folder) => {
                self.move_shelf(folder);
                return Ok(());
            }
        };
        self.tell(outcome)
    }

    fn settled(&mut self) -> Outcome<bool> {
        self.notice = None;
        self.save_all(self.unsaved())?;
        Ok(self.notice.is_none())
    }

    fn relocate(&mut self, id: Id, to: impl Fn(&str) -> String) -> Outcome<()> {
        if !self.settled()? {
            return Ok(());
        }
        let to = self.entry(id).map(|entry| to(&entry.path));
        if let Some((notes, to)) = self.notes.as_mut().zip(to) {
            notes.relocate(id, &to)?;
        }
        self.finish_move(QUICK)?;
        Ok(())
    }

    pub(super) fn finish_move(&mut self, wait: Duration) -> Result<bool> {
        if !self.is_moving() {
            return Ok(false);
        }
        let moved = self.notes.as_mut().and_then(|notes| notes.moved(wait));
        let Some(moved) = moved else {
            self.notice = Some((Role::Focus, "링크를 고치는 중…".to_owned()));
            return Ok(false);
        };
        self.list()?;
        let shown = match moved {
            Ok((id, stays, moved)) => self.show_moved(id, stays, &moved),
            Err(error) => Err(error.into()),
        };
        self.tell(shown)?;
        Ok(true)
    }

    fn show_moved(&mut self, id: Id, stays: bool, moved: &Moved) -> Outcome<()> {
        let note = self.notes.as_ref().and_then(|notes| notes.get(Some(id)));
        if let Some(title) = note.map(|note| shorten(&note.title)) {
            self.tabs.put(id, &title)?;
        }
        self.tree.show(id)?;
        let done = if stays {
            "이름을 바꿨습니다"
        } else {
            "옮겼습니다"
        };
        let mut notice = format!("{done}: {}", shorten(&moved.path));
        if moved.notes > 0 {
            notice += &format!(" · 노트 {}개의 링크를 고쳤습니다", moved.notes);
        }
        if moved.unread > 0 {
            notice += &format!(" · 읽지 못한 노트 {}개는 그대로입니다", moved.unread);
        }
        self.notice = Some((Role::Focus, notice));
        Ok(())
    }

    pub(super) fn discard(&mut self, measure: &dyn Measure) -> Outcome<()> {
        let Some(id) = self.chosen() else {
            return Ok(());
        };
        if !self.settled()? {
            return Ok(());
        }
        let Some(notes) = &mut self.notes else {
            return Ok(());
        };
        let (path, open) = notes.discard(id)?;
        self.list()?;
        for note in open {
            self.close_note(note, measure)?;
        }
        let notice = format!(
            "휴지통으로 옮겼습니다: {} (파일 메뉴에서 되살릴 수 있습니다)",
            shorten(&path)
        );
        self.notice = Some((Role::Focus, notice));
        Ok(())
    }

    fn restore(&mut self, entry: &Entry, measure: &dyn Measure) -> Outcome<()> {
        let restored = self.notes.as_mut().map(|notes| notes.restore(&entry.path));
        let id = restored.transpose()?.flatten();
        self.list()?;
        let Some(id) = id else {
            return Ok(());
        };
        if entry.kind == Kind::Note {
            self.open_note(id, measure)?;
        } else {
            self.tree.show(id)?;
        }
        let path = self.entry(id).map(|entry| shorten(&entry.path));
        let notice = format!("되살렸습니다: {}", path.unwrap_or_default());
        self.notice = Some((Role::Focus, notice));
        Ok(())
    }
}
