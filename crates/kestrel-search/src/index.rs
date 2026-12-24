use crate::query::{END, Group, Query, Unit, Want};
use crate::tokens::{Token, pieces};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

pub const MAX_BYTES: usize = 256 << 20;
const MAX_SPOTS: usize = 4 << 20;
const KEY_BYTES: usize = 128;
const SLACK: u64 = 10_000;
const NOTE_SHIFT: u32 = 32;
const PLACE: u64 = (1 << NOTE_SHIFT) - 1;
const TITLE_WEIGHT: f64 = 3.0;
const SATURATION: f64 = 1.2;
const LENGTH_SHARE: f64 = 0.75;

#[derive(Debug, Default)]
struct Spots {
    bytes: Vec<u8>,
    last: u64,
}

struct Reading<'a> {
    bytes: std::slice::Iter<'a, u8>,
    last: u64,
}

fn write(bytes: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        bytes.push((value & 0x7F) as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
}

impl Spots {
    fn push(&mut self, spot: u64) {
        let (note, last) = (spot >> NOTE_SHIFT, self.last >> NOTE_SHIFT);
        if note == last {
            write(&mut self.bytes, (spot - self.last) << 1);
        } else {
            write(&mut self.bytes, (spot & PLACE) << 1 | 1);
            write(&mut self.bytes, note - last);
        }
        self.last = spot;
    }

    fn iter(&self) -> Reading<'_> {
        Reading {
            bytes: self.bytes.iter(),
            last: 0,
        }
    }
}

impl Reading<'_> {
    fn value(&mut self) -> Option<u64> {
        let (mut value, mut shift) = (0, 0);
        loop {
            let byte = u64::from(*self.bytes.next()?);
            value |= (byte & 0x7F) << shift;
            if byte < 0x80 {
                return Some(value);
            }
            shift += 7;
        }
    }
}

impl Iterator for Reading<'_> {
    type Item = u64;

    fn next(&mut self) -> Option<u64> {
        let value = self.value()?;
        self.last = if value & 1 == 0 {
            self.last + (value >> 1)
        } else {
            ((self.last >> NOTE_SHIFT) + self.value()?) << NOTE_SHIFT | value >> 1
        };
        Some(self.last)
    }
}

#[derive(Debug)]
struct Note {
    name: String,
    title: u64,
    body: u64,
    live: bool,
}

#[derive(Debug, Clone, Copy)]
struct Hits {
    note: usize,
    title: f64,
    body: f64,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found<'a> {
    pub names: Vec<&'a str>,
    pub grown: bool,
}

#[derive(Debug)]
pub struct Index {
    pairs: HashMap<(char, char), Spots>,
    words: HashMap<String, Spots>,
    notes: Vec<Note>,
    places: HashMap<String, usize>,
    size: usize,
    dead: u64,
    titles: u64,
    bodies: u64,
    room: usize,
}

impl Default for Index {
    fn default() -> Self {
        Self::with_room(MAX_BYTES)
    }
}

fn merged(lists: &[&Spots]) -> Vec<u64> {
    let most = lists.iter().map(|spots| spots.bytes.len()).sum::<usize>();
    let mut merged = Vec::with_capacity(most.min(MAX_SPOTS));
    let spots = lists.iter().flat_map(|spots| spots.iter());
    merged.extend(spots.take(MAX_SPOTS));
    if lists.len() > 1 {
        merged.sort();
    }
    merged
}

fn followed(spots: &mut Vec<u64>, after: usize, next: impl Iterator<Item = u64>) {
    let mut next = next.peekable();
    spots.retain(|spot| {
        let wanted = spot + after as u64;
        while next.next_if(|spot| *spot < wanted).is_some() {}
        next.peek() == Some(&wanted)
    });
}

fn rate(hits: f64, length: u64, average: f64) -> f64 {
    let long = 1.0 - LENGTH_SHARE + LENGTH_SHARE * length as f64 / average;
    hits * (SATURATION + 1.0) / (hits + SATURATION * long)
}

impl Index {
    pub(crate) fn with_room(room: usize) -> Self {
        Self {
            pairs: HashMap::new(),
            words: HashMap::new(),
            notes: Vec::new(),
            places: HashMap::new(),
            size: 0,
            dead: 0,
            titles: 0,
            bodies: 0,
            room,
        }
    }

    pub const fn is_full(&self) -> bool {
        self.size >= self.room
    }

    pub fn put(&mut self, name: &str, title: &str, text: &str) -> bool {
        self.remove(name);
        self.tidy();
        if self.is_full() {
            return false;
        }
        self.places.insert(name.to_owned(), self.notes.len());
        let first = (self.notes.len() as u64 + 1) << NOTE_SHIFT;
        let title = self.add(title, first);
        let body = self.add(text, first + title + 1);
        self.titles += title;
        self.bodies += body;
        self.notes.push(Note {
            name: name.to_owned(),
            title,
            body,
            live: true,
        });
        true
    }

