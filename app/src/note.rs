mod cite;
mod daily;
mod find;
pub(crate) mod form;
mod images;
pub(crate) mod ledger;
mod lookout;
mod material;
mod mention;
mod organize;
mod reader;
mod relate;
mod store;
pub(crate) mod tools;

pub(crate) use cite::Cited;
pub(crate) use find::{Answer, MAX_PLACES};
pub(crate) use form::Form;
pub(crate) use images::{Image, Images, is_picture};
pub(crate) use organize::{Gathered, Standing, demo as demo_organized, digest};
pub(crate) use reader::{Pick, column};
pub(crate) use relate::Room;

use find::Finding;
use kestrel_edit::Editor;
use kestrel_md::{Document, Inline, Kind as Block, parse, plain};
use kestrel_ui::{Builder, Event, Id, Measure, Rect, Result as UiResult, Row, Theme, Widget};
use kestrel_vault::{
    Entry, Error, Index, Kind, Link, Meta, Move, Moved, Result, Stamp, Vault, Watch, clean_title,
    fold, join, local, split, stem, title_from,
};
use lookout::{Ask, Found, Lookout, Quick};
use mention::Seeking;
use reader::Reader;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::{Duration, Instant};
use store::Store;

const QUIET: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(10);
const FIRST_ID: u64 = 1 << 32;
const TITLE_BYTES: usize = 240;
const MAX_OPEN: usize = 100;
const MAX_HEADINGS: usize = 4_000;
const STUDIED_AT_ONCE: usize = 64 << 10;
const NEW_TITLE: &str = "제목 없음";
const MOVING: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
struct Unsaved {
    first: Instant,
    last: Instant,
}

pub(crate) type Source = (PathBuf, Option<String>);

pub(crate) struct Heading {
    pub(crate) level: usize,
    pub(crate) title: String,
    at: usize,
}

#[derive(Default)]
pub(crate) struct Study {
    document: Document,
    pub(crate) letters: usize,
    pub(crate) outline: Vec<Heading>,
    pub(crate) meta: Meta,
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
    pub(crate) study: Study,
    studied: u64,
    reader: RefCell<Reader>,
}

pub(crate) struct Notes {
    store: Store,
    images: Images,
    active: bool,
    index: Index,
    ids: HashMap<String, Id>,
    next: u64,
    open: Vec<Note>,
    lookout: Option<Lookout>,
    finding: Finding,
    seeking: Seeking,
    moving: Option<(String, Receiver<Result<Moved>>)>,
    scans: u64,
    pub(crate) indexed: bool,
    pub(crate) version: u64,
    pub(crate) texts: u64,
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

fn inside(path: &str, folder: &str) -> bool {
    folder.is_empty()
        || path
            .strip_prefix(folder)
            .is_some_and(|tail| tail.starts_with('/'))
}

fn words(text: &str) -> String {
    let text = fold(text).replace(|c: char| !c.is_alphanumeric(), " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Study {
    fn of(path: &str, text: &str) -> Result<Self> {
        let document = parse(text).map_err(|_| Error::Limit("note bytes"))?;
        let heading = |block: &kestrel_md::Block| match &block.kind {
            Block::Heading { level, text } => Some(Heading {
                level: usize::from(*level),
                title: title_of(text),
                at: block.source.start,
            }),
            _ => None,
        };
        let headings = document.blocks.iter().filter_map(heading);
        Ok(Self {
            letters: text.chars().filter(|c| !c.is_whitespace()).count(),
            outline: headings.take(MAX_HEADINGS).collect(),
            meta: Meta::of(path, text, &document),
            document,
        })
    }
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
            study: Study::default(),
            studied: u64::MAX,
            reader: RefCell::default(),
        };
        note.parse()?;
        Ok(note)
    }

    fn parse(&mut self) -> Result<()> {
        if self.studied != self.editor.version() {
            let study = Study::of(&self.path, self.editor.text())?;
            self.learn(study);
        }
        Ok(())
    }

    fn learn(&mut self, study: Study) {
        self.study = study;
        self.studied = self.editor.version();
        self.reader.get_mut().stale();
    }

