use crate::{Error, Result};
use std::{
    fmt,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
static LAST: Mutex<Option<Id>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Id([u8; 16]);

impl Id {
    pub fn new() -> Result<Self> {
        let mut last = LAST.lock().map_err(|_| Error::Invalid("ID state"))?;
        let next = Self::at(SystemTime::now(), *last)?;
        *last = Some(next);
        Ok(next)
    }
    fn at(now: SystemTime, last: Option<Self>) -> Result<Self> {
        let ms = now
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::Invalid("ID timestamp"))?
            .as_millis();
        if ms >= 1 << 48 {
            return Err(Error::Invalid("ID timestamp"));
        }
        if let Some(previous) = last
            && ms <= u128::from(previous.timestamp_ms())
        {
            let value = u128::from_be_bytes(previous.0);
            if value.trailing_ones() >= 80 {
                return Err(Error::Limit("ID counter"));
            }
            return Ok(Self((value + 1).to_be_bytes()));
        }
        let mut bytes = (ms << 80).to_be_bytes();
        let (_, random) = bytes.split_at_mut(6);
        kestrel_sys::random::fill(random).map_err(Error::Sys)?;
        Ok(Self(bytes))
    }
    pub fn timestamp_ms(&self) -> u64 {
        (u128::from_be_bytes(self.0) >> 80) as u64
    }
    pub fn parse(s: &str) -> Result<Self> {
        if s.len() != 26 || !matches!(s.as_bytes().first(), Some(b'0'..=b'7')) {
            return Err(Error::Invalid("ID"));
        }
        let mut n = 0u128;
        for b in s.bytes() {
            let digit = ALPHABET
                .iter()
                .position(|&v| v == b)
                .ok_or(Error::Invalid("ID digit"))?;
            n = (n << 5) | digit as u128;
        }
        Ok(Self(n.to_be_bytes()))
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let value = u128::from_be_bytes(self.0);
        for i in (0..26).rev() {
            let digit = ((value >> (5 * i)) & 31) as usize;
            let ch = *ALPHABET.get(digit).ok_or(fmt::Error)?;
            write!(f, "{}", char::from(ch))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn counter_and_clock_limits() -> Result<()> {
        let tick = UNIX_EPOCH + Duration::from_millis(1);
        let first = Id((1u128 << 80).to_be_bytes());
        let second = Id(((1u128 << 80) + 1).to_be_bytes());
        assert_eq!(Id::at(tick, Some(first))?, second);
        assert_eq!(Id::at(UNIX_EPOCH, Some(first))?, second);
        let full = Id(((1u128 << 80) - 1).to_be_bytes());
        assert!(matches!(
            Id::at(UNIX_EPOCH, Some(full)),
            Err(Error::Limit(_))
        ));
        assert_eq!(Id::at(tick, Some(full))?.timestamp_ms(), 1);
        for t in [
            UNIX_EPOCH - Duration::from_nanos(1),
            UNIX_EPOCH + Duration::from_millis(1 << 48),
        ] {
            assert!(matches!(Id::at(t, None), Err(Error::Invalid(_))));
        }
        Ok(())
    }
}
