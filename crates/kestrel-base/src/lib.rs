pub mod atomic;
pub mod base64;
pub mod cron;
pub mod fuzz;
pub mod hash;
pub mod hex;
pub mod id;
pub mod rng;
pub mod sha256;
pub mod speed;
pub mod time;

#[derive(Debug)]
pub enum Error {
    Invalid(&'static str),
    Limit(&'static str),
    Sys(kestrel_sys::Error),
    Io(std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(kind) => write!(f, "invalid {kind}"),
            Self::Limit(kind) => write!(f, "{kind} limit exceeded"),
            Self::Sys(error) => error.fmt(f),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Sys(error) => Some(error),
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
