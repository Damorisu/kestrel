use super::{SEARCH_TAB, START_TAB, Shell, context::Goal, regions::Area};
use crate::note::{Answer, MAX_PLACES, Notes};
use kestrel_ui::{Edit, EditState, Event, Field, Id, Measure, Rect, Result, Row, Tree, Widget};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_millis(500);
const LINE_SHIFT: u32 = 4;
const HELP: [(&str, &str); 5] = [
    ("낱말 여러 개", "모두 들어 있는 노트"),
    ("\"흐름 화면\"", "이어진 구절"),
    ("tag:회의", "태그"),
    ("path:노트/", "폴더나 이름"),
    ("상태:초안", "속성의 값"),
];

pub(super) struct Finder {
    pub(super) field: Field,
    pub(super) tree: Tree,
    spots: HashMap<Id, (Id, Option<usize>)>,
    texts: u64,
    asked: Instant,
    fresh: bool,
}

fn told(id: usize, title: &str, detail: &str) -> Row {
    Row {
        id: Id(id as u64),
        depth: 0,
        title: title.to_owned(),
        detail: detail.to_owned(),
        enabled: false,
    }
}

fn help() -> Vec<Row> {
    let rows = HELP.iter().enumerate();
    rows.map(|(id, (title, detail))| told(id, title, detail))
        .collect()
}

impl Finder {
    fn new() -> Result<Self> {
        let field = Field::new(Area::SearchField.id(), EditState::default());
        Ok(Self {
            field: field.with_hint("노트 제목과 내용에서 찾기")?,
            tree: Tree::new(&help())?,
            spots: HashMap::new(),
            texts: 0,
            asked: Instant::now(),
            fresh: true,
        })
    }

    fn list(&mut self, answer: &Answer, notes: &Notes) -> Result<()> {
        let detail = match answer.count {
            _ if !notes.indexed => "색인을 만드는 중",
            _ if answer.full => "색인이 가득 차 일부 노트는 찾지 못함",
            _ if answer.grown => "이어질 글자까지 찾음",
            0..=MAX_PLACES => "",
            _ => &format!("가까운 {MAX_PLACES}개"),
        };
        let title = match answer.count {
            0 => "찾은 노트가 없습니다".to_owned(),
            count => format!("노트 {count}개"),
        };
        let mut rows = vec![told(0, &title, detail)];
        self.spots.clear();
        for place in &answer.places {
            let Some(row) = notes.place_row(&place.path) else {
                continue;
            };
            let note = row.id;
            self.spots.insert(note, (note, None));
            rows.push(row);
            for (line, (at, text)) in (1..).zip(&place.lines) {
                let id = Id((note.0 << LINE_SHIFT) + line);
                self.spots.insert(id, (note, Some(*at)));
                rows.push(Row {
                    id,
                    depth: 1,
                    title: text.clone(),
                    detail: String::new(),
                    enabled: true,
                });
            }
        }
        if std::mem::take(&mut self.fresh) {
            self.tree = Tree::new(&rows)?;
            return Ok(());
        }
        self.tree.update(&rows, |_| true)
    }
}

impl Shell {
    pub(super) fn finder(&self) -> Option<&Finder> {
        let shown = self.tabs.selected() == Some(SEARCH_TAB);
        self.finder.as_ref().filter(|_| shown)
    }

    pub(super) fn asking(&self) -> Option<&Finder> {
        let typing = self.focus == Area::SearchField && self.palette.is_none();
        self.finder().filter(|_| typing && !self.is_moving())
    }

    pub(super) fn open_search(&mut self, measure: &dyn Measure) -> Result<()> {
        self.signal(false, measure)?;
        if self.finder.is_none() {
            self.finder = Some(Finder::new()?);
            self.tabs.put(SEARCH_TAB, "검색")?;
        }
        if std::mem::take(&mut self.start) {
            self.tabs.close(START_TAB)?;
        }
        self.tabs.select(SEARCH_TAB)?;
        self.focus = Area::SearchField;
        self.signal(self.active, measure)?;
        self.fill_search(Edit::SelectAll, measure)
    }

    pub(super) fn fill_search(&mut self, edit: Edit, measure: &dyn Measure) -> Result<()> {
        if let Some(finder) = &mut self.finder {
            let edit = Event::Edit(edit);
            finder.field.event(&edit, Rect::ZERO, measure)?;
        }
        Ok(())
    }

    pub(super) fn search(&mut self, fresh: bool) -> Result<()> {
        let Some((finder, notes)) = self.finder.as_mut().zip(self.notes.as_mut()) else {
            return Ok(());
        };
        let state = finder.field.state();
        notes.ask(state.text());
        finder.fresh |= fresh;
        finder.texts = notes.texts;
        finder.asked = Instant::now();
        if state.text().trim().is_empty() {
            finder.tree = Tree::new(&help())?;
            finder.spots.clear();
        }
        self.list_found().map(drop)
    }

    pub(super) fn list_found(&mut self) -> Result<bool> {
        let Some((finder, notes)) = self.finder.as_mut().zip(self.notes.as_mut()) else {
            return Ok(false);
        };
        let Some(answer) = notes.answer() else {
            return Ok(false);
        };
        finder.list(&answer, notes)?;
        Ok(true)
    }

    pub(super) fn keep_found(&mut self, now: Instant) -> Result<()> {
        let texts = self.notes.as_ref().map(|notes| notes.texts);
        let stale = self.finder().is_some_and(|finder| {
            let asked = !finder.field.state().text().trim().is_empty();
            asked && Some(finder.texts) != texts && now >= finder.asked + REFRESH
        });
        if stale { self.search(false) } else { Ok(()) }
    }

    pub(super) fn open_found(&mut self, id: Id, measure: &dyn Measure) -> Result<()> {
        let spots = self.finder.as_ref().map(|finder| &finder.spots);
        match spots.and_then(|spots| spots.get(&id)).copied() {
            Some((note, at)) => self.visit(note, at.map(Goal::At), measure),
            None => Ok(()),
        }
    }
}
