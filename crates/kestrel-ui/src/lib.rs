mod display;
mod edit;
mod event;
mod geometry;
mod layout;
mod measure;
mod text;
mod theme;

pub use display::{
    Builder, Command, DisplayList, MAX_CLIP_DEPTH, MAX_COMMANDS, MAX_TEXT_BYTES,
    MAX_TOTAL_TEXT_BYTES,
};
pub use edit::{Edit, EditState};
pub use event::{
    Event, Key, KeyEvent, KeyState, Modifiers, NamedKey, PointerButton, PointerEvent, PointerKind,
    ScrollPhase, ScrollUnit, WheelEvent,
};
pub use geometry::{Point, Rect, Size};
pub use layout::{Axis, Node, layout};
pub use measure::{Face, Fixed, Font, MAX_FONT_PT, MIN_FONT_PT, Measure, Metrics};
pub use text::visible;
pub use theme::{Mode, Role, Theme, contrast};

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
