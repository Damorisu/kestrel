use super::context::{Fold, Goal, refold};
use super::{ORGANIZED_TAB, SEARCH_TAB, START_TAB, Shell, TASKS_TAB, regions::Area};
use crate::note::{Answer, MAX_PLACES, Notes, Standing};
use kestrel_proto::Organized;
use kestrel_ui::{Edit, EditState, Event, Field, Id, Measure, Rect, Result, Row, Tree, Widget};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_millis(500);
const LINE_SHIFT: u32 = 23;
const TODO: Id = Id(1);
const DONE: Id = Id(2);
const MAX_TASKS: usize = 5_000;
const GROUPS: [(Id, &str, &[Standing]); 3] = [
    (Id(1), "초안", &[Standing::Draft, Standing::Unknown]),
    (Id(2), "바뀜", &[Standing::Edited, Standing::Altered]),
    (Id(3), "확정함", &[Standing::Kept]),
];
const HELP: [(&str, &str); 5] = [
    ("낱말 여러 개", "모두 들어 있는 노트"),
    ("\"흐름 화면\"", "이어진 구절"),
    ("tag:회의", "태그"),
    ("path:노트/", "폴더나 이름"),
    ("상태:초안", "속성의 값"),
];

pub(super) struct Finder {
    tab: Id,
    pub(super) field: Field,
    pub(super) tree: Tree,
    folds: Vec<Fold>,
    spots: HashMap<Id, (Id, Option<usize>)>,
    listed: Vec<Id>,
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

fn group(id: Id, title: &str, count: usize, notes: &Notes) -> Row {
    let detail = match count {
        0 if !notes.indexed => "찾는 중".to_owned(),
        0 => "없음".to_owned(),
        count => count.to_string(),
    };
    Row {
        enabled: count > 0,
        ..told(id.0 as usize, title, &detail)
    }
}

fn line(note: Id, at: usize) -> Id {
    Id((note.0 << LINE_SHIFT) + 2 + at as u64)
}

fn help() -> Vec<Row> {
    let rows = HELP.iter().enumerate();
    rows.map(|(id, (title, detail))| told(id, title, detail))
        .collect()
}

impl Finder {
    pub(super) fn is(&self, tab: Id) -> bool {
        self.tab == tab
    }

    pub(super) fn notes(&self, notes: &Notes) -> Vec<String> {
        let rows = self.listed.iter().filter_map(|id| notes.entry(*id));
        rows.map(|entry| entry.path.clone()).collect()
    }

