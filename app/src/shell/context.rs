use super::{Palette, Shell, ledger::Docket, places::Purpose, regions::Area};
use crate::note::{Heading, Note, Notes, Pick, shorten};
use kestrel_md::{Span, parse};
use kestrel_ui::{Event, Id, Measure, Rect, Result, Row, Tree, Widget, visible};
use kestrel_vault::Value;
use std::collections::HashMap;
use std::time::Instant;

const BACKLINKS: Id = Id(1);
const OUTLINE: Id = Id(2);
const TAGS: Id = Id(3);
const PROPERTIES: Id = Id(4);
const MENTIONS: Id = Id(5);
const CREW: Id = Id(6);
const RELATED: Id = Id(7);
const LEDGER: Id = Id(8);
const FOLDS: [Fold; 8] = [
    (LEDGER, false),
    (CREW, false),
    (RELATED, false),
    (BACKLINKS, false),
    (MENTIONS, true),
    (OUTLINE, false),
    (TAGS, false),
    (PROPERTIES, false),
];
const SHARE: u64 = 1 << 20;
const MAX_SOURCES: usize = 500;
const MAX_LINES: usize = 10;
const MAX_VALUES: usize = 500;
const MAX_BYTES: usize = 3 << 20;

pub(super) type Fold = (Id, bool);

#[derive(Debug, Clone)]
enum Spot {
    Fold,
    Heading(usize),
    Note(Id),
    Agent(Id),
    Place(Id, usize),
    Pick(Pick),
    Value(String, String),
    Item(usize),
}

pub(super) enum Goal {
    Place(String),
    At(usize),
}

#[derive(PartialEq, Eq)]
struct Shape {
    subject: Id,
    versions: (u64, u64, u64),
    crew: Vec<Row>,
}

pub(super) struct Context {
    pub(super) tree: Tree,
    spots: HashMap<Id, Spot>,
    shape: Option<Shape>,
    folds: [Fold; 8],
}

pub(super) fn refold(tree: &mut Tree, rows: &[Row], fresh: bool, folds: &mut [Fold]) -> Result<()> {
    for (id, closed) in &mut *folds {
        *closed = tree.is_open(*id).map_or(*closed, |open| !open);
    }
    if fresh {
        *tree = Tree::new(rows)?;
    } else {
        tree.update(rows, |_| true)?;
    }
    for (id, closed) in folds {
        if tree.is_open(*id) == Some(*closed) {
            tree.toggle(*id)?;
        }
    }
    Ok(())
}

struct Rows {
    rows: Vec<Row>,
    spots: HashMap<Id, Spot>,
    next: u64,
    room: Option<usize>,
}

impl Rows {
    fn section(&mut self, id: Id, title: &str, count: usize, none: &str) {
        let detail = if count == 0 {
            none.to_owned()
        } else {
            count.to_string()
        };
        self.rows.push(Row {
            id,
            depth: 0,
            title: title.to_owned(),
            detail,
            enabled: count > 0,
        });
        self.next = id.0 * SHARE;
    }

    fn push(&mut self, row: Row, spot: Option<Spot>) {
        let size = |text: &str| visible(text).map_or(MAX_BYTES, |text| text.len());
        let size = size(&row.title) + size(&row.detail);
        self.room = self.room.and_then(|room| room.checked_sub(size));
        if self.room.is_some() {
            self.spots.extend(spot.map(|spot| (row.id, spot)));
            self.rows.push(row);
        }
    }

    fn add(&mut self, depth: usize, (title, detail): (String, String), spot: Option<Spot>) {
        let row = Row {
            id: Id(self.next),
            depth,
            title,
            detail,
            enabled: spot.is_some(),
        };
        self.next += 1;
        self.push(row, spot);
    }

    fn rest(&mut self, depth: usize, more: usize) {
        if more > 0 {
            self.add(depth, (format!("외 {more}개"), String::new()), None);
        }
    }