    pub(crate) const fn shape(&self) -> (Id, u64) {
        (self.id, self.studied)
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

    pub(crate) fn heading(&mut self, heading: usize) -> UiResult<Option<usize>> {
        self.parse()
            .map_err(|_| kestrel_ui::Error::Invalid("note"))?;
        let heading = self.study.outline.get(heading);
        Ok(heading.map(|heading| heading.at))
    }

    pub(crate) fn place(&mut self, place: &str) -> Option<usize> {
        self.parse().ok()?;
        self.study.part(place).map(|part| part.start)
    }

    pub(crate) fn show(&mut self, at: usize) -> UiResult<()> {
        if self.reading {
            return self.reader.get_mut().show(at);
        }
        let at = self.editor.text().floor_char_boundary(at);
        self.editor.show(at)
    }

    fn reflow(&self) {
        self.reader.borrow_mut().reflow();
    }

    pub(crate) fn lay(
        &self,
        known: &dyn Fn(&Pick) -> bool,
        area: Rect,
        measure: &dyn Measure,
    ) -> UiResult<()> {
        let mut reader = self.reader.borrow_mut();
        let (document, text) = (&self.study.document, self.editor.text());
        reader.path.clone_from(&self.path);
        reader.lay(document, text, known, area, measure)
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
            self.reader.borrow().paint(area, theme, measure, out)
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

    pub(crate) fn rewrite(&mut self, range: Range<usize>, text: &str) -> Result<()> {
        let written = self.editor.replace(range, text);
        written.map_err(|error| match error {
            kestrel_ui::Error::Limit(_) => Error::Limit("note bytes"),
            _ => Error::Invalid("row"),
        })?;
        self.touch();
        self.parse()
    }

    pub(crate) fn access_reading(
        &self,
        area: Rect,
        area_id: Id,
    ) -> UiResult<Vec<kestrel_ui::ax::Node>> {
        self.reader
            .borrow()
            .access(&self.study.document, self.editor.text(), area, area_id)
    }

    pub(crate) fn pick_at(&self, index: usize) -> Option<Pick> {
        self.reader.borrow().pick_at(index)
    }

    pub(crate) fn reveal_pick(&mut self, index: usize, area: Rect) -> UiResult<bool> {
        self.reader.get_mut().reveal_pick(index, area)
    }
}

fn folder(path: &str) -> &str {
    split(path).0
}

pub(crate) const fn is_entry(id: Id) -> bool {
    id.0 >= FIRST_ID
}

fn heading_of(text: &[Inline]) -> String {
    let title = plain(text);
    if title.trim().is_empty() {
        "(빈 제목)".to_owned()
    } else {
        title
    }
}

fn title_of(text: &[Inline]) -> String {
    shorten(&heading_of(text))
}

impl Notes {
    pub(crate) fn folder(path: &Path) -> Result<Self> {
        let vault = Vault::open(path)?;
        let watch = Watch::new(vault.try_clone()?);
        let mut notes = Self::new(Store::Folder(vault))?;
        let failed = |err| Error::File(kestrel_base::Error::Io(err));
        let lookout = Lookout::start(watch, notes.scans).map_err(failed)?;
        notes.lookout = Some(lookout);
        Ok(notes)
    }

    pub(crate) fn demo() -> Result<Self> {
        let mut notes = Self::new(Store::demo())?;
        let paths: Vec<_> = notes.index.notes().map(|e| e.path.clone()).collect();
        for path in paths {
            notes.remember(path);
        }
        notes.indexed = true;
        Ok(notes)
    }

    fn new(store: Store) -> Result<Self> {
        let mut notes = Self {
            images: Images::new(&store)?,
            active: false,
            store,
            index: Index::default(),
            ids: HashMap::new(),
            next: FIRST_ID,
            open: Vec::new(),
            lookout: None,
            finding: Finding::default(),
            seeking: Seeking::default(),
            moving: None,
            scans: 0,
            indexed: false,
            version: 0,
            texts: 0,
        };
        notes.scan()?;
        Ok(notes)
    }

    pub(crate) fn scan(&mut self) -> Result<bool> {
        self.scans += 1;
        let entries = self.store.scan()?;
        Ok(self.list(entries))
    }

    fn list(&mut self, entries: Vec<Entry>) -> bool {
        if !self.index.list(entries) {
            return false;
        }
        self.version += 1;
        self.texts += 1;
        let index = &self.index;
        self.finding
            .words
            .retain(|path| index.exact(path).is_some());
        for entry in self.index.entries() {
            if !self.ids.contains_key(&entry.path) {
                self.ids.insert(entry.path.clone(), Id(self.next));
                self.next += 1;
            }
        }
        for note in &mut self.open {
            note.reader.get_mut().stale();
        }
        if self.indexed {
            let unread: Vec<_> = self.index.unread().map(|e| e.path.clone()).collect();
            unread.into_iter().for_each(|path| self.remember(path));
        }
        true
    }

    fn remember(&mut self, path: String) {
        if let Some(lookout) = &mut self.lookout {
            lookout.ask(Ask::One(path));
        } else if let Ok(text) = self.store.read(&path) {
            let meta = Meta::read(&path, &text);
            self.finding.words.put(&path, stem(split(&path).1), &text);
            self.texts += 1;
            self.version += u64::from(self.index.put(&path, Some(meta)));
        }
    }

    pub(crate) fn hurry(&mut self) {
        if let Some(lookout) = &mut self.lookout {
            lookout.hurry();
        }
    }

    pub(crate) fn watch(&mut self, now: Instant, active: bool) -> Result<bool> {
        let Some(lookout) = &mut self.lookout else {
            return Ok(false);
        };
        let came = active && !self.active;
        self.active = active;
        if came {
            self.images.refresh();
            self.open.iter().for_each(Note::reflow);
        }
        if let Some(resized) = self.images.poll() {
            self.version += 1;
            if resized {
                self.open.iter().for_each(Note::reflow);
            }
        }
        let found = lookout.collect(now);
        if active {
            lookout.patrol(now, self.scans);
        }
        let (mut changed, mut relisted) = (false, None);
        for one in found {
            match one {
                Found::Note(path, meta) => {
                    self.texts += 1;
                    changed |= self.index.put(&path, meta);
                }
                Found::List(scans, entries) => {
                    self.texts += 1;
                    relisted = Some((scans, entries));
                }
                Found::Answer(answer) => self.answered(answer),
                Found::Mentions(found) => self.mentioned(found),
                Found::Study(id, text, study) => {
                    let mut open = self.open.iter_mut();
                    let note = open.find(|note| note.id == id);
                    let note = note.filter(|note| note.editor.text() == text);
                    if let Some((note, study)) = note.zip(study) {
                        note.learn(study);
                        changed = true;
                    }
                }
                Found::One => {}
                Found::Round { looked, .. } => {
                    changed |= looked && !std::mem::replace(&mut self.indexed, true);
                }
            }
        }
        self.version += u64::from(changed);
        match relisted {
            Some((scans, entries)) if scans == self.scans => Ok(self.list(entries)),
            Some(_) => self.scan(),
            None => Ok(false),
        }
    }

    pub(crate) const fn takes_files(&self) -> bool {
        matches!(self.store, Store::Folder(_))
    }

    pub(crate) fn attach(&self, files: Vec<Source>) -> Result<Receiver<Result<String>>> {
        let Store::Folder(vault) = &self.store else {
            return Err(Error::ReadOnly);
        };
        let (vault, (tell, told)) = (vault.try_clone()?, channel());
        let copy = move || {
            for (file, inside) in files {
                let placed = inside.map_or_else(|| vault.attach(&file), Ok);
                if tell.send(placed).is_err() {
                    break;
                }
            }
        };
        let started = thread::Builder::new().name("attach".into()).spawn(copy);
        let failed = |error| Error::File(kestrel_base::Error::Io(error));
        started.map(|_| told).map_err(failed)
    }

    pub(crate) fn holds(&self, path: &str) -> bool {
        matches!(&self.store, Store::Folder(vault) if vault.holds(path))
    }

    pub(crate) fn locate(&self, from: &str, target: &str, wiki: bool) -> Option<String> {
        match &self.store {
            Store::Folder(vault) => vault.locate(from, target, wiki).ok(),
            Store::Demo { .. } => None,
        }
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
        let entries = self.index.entries().iter();
        entries.filter_map(|e| self.row(e, e.depth, "")).collect()
    }

    fn listed<'a>(&self, entries: impl IntoIterator<Item = &'a Entry>) -> Vec<Row> {
        let row = |entry: &Entry| self.row(entry, 0, folder(&entry.path));
        entries.into_iter().filter_map(row).collect()
    }

    pub(crate) fn place_row(&self, path: &str) -> Option<Row> {
        let entry = self.index.exact(path)?;
        self.row(entry, 0, folder(path))
    }

    pub(crate) fn note_rows(&self) -> Vec<Row> {
        self.listed(self.index.notes())
    }

    pub(crate) fn tagged(&self, tag: &str) -> Vec<Row> {
        self.listed(self.index.tagged(tag))
    }

    pub(crate) fn with(&self, name: &str, text: &str) -> Vec<Row> {
        self.listed(self.index.with(name, text))
    }

    pub(crate) fn tags(&self) -> Vec<(String, usize)> {
        self.index.tags()
    }

    pub(crate) fn links_to(&self, note: &Note) -> Vec<(Row, Vec<&Link>)> {
        let found = self.index.links_to(&note.path).into_iter();
        let row = |entry: &Entry| self.row(entry, 1, folder(&entry.path));
        found
            .filter_map(|(entry, links)| Some((row(entry)?, links)))
            .collect()
    }

    pub(crate) fn count(&self) -> usize {
        self.index.notes().count()
    }

    pub(crate) fn find(&self, name: &str) -> Option<Id> {
        self.ids.get(&self.index.named(name)?.path).copied()
    }

    pub(crate) fn placed(&self, path: &str) -> Option<Id> {
        self.ids.get(&self.index.placed(path)?.path).copied()
    }

    pub(crate) fn knows(&self, from: &str, pick: &Pick) -> bool {
        match pick {
            Pick::Note { note, .. } => {
                let known = note.is_empty() || self.index.named(note).is_some();
                known || note.contains('.') && self.holds(note)
            }
            Pick::Address(address) => {
                let path = local(from, address).map(|(path, _)| path);
                path.is_none_or(|path| path == from || self.index.placed(&path).is_some())
            }
            Pick::Toggle(_) | Pick::Export(..) | Pick::Tag(_) | Pick::Task(_) => true,
        }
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
        let Some(entry) = self.entry(id).filter(|entry| entry.kind == Kind::Note) else {
            return Ok(false);
        };
        let mut note = Note::read(id, entry, &self.store)?;
        note.reader.get_mut().images = Some(self.images.clone());
        self.images.refresh();
        self.open.push(note);
        Ok(true)
    }

    pub(crate) fn create(&mut self, beside: Option<Id>) -> Result<Option<Id>> {
        let near = beside.and_then(|id| self.entry(id));
        let folder = near.map_or("", |entry| match entry.kind {
            Kind::Folder => entry.path.as_str(),
            Kind::Note => folder(&entry.path),
        });
        let folder = folder.to_owned();
        let path = self.store.create(&folder, NEW_TITLE)?;
        self.scan()?;
        Ok(self.ids.get(&path).copied())
    }

    pub(crate) fn create_named(&mut self, from: &str, name: &str) -> Result<Option<Id>> {
        let (wanted, title) = name.rsplit_once('/').unwrap_or((folder(from), name));
        let wanted = wanted.strip_prefix('/').unwrap_or(wanted);
        let folder = self.folder_at(wanted).map_or(wanted, |entry| &entry.path);
        let folder = folder.to_owned();
        let path = self.store.create_only(&folder, stem(title))?;
        self.scan()?;
        Ok(self.ids.get(&path).copied())
    }

    pub(crate) fn entry(&self, id: Id) -> Option<&Entry> {
        let mut entries = self.index.entries().iter();
        entries.find(|entry| self.ids.get(&entry.path) == Some(&id))
    }

    pub(crate) fn top_folders(&self) -> impl Iterator<Item = &str> {
        self.folders()
            .filter(|path| !path.contains('/') && !path.chars().any(char::is_control))
    }

    pub(crate) fn folders(&self) -> impl Iterator<Item = &str> {
        let entries = self.index.entries().iter();
        let folders = entries.filter(|entry| entry.kind == Kind::Folder);
        folders.map(|entry| &*entry.path)
    }

    pub(crate) fn folder_at(&self, path: &str) -> Option<&Entry> {
        let mut entries = self.index.entries().iter();
        entries.find(|entry| entry.kind == Kind::Folder && fold(&entry.path) == fold(path))
    }

    pub(crate) fn can_name(&self, id: Id, title: &str) -> Result<()> {
        let entry = self.entry(id).ok_or(Error::Missing)?;
        let wanted = fold(&join(folder(&entry.path), &clean_title(title)?));
        let same = |other: &Entry| {
            let path = match other.kind {
                Kind::Note => stem(&other.path),
                Kind::Folder => &other.path,
            };
            other.kind == entry.kind && other.path != entry.path && fold(path) == wanted
        };
        if self.index.entries().iter().any(same) {
            return Err(Error::Taken);
        }
        Ok(())
    }

    pub(crate) fn folders_for(&self, id: Id) -> Vec<Row> {
        let Some(moved) = self.entry(id).map(|entry| entry.path.as_str()) else {
            return Vec::new();
        };
        let inside = format!("{moved}/");
        let usable = |entry: &&Entry| {
            let path = &entry.path;
            let within = path == moved || path.starts_with(&inside);
            entry.kind == Kind::Folder && !within && path != folder(moved)
        };
        let row = |entry: &Entry| {
            let title = shorten(&entry.path);
            Some(Row {
                title,
                ..self.row(entry, 0, "")?
            })
        };
        let folders = self.index.entries().iter().filter(usable);
        folders.filter_map(row).collect()
    }

    pub(crate) fn relocate(&mut self, id: Id, to: &str) -> Result<()> {
        let from = self.entry(id).ok_or(Error::Missing)?.path.clone();
        let (tell, told) = channel();
        if let Some(lookout) = &mut self.lookout {
            lookout.ask(Ask::Move(from.clone(), to.to_owned(), tell));
        } else {
            let _ = tell.send(self.store.relocate(&from, to));
        }
        self.moving = Some((from, told));
        Ok(())
    }

    pub(crate) const fn is_moving(&self) -> bool {
        self.moving.is_some()
    }

    pub(crate) fn moved(&mut self, wait: Duration) -> Option<Result<(Id, bool, Moved)>> {
        let (from, told) = self.moving.take()?;
        let moved = match told.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => {
                self.moving = Some((from, told));
                return None;
            }
            Err(RecvTimeoutError::Disconnected) => Err(Error::Torn(from.clone())),
            Ok(moved) => moved,
        };
        Some(moved.and_then(|moved| {
            let to = moved.path.clone();
            let stays = folder(&from) == folder(&to);
            let id = self.arrive(&Move { from, to })?;
            Ok((id, stays, moved))
        }))
    }

