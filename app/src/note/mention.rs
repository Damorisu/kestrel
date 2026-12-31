use super::find::{MAX_READ, Place};
use super::lookout::{Ask, Quick};
use super::{Note, Notes};
use kestrel_md::{Part, Span, parse};
use kestrel_search::{Index, Query};
use kestrel_ui::{Id, Row};
use kestrel_vault::{Entry, split, stem};
use std::collections::HashMap;
use std::ops::Range;
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(2);
const MAX_LINES: usize = 10;

pub(crate) struct Mentions {
    path: String,
    places: Vec<Place>,
    pub(crate) unread: usize,
}

#[derive(Default)]
pub(super) struct Seeking {
    asked: Option<(String, u64, Instant)>,
    busy: bool,
    found: Option<Mentions>,
}

fn marks(query: &Query, text: &str) -> Vec<usize> {
    let mut marks = query.marks(text);
    marks.retain(|at| {
        let before = text.get(..*at).and_then(|text| text.chars().next_back());
        before.is_none_or(|before| !before.is_alphanumeric())
    });
    if marks.is_empty() {
        return marks;
    }
    let Ok(document) = parse(text) else {
        return Vec::new();
    };
    let (mut plain, mut linked): (Vec<Range<usize>>, usize) = (Vec::new(), 0);
    document.visit(&mut |part| {
        let Part::Inline(inline) = part else {
            return;
        };
        match &inline.span {
            Span::Link { .. } | Span::Image { .. } => linked = linked.max(inline.source.end),
            Span::Text(_) if inline.source.start >= linked => plain.push(inline.source.clone()),
            _ => {}
        }
    });
    marks.retain(|at| {
        let next = plain.partition_point(|range| range.start <= *at);
        let last = next.checked_sub(1).and_then(|last| plain.get(last));
        last.is_some_and(|range| range.contains(at))
    });
    marks
}

pub(super) fn mentions(
    words: &Index,
    read: &dyn Fn(&str) -> Option<String>,
    path: String,
) -> Mentions {
    let query = Query::phrase(stem(split(&path).1));
    let found = words.find(&query, &|name| name != path);
    let mut names = found.names.into_iter();
    let (mut places, mut unread, mut room) = (Vec::new(), 0, MAX_READ);
    for name in names.by_ref() {
        let Some(text) = read(name) else {
            continue;
        };
        let Some(left) = room.checked_sub(text.len()) else {
            unread = 1;
            break;
        };
        room = left;
        let place = Place::new(name, &text, marks(&query, &text), MAX_LINES);
        places.extend((!place.lines.is_empty()).then_some(place));
    }
    unread += names.count();
    Mentions {
        path,
        places,
        unread,
    }
}

impl Notes {
    pub(crate) fn seek(&mut self, id: Option<Id>, now: Instant) {
        let Some(path) = self.get(id).map(|note| note.path.clone()) else {
            return;
        };
        let known = |(asked, texts, at): &(String, u64, Instant)| {
            *asked == path && (*texts == self.texts || now < *at + REFRESH)
        };
        let seeking = &self.seeking;
        if !self.indexed || seeking.busy || seeking.asked.as_ref().is_some_and(known) {
            return;
        }
        self.seeking.asked = Some((path.clone(), self.texts, now));
        if let Some(lookout) = &mut self.lookout {
            self.seeking.busy = lookout.ask(Ask::Quick(Quick::Mentions(path)));
        } else {
            let read = |path: &str| self.store.read(path).ok();
            let found = mentions(&self.finding.words, &read, path);
            self.mentioned(found);
        }
    }

    pub(super) fn mentioned(&mut self, found: Mentions) {
        self.seeking.busy = false;
        self.seeking.found = Some(found);
        self.version += 1;
    }