    fn lines<'a>(&mut self, note: Id, lines: impl Iterator<Item = (usize, &'a String)>) {
        for (at, text) in lines {
            let spot = Spot::Place(note, at);
            self.add(2, (text.clone(), String::new()), Some(spot));
        }
    }

    fn backlinks(&mut self, notes: &Notes, note: &Note) {
        let sources = notes.links_to(note);
        let none = if notes.indexed {
            "없음"
        } else {
            "찾는 중"
        };
        self.section(BACKLINKS, "백링크", sources.len(), none);
        for (row, links) in sources.iter().take(MAX_SOURCES) {
            self.push(row.clone(), Some(Spot::Note(row.id)));
            let lines = links.iter().take(MAX_LINES);
            self.lines(row.id, lines.map(|link| (link.at, &link.text)));
            self.rest(2, links.len().saturating_sub(MAX_LINES));
        }
        self.rest(1, sources.len().saturating_sub(MAX_SOURCES));
    }

    fn ledger(&mut self, docket: &[Docket]) {
        self.section(LEDGER, "요구 원장", docket.len(), "항목 없음");
        let left = docket.iter().filter(|one| one.is_left()).count();
        if let Some(head) = self.rows.last_mut().filter(|_| !docket.is_empty()) {
            head.detail = match left {
                0 => format!("모두 통과 · {}", docket.len()),
                left => format!("남은 {left} / {}", docket.len()),
            };
        }
        for one in docket {
            self.add(1, one.row(), Some(Spot::Item(one.start())));
        }
    }

    fn crew(&mut self, crew: &[Row]) {
        if crew.is_empty() {
            return;
        }
        self.section(CREW, "에이전트", crew.len(), "없음");
        for row in crew {
            let titles = (row.title.clone(), row.detail.clone());
            self.add(1, titles, Some(Spot::Agent(row.id)));
        }
    }

    fn related(&mut self, notes: &Notes, agent: &str) {
        let found = notes.of_agent(agent);
        let none = if notes.indexed {
            "없음"
        } else {
            "찾는 중"
        };
        self.section(RELATED, "노트", found.len(), none);
        for row in found.iter().take(MAX_SOURCES) {
            let row = Row {
                depth: 1,
                ..row.clone()
            };
            self.push(row.clone(), Some(Spot::Note(row.id)));
        }
        self.rest(1, found.len().saturating_sub(MAX_SOURCES));
    }

    fn mentions(&mut self, notes: &Notes, note: &Note) {
        let found = notes.mentions(note);
        let none = if found.is_some() {
            "없음"
        } else {
            "찾는 중"
        };
        let (places, unread) = found.unwrap_or_default();
        self.section(MENTIONS, "링크 안 된 언급", places.len(), none);
        for (row, place) in places.iter().take(MAX_SOURCES) {
            let titles = (row.title.clone(), row.detail.clone());
            self.add(1, titles, Some(Spot::Note(row.id)));
            self.lines(row.id, place.lines.iter().map(|(at, text)| (*at, text)));
            self.rest(2, place.more);
        }
        self.rest(1, places.len().saturating_sub(MAX_SOURCES));
        if unread > 0 && !places.is_empty() {
            let unread = format!("노트 {unread}개는 읽지 않음");
            self.add(1, (unread, String::new()), None);
        }
    }

    fn outline(&mut self, headings: &[Heading]) {
        self.section(OUTLINE, "개요", headings.len(), "없음");
        let mut levels: Vec<usize> = Vec::new();
        for (index, heading) in headings.iter().enumerate() {
            levels.retain(|level| *level < heading.level);
            levels.push(heading.level);
            let title = (heading.title.clone(), String::new());
            self.add(levels.len(), title, Some(Spot::Heading(index)));
        }
    }

    fn tags(&mut self, tags: &[String]) {
        self.section(TAGS, "태그", tags.len(), "없음");
        for tag in tags {
            let spot = Spot::Pick(Pick::Tag(tag.clone()));
            self.add(1, (format!("#{tag}"), String::new()), Some(spot));
        }
    }

    fn properties(&mut self, note: &Note) {
        let properties = &note.study.meta.properties;
        self.section(PROPERTIES, "속성", properties.len(), "없음");
        let mut room = MAX_VALUES;
        for property in properties {
            let name = &property.name;
            if let Value::List(items) = &property.value {
                let titles = (name.clone(), items.len().to_string());
                self.add(1, titles, Some(Spot::Fold));
                for item in items.iter().take(room) {
                    self.add(2, (item.clone(), String::new()), Some(value(name, item)));
                }
                self.rest(2, items.len().saturating_sub(room));
                room = room.saturating_sub(items.len());
                continue;
            }
            let text = property.value.to_string();
            if name.is_empty() {
                self.add(1, (text, String::new()), None);
            } else {
                let spot = value(name, &text);
                self.add(1, (name.clone(), text), Some(spot));
            }
        }
    }
}

fn value(name: &str, text: &str) -> Spot {
    let mut link = None;
    if let Ok(document) = parse(text) {
        document.visit(&mut |part| {
            if let kestrel_md::Part::Inline(inline) = part
                && let Span::Wiki { note, place, .. } = &inline.span
            {
                link.get_or_insert_with(|| Pick::Note {
                    note: note.clone(),
                    place: place.clone().unwrap_or_default(),
                });
            }
        });
    }
    link.map_or_else(|| Spot::Value(name.to_owned(), text.to_owned()), Spot::Pick)
}

impl Context {
    pub(super) fn new() -> Result<Self> {
        Ok(Self {
            tree: Tree::new(&[])?,
            spots: HashMap::new(),
            shape: None,
            folds: FOLDS,
        })
    }

    fn list(&mut self, rows: Rows, same: bool) -> Result<()> {
        refold(&mut self.tree, &rows.rows, !same, &mut self.folds)?;
        self.spots = rows.spots;
        Ok(())
    }
}

