use super::{
    Notes,
    lookout::{Ask, Quick},
};
use kestrel_search::{Filter, Index, Query};
use kestrel_vault::{Entry, excerpt, fold};
use std::collections::HashSet;

pub(crate) const MAX_PLACES: usize = 50;
const MAX_LINES: usize = 3;
const MAX_READ: usize = 4 << 20;

#[derive(Debug)]
pub(super) struct Request {
    pub(super) query: Query,
    pub(super) within: Option<HashSet<String>>,
}

pub(crate) struct Place {
    pub(crate) path: String,
    pub(crate) lines: Vec<(usize, String)>,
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

fn lines(query: &Query, text: &str) -> Vec<(usize, String)> {
    let mut lines: Vec<(usize, String)> = Vec::new();
    let (mut line, mut seen) = (0, None);
    for at in query.marks(text) {
        let passed = text.get(line..at).unwrap_or_default();
        line += passed.rfind(['\n', '\r']).map_or(0, |end| end + 1);
        if seen.replace(line) == Some(line) {
            continue;
        }
        if lines.len() == MAX_LINES {
            break;
        }
        lines.push((at, excerpt(text, line, at)));
    }
    lines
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
        Place {
            path: (*path).to_owned(),
            lines: lines(&request.query, &text),
        }
    };
    Answer {
        places: found.names.iter().take(MAX_PLACES).map(place).collect(),
        count: found.names.len(),
        grown: found.grown,
        full: words.is_full(),
    }
}

impl Notes {
    fn within(&self, filters: &[Filter]) -> Option<HashSet<String>> {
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
        let query = Query::parse(text);
        let within = self.within(query.filters());
        self.finding.next = None;
        self.finding.wanted = false;
        self.finding.answer = None;
        if query.has_words() {
            self.finding.next = Some(Request { query, within });
            self.ask_next();
        } else if let Some(within) = within {
            let notes = self.index.notes().map(|entry| &entry.path);
            let places = notes.filter(|path| within.contains(*path));
            let places = places.take(MAX_PLACES).map(|path| Place {
                path: path.clone(),
                lines: Vec::new(),
            });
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

    pub(crate) fn answer(&mut self) -> Option<Answer> {
        self.finding.answer.take()
    }
}
