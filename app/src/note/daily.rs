use super::{Note, Notes};
use kestrel_base::time::Date;
use kestrel_md::{Document, parse};
use kestrel_ui::{Id, Row};
use kestrel_vault::{Error, Result, day_folder, day_template, fill, templates};

fn body_start(text: &str, document: &Document) -> usize {
    let Some(front) = &document.front else {
        return 0;
    };
    let fence = text.get(front.end..).and_then(|rest| rest.find('\n'));
    fence.map_or(text.len(), |fence| front.end + fence + 1)
}

fn body(text: &str) -> Result<&str> {
    let document = parse(text).map_err(|_| Error::Limit("note bytes"))?;
    Ok(text.get(body_start(text, &document)..).unwrap_or_default())
}

impl Notes {
    fn text(&self, id: Id) -> Result<String> {
        if let Some(note) = self.get(Some(id)) {
            return Ok(note.editor.text().to_owned());
        }
        let entry = self.entry(id).ok_or(Error::Missing)?;
        self.store.read(&entry.path)
    }

    fn filled(&self, template: Id, title: &str, today: Date) -> Result<String> {
        let text = self.text(template);
        fill(&text.map_err(|_| Error::Invalid("template"))?, title, today)
    }

    pub(crate) fn template_rows(&self) -> Vec<Row> {
        self.listed(templates(self.index.entries()))
    }

    pub(crate) fn day(&mut self, today: Date) -> Result<Option<(Id, bool)>> {
        self.scan()?;
        let title = today.to_string();
        if let Some(id) = self.find(&title) {
            return Ok(Some((id, false)));
        }
        let entries = self.index.entries();
        let template = day_template(entries).and_then(|entry| self.ids.get(&entry.path));
        let text = template.map(|id| self.filled(*id, &title, today));
        let text = text.transpose()?.unwrap_or_default();
        let folder = day_folder(entries, today).to_owned();
        let path = self.store.create_in(&folder, &title)?;
        self.store.save(&path, "", &text)?;
        self.scan()?;
        let Some(id) = self.ids.get(&path).copied() else {
            return Ok(None);
        };
        self.open(id)?;
        if let Some(note) = self.get_mut(Some(id)) {
            note.reading = false;
        }
        Ok(Some((id, true)))
    }

    pub(crate) fn insert(&mut self, template: Id, into: Id, today: Date) -> Result<bool> {
        let note = self.get(Some(into)).ok_or(Error::Missing)?;
        let text = self.filled(template, &note.title, today)?;
        let note = self.get_mut(Some(into)).ok_or(Error::Missing)?;
        note.insert(&text)
    }
}

impl Note {
    fn insert(&mut self, template: &str) -> Result<bool> {
        self.parse()?;
        let text = self.editor.text();
        let start = body_start(text, &self.study.document);
        let mut place = self.editor.selection();
        if place.end < start {
            place = start..start;
        }
        let mut put = template.to_owned();
        let whole = place.start == 0;
        if !whole {
            put = body(template)?.to_owned();
        }
        let fence_ends = text.get(..start).is_some_and(|front| front.ends_with('\n'));
        if place.start == start && start > 0 && !fence_ends {
            put.insert(0, '\n');
        }
        let caret = place.start + put.len();
        let rest = text.get(place.end..).unwrap_or_default();
        let apart = put.is_empty() || put.ends_with('\n') || rest.starts_with(['\r', '\n']);
        if place == (start..start) && !apart && !rest.is_empty() {
            put.push('\n');
        }
        let done = self.editor.replace(place, &put);
        done.and_then(|()| self.editor.show(caret))
            .map_err(|_| Error::Limit("note bytes"))?;
        self.touch();
        Ok(whole || body(template)?.len() == template.len())
    }
}
