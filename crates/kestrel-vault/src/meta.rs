use crate::address::local;
use crate::path::stem;
use kestrel_base::sha256;
use kestrel_md::{Block, Document, Item, Kind, Part, Property, Span, Value, parse, plain};
use kestrel_text::hangul::to_nfc;
use std::collections::HashSet;

const MAX_LINKS: usize = 10_000;
const MAX_TASKS: usize = 10_000;
const MAX_TAGS: usize = 1_000;
const MAX_PROPERTIES: usize = 200;
const TEXT_BYTES: usize = 240;
const BEFORE_BYTES: usize = 36;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    Name(String),
    Path(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub target: Target,
    pub at: usize,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub at: usize,
    pub done: bool,
    pub text: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Meta {
    pub links: Vec<Link>,
    pub tasks: Vec<Task>,
    pub tags: Vec<String>,
    pub properties: Vec<Property>,
    pub digest: Option<[u8; 32]>,
}

pub fn fold(name: &str) -> String {
    to_nfc(name).to_lowercase()
}

pub(crate) fn note_key(path: &str) -> String {
    fold(stem(path.strip_prefix('/').unwrap_or(path)))
}

pub fn tags_of(property: &Property) -> Option<Vec<String>> {
    if !matches!(fold(&property.name).as_str(), "tags" | "tag") {
        return None;
    }
    let bare = |text: &str| text.trim_matches(['#', '/']).to_owned();
    let mut tags: Vec<String> = match &property.value {
        Value::List(items) => items.iter().map(|item| bare(item)).collect(),
        value => {
            let text = value.to_string();
            let words = text.split(|c: char| c == ',' || c.is_whitespace());
            words.map(bare).collect()
        }
    };
    tags.retain(|tag| !tag.is_empty());
    Some(tags)
}

pub(crate) fn front_lines<'a>(
    text: &'a str,
    document: &Document,
) -> impl Iterator<Item = (usize, &'a str)> {
    let front = document.front.clone().unwrap_or_default();
    let mut start = front.start;
    let lines = text.get(front).unwrap_or_default();
    let lines = lines.split_inclusive(['\n', '\r']).map(move |line| {
        start += line.len();
        let text = line.trim_start();
        (start - text.len(), text)
    });
    lines.filter(|(_, text)| text.contains("[[") && !text.starts_with('#'))
}

fn cut(text: &str, bytes: usize) -> &str {
    text.get(..text.floor_char_boundary(bytes))
        .unwrap_or_default()
}

pub fn excerpt(text: &str, line: usize, at: usize) -> String {
    let near = text.ceil_char_boundary(at.saturating_sub(BEFORE_BYTES));
    let before = text.get(line.max(near)..at).unwrap_or_default();
    let (mark, before) = if near > line {
        let words = before.split_once(char::is_whitespace);
        ("…", words.map_or(before, |(_, words)| words))
    } else {
        ("", before.trim_start())
    };
    let after = cut(
        text.get(at..).unwrap_or_default(),
        TEXT_BYTES - BEFORE_BYTES,
    );
    let after = after.split(['\n', '\r']).next().unwrap_or_default();
    format!("{mark}{before}{}", after.trim_end())
}

struct Reader<'a> {
    path: &'a str,
    text: &'a str,
    line: usize,
    seen: usize,
    tags: HashSet<String>,
    meta: Meta,
}

