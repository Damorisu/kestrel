use crate::meta::{Link, Meta, Target, Task, fold, note_key};
use crate::path::{split, stem};
use crate::scan::natural_cmp;
use crate::{Entry, Kind};
use kestrel_md::Value;
use std::collections::{HashMap, HashSet};

pub const MAX_LISTED_TAGS: usize = 10_000;
const TAG_LEVELS: usize = 8;

#[derive(Debug, Default)]
pub(crate) struct Names {
    paths: HashMap<String, usize>,
    titles: HashMap<String, usize>,
}

impl Names {
    pub(crate) fn new<'a>(notes: impl Iterator<Item = (usize, &'a str)>) -> Self {
        let mut names = Self::default();
        for (note, path) in notes {
            let title = fold(stem(split(path).1));
            names.titles.entry(title).or_insert(note);
            names.paths.entry(note_key(path)).or_insert(note);
        }
        names
    }

    pub(crate) fn at(&self, target: &Target) -> Option<usize> {
        let note = match target {
            Target::Path(path) => self.paths.get(path),
            Target::Name(name) => self.paths.get(name).or_else(|| self.titles.get(name)),
        };
        note.copied()
    }
}

#[derive(Debug, Default)]
pub struct Index {
    entries: Vec<Entry>,
    names: Names,
    notes: HashMap<String, Meta>,
}

impl Index {
    pub fn list(&mut self, entries: Vec<Entry>) -> bool {
        if entries == self.entries {
            return false;
        }
        let notes = entries.iter().enumerate();
        let notes = notes.filter(|(_, entry)| entry.kind == Kind::Note);
        let notes = notes.map(|(index, entry)| (index, entry.path.as_str()));
        self.names = Names::new(notes.clone());
        let listed: HashSet<&str> = notes.map(|(_, path)| path).collect();
        self.notes.retain(|path, _| listed.contains(path.as_str()));
        self.entries = entries;
        true
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn notes(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.kind == Kind::Note)
    }

    pub fn exact(&self, path: &str) -> Option<&Entry> {
        self.placed(path).filter(|entry| entry.path == path)
    }

    pub fn unread(&self) -> impl Iterator<Item = &Entry> {
        self.notes().filter(|e| !self.notes.contains_key(&e.path))
    }

    pub fn put(&mut self, path: &str, meta: Option<Meta>) -> bool {
        let meta = meta.unwrap_or_default();
        let changed = self.notes.get(path).unwrap_or(&Meta::default()) != &meta;
        self.notes.insert(path.to_owned(), meta);
        changed
    }

    fn at(&self, target: &Target) -> Option<&Entry> {
        self.entries.get(self.names.at(target)?)
    }

    pub fn named(&self, name: &str) -> Option<&Entry> {
        self.at(&Target::Name(note_key(name)))
    }

    pub fn placed(&self, path: &str) -> Option<&Entry> {
        self.at(&Target::Path(note_key(path)))
    }

    pub fn links_to(&self, path: &str) -> Vec<(&Entry, Vec<&Link>)> {
        let (key, title) = (note_key(path), note_key(split(path).1));
        let ways = [
            Target::Path(key.clone()),
            Target::Name(key),
            Target::Name(title),
        ];
        let ways = ways.map(|way| self.at(&way).filter(|e| e.path == path).map(|_| way));
        let others = self.notes().filter(|entry| entry.path != path);
        let linking = others.filter_map(|entry| {
            let links = self.notes.get(&entry.path)?.links.iter();
            let here = |link: &&Link| ways.iter().flatten().any(|way| *way == link.target);
            let mut links: Vec<_> = links.filter(here).collect();
            links.dedup_by_key(|link| link.line);
            (!links.is_empty()).then_some((entry, links))
        });
        linking.collect()
    }

    pub fn tasks(&self) -> impl Iterator<Item = (&Entry, &[Task])> {
        self.notes().filter_map(|entry| {
            let tasks = &self.notes.get(&entry.path)?.tasks;
            (!tasks.is_empty()).then_some((entry, tasks.as_slice()))
        })
    }

    pub fn meta(&self, path: &str) -> Option<&Meta> {
        self.notes.get(path)
    }

    pub fn links_from(&self, path: &str) -> Vec<&Entry> {
        let links = self.notes.get(path).map(|meta| meta.links.iter());
        let links = links.into_iter().flatten();
        let mut seen = HashSet::new();
        let entries = links.filter_map(|link| self.at(&link.target));
        entries
            .filter(|entry| entry.path != path && seen.insert(&entry.path))
            .collect()
    }

    fn having(&self, wanted: impl Fn(&Meta) -> bool) -> Vec<&Entry> {
        let has = |entry: &&Entry| self.notes.get(&entry.path).is_some_and(&wanted);
        self.notes().filter(has).collect()
    }

    pub fn tagged(&self, tag: &str) -> Vec<&Entry> {
        let tag = fold(tag.trim_matches('/'));
        self.having(|meta| {
            let mut tags = meta.tags.iter().map(|own| fold(own));
            tags.any(|own| {
                let rest = own.strip_prefix(tag.as_str());
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
    }

    pub fn with(&self, name: &str, text: &str) -> Vec<&Entry> {
        let (name, text) = (fold(name), fold(text));
        self.having(|meta| {
            let mut own = meta.properties.iter().filter(|p| fold(&p.name) == name);
            own.any(|property| match &property.value {
                Value::List(items) => items.iter().any(|item| fold(item) == text),
                value => fold(&value.to_string()) == text,
            })
        })
    }

    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut found: HashMap<String, (String, usize)> = HashMap::new();
        for meta in self.notes().filter_map(|e| self.notes.get(&e.path)) {
            let mut counted = HashSet::new();
            for tag in &meta.tags {
                let ends = tag.match_indices('/').map(|(at, _)| at);
                for end in ends.take(TAG_LEVELS).chain([tag.len()]) {
                    let part = tag.get(..end).unwrap_or_default();
                    let key = fold(part);
                    if !counted.insert(key.clone()) {
                        continue;
                    }
                    if let Some((_, count)) = found.get_mut(&key) {
                        *count += 1;
                    } else if found.len() < MAX_LISTED_TAGS {
                        found.insert(key, (part.to_owned(), 1));
                    }
                }
            }
        }
        let mut found: Vec<_> = found.into_iter().collect();
        found.sort_unstable_by(|(a, _), (b, _)| natural_cmp(a, b).then_with(|| a.cmp(b)));
        found.into_iter().map(|(_, tag)| tag).collect()
    }
}