    fn arrive(&mut self, step: &Move) -> Result<Id> {
        let inside = self.ids.extract_if(|path, _| step.place(path).is_some());
        let inside: Vec<_> = inside.collect();
        let placed = |(path, id): (String, Id)| Some((step.place(&path)?, id));
        self.ids.extend(inside.into_iter().filter_map(placed));
        for note in &mut self.open {
            note.path = step.place(&note.path).unwrap_or(note.path.clone());
            note.studied = u64::MAX;
        }
        self.watch(Instant::now(), false)?;
        self.scan()?;
        for id in self.open.iter().map(|note| note.id).collect::<Vec<_>>() {
            let looked = self.look(id);
            let title = self.entry(id).map(|entry| entry.title.clone());
            if let Some(note) = self.get_mut(Some(id)) {
                note.title = title.unwrap_or(note.title.clone());
                note.parse()?;
            }
            if let Err(error) = looked
                && !matches!(error, Error::Missing)
            {
                return Err(error);
            }
        }
        self.ids.get(&step.to).copied().ok_or(Error::Missing)
    }

    pub(crate) fn discard(&mut self, id: Id) -> Result<(String, Vec<Id>)> {
        let path = self.entry(id).ok_or(Error::Missing)?.path.clone();
        self.store.discard(&path)?;
        self.scan()?;
        self.hurry();
        let gone = Move {
            from: path.clone(),
            to: String::new(),
        };
        let open = self.open.iter();
        let open = open.filter(|note| gone.place(&note.path).is_some());
        Ok((path, open.map(|note| note.id).collect()))
    }

