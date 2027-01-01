mod block;
mod cursor;
mod emphasis;
mod entity;
mod finalize;
mod inline;
mod link;
mod map;
mod property;
mod scan;
mod stack;
mod table;
mod unicode;
mod visit;

pub use property::{Property, Value};
pub use table::cells;
pub use visit::Part;

use std::ops::Range;

pub const MAX_SOURCE_BYTES: usize = 4 << 20;
pub const MAX_DEPTH: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Limit(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Limit(kind) => write!(f, "{kind} limit exceeded"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Document {
    pub front: Option<Range<usize>>,
    pub blocks: Vec<Block>,
    pub addresses: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub source: Range<usize>,
    pub anchor: Option<String>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Paragraph(Vec<Inline>),
    Heading {
        level: u8,
        text: Vec<Inline>,
    },
    Code {
        info: String,
        text: String,
    },
    Quote(Vec<Block>),
    Callout {
        name: String,
        title: Vec<Inline>,
        folded: Option<bool>,
        body: Vec<Block>,
    },
    List {
        start: Option<u32>,
        tight: bool,
        items: Vec<Item>,
    },
    Table {
        align: Vec<Align>,
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub source: Range<usize>,
    pub task: Option<Task>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    pub done: bool,
    pub at: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inline {
    pub source: Range<usize>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Span {
    Text(String),
    Code(String),
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strike(Vec<Inline>),
    Highlight(Vec<Inline>),
    Link {
        target: String,
        title: String,
        text: Vec<Inline>,
    },
    Image {
        target: String,
        title: String,
        alt: Vec<Inline>,
    },
    Wiki {
        note: String,
        place: Option<String>,
        alias: Option<String>,
        embed: bool,
    },
    Tag(String),
    Soft,
    Break,
}

pub fn parse(source: &str) -> Result<Document> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(Error::Limit("source bytes"));
    }
    Ok(block::parse_document(source))
}

pub fn address(written: &str) -> String {
    let bare = written.strip_prefix('<').and_then(|w| w.strip_suffix('>'));
    entity::unescape(bare.unwrap_or(written))
}

pub fn plain(inlines: &[Inline]) -> String {
    let mut out = String::new();
    let mut stack = vec![inlines.iter()];
    while let Some(iter) = stack.last_mut() {
        let Some(inl) = iter.next() else {
            stack.pop();
            continue;
        };
        match &inl.span {
            Span::Text(s) | Span::Code(s) => out.push_str(s),
            Span::Emphasis(v)
            | Span::Strong(v)
            | Span::Strike(v)
            | Span::Highlight(v)
            | Span::Link { text: v, .. }
            | Span::Image { alt: v, .. } => stack.push(v.iter()),
            Span::Wiki {
                note, place, alias, ..
            } => {
                if let Some(a) = alias {
                    out.push_str(a);
                } else {
                    out.push_str(note);
                    if let Some(p) = place {
                        out.push('#');
                        out.push_str(p);
                    }
                }
            }
            Span::Tag(t) => {
                out.push('#');
                out.push_str(t);
            }
            Span::Soft | Span::Break => out.push(' '),
        }
    }
    out
}
