use crate::address::{Reached, decoded, divide, encoded};
use crate::index::Names;
use crate::meta::{Target, fold, front_lines, note_key};
use crate::path::{check_entry, clean_title, is_md, join, split, stem};
use crate::scan::order;
use crate::{Entry, Error, Kind, MAX_NOTE_BYTES, Result};
use kestrel_md::{Document, Inline, Part, Span, address, parse};
use kestrel_text::hangul::to_nfc;
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub from: String,
    pub path: String,
    pub before: String,
    pub after: String,
    pub links: usize,
}

pub struct Links<'a> {
    moved: &'a Move,
    exists: &'a dyn Fn(&str) -> bool,
    before: Names,
    after: Names,
    paths: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Written {
    Name(String),
    Address(String),
}

#[derive(Debug)]
struct Site {
    at: Range<usize>,
    written: Written,
    quote: Option<char>,
}

#[derive(Debug)]
enum Goal {
    Note(usize),
    Place(Reached),
}

impl Move {
    pub fn new(entries: &[Entry], from: &str, to: &str) -> Result<Self> {
        check_entry(to)?;
        let entry = entries.iter().find(|entry| entry.path == from);
        let kind = entry.ok_or(Error::Missing)?.kind;
        let (folder, title) = split(to);
        let old = split(from).1;
        let (title, old_title) = match kind {
            Kind::Note => (stem(title), stem(old)),
            Kind::Folder => (title, old),
        };
        let name = if to_nfc(title) == to_nfc(old_title) {
            old.to_owned()
        } else {
            let end = old.get(old_title.len()..).unwrap_or_default();
            format!("{}{end}", clean_title(title)?)
        };
        let within = format!("{}/", fold(folder)).starts_with(&format!("{}/", fold(from)));
        if kind == Kind::Folder && within {
            return Err(Error::Invalid("path"));
        }
        Ok(Self {
            from: from.to_owned(),
            to: join(folder, &name),
        })
    }

    pub fn place(&self, path: &str) -> Option<String> {
        let rest = path.strip_prefix(&self.from)?;
        let inside = rest.is_empty() || rest.starts_with('/');
        inside.then(|| format!("{}{rest}", self.to))
    }

    fn reached(&self, reached: &Reached) -> Option<Reached> {
        let from: Vec<&str> = self.from.split('/').collect();
        if reached.above > 0 || !reached.starts_with(&from) {
            return None;
        }
        let to = self.to.split('/').map(str::to_owned);
        let rest = reached.parts.iter().skip(from.len()).cloned();
        Some(Reached {
            above: 0,
            parts: to.chain(rest).collect(),
        })
    }
}

impl Goal {
    fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Note(a), Self::Note(b)) => a == b,
            (Self::Place(a), Self::Place(b)) => a.is(b),
            _ => false,
        }
    }
}

fn names(text: &str, document: &Document) -> Vec<(Range<usize>, Written)> {
    let mut names = Vec::new();
    document.visit(&mut |part| {
        if let Part::Inline(Inline { source, span }) = part
            && let Span::Wiki { note, .. } = span
            && !note.is_empty()
        {
            let written = text.get(source.clone()).unwrap_or_default();
            let inner = written.trim_start_matches('!').trim_start_matches('[');
            let inner = inner.trim_start();
            if inner.starts_with(note.as_str()) {
                let start = source.end - inner.len();
                names.push((start..start + note.len(), Written::Name(note.clone())));
            }
        }
    });
    names
}

fn sites(text: &str) -> Option<Vec<Site>> {
    let document = parse(text).ok()?;
    let mut sites = Vec::new();
    for (shift, line) in front_lines(text, &document) {
        let (mut seen, mut quote) = (0, None);
        for (at, written) in names(line, &parse(line).ok()?) {
            let passed = line.get(seen..at.start).unwrap_or_default();
            quote = passed.chars().rfind(|c| ['"', '\''].contains(c)).or(quote);
            seen = at.start;
            let at = at.start + shift..at.end + shift;
            sites.push(Site { at, written, quote });
        }
    }
    let addresses = document.addresses.iter().map(|at| {
        let written = text.get(at.clone()).unwrap_or_default();
        let bare = usize::from(written.starts_with('<'));
        let at = at.start + bare..at.end - bare;
        (at, Written::Address(address(written)))
    });
    let body = names(text, &document).into_iter().chain(addresses);
    sites.extend(body.map(|(at, written)| Site {
        at,
        written,
        quote: None,
    }));
    sites.sort_unstable_by_key(|site| site.at.start);
    Some(sites)
}

impl<'a> Links<'a> {
    pub fn new(entries: &[Entry], moved: &'a Move, exists: &'a dyn Fn(&str) -> bool) -> Self {
        let place = |entry: &Entry| moved.place(&entry.path);
        let paths = entries
            .iter()
            .map(|e| place(e).unwrap_or_else(|| e.path.clone()));
        let paths: Vec<String> = paths.collect();
        let notes = entries.iter().enumerate();
        let notes = notes.filter(|(_, entry)| entry.kind == Kind::Note);
        let mut later: Vec<(usize, &str)> = notes
            .clone()
            .filter_map(|(note, _)| Some((note, paths.get(note)?.as_str())))
            .collect();
        later.sort_by(|(_, a), (_, b)| order(a, b));
        let (now, later) = (
            Names::new(notes.map(|(note, entry)| (note, entry.path.as_str()))),
            Names::new(later.into_iter()),
        );
        Self {
            moved,
            exists,
            before: now,
            after: later,
            paths,
        }
    }

