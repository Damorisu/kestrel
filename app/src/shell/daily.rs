use super::notes::Outcome;
use super::places::Purpose;
use super::{Palette, Shell, context::Goal, regions::Area};
use crate::note::{Notes, shorten};
use kestrel_ui::{Id, Measure, Role};
use kestrel_vault::Error;

const NO_TEMPLATES: &str = "템플릿이 없습니다. 볼트 맨 위의 ‘템플릿’ 폴더에 노트를 만드세요";

impl Shell {
    pub(super) fn open_today(&mut self, measure: &dyn Measure) -> Outcome<()> {
        let today = (self.clock)().map_err(Error::File)?;
        let day = self.notes.as_mut().map(|notes| notes.day(today));
        self.list()?;
        let Some((id, made)) = day.transpose()?.flatten() else {
            return Ok(());
        };
        let note = self.notes.as_ref().and_then(|notes| notes.get(Some(id)));
        let end = note.filter(|_| made).map(|note| note.editor.text().len());
        self.visit(id, end.map(Goal::At), measure)?;
        if made {
            let path = self.note().map(|note| shorten(&note.path));
            let notice = format!("오늘 노트를 만들었습니다: {}", path.unwrap_or_default());
            self.notice = Some((Role::Focus, notice));
        }
        Ok(())
    }

    pub(super) fn ask_template(&mut self, measure: &dyn Measure) -> Outcome<()> {
        let rows = self.notes.as_ref().map(Notes::template_rows);
        let rows = rows.unwrap_or_default();
        if rows.is_empty() {
            self.notice = Some((Role::Focus, NO_TEMPLATES.to_owned()));
            return Ok(());
        }
        let palette = Palette::new(rows, "템플릿 찾기")?;
        Ok(self.ask(Purpose::Template, palette, measure)?)
    }

    pub(super) fn insert(&mut self, template: Id, measure: &dyn Measure) -> Outcome<()> {
        let today = (self.clock)().map_err(Error::File)?;
        let Some((notes, into)) = self.notes.as_mut().zip(self.tabs.selected()) else {
            return Ok(());
        };
        let whole = notes.insert(template, into, today)?;
        if !whole {
            let title = notes.entry(template).map(|entry| shorten(&entry.title));
            let notice = format!("속성은 빼고 넣었습니다: {}", title.unwrap_or_default());
            self.notice = Some((Role::Focus, notice));
        }
        self.signal(false, measure)?;
        self.focus = Area::Page;
        self.signal(self.active, measure)?;
        let page = self.page;
        if let Some(note) = self.note_mut() {
            note.editor.reveal(page, measure)?;
        }
        Ok(())
    }
}
