mod page;
mod reader;
mod store;

pub(crate) use reader::Pick;

use kestrel_edit::Editor;
use kestrel_md::{Document, Inline, Kind as Block, parse, plain};
use kestrel_ui::{Builder, Event, Id, Measure, Rect, Result as UiResult, Row, Theme, Widget};
use kestrel_vault::{Entry, Error, Kind, Result, Stamp, title_from};
use reader::Reader;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};
use store::Store;

const QUIET: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_secs(2);
const FIRST_ID: u64 = 1 << 32;
const TITLE_BYTES: usize = 240;
const MAX_OPEN: usize = 100;
const MAX_HEADINGS: usize = 4_000;
const NEW_TITLE: &str = "제목 없음";

#[derive(Debug, Clone, Copy)]
struct Unsaved {
    first: Instant,
    last: Instant,
}

pub(crate) struct Heading {
    pub(crate) level: usize,
    pub(crate) title: String,
    at: usize,
}

pub(crate) struct Note {
    pub(crate) id: Id,
    pub(crate) path: String,
    pub(crate) title: String,
    pub(crate) reading: bool,
    pub(crate) editor: Editor,
    seen: String,
    stamp: Option<Stamp>,
    unsaved: Option<Unsaved>,
    moved: Option<&'static str>,
    document: Document,
    parsed: u64,
    pub(crate) letters: usize,
    pub(crate) outline: Vec<Heading>,
    reader: RefCell<Reader>,
}