    pub fn change(&self, path: &str, text: &str) -> Result<Option<Change>> {
        if !["[[", "](", "]:"].iter().any(|mark| text.contains(mark)) {
            return Ok(None);
        }
        let to = self.moved.place(path).unwrap_or_else(|| path.to_owned());
        let stuck = || Error::Stuck(path.to_owned());
        let written = sites(text).ok_or_else(stuck)?;
        let goals: Vec<Option<Goal>> = written
            .iter()
            .map(|w| self.goal(&w.written, path))
            .collect();
        let holds = |site: &Site, goal: &Goal| {
            let now = Self::reach(&self.after, &site.written, &to);
            now.is_some_and(|now| now.is(goal))
        };
        let (mut after, mut end, mut links) = (String::with_capacity(text.len()), 0, 0);
        for (site, goal) in written.iter().zip(&goals) {
            let Some(goal) = goal.as_ref().filter(|goal| !holds(site, goal)) else {
                continue;
            };
            after.push_str(text.get(end..site.at.start).ok_or_else(stuck)?);
            after.push_str(&self.write(site, goal, &to).ok_or_else(stuck)?);
            if after.len() > MAX_NOTE_BYTES {
                return Err(stuck());
            }
            end = site.at.end;
            links += 1;
        }
        if links == 0 {
            return Ok(None);
        }
        after.push_str(text.get(end..).ok_or_else(stuck)?);
        let again = sites(&after).ok_or_else(stuck)?;
        let mut pairs = again.iter().zip(written.iter().zip(&goals));
        let kept = |(new, (old, goal)): (&Site, (&Site, &Option<Goal>))| match goal {
            Some(goal) => holds(new, goal),
            None => new.written == old.written,
        };
        if again.len() != written.len() || !pairs.all(kept) {
            return Err(stuck());
        }
        Ok(Some(Change {
            from: path.to_owned(),
            path: to,
            before: text.to_owned(),
            after,
            links,
        }))
    }

    fn reach(names: &Names, written: &Written, from: &str) -> Option<Goal> {
        match written {
            Written::Name(name) => {
                let note = names.at(&Target::Name(note_key(name)));
                let place = || Reached::from("", name).map(Goal::Place);
                note.map(Goal::Note).or_else(place)
            }
            Written::Address(address) => {
                let path = Some(divide(address).0).filter(|path| !path.is_empty())?;
                let path = decoded(path).unwrap_or_else(|| path.to_owned());
                let reached = Reached::from(from, &path)?;
                let inside = reached.inside().filter(|path| is_md(path));
                let note = inside.and_then(|path| names.at(&Target::Path(note_key(&path))));
                Some(note.map_or(Goal::Place(reached), Goal::Note))
            }
        }
    }

    fn goal(&self, written: &Written, from: &str) -> Option<Goal> {
        let goal = Self::reach(&self.before, written, from)?;
        let Goal::Place(reached) = &goal else {
            return Some(goal);
        };
        let moved = self.moved.reached(reached).map(Goal::Place);
        match written {
            Written::Name(_) => {
                let depth = self.moved.from.split('/').count();
                moved.filter(|_| reached.parts.len() > depth)
            }
            Written::Address(_) => {
                let there = reached.inside().is_none_or(|path| (self.exists)(&path));
                moved.or(Some(goal)).filter(|_| there)
            }
        }
    }

    fn write(&self, site: &Site, goal: &Goal, at: &str) -> Option<String> {
        let quote = site.quote;
        let quoted = |way: &str| quote.is_some_and(|quote| way.contains([quote, '\\']));
        match (&site.written, goal) {
            (Written::Name(name), goal) => {
                let usable = |way: &String| {
                    let broken = way.contains(['#', '|', '[', ']', '\n', '\r', '\0']);
                    !broken && !quoted(way) && way.trim() == way
                };
                let top = if name.starts_with('/') { "/" } else { "" };
                let note = match goal {
                    Goal::Note(note) => *note,
                    Goal::Place(place) => {
                        return Some(format!("{top}{}", place.inside()?)).filter(usable);
                    }
                };
                let path = to_nfc(stem(self.paths.get(note)?));
                let title = split(&path).1.to_owned();
                let long = format!("{top}{path}");
                let ways = if split(name).0.is_empty() {
                    [title, long]
                } else {
                    [long, title]
                };
                let end = name.get(stem(name).len()..).unwrap_or_default();
                let ends = |way: &String| [format!("{way}{end}"), format!("{way}.md")];
                let found =
                    |way: &String| self.after.at(&Target::Name(note_key(way))) == Some(note);
                let mut ways = ways.iter().flat_map(ends);
                ways.find(|way| usable(way) && found(way))
            }
            (Written::Address(address), goal) => {
                let (path, place) = divide(address);
                let note = match goal {
                    Goal::Note(note) => Some(format!("/{}", to_nfc(self.paths.get(*note)?))),
                    Goal::Place(_) => None,
                };
                let note = note.and_then(|path| Reached::from("", &path));
                let reached = match goal {
                    Goal::Place(reached) => reached,
                    Goal::Note(_) => note.as_ref()?,
                };
                let path = if path.starts_with('/') {
                    reached.seen_from_top()
                } else {
                    reached.seen_from(at)
                };
                Some(format!("{path}{}", encoded(place, "#%"))).filter(|way| !quoted(way))
            }
        }
    }
}
