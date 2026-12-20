pub mod hangul;
pub mod props;
pub mod segment;
mod tables;
pub mod utf16;

pub const UNICODE_VERSION: (u8, u8, u8) = tables::UNICODE_VERSION;