    fn add(&mut self, text: &str, first: u64) -> u64 {
        let mut spot = first;
        let mut open = None;
        for piece in pieces(text) {
            let letter = match piece.token {
                Token::Letter(letter) => Some(letter),
                Token::Word(_) => None,
            };
            if let Some((before, at)) = open.take() {
                let next = letter.filter(|_| piece.joined).unwrap_or(END);
                self.pair((before, next), at);
            }
            match piece.token {
                Token::Letter(letter) => open = Some((letter, spot)),
                Token::Word(word) => self.word(word, spot),
            }
            spot += 1;
        }
        if let Some((last, at)) = open {
            self.pair((last, END), at);
        }
        spot - first
    }

    fn pair(&mut self, pair: (char, char), spot: u64) {
        self.size += Self::record(self.pairs.entry(pair), spot, 0);
    }

    fn word(&mut self, word: String, spot: u64) {
        let len = word.len();
        self.size += Self::record(self.words.entry(word), spot, len);
    }

    fn record<K>(entry: Entry<'_, K, Spots>, spot: u64, extra: usize) -> usize {
        let (spots, cost) = match entry {
            Entry::Occupied(known) => (known.into_mut(), 0),
            Entry::Vacant(new) => (new.insert(Spots::default()), KEY_BYTES + extra),
        };
        let before = spots.bytes.len();
        spots.push(spot);
        cost + spots.bytes.len() - before
    }

    pub fn remove(&mut self, name: &str) {
        let place = self.places.remove(name);
        if let Some(note) = place.and_then(|place| self.notes.get_mut(place)) {
            note.live = false;
            self.dead += note.title + note.body;
            self.titles -= note.title;
            self.bodies -= note.body;
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        let gone: Vec<String> = self
            .places
            .keys()
            .filter(|name| !keep(name))
            .cloned()
            .collect();
        gone.iter().for_each(|name| self.remove(name));
        self.tidy();
    }

    fn tidy(&mut self) {
        let live = self.titles + self.bodies;
        let spare = if self.is_full() {
            live / 8
        } else {
            live + SLACK
        };
        if self.dead <= spare {
            return;
        }
        let mut moved = vec![0; self.notes.len() + 1];
        let notes = std::mem::take(&mut self.notes);
        for (note, moved) in notes.into_iter().zip(moved.iter_mut().skip(1)) {
            if note.live {
                self.places.insert(note.name.clone(), self.notes.len());
                self.notes.push(note);
                *moved = self.notes.len() as u64;
            }
        }
        let mut size = 0;
        let mut keep = |spots: &mut Spots, key: usize| {
            let mut kept = Spots::default();
            for spot in spots.iter() {
                let note = moved.get((spot >> NOTE_SHIFT) as usize).copied();
                if let Some(note) = note.filter(|note| *note > 0) {
                    kept.push(note << NOTE_SHIFT | spot & PLACE);
                }
            }
            kept.bytes.shrink_to_fit();
            *spots = kept;
            let used = !spots.bytes.is_empty();
            size += usize::from(used) * (key + spots.bytes.len());
            used
        };
        self.pairs.retain(|_, spots| keep(spots, KEY_BYTES));
        self.words
            .retain(|word, spots| keep(spots, KEY_BYTES + word.len()));
        self.size = size;
        self.dead = 0;
    }

    fn lists(&self, unit: &Unit) -> Vec<&Spots> {
        match unit {
            Unit::Pair(Want::Is(first), Want::Is(second)) => {
                self.pairs.get(&(*first, *second)).into_iter().collect()
            }
            Unit::Pair(first, second) => {
                let fits = |(a, b): &(char, char)| first.fits(*a) && second.fits(*b);
                let pairs = self.pairs.iter().filter(|(pair, _)| fits(pair));
                pairs.map(|(_, spots)| spots).collect()
            }
            Unit::Word { text, whole: true } => self.words.get(text).into_iter().collect(),
            Unit::Word { text, .. } => {
                let words = self.words.iter().filter(|(word, _)| word.starts_with(text));
                words.map(|(_, spots)| spots).collect()
            }
        }
    }

    fn hits(&self, group: &Group) -> Vec<Hits> {
        let mut spots = Vec::new();
        for (after, unit) in group {
            let lists = self.lists(unit);
            match lists.as_slice() {
                lists if *after == 0 => spots = merged(lists),
                _ if spots.is_empty() => break,
                [one] => followed(&mut spots, *after, one.iter().take(MAX_SPOTS)),
                lists => followed(&mut spots, *after, merged(lists).into_iter()),
            }
        }
        let mut hits: Vec<Hits> = Vec::new();
        for spot in spots {
            let number = (spot >> NOTE_SHIFT) as usize - 1;
            let Some(note) = self.notes.get(number).filter(|note| note.live) else {
                continue;
            };
            if hits.last().is_none_or(|hits| hits.note != number) {
                hits.push(Hits {
                    note: number,
                    title: 0.0,
                    body: 0.0,
                });
            }
            if let Some(hits) = hits.last_mut() {
                let titled = spot & PLACE < note.title;
                *(if titled {
                    &mut hits.title
                } else {
                    &mut hits.body
                }) += 1.0;
            }
        }
        hits
    }

    pub fn find(&self, query: &Query, within: &dyn Fn(&str) -> bool) -> Found<'_> {
        let Some((last, first)) = query.groups.split_last() else {
            return Found::default();
        };
        let first: Vec<_> = first.iter().map(|group| self.hits(group)).collect();
        if first.iter().any(Vec::is_empty) {
            return Found::default();
        }
        let grown = query.typed.iter().map(|last| (last, true));
        let mut found = [(last, false)].into_iter().chain(grown);
        let found = found.find_map(|(last, grown)| {
            let names = self.rank(&first, &self.hits(last), within);
            (!names.is_empty()).then_some(Found { names, grown })
        });
        found.unwrap_or_default()
    }