pub(crate) struct Notes {
    store: Store,
    entries: Vec<Entry>,
    ids: HashMap<String, Id>,
    names: HashMap<String, usize>,
    next: u64,
    open: Vec<Note>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Saved {
    Kept,
    Moved(&'static str),
}

pub(crate) fn shorten(text: &str) -> String {
    let end = text.floor_char_boundary(TITLE_BYTES);
    text.get(..end).unwrap_or_default().to_owned()
}

fn folded(name: &str) -> String {
    kestrel_text::hangul::to_nfc(name).to_lowercase()
}

impl Note {
    fn read(id: Id, entry: &Entry, store: &Store) -> Result<Self> {
        let stamp = store.stamp(&entry.path)?;
        let seen = store.read(&entry.path)?;
        let editor = Editor::new(id, seen.clone()).map_err(|_| Error::Limit("note bytes"))?;
        let mut note = Self {
            id,
            path: entry.path.clone(),
            title: entry.title.clone(),
            reading: !seen.trim().is_empty(),
            editor,
            seen,
            stamp,
            unsaved: None,
            moved: None,
            document: Document::default(),
            parsed: u64::MAX,
            letters: 0,
            outline: Vec::new(),
            reader: RefCell::default(),
        };
        note.parse()?;
        Ok(note)
    }

    fn parse(&mut self) -> Result<()> {
        let text = self.editor.text();
        if self.parsed == self.editor.version() {
            return Ok(());
        }
        self.document = parse(text).map_err(|_| Error::Limit("note bytes"))?;
        self.letters = text.chars().filter(|c| !c.is_whitespace()).count();
        let heading = |block: &kestrel_md::Block| match &block.kind {
            Block::Heading { level, text } => Some(Heading {
                level: usize::from(*level),
                title: title_of(text),
                at: block.source.start,
            }),
            _ => None,
        };
        let headings = self.document.blocks.iter().filter_map(heading);
        self.outline = headings.take(MAX_HEADINGS).collect();
        self.parsed = self.editor.version();
        self.reader.get_mut().stale();
        Ok(())
    }

    pub(crate) const fn shape(&self) -> (Id, u64) {
        (self.id, self.parsed)
    }

    pub(crate) fn touch(&mut self) {
        let now = Instant::now();
        let first = self.unsaved.map_or(now, |unsaved| unsaved.first);
        self.unsaved = Some(Unsaved { first, last: now });
    }

    pub(crate) const fn is_unsaved(&self) -> bool {
        self.unsaved.is_some()
    }

    fn due(&self) -> Option<Instant> {
        let unsaved = self.unsaved?;
        Some((unsaved.last + QUIET).min(unsaved.first + LONGEST))
    }

    pub(crate) fn read_or_edit(&mut self) -> Result<()> {
        self.parse()?;
        self.reading = !self.reading;
        Ok(())
    }

    pub(crate) fn go(&mut self, heading: usize) -> UiResult<()> {
        if self.reading {
            return self.reader.get_mut().show(heading);
        }
        self.parse()
            .map_err(|_| kestrel_ui::Error::Invalid("note"))?;
        let at = self.outline.get(heading).map(|heading| heading.at);
        at.map_or(Ok(()), |at| self.editor.show(at))
    }

    pub(crate) fn lay(
        &self,
        known: &dyn Fn(&str) -> bool,
        area: Rect,
        measure: &dyn Measure,
    ) -> UiResult<()> {
        let mut reader = self.reader.borrow_mut();
        reader.lay(&self.document, self.editor.text(), known, area, measure)
    }

    pub(crate) fn event(&mut self, event: &Event, area: Rect) -> UiResult<Option<Pick>> {
        self.reader.get_mut().event(event, area)
    }

    pub(crate) fn paint(
        &self,
        area: Rect,
        theme: &Theme,
        measure: &dyn Measure,
        out: &mut Builder,
    ) -> UiResult<()> {
        if self.reading {
            self.reader.borrow().paint(area, theme, out)
        } else {
            self.editor.paint(area, theme, measure, out)
        }
    }

    pub(crate) fn check(&mut self, at: usize) -> Result<()> {
        let done = self.editor.text().get(at..at + 1) != Some(" ");
        let mark = if done { " " } else { "x" };
        let checked = self.editor.replace(at..at + 1, mark);
        checked.map_err(|_| Error::Invalid("task"))?;
        self.touch();
        self.parse()
    }
}

fn title_of(text: &[Inline]) -> String {
    let title = shorten(&plain(text));
    if title.trim().is_empty() {
        "(빈 제목)".to_owned()
    } else {
        title
    }
}

impl Notes {
    pub(crate) fn folder(path: &Path) -> Result<Self> {
        Self::new(Store::folder(path)?)
    }

    pub(crate) fn demo() -> Result<Self> {
        Self::new(Store::demo())
    }

    fn new(store: Store) -> Result<Self> {
        let mut notes = Self {
            store,
            entries: Vec::new(),
            ids: HashMap::new(),
            names: HashMap::new(),
            next: FIRST_ID,
            open: Vec::new(),
        };
        notes.scan()?;
        Ok(notes)
    }

    pub(crate) fn scan(&mut self) -> Result<bool> {
        let entries = self.store.scan()?;
        if entries == self.entries {
            return Ok(false);
        }
        self.names.clear();
        for (index, entry) in entries.iter().enumerate() {
            if entry.kind == Kind::Note {
                self.names.entry(folded(&entry.title)).or_insert(index);
                let path = entry.path.strip_suffix(".md").unwrap_or(&entry.path);
                self.names.insert(folded(path), index);
            }
            if !self.ids.contains_key(&entry.path) {
                self.ids.insert(entry.path.clone(), Id(self.next));
                self.next += 1;
            }
        }
        self.entries = entries;
        for note in &mut self.open {
            note.reader.get_mut().stale();
        }
        Ok(true)
    }

    pub(crate) fn name(&self) -> String {
        shorten(self.store.name())
    }

    fn row(&self, entry: &Entry, depth: usize, detail: &str) -> Option<Row> {
        Some(Row {
            id: *self.ids.get(&entry.path)?,
            depth,
            title: shorten(&entry.title),
            detail: shorten(detail),
            enabled: true,
        })
    }

    pub(crate) fn rows(&self) -> Vec<Row> {
        let entries = self.entries.iter();
        entries.filter_map(|e| self.row(e, e.depth, "")).collect()
    }

    pub(crate) fn note_rows(&self) -> Vec<Row> {
        let notes = self.entries.iter().filter(|e| e.kind == Kind::Note);
        let row = |entry: &Entry| {
            let folder = entry.path.rsplit_once('/').map_or("", |(folder, _)| folder);
            self.row(entry, 0, folder)
        };
        notes.filter_map(row).collect()
    }

    pub(crate) fn count(&self) -> usize {
        let notes = self.entries.iter().filter(|e| e.kind == Kind::Note);
        notes.count()
    }

    pub(crate) fn find(&self, name: &str) -> Option<Id> {
        let entry = self.entries.get(*self.names.get(&folded(name))?)?;
        self.ids.get(&entry.path).copied()
    }

    pub(crate) fn get(&self, id: Option<Id>) -> Option<&Note> {
        self.open.iter().find(|note| Some(note.id) == id)
    }

    pub(crate) fn get_mut(&mut self, id: Option<Id>) -> Option<&mut Note> {
        self.open.iter_mut().find(|note| Some(note.id) == id)
    }

    pub(crate) fn open(&mut self, id: Id) -> Result<bool> {
        if self.get(Some(id)).is_some() {
            return match self.look(id) {
                Ok(_) | Err(Error::Missing) => Ok(true),
                Err(error) => Err(error),
            };
        }
        if self.open.len() >= MAX_OPEN {
            return Err(Error::Limit("open notes"));
        }
        let mut entries = self.entries.iter();
        let found = entries.find(|entry| self.ids.get(&entry.path) == Some(&id));
        let Some(entry) = found.filter(|entry| entry.kind == Kind::Note) else {
            return Ok(false);
        };
        self.open.push(Note::read(id, entry, &self.store)?);
        Ok(true)
    }

    pub(crate) fn create(&mut self, beside: Option<Id>) -> Result<Option<Id>> {
        let near = self
            .entries
            .iter()
            .find(|entry| self.ids.get(&entry.path).copied() == beside);
        let folder = near.map_or("", |entry| match entry.kind {
            Kind::Folder => entry.path.as_str(),
            Kind::Note => entry.path.rsplit_once('/').map_or("", |(folder, _)| folder),
        });
        let path = self.store.create(folder, NEW_TITLE)?;
        self.scan()?;
        Ok(self.ids.get(&path).copied())
    }

    pub(crate) fn close(&mut self, id: Id) {
        self.open.retain(|note| note.id != id);
    }

    pub(crate) fn save(&mut self, id: Id) -> Result<Saved> {
        let Some(note) = self.open.iter_mut().find(|note| note.id == id) else {
            return Ok(Saved::Kept);
        };
        if !note.is_unsaved() {
            return Ok(Saved::Kept);
        }
        let now = Instant::now();
        note.unsaved = Some(Unsaved {
            first: now,
            last: now + LONGEST,
        });
        let parsed = note.parse();
        let text = note.editor.text().to_owned();
        let kept = if text == note.seen {
            Ok(())
        } else {
            self.store.save(&note.path, &note.seen, &text)
        };
        let aside = match kept {
            Ok(()) => None,
            Err(Error::Changed) => Some(("바깥에서 바뀌어", " (충돌)")),
            Err(Error::Missing) => Some(("바깥에서 지워져", "")),
            Err(Error::ReadOnly) => Some(("쓸 수 없는 노트라", " (사본)")),
            Err(error) => return Err(error),
        };
        if let Some((why, suffix)) = aside {
            let folder = note.path.rsplit_once('/').map_or("", |(folder, _)| folder);
            let title = title_from(&note.title, suffix);
            let path = self.store.create(folder, &title)?;
            self.ids.remove(&note.path);
            self.ids.insert(path.clone(), id);
            note.path = path;
            note.title = title;
            note.seen = String::new();
            note.moved = Some(why);
            self.store.save(&note.path, "", &text)?;
        }
        note.stamp = None;
        note.seen = text;
        note.unsaved = None;
        parsed?;
        let Some(why) = note.moved.take() else {
            return Ok(Saved::Kept);
        };
        self.scan()?;
        Ok(Saved::Moved(why))
    }

    pub(crate) fn look(&mut self, id: Id) -> Result<bool> {
        let Some(note) = self.open.iter_mut().find(|note| note.id == id) else {
            return Ok(false);
        };
        if note.is_unsaved() {
            return Ok(false);
        }
        let stamp = self.store.stamp(&note.path)?;
        if stamp == note.stamp {
            return Ok(false);
        }
        let text = self.store.read(&note.path)?;
        note.stamp = stamp;
        if text == note.seen {
            return Ok(false);
        }
        let reloaded = note.editor.reload(&text);
        reloaded.map_err(|_| Error::Limit("note bytes"))?;
        note.seen = text;
        note.parse()?;
        Ok(true)
    }

    pub(crate) fn unsaved(&self) -> Vec<Id> {
        let unsaved = self.open.iter().filter(|note| note.is_unsaved());
        unsaved.map(|note| note.id).collect()
    }

    pub(crate) fn due(&self, now: Instant) -> Vec<Id> {
        let due = |note: &&Note| note.due().is_some_and(|due| due <= now);
        self.open.iter().filter(due).map(|note| note.id).collect()
    }

    pub(crate) fn wake(&self, now: Instant) -> Option<Duration> {
        if self.open.is_empty() || !self.store.is_folder() {
            return None;
        }
        let due = self.open.iter().filter_map(Note::due).min();
        Some(due.map_or(LOOK, |due| due.saturating_duration_since(now).min(LOOK)))
    }
}