impl Reader<'_> {
    fn inlines(&mut self, document: &Document, shift: usize, body: bool) {
        document.visit(&mut |part| {
            let inline = match part {
                Part::Inline(inline) => inline,
                Part::Block(Block {
                    kind: Kind::List { items, .. },
                    ..
                }) => return self.tasks(items),
                Part::Block(_) => return,
            };
            let at = inline.source.start + shift;
            match &inline.span {
                Span::Wiki { note, .. } if !note.is_empty() => {
                    self.link(Target::Name(note_key(note)), at);
                }
                Span::Link { target, .. } if body => {
                    let local = local(self.path, target).filter(|(path, _)| path != self.path);
                    if let Some((path, _)) = local {
                        self.link(Target::Path(note_key(&path)), at);
                    }
                }
                Span::Tag(name) if body => self.tag(name),
                _ => {}
            }
        });
    }

    fn link(&mut self, target: Target, at: usize) {
        if self.meta.links.len() >= MAX_LINKS {
            return;
        }
        let passed = self.text.get(self.seen..at).unwrap_or_default();
        if let Some(end) = passed.rfind(['\n', '\r']) {
            self.line = self.seen + end + 1;
        }
        self.seen = at;
        self.meta.links.push(Link {
            target,
            at,
            line: self.line,
            text: excerpt(self.text, self.line, at),
        });
    }

    fn tasks(&mut self, items: &[Item]) {
        let room = MAX_TASKS - self.meta.tasks.len();
        let task = |item: &Item| {
            let task = item.task?;
            let text = match item.blocks.first().map(|block| &block.kind) {
                Some(Kind::Paragraph(text)) => plain(text),
                _ => String::new(),
            };
            Some(Task {
                at: task.at,
                done: task.done,
                text: cut(text.trim(), TEXT_BYTES).to_owned(),
            })
        };
        let tasks = items.iter().filter_map(task).take(room);
        self.meta.tasks.extend(tasks);
    }

    fn tag(&mut self, name: &str) {
        let name = name.trim_matches('/');
        let fits = name.len() <= TEXT_BYTES && self.tags.len() < MAX_TAGS;
        if fits && !name.chars().all(char::is_numeric) && self.tags.insert(fold(name)) {
            self.meta.tags.push(name.to_owned());
        }
    }

    fn front(&mut self, document: &Document) {
        for (shift, line) in front_lines(self.text, document).take(MAX_LINKS) {
            if let Ok(line) = parse(line) {
                self.inlines(&line, shift, false);
            }
        }
        for property in document.properties(self.text) {
            if let Some(tags) = tags_of(&property) {
                tags.iter().for_each(|tag| self.tag(tag));
            } else if self.meta.properties.len() < MAX_PROPERTIES {
                self.meta.properties.push(short(property));
            }
        }
    }
}

fn short(property: Property) -> Property {
    let short = |text: String| cut(&text, TEXT_BYTES).to_owned();
    let value = match property.value {
        Value::Text(text) => Value::Text(short(text)),
        Value::Number(text) => Value::Number(short(text)),
        Value::List(items) => {
            Value::List(items.into_iter().take(MAX_PROPERTIES).map(short).collect())
        }
        other => other,
    };
    Property {
        name: short(property.name),
        value,
        ..property
    }
}

fn after_front<'a>(text: &'a str, document: &Document) -> &'a str {
    let Some(front) = &document.front else {
        return text;
    };
    let rest = text.get(front.end..).unwrap_or_default();
    rest.split_once('\n').map_or("", |(_, rest)| rest)
}

pub fn body(text: &str) -> &str {
    parse(text).map_or(text, |document| after_front(text, &document))
}

impl Meta {
    fn is_organized(&self) -> bool {
        let mut known = self.properties.iter();
        let kind = known.find(|property| property.name == "type");
        kind.is_some_and(|kind| kind.value.to_string() == "organized")
    }

    pub fn read(path: &str, text: &str) -> Self {
        parse(text).map_or_else(
            |_| Self::default(),
            |document| Self::of(path, text, &document),
        )
    }

    pub fn of(path: &str, text: &str, document: &Document) -> Self {
        let mut reader = Reader {
            path,
            text,
            line: 0,
            seen: 0,
            tags: HashSet::new(),
            meta: Self::default(),
        };
        reader.front(document);
        reader.inlines(document, 0, true);
        reader.meta.tasks.sort_unstable_by_key(|task| task.at);
        if reader.meta.is_organized() {
            let body = after_front(text, document);
            reader.meta.digest = Some(sha256::digest(body.as_bytes()));
        }
        reader.meta
    }

    pub(crate) fn size(&self) -> usize {
        let links = self.links.iter().map(|link| {
            let (Target::Name(name) | Target::Path(name)) = &link.target;
            size_of::<Link>() + name.len() + link.text.len()
        });
        let tasks = self.tasks.iter();
        let tasks = tasks.map(|task| size_of::<Task>() + task.text.len());
        let tags = self.tags.iter().map(|tag| size_of::<String>() + tag.len());
        let properties = self.properties.iter().map(|property| {
            let value = match &property.value {
                Value::Text(text) | Value::Number(text) | Value::Date(text) => text.len(),
                Value::List(items) => items.iter().map(|i| size_of::<String>() + i.len()).sum(),
                Value::Empty | Value::Bool(_) => 0,
            };
            size_of::<Property>() + property.name.len() + value
        });
        let texts = links.chain(tasks).chain(tags);
        texts.chain(properties).sum()
    }
}