    fn new(tab: Id, hint: &str) -> Result<Self> {
        let field = Field::new(Area::SearchField.id(), EditState::default());
        Ok(Self {
            tab,
            field: field.with_hint(hint)?,
            tree: Tree::new(&help())?,
            folds: match tab {
                TASKS_TAB => vec![(TODO, false), (DONE, true)],
                _ => GROUPS.iter().map(|(id, ..)| (*id, false)).collect(),
            },
            spots: HashMap::new(),
            listed: Vec::new(),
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
        self.listed.clear();
        for place in &answer.places {
            let Some(row) = notes.place_row(&place.path) else {
                continue;
            };
            let note = row.id;
            self.spots.insert(note, (note, None));
            self.listed.push(note);
            rows.push(row);
            for (at, text) in &place.lines {
                let id = line(note, *at);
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

    fn list_tasks(&mut self, notes: &Notes) -> Result<()> {
        let found = notes.tasks(self.field.state().text());
        let mut rows = Vec::new();
        self.spots.clear();
        for (section, title, done) in [(TODO, "할 일", false), (DONE, "끝낸 일", true)] {
            let tasks = found.iter().flat_map(|(_, tasks)| tasks);
            let count = tasks.filter(|task| task.done == done).count();
            rows.push(group(section, title, count, notes));
            let mut room = MAX_TASKS;
            for (row, tasks) in &found {
                let note = row.id;
                let tasks = tasks.iter().filter(|task| task.done == done);
                let mut tasks = tasks.take(room).peekable();
                if tasks.peek().is_none() {
                    continue;
                }
                let id = Id((note.0 << LINE_SHIFT) + u64::from(done));
                self.spots.insert(id, (note, None));
                rows.push(Row {
                    id,
                    depth: 1,
                    ..row.clone()
                });
                for task in tasks {
                    let id = line(note, task.at);
                    self.spots.insert(id, (note, Some(task.at)));
                    let title = match task.text.as_str() {
                        "" => "(빈 할 일)",
                        text => text,
                    };
                    rows.push(Row {
                        id,
                        depth: 2,
                        title: title.to_owned(),
                        detail: String::new(),
                        enabled: true,
                    });
                    room -= 1;
                }
            }
            if count > MAX_TASKS {
                let id = Id(section.0 + DONE.0);
                let title = format!("외 {}개", count - MAX_TASKS);
                rows.push(Row {
                    id,
                    depth: 1,
                    title,
                    detail: String::new(),
                    enabled: false,
                });
            }
        }
        self.show(&rows, 2)
    }

    fn list_gathered(&mut self, notes: &Notes, known: Option<&[Organized]>) -> Result<()> {
        let found = notes.all_gathered(self.field.state().text(), known);
        let mut rows = Vec::new();
        self.spots.clear();
        for (id, title, standings) in GROUPS {
            let inside = found
                .iter()
                .filter(|(_, one)| standings.contains(&one.standing));
            let inside: Vec<_> = inside.collect();
            rows.push(group(id, title, inside.len(), notes));
            for (row, one) in inside {
                self.spots.insert(row.id, (row.id, None));
                let detail = match one.standing {
                    Standing::Draft | Standing::Kept => one.form.to_owned(),
                    other => format!("{} · {}", one.form, other.title()),
                };
                rows.push(Row {
                    depth: 1,
                    detail,
                    ..row.clone()
                });
            }
        }
        self.show(&rows, 1)
    }

    fn show(&mut self, rows: &[Row], depth: usize) -> Result<()> {
        let fresh = std::mem::take(&mut self.fresh) || self.tree.selected().is_none();
        refold(&mut self.tree, rows, fresh, &mut self.folds)?;
        let mut open = false;
        let first = rows.iter().find(|row| {
            if row.depth == 0 {
                open = self.tree.is_open(row.id) == Some(true);
            }
            open && row.depth == depth
        });
        match first.filter(|_| fresh) {
            Some(first) => self.tree.show(first.id),
            None => Ok(()),
        }
    }
}

impl Shell {
    pub(super) fn finder(&self) -> Option<&Finder> {
        let shown = self.tabs.selected();
        self.finders.iter().find(|finder| Some(finder.tab) == shown)
    }

    pub(super) fn finder_mut(&mut self) -> Option<&mut Finder> {
        let shown = self.tabs.selected();
        let mut finders = self.finders.iter_mut();
        finders.find(|finder| Some(finder.tab) == shown)
    }

    pub(super) fn asking(&self) -> Option<&Finder> {
        let typing = self.focus == Area::SearchField && self.palette.is_none();
        self.finder().filter(|_| typing && !self.is_moving())
    }

    pub(super) fn open_finder(&mut self, tab: Id, measure: &dyn Measure) -> Result<()> {
        self.signal(false, measure)?;
        if !self.finders.iter().any(|finder| finder.tab == tab) {
            let (title, hint) = match tab {
                TASKS_TAB => ("할 일", "할 일 거르기"),
                ORGANIZED_TAB => ("정리", "제목이나 형태로 거르기"),
                _ => ("검색", "노트 제목과 내용에서 찾기"),
            };
            self.finders.push(Finder::new(tab, hint)?);
            self.tabs.put(tab, title)?;
        }
        if std::mem::take(&mut self.start) {
            self.tabs.close(START_TAB)?;
        }
        self.tabs.select(tab)?;
        self.focus = Area::SearchField;
        self.signal(self.active, measure)?;
        self.fill_search(Edit::SelectAll, measure)?;
        if tab != SEARCH_TAB {
            self.search(false)?;
        }
        Ok(())
    }

    pub(super) fn close_finder(&mut self) -> Option<Id> {
        let tab = self.finder()?.tab;
        self.finders.retain(|finder| finder.tab != tab);
        Some(tab)
    }

    pub(super) fn fill_search(&mut self, edit: Edit, measure: &dyn Measure) -> Result<()> {
        if let Some(finder) = self.finder_mut() {
            let edit = Event::Edit(edit);
            finder.field.event(&edit, Rect::ZERO, measure)?;
        }
        Ok(())
    }

    pub(super) fn search(&mut self, fresh: bool) -> Result<()> {
        let shown = self.tabs.selected();
        let mut finders = self.finders.iter_mut();
        let finder = finders.find(|finder| Some(finder.tab) == shown);
        let Some((finder, notes)) = finder.zip(self.notes.as_mut()) else {
            return Ok(());
        };
        finder.fresh |= fresh;
        finder.texts = notes.texts;
        finder.asked = Instant::now();
        if finder.tab == TASKS_TAB {
            return finder.list_tasks(notes);
        }
        if finder.tab == ORGANIZED_TAB {
            return finder.list_gathered(notes, self.projects.organized());
        }
        let state = finder.field.state();
        notes.ask(state.text());
        if state.text().trim().is_empty() {
            finder.tree = Tree::new(&help())?;
            finder.spots.clear();
            finder.listed.clear();
        }
        self.list_found().map(drop)
    }

    pub(super) fn list_found(&mut self) -> Result<bool> {
        let mut finders = self.finders.iter_mut();
        let finder = finders.find(|finder| finder.tab == SEARCH_TAB);
        let Some((finder, notes)) = finder.zip(self.notes.as_mut()) else {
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
            let blank = finder.field.state().text().trim().is_empty();
            let asked = finder.tab != SEARCH_TAB || !blank;
            asked && Some(finder.texts) != texts && now >= finder.asked + REFRESH
        });
        if stale { self.search(false) } else { Ok(()) }
    }

    pub(super) fn open_found(&mut self, id: Id, measure: &dyn Measure) -> Result<()> {
        let Some(finder) = self.finder_mut() else {
            return Ok(());
        };
        if let Some((note, at)) = finder.spots.get(&id).copied() {
            return self.visit(note, at.map(Goal::At), measure);
        }
        let _ = finder.tree.toggle(id);
        Ok(())
    }
}
