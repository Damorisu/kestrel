mod cache;
mod command;
mod event;
mod ime;
mod measure;
#[cfg(test)]
mod png_decode;
mod render;
mod window;

pub use cache::{MAX_CACHE_BYTES, MAX_CACHE_LINES};
pub use command::Binding;
pub use event::translate;
pub use ime::{EditorSnapshot, Ime};
pub use measure::CoreMeasure;
pub use render::{FALLBACK_TEXT, MAX_PNG_PIXELS, MAX_PNG_SIDE, MIN_PNG_SIDE, Renderer};
pub use window::{Client, WindowOptions, run};

use std::fmt;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Sys(kestrel_sys::Error),
    Ui(kestrel_ui::Error),
    Invalid(&'static str),
    Limit(&'static str),
    Clipboard(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sys(error) => error.fmt(f),
            Self::Ui(error) => error.fmt(f),
            Self::Invalid(kind) => write!(f, "invalid {kind}"),
            Self::Limit(kind) => write!(f, "{kind} limit exceeded"),
            Self::Clipboard(kind) => write!(f, "clipboard {kind} failed"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sys(error) => Some(error),
            Self::Ui(error) => Some(error),
            Self::Invalid(_) | Self::Limit(_) | Self::Clipboard(_) => None,
        }
    }
}

impl From<kestrel_sys::Error> for Error {
    fn from(error: kestrel_sys::Error) -> Self {
        Self::Sys(error)
    }
}

impl From<kestrel_ui::Error> for Error {
    fn from(error: kestrel_ui::Error) -> Self {
        Self::Ui(error)
    }
}