    fn rank(&self, first: &[Vec<Hits>], last: &[Hits], within: &dyn Fn(&str) -> bool) -> Vec<&str> {
        let count = self.places.len() as f64;
        let titles = (self.titles as f64 / count).max(1.0);
        let bodies = (self.bodies as f64 / count).max(1.0);
        let mut scores = vec![(0, 0.0); self.notes.len()];
        for hits in first.iter().map(Vec::as_slice).chain([last]) {
            let rare = (1.0 + (count - hits.len() as f64 + 0.5) / (hits.len() as f64 + 0.5)).ln();
            for one in hits {
                if let Some((note, (groups, score))) =
                    self.notes.get(one.note).zip(scores.get_mut(one.note))
                {
                    let title = rate(one.title, note.title, titles);
                    *groups += 1;
                    *score += rare * (TITLE_WEIGHT * title + rate(one.body, note.body, bodies));
                }
            }
        }
        let scored = self.notes.iter().zip(scores);
        let whole = scored.filter(|(_, (groups, _))| *groups == first.len() + 1);
        let whole = whole.map(|(note, (_, score))| (note.name.as_str(), score));
        let mut found: Vec<_> = whole.filter(|(name, _)| within(name)).collect();
        found.sort_by(|(a, x), (b, y)| y.total_cmp(x).then_with(|| a.cmp(b)));
        found.into_iter().map(|(name, _)| name).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(index: &Index, query: &str) -> usize {
        let query = Query::parse(&format!("{query} "));
        index.find(&query, &|_| true).names.len()
    }

    #[test]
    fn a_full_index_refuses_notes_until_others_leave() {
        let mut index = Index::with_room(4_000);
        let text = "가나다라 마바사 아자차카 word ".repeat(20);
        let taken = (0..100).take_while(|n| index.put(&n.to_string(), "제목", &text));
        let taken = taken.count();
        assert!((2..100).contains(&taken), "{taken}");
        assert!(index.is_full() && !index.put("새 노트", "제목", "새 글"));
        assert_eq!(
            (found(&index, "아자차카"), found(&index, "새 글")),
            (taken, 0)
        );
        index.retain(|name| name == "0");
        assert!(index.put("새 노트", "제목", "새 글") && !index.is_full());
        assert_eq!((found(&index, "아자차카"), found(&index, "새 글")), (1, 1));
    }

    #[test]
    fn a_note_saved_again_and_again_does_not_grow_the_index() {
        let mut index = Index::default();
        let text = "가나다라 마바사 아자차카 word ".repeat(100);
        assert!(index.put("그대로", "제목", &text) && index.put("고침", "제목", &text));
        let first = index.size;
        for n in 0..200 {
            assert!(index.put("고침", "제목", &format!("{text}{n}번째")));
        }
        assert!(index.size < first * 20, "{first} {}", index.size);
        assert_eq!((found(&index, "word"), found(&index, "199번째")), (2, 1));
        assert_eq!(found(&index, "198번째"), 0);
        index.room = 0;
        index.retain(|_| false);
        assert_eq!((found(&index, "word"), index.notes.len()), (0, 0));
        assert_eq!(
            (index.size, index.pairs.len(), index.words.len()),
            (0, 0, 0)
        );
    }

    #[test]
    fn places_far_apart_come_back_as_they_were() {
        let spots = [
            1 << NOTE_SHIFT,
            (1 << NOTE_SHIFT) + 1,
            (1 << NOTE_SHIFT) + 200,
            (2 << NOTE_SHIFT) + 1_048_576,
            (50_000 << NOTE_SHIFT) + 3,
            (50_000 << NOTE_SHIFT) + PLACE,
        ];
        let mut kept = Spots::default();
        spots.iter().for_each(|spot| kept.push(*spot));
        assert_eq!(kept.iter().collect::<Vec<_>>(), spots);
    }
}
