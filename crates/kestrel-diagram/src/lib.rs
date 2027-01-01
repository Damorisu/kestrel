mod flow;
mod layout;
mod paint;
mod parse;
use kestrel_ui::Measure;
pub use layout::Picture;
pub use parse::read;
use std::fmt;
pub const MAX_BYTES: usize = 65536;
pub const MAX_NODES: usize = 500;
pub const MAX_EDGES: usize = 1000;
pub const MAX_DEPTH: usize = 8;
const ROOT: usize = usize::MAX;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Flowchart,
    Sequence,
    Mindmap,
    Timeline,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Unsupported,
    Syntax,
    Empty,
    TooLong,
    TooMany,
    TooDeep,
    Tangled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trouble {
    pub line: Option<usize>,
    pub why: Why,
}
impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(f, "{line}번째 줄: ")?;
        }
        f.write_str(match self.why {
            Why::Unsupported => "지원하지 않는 문장입니다",
            Why::Syntax => "문장의 형식이 잘못되었습니다",
            Why::Empty => "그림이 비었습니다",
            Why::TooLong => "글이 너무 깁니다",
            Why::TooMany => "항목이 너무 많습니다",
            Why::TooDeep => "너무 깊게 겹쳤습니다",
            Why::Tangled => "그림이 너무 복잡합니다",
        })
    }
}
impl std::error::Error for Trouble {}
type Result<T> = std::result::Result<T, Why>;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Shape {
    #[default]
    Box,
    Round,
    Pill,
    Double,
    Cylinder,
    Circle,
    Ring,
    Flag,
    Diamond,
    Hex,
    LeanR,
    LeanL,
    TrapB,
    TrapT,
    Group,
    Plain,
    Band,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Dir {
    #[default]
    Down,
    Up,
    Right,
    Left,
}
#[derive(Debug)]
struct Node {
    text: String,
    shape: Shape,
    parent: usize,
    dir: Option<Dir>,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Tip {
    #[default]
    None,
    Arrow,
    Dot,
    Cross,
    Open,
}
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Stroke {
    start: Tip,
    end: Tip,
    dash: bool,
    bold: bool,
    hidden: bool,
}
#[derive(Debug)]
struct Edge {
    a: usize,
    b: usize,
    text: String,
    span: usize,
    stroke: Stroke,
}
#[derive(Debug)]
enum Event {
    Message(usize),
    Note(usize, i8),
    Active(usize, bool),
    Frame(String),
    Branch(String),
    Close,
}
#[derive(Debug)]
pub struct Diagram {
    kind: Kind,
    title: Option<String>,
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    events: Vec<Event>,
    dir: Dir,
}
impl Diagram {
    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }
    pub fn count(&self) -> usize {
        let nodes = self.nodes.iter().filter(|node| node.shape != Shape::Band);
        nodes.count() + self.edges.len()
    }
    pub fn lay_out(
        &self,
        width: f64,
        measure: &dyn Measure,
    ) -> std::result::Result<Picture, Trouble> {
        layout::picture(self, width, measure).map_err(|why| Trouble { line: None, why })
    }
}
trait Access<T> {
    fn at(&self, i: usize) -> Result<&T>;
    fn edit(&mut self, i: usize) -> Result<&mut T>;
}
impl<T> Access<T> for [T] {
    fn at(&self, i: usize) -> Result<&T> {
        self.get(i).ok_or(Why::Tangled)
    }
    fn edit(&mut self, i: usize) -> Result<&mut T> {
        self.get_mut(i).ok_or(Why::Tangled)
    }
}
#[cfg(test)]
mod tests;