impl Shell {
    pub(super) fn list_context(&mut self, measure: &dyn Measure) -> Result<()> {
        if let Some(notes) = &mut self.notes {
            notes.seek(self.tabs.selected(), Instant::now());
        }
        self.read_near();
        let shown = self.notes.as_ref().zip(self.note());
        let agent = self.notes.as_ref().zip(self.talking_to());
        let shape = match (shown, agent) {
            (Some((notes, note)), _) => {
                let (subject, parsed) = note.shape();
                Some(Shape {
                    subject,
                    versions: (parsed, notes.version, self.projects.ledger_version()),
                    crew: self.projects.crew_of(&notes.agents_of(&note.path)),
                })
            }
            (None, Some((notes, agent))) => self.projects.id(agent.id).map(|subject| Shape {
                subject,
                versions: (0, notes.version, 0),
                crew: Vec::new(),
            }),
            (None, None) => None,
        };
        if shape == self.context.shape {
            return Ok(());
        }
        let mut rows = Rows {
            rows: Vec::new(),
            spots: HashMap::new(),
            next: 0,
            room: Some(MAX_BYTES),
        };
        if let Some((notes, note)) = shown {
            if let Some(docket) = self.docket() {
                rows.ledger(&docket);
            }
            rows.crew(shape.as_ref().map_or(&[], |shape| &shape.crew));
            rows.backlinks(notes, note);
            rows.mentions(notes, note);
            rows.outline(&note.study.outline);
            rows.tags(&note.study.meta.tags);
            rows.properties(note);
        } else if let Some((notes, agent)) = agent {
            rows.related(notes, &agent.id.to_string());
        }
        let id = |shape: &Option<Shape>| shape.as_ref().map(|shape| shape.subject);
        let same = id(&shape) == id(&self.context.shape);
        self.context.shape = shape;
        self.context.list(rows, same)?;
        let focused = Event::Focus(self.active && self.focus == Area::Records);
        self.context.tree.event(&focused, Rect::ZERO, measure)?;
        Ok(())
    }

    pub(super) fn show_spot(&mut self, id: Id, measure: &dyn Measure) -> Result<()> {
        match self.context.spots.get(&id) {
            Some(Spot::Heading(heading)) => self.go_heading(*heading, measure),
            _ => Ok(()),
        }
    }

    pub(super) fn open_spot(&mut self, id: Id, measure: &dyn Measure) -> Result<()> {
        match self.context.spots.get(&id).cloned() {
            Some(Spot::Heading(heading)) => {
                self.go_heading(heading, measure)?;
                self.move_focus(Area::Page, measure)
            }
            Some(Spot::Note(note)) => self.visit(note, None, measure),
            Some(Spot::Agent(agent)) => self.open_agent(agent, measure).map(drop),
            Some(Spot::Place(note, at)) => self.visit(note, Some(Goal::At(at)), measure),
            Some(Spot::Pick(pick)) => self.follow(Some(pick), measure),
            Some(Spot::Item(start)) => self.ask_judge(start, measure),
            Some(Spot::Value(name, text)) => {
                let hint = format!("{name}: {text}");
                self.show_notes(|notes| notes.with(&name, &text), &hint, measure)
            }
            Some(Spot::Fold) | None => {
                let _ = self.context.tree.toggle(id);
                Ok(())
            }
        }
    }

    pub(super) fn show_tags(&mut self, measure: &dyn Measure) -> Result<()> {
        let tags = self.notes.as_ref().map_or_else(Vec::new, Notes::tags);
        let row = |(id, (tag, count)): (u64, (String, usize))| Row {
            id: Id(id),
            depth: 0,
            title: format!("#{tag}"),
            detail: count.to_string(),
            enabled: true,
        };
        let rows = (TAGS.0 * SHARE..).zip(tags).map(row).collect();
        self.set_palette(Some(Palette::new(rows, "태그 찾기")?), measure)
    }

    pub(super) fn choose(&mut self, id: Id, measure: &dyn Measure) -> Result<()> {
        let rows = self.palette.as_ref().map(|palette| palette.all.iter());
        let tag = rows.into_iter().flatten().find(|row| row.id == id);
        let tag = tag.filter(|_| id.0 / SHARE == TAGS.0);
        let tag = tag.map(|row| row.title.trim_start_matches('#').to_owned());
        let palette = self.palette.as_mut();
        let asked = palette.map(|p| (matches!(p.purpose, Purpose::Open), p.place(id)));
        self.show_palette(false, measure)?;
        match asked {
            Some((_, Some(place))) => return self.put(place, measure),
            Some((false, None)) => return Ok(()),
            _ => {}
        }
        match (tag, u16::try_from(id.0)) {
            (Some(tag), _) => self.show_tagged(&tag, measure),
            (None, Ok(command)) => self.run(command, measure),
            (None, Err(_)) => self.open_note(id, measure).map(drop),
        }
    }

    pub(super) fn show_tagged(&mut self, tag: &str, measure: &dyn Measure) -> Result<()> {
        self.show_notes(|notes| notes.tagged(tag), &format!("#{tag}"), measure)
    }

    pub(super) fn show_notes(
        &mut self,
        find: impl Fn(&Notes) -> Vec<Row>,
        what: &str,
        measure: &dyn Measure,
    ) -> Result<()> {
        let rows = self.notes.as_ref().map_or_else(Vec::new, find);
        let hint = format!("{} · 노트 {}개", shorten(what), rows.len());
        self.set_palette(Some(Palette::new(rows, &hint)?), measure)
    }
}
