use super::{
    Notes,
    lookout::{Ask, Quick},
};
use kestrel_search::{Filter, Index, Query};
use kestrel_ui::Row;
use kestrel_vault::{Entry, Task, excerpt, fold, templates};
use std::collections::HashSet;

pub(crate) const MAX_PLACES: usize = 50;
const MAX_LINES: usize = 3;
pub(super) const MAX_READ: usize = 4 << 20;

#[derive(Debug)]
pub(super) struct Request {
    pub(super) query: Query,
    pub(super) within: Option<HashSet<String>>,
}

pub(crate) struct Place {
    pub(crate) path: String,
    pub(crate) lines: Vec<(usize, String)>,
    pub(crate) more: usize,
}

pub(crate) struct Answer {
    pub(crate) places: Vec<Place>,
    pub(crate) count: usize,
    pub(crate) grown: bool,
    pub(crate) full: bool,
}

#[derive(Default)]
pub(super) struct Finding {
    pub(super) words: Index,
    next: Option<Request>,
    busy: bool,
    wanted: bool,
    answer: Option<Answer>,
}

impl Finding {
    pub(super) const fn is_busy(&self) -> bool {
        self.busy
    }
}

impl Place {
    pub(super) fn new(path: &str, text: &str, marks: Vec<usize>, most: usize) -> Self {
        let (mut line, mut seen) = (0, None);
        let mut place = Self {
            path: path.to_owned(),
            lines: Vec::new(),
            more: 0,
        };
        for at in marks {
            let passed = text.get(line..at).unwrap_or_default();
            line += passed.rfind(['\n', '\r']).map_or(0, |end| end + 1);
            if seen.replace(line) == Some(line) {
                continue;
            }
            if place.lines.len() < most {
                place.lines.push((at, excerpt(text, line, at)));
            } else {
                place.more += 1;
            }
        }
        place
    }
}

pub(super) fn answer(
    words: &Index,
    read: &dyn Fn(&str) -> Option<String>,
    request: &Request,
) -> Answer {
    let within = request.within.as_ref();
    let found = words.find(&request.query, &|path| {
        within.is_none_or(|paths| paths.contains(path))
    });
    let mut room = MAX_READ;
    let place = |path: &&str| {
        let text = read(path).filter(|text| text.len() <= room);
        let text = text.unwrap_or_default();
        room -= text.len();
        Place::new(path, &text, request.query.marks(&text), MAX_LINES)
    };
    Answer {
        places: found.names.iter().take(MAX_PLACES).map(place).collect(),
        count: found.names.len(),
        grown: found.grown,
        full: words.is_full(),
    }
}

impl Notes {
    pub(super) fn within(&self, filters: &[Filter]) -> Option<HashSet<String>> {
        let paths = |entries: Vec<&Entry>| -> HashSet<String> {
            entries
                .into_iter()
                .map(|entry| entry.path.clone())
                .collect()
        };
        let allowed = |filter: &Filter| match filter {
            Filter::Tag(tag) => paths(self.index.tagged(tag)),
            Filter::Property(name, text) => paths(self.index.with(name, text)),
            Filter::Path(part) => {
                let part = fold(part);
                let inside = |entry: &&Entry| fold(&entry.path).contains(&part);
                paths(self.index.notes().filter(inside).collect())
            }
        };
        let both = |a: HashSet<String>, b: HashSet<String>| &a & &b;
        filters.iter().map(allowed).reduce(both)
    }

    pub(crate) fn ask(&mut self, text: &str) {
        self.ask_within(text, None);
    }
    pub(super) fn ask_within(&mut self, text: &str, scope: Option<HashSet<String>>) {
        let query = Query::parse(text);
        let within = match (scope, self.within(query.filters())) {
            (Some(a), Some(b)) => Some(&a & &b),
            (a, b) => a.or(b),
        };
        self.finding.next = None;
        self.finding.wanted = false;
        self.finding.answer = None;
        if query.has_words() {
            self.finding.next = Some(Request { query, within });
            self.ask_next();
        } else if let Some(within) = within {
            let notes = self.index.notes().map(|entry| &entry.path);
            let places = notes.filter(|path| within.contains(*path));
            let places = places.take(MAX_PLACES);
            let places = places.map(|path| Place::new(path, "", Vec::new(), 0));
            self.finding.answer = Some(Answer {
                places: places.collect(),
                count: within.len(),
                grown: false,
                full: false,
            });
        }
    }

    fn ask_next(&mut self) {
        if self.finding.busy {
            return;
        }
        let Some(request) = self.finding.next.take() else {
            return;
        };
        if let Some(lookout) = &mut self.lookout {
            self.finding.busy = lookout.ask(Ask::Quick(Quick::Find(request)));
            self.finding.wanted = true;
        } else {
            let read = |path: &str| self.store.read(path).ok();
            self.finding.answer = Some(answer(&self.finding.words, &read, &request));
        }
    }

    pub(super) fn answered(&mut self, answer: Answer) {
        self.finding.busy = false;
        self.finding.answer = self.finding.wanted.then_some(answer);
        self.ask_next();
    }

    pub(crate) fn tasks(&self, text: &str) -> Vec<(Row, Vec<&Task>)> {
        let query = Query::parse(text);
        let within = self.within(query.filters());
        let drafts = templates(self.index.entries()).map(|entry| &entry.path);
        let drafts: HashSet<&String> = drafts.collect();
        let mut found = Vec::new();
        for (entry, tasks) in self.index.tasks() {
            let path = &entry.path;
            if drafts.contains(path) || within.as_ref().is_some_and(|paths| !paths.contains(path)) {
                continue;
            }
            let fits = |task: &&Task| query.fits(&format!("{}\n{}", entry.title, task.text));
            let tasks: Vec<&Task> = tasks.iter().filter(fits).collect();
            let row = self.place_row(path).filter(|_| !tasks.is_empty());
            found.extend(row.map(|row| (row, tasks)));
        }
        found
    }

    pub(crate) fn answer(&mut self) -> Option<Answer> {
        self.finding.answer.take()
    }
}
