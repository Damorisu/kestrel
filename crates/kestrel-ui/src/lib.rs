pub mod ax;
mod change;
mod display;
mod divider;
mod edit;
mod event;
mod field;
mod flow;
mod geometry;
mod layout;
mod measure;
mod scroll;
mod tabs;
mod target;
mod text;
mod theme;
mod tree;
mod widget;
mod wrap;

pub use change::Areas;
pub use display::{
    Builder, Command, DisplayList, MAX_CLIP_DEPTH, MAX_COMMANDS, MAX_TEXT_BYTES,
    MAX_TOTAL_TEXT_BYTES, Picture,
};
pub use divider::Divider;
pub use edit::{Edit, EditState, Motion, word_edge};
pub use event::{
    Event, Key, KeyEvent, KeyState, Modifiers, NamedKey, PointerButton, PointerEvent, PointerKind,
    ScrollPhase, ScrollUnit, WheelEvent,
};
pub use field::{Field, FieldView};
pub use flow::{Flow, FlowLink, FlowNode, Pick};
pub use geometry::{Point, Rect, Size};
pub use layout::{Axis, Node, layout};
pub use measure::{Face, Fixed, Font, MAX_FONT_PT, MIN_FONT_PT, Measure, Metrics};
pub use scroll::Scroll;
pub use tabs::Tabs;
pub use target::{Capture, Target, Targets};
pub use text::{exposed, is_hidden, single_line, visible};
pub use theme::{Mode, Role, Theme, contrast};
pub use tree::{Row, Tree};
pub use widget::{Action, Button, Label, Widget, baseline};
pub use wrap::{Piece, PieceKind, Span, Widths, WrappedRow, mark_label, wrap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Invalid(&'static str),
    Limit(&'static str),
    Measure(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(kind) => write!(f, "invalid {kind}"),
            Self::Limit(kind) => write!(f, "{kind} limit exceeded"),
            Self::Measure(kind) => write!(f, "measure {kind} failed"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
}

impl std::fmt::Display for Rgba {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "#{:02X}{:02X}{:02X}{:02X}",
            self.r, self.g, self.b, self.a
        )
    }
}