    pub(crate) fn mentions(&self, note: &Note) -> Option<(Vec<(Row, &Place)>, usize)> {
        let found = self.seeking.found.as_ref();
        let found = found.filter(|found| found.path == note.path)?;
        let places: HashMap<&String, &Place> = found
            .places
            .iter()
            .map(|place| (&place.path, place))
            .collect();
        let row = |entry: &Entry| {
            let place = places.get(&entry.path)?;
            Some((self.place_row(&entry.path)?, *place))
        };
        Some((self.index.notes().filter_map(row).collect(), found.unread))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_words_count_as_mentions() {
        for (title, text, expected) in [
            (
                "회의",
                "회의를 연다. (회의록)도 본다.",
                &["회의를", "회의록)도"][..],
            ),
            ("회의", "임시회의와 제2회의, 회 의", &[]),
            (
                "회의",
                "[[회의]] [[자료|회의]] [회의](회의.md) ![회의](a.png) [![회의](a.png) 회의](b.md) \
                 `회의` #회의",
                &[],
            ),
            (
                "회의",
                "```\n회의\n```\n\n# 회의\n\n**회의** 뒤\n\n> 회의",
                &["회의", "회의**", "회의"],
            ),
            (
                "회의",
                "---\n제목: 회의\n---\n| 회의 |\n|---|\n| [[회의]] 회의는 |",
                &["회의", "회의는"],
            ),
            (
                "회의",
                "[회의]: https://example.com/회의\n\nhttps://example.com/회의 <https://example.com/ 회의>",
                &["회의>"],
            ),
            (
                "첫 모임",
                "첫-모임, 첫모임이 첫\n모임",
                &["첫-모임,", "첫모임이", "첫"],
            ),
            (
                "Note",
                "note Notes noted (NOTE) note의",
                &["note", "NOTE)", "note의"],
            ),
            ("2027-01-01", "2027.01.01 12027-01-01", &["2027.01.01"]),
            ("!?", "!?", &[]),
        ] {
            let found = marks(&Query::phrase(title), text);
            let words = found.iter().map(|at| {
                let word = text[*at..].split_whitespace().next();
                word.unwrap_or_default()
            });
            assert_eq!(words.collect::<Vec<_>>(), expected, "{title}: {text}");
        }
    }

    #[test]
    fn notes_left_unread_are_counted() {
        let mut words = Index::default();
        for note in 0..5 {
            assert!(words.put(&format!("{note}.md"), "", "회의"));
        }
        let read = |size: usize| move |_: &str| Some(format!("회의 {}", "가".repeat(size / 3)));
        let seek = |read: &dyn Fn(&str) -> Option<String>| {
            let found = mentions(&words, read, "회의.md".to_owned());
            (found.places.len(), found.unread)
        };
        assert_eq!(seek(&read(1 << 10)), (5, 0));
        assert_eq!(seek(&read(MAX_READ / 2)), (1, 4));
        assert_eq!(seek(&|_| None), (0, 0));
    }

    #[test]
    fn a_note_is_sought_again_only_after_a_change() {
        let mut notes = Notes::demo().unwrap();
        let id = notes.find("입력 사건 순서");
        assert!(notes.open(id.unwrap()).unwrap());
        let now = Instant::now();
        let version = notes.version;
        let seek = |notes: &mut Notes, seconds: u64| {
            notes.seek(id, now + Duration::from_secs(seconds));
            notes.version - version
        };
        assert_eq!(seek(&mut notes, 0), 1);
        assert_eq!(seek(&mut notes, 9), 1);
        notes.texts += 1;
        assert_eq!(seek(&mut notes, 1), 1);
        assert_eq!(seek(&mut notes, 2), 2);
        let other = notes.find("용어");
        assert!(notes.open(other.unwrap()).unwrap());
        notes.seek(other, now + Duration::from_secs(2));
        assert_eq!(notes.version - version, 3);
        assert!(notes.mentions(notes.get(id).unwrap()).is_none());
        assert!(notes.mentions(notes.get(other).unwrap()).is_some());
    }
}
