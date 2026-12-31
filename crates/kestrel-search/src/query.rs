use crate::tokens::{Piece, Token, pieces};
use crate::typing::{grows, part_last};

pub const MAX_QUERY_BYTES: usize = 1_024;
pub(crate) const END: char = '\0';

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Filter {
    Tag(String),
    Path(String),
    Property(String, String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Want {
    Any,
    Is(char),
    Grows(char),
}

impl Want {
    pub(crate) fn fits(self, letter: char) -> bool {
        match self {
            Self::Any => true,
            Self::Is(wanted) => wanted == letter,
            Self::Grows(typed) => grows(typed, letter),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unit {
    Pair(Want, Want),
    Word { text: String, whole: bool },
}

impl Unit {
    fn fits(&self, pieces: &[Piece], at: usize) -> bool {
        match (self, pieces.get(at).map(|piece| &piece.token)) {
            (Self::Word { text, whole: true }, Some(Token::Word(word))) => text == word,
            (Self::Word { text, .. }, Some(Token::Word(word))) => word.starts_with(text),
            (Self::Pair(first, second), Some(Token::Letter(letter))) => {
                first.fits(*letter) && second.fits(after(pieces, at).unwrap_or(END))
            }
            _ => false,
        }
    }
}

pub(crate) type Group = Vec<(usize, Unit)>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub(crate) groups: Vec<Group>,
    pub(crate) typed: Vec<Group>,
    filters: Vec<Filter>,
}

enum Chunk<'a> {
    Text(&'a str, bool),
    Filter(Filter),
    Unfinished,
}

fn quoted(text: &str) -> (&str, bool, &str) {
    text.split_once('"')
        .map_or((text, false, ""), |(inner, rest)| (inner, true, rest))
}

fn chunk(text: &str) -> (Chunk<'_>, &str) {
    if let Some(text) = text.strip_prefix('"') {
        let (inner, closed, rest) = quoted(text);
        return (Chunk::Text(inner, closed), rest);
    }
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    let plain = (Chunk::Text(word, false), rest);
    let Some((name, value)) = word.split_once(':') else {
        return plain;
    };
    let kind = name.to_lowercase();
    let known = matches!(kind.as_str(), "tag" | "path");
    if value.is_empty() && known {
        return (Chunk::Unfinished, rest);
    }
    let is_number = name.bytes().all(|byte| byte.is_ascii_digit());
    if is_number || value.is_empty() || name.contains('"') || value.starts_with(['/', ':']) {
        return plain;
    }
    let (value, rest) = if value.starts_with('"') {
        let from = name.len() + ":\"".len();
        let (inner, _, rest) = quoted(text.get(from..).unwrap_or_default());
        (inner, rest)
    } else {
        (value, rest)
    };
    let value = value.trim();
    let filter = match kind.as_str() {
        _ if value.is_empty() => return (Chunk::Unfinished, rest),
        "tag" => Filter::Tag(value.trim_start_matches('#').to_owned()),
        "path" => Filter::Path(value.to_owned()),
        _ => Filter::Property(name.to_owned(), value.to_owned()),
    };
    (Chunk::Filter(filter), rest)
}

fn after(pieces: &[Piece], at: usize) -> Option<char> {
    match pieces.get(at + 1).filter(|next| next.joined)?.token {
        Token::Letter(letter) => Some(letter),
        Token::Word(_) => None,
    }
}

fn group(pieces: &[Piece], closed: bool) -> Group {
    let mut group = Group::new();
    let mut covered = false;
    for (at, piece) in pieces.iter().enumerate() {
        let letter = match &piece.token {
            Token::Letter(letter) => *letter,
            Token::Word(text) => {
                let (text, whole) = (text.clone(), closed || at + 1 < pieces.len());
                group.push((at, Unit::Word { text, whole }));
                covered = false;
                continue;
            }
        };
        let next = after(pieces, at);
        if next.is_some() || !covered {
            let second = next.map_or(Want::Any, Want::Is);
            group.push((at, Unit::Pair(Want::Is(letter), second)));
        }
        covered = next.is_some();
    }
    group
}

fn typed(pieces: &[Piece]) -> Vec<Group> {
    let Some((last, before)) = pieces.split_last() else {
        return Vec::new();
    };
    let Token::Letter(letter) = last.token else {
        return Vec::new();
    };
    let parted = part_last(letter).map(|(kept, moved)| {
        let (mut first, mut second) = (last.clone(), last.clone());
        first.token = Token::Letter(kept);
        second.token = Token::Letter(moved);
        second.joined = true;
        [before, &[first, second]].concat()
    });
    let ways = [Some(pieces.to_vec()), parted].into_iter().flatten();
    let growing = |way: Vec<Piece>| {
        let mut group = group(&way, true);
        if let Some((_, Unit::Pair(first, second))) = group.last_mut() {
            let last = if *second == Want::Any { first } else { second };
            if let Want::Is(letter) = *last {
                *last = Want::Grows(letter);
            }
        }
        group
    };
    ways.map(growing).collect()
}

impl Query {
    pub fn parse(text: &str) -> Self {
        let end = text.floor_char_boundary(MAX_QUERY_BYTES);
        let text = text.get(..end).unwrap_or_default();
        let mut query = Self::default();
        let mut open = Vec::new();
        let mut rest = text.trim_start();
        while !rest.is_empty() {
            let (chunk, after) = chunk(rest);
            open.clear();
            match chunk {
                Chunk::Unfinished => {}
                Chunk::Filter(filter) => query.filters.push(filter),
                Chunk::Text(text, closed) => {
                    let pieces: Vec<Piece> = pieces(text).collect();
                    let group = group(&pieces, closed);
                    query.groups.extend((!group.is_empty()).then_some(group));
                    if !closed && after.is_empty() {
                        open = pieces;
                    }
                }
            }
            rest = after.trim_start();
        }
        query.typed = typed(&open);
        query
    }

    pub fn phrase(text: &str) -> Self {
        let pieces: Vec<Piece> = pieces(text).collect();
        let group = group(&pieces, true);
        Self {
            groups: (!group.is_empty()).then_some(group).into_iter().collect(),
            ..Self::default()
        }
    }

    pub const fn has_words(&self) -> bool {
        !self.groups.is_empty()
    }

    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    fn places(&self, text: &str) -> Vec<Vec<usize>> {
        let pieces: Vec<Piece> = pieces(text).collect();
        let starts = |group: &Group| -> Vec<usize> {
            let fits = |at: &usize| {
                group
                    .iter()
                    .all(|(after, unit)| unit.fits(&pieces, at + after))
            };
            let starts = (0..pieces.len()).filter(fits);
            let starts = starts.filter_map(|at| pieces.get(at));
            starts.map(|piece| piece.place.start).collect()
        };
        let mut places: Vec<Vec<usize>> = self.groups.iter().map(starts).collect();
        if let Some(last) = places.last_mut().filter(|places| places.is_empty()) {
            let mut typed = self.typed.iter().map(starts);
            *last = typed.find(|places| !places.is_empty()).unwrap_or_default();
        }
        places
    }

    pub fn fits(&self, text: &str) -> bool {
        !self.has_words() || self.places(text).iter().all(|places| !places.is_empty())
    }

    pub fn marks(&self, text: &str) -> Vec<usize> {
        let mut marks = self.places(text).concat();
        marks.sort_unstable();
        marks.dedup();
        marks
    }
}
