use crate::{Entry, Error, Kind, Meta, Result, Stamp, Vault};
use std::collections::HashMap;

pub const MAX_INDEX_BYTES: usize = 256 << 20;
pub const MAX_INDEXED_NOTE_BYTES: u64 = 1 << 20;

#[derive(Debug)]
pub struct Watch {
    vault: Vault,
    entries: Vec<Entry>,
    seen: HashMap<String, (Stamp, usize)>,
    room: usize,
}

impl Watch {
    pub fn new(vault: Vault) -> Self {
        Self::with_room(vault, MAX_INDEX_BYTES)
    }

    pub(crate) fn with_room(vault: Vault, room: usize) -> Self {
        Self {
            vault,
            entries: Vec::new(),
            seen: HashMap::new(),
            room,
        }
    }

    pub const fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn look(&mut self, found: &mut dyn FnMut(&str, Option<Meta>) -> bool) -> Result<bool> {
        let entries = self.vault.scan()?;
        let changed = entries != self.entries;
        if changed {
            self.entries = entries;
            let mut seen = HashMap::with_capacity(self.seen.len());
            for entry in &self.entries {
                seen.extend(self.seen.remove_entry(&entry.path));
            }
            self.room += self.seen.values().map(|(_, size)| size).sum::<usize>();
            self.seen = seen;
        }
        let notes = self.entries.iter().filter(|e| e.kind == Kind::Note);
        let paths: Vec<String> = notes.map(|entry| entry.path.clone()).collect();
        for path in paths {
            if !self.check(&path, false, found) {
                break;
            }
        }
        Ok(changed)
    }

    pub fn look_at(
        &mut self,
        path: &str,
        found: &mut dyn FnMut(&str, Option<Meta>) -> bool,
    ) -> bool {
        self.check(path, true, found)
    }

    fn check(
        &mut self,
        path: &str,
        again: bool,
        found: &mut dyn FnMut(&str, Option<Meta>) -> bool,
    ) -> bool {
        let Ok(stamp) = self.vault.stamp(path) else {
            return true;
        };
        let known = self.seen.get(path);
        if !again && known.is_some_and(|(seen, _)| *seen == stamp) {
            return true;
        }
        let text = if stamp.len > MAX_INDEXED_NOTE_BYTES {
            Err(Error::Limit("note bytes"))
        } else {
            self.vault.read(path)
        };
        let meta = match text {
            Ok(text) => Some(Meta::read(path, &text)),
            Err(Error::NotText | Error::Limit(_)) => None,
            Err(_) => return true,
        };
        let room = self.room + known.map_or(0, |(_, size)| *size);
        let meta = meta.filter(|meta| meta.size() <= room);
        let size = meta.as_ref().map_or(0, Meta::size);
        self.room = room - size;
        self.seen.insert(path.to_owned(), (stamp, size));
        found(path, meta)
    }
}
