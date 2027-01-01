use super::Notes;
use kestrel_ui::Row;
use kestrel_vault::{Entry, Value, fold};
use std::collections::HashSet;

const OWNER: &str = "agent";

pub(crate) struct Room<'a> {
    pub(crate) project: &'a str,
    pub(crate) space: &'a str,
    pub(crate) branch: Option<&'a str>,
}

impl Notes {
    pub(super) fn known(&self, path: &str, name: &str) -> Option<String> {
        let mut known = self.index.meta(path)?.properties.iter();
        match &known.find(|property| property.name == name)?.value {
            Value::List(_) | Value::Empty => None,
            value => Some(fold(&value.to_string())),
        }
    }

    fn joined(&self, path: &str) -> HashSet<&str> {
        let to = self.index.links_from(path).into_iter();
        let from = self.index.links_to(path).into_iter();
        let all = to.chain(from.map(|(entry, _)| entry));
        all.map(|entry| entry.path.as_str()).collect()
    }

    fn told(&self, wanted: impl Fn(&Entry) -> bool) -> Vec<Row> {
        let notes = self.index.notes().filter(|entry| wanted(entry));
        notes
            .filter_map(|entry| self.place_row(&entry.path))
            .collect()
    }

    pub(crate) fn of_agent(&self, agent: &str) -> Vec<Row> {
        let own = self.index.with(OWNER, agent).into_iter();
        let own: HashSet<&str> = own.map(|entry| entry.path.as_str()).collect();
        let near: HashSet<&str> = own.iter().flat_map(|path| self.joined(path)).collect();
        let mut notes = self.told(|entry| own.contains(&*entry.path));
        notes.extend(self.told(|entry| {
            let path = entry.path.as_str();
            near.contains(path) && !own.contains(path)
        }));
        notes
    }

    pub(crate) fn agents_of(&self, path: &str) -> HashSet<String> {
        let near = self.joined(path).into_iter().chain([path]);
        near.filter_map(|path| self.known(path, OWNER)).collect()
    }

    pub(crate) fn of_room(&self, room: &Room<'_>) -> Vec<Row> {
        let is = |entry: &Entry, name: &str, wanted: &str| {
            self.known(&entry.path, name).as_deref() == Some(&*fold(wanted))
        };
        self.told(|entry| {
            let here = is(entry, "space", room.space);
            let there = room
                .branch
                .is_some_and(|branch| is(entry, "branch", branch));
            is(entry, "project", room.project) && (here || there)
        })
    }
}