    pub(crate) fn discarded(&self) -> Result<Vec<Entry>> {
        self.store.discarded()
    }

    pub(crate) fn restore(&mut self, path: &str) -> Result<Option<Id>> {
        let path = self.store.restore(path)?;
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
        let text = note.editor.text().to_owned();
        let is_new = note.studied != note.editor.version();
        let is_long = text.len() > STUDIED_AT_ONCE && is_new;
        let parsed = match self.lookout.as_mut().filter(|_| is_long) {
            Some(lookout) => {
                let study = Quick::Study(id, note.path.clone(), text.clone());
                lookout.ask(Ask::Quick(study));
                Ok(())
            }
            None => note.parse(),
        };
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
            let title = title_from(&note.title, suffix);
            let path = self.store.create(folder(&note.path), &title)?;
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
        let (moved, path) = (note.moved.take(), note.path.clone());
        self.remember(path);
        let Some(why) = moved else {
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

    pub(crate) fn wake(&self, now: Instant, active: bool) -> Option<Duration> {
        if self.images.is_busy() {
            return Some(Duration::from_millis(16));
        }
        if self.is_moving() {
            return Some(MOVING);
        }
        let lookout = self.lookout.as_ref()?;
        let due = self.open.iter().filter_map(Note::due).min();
        let due = due.map(|due| due.saturating_duration_since(now));
        let finding = self.finding.is_busy();
        let look = active || finding || !self.open.is_empty();
        let look = look.then(|| lookout.pace(finding));
        due.into_iter().chain(look).min()
    }
}
