use crate::{Error, Result};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Date {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

fn month_length(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}

fn january_first(year: i32) -> i64 {
    let y = i64::from(year) - 1;
    365 * y + y / 4 - y / 100 + y / 400 - 719162
}

impl Date {
    pub fn new(year: i32, month: u8, day: u8) -> Result<Self> {
        if !(1..=9999).contains(&year) || day == 0 || day > month_length(year, month) {
            return Err(Error::Invalid("date"));
        }
        Ok(Self { year, month, day })
    }
    pub fn to_days(&self) -> i64 {
        january_first(self.year)
            + (1..self.month)
                .map(|m| i64::from(month_length(self.year, m)))
                .sum::<i64>()
            + i64::from(self.day)
            - 1
    }
    pub fn from_days(days: i64) -> Result<Self> {
        if !(january_first(1)..january_first(10000)).contains(&days) {
            return Err(Error::Invalid("days"));
        }
        let (mut year, mut end) = (1, 10000);
        while year + 1 < end {
            let mid = (year + end) / 2;
            if january_first(mid) <= days {
                year = mid
            } else {
                end = mid
            }
        }
        let mut remaining = days - january_first(year);
        for month in 1..=12 {
            let length = i64::from(month_length(year, month));
            if remaining < length {
                return Ok(Self {
                    year,
                    month,
                    day: (remaining + 1) as u8,
                });
            }
            remaining -= length;
        }
        Err(Error::Invalid("days"))
    }
    pub fn weekday(&self) -> u8 {
        (self.to_days() + 4).rem_euclid(7) as u8
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut rest = text;
        let date = Self::take(&mut rest)?;
        if !rest.is_empty() {
            return Err(Error::Invalid("date"));
        }
        Ok(date)
    }
    fn take(input: &mut &str) -> Result<Self> {
        let year = digits(input, 4)? as i32;
        let month = pair(input, '-')?;
        let day = pair(input, '-')?;
        Self::new(year, month, day)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DateTime {
    pub date: Date,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub nanos: u32,
    pub offset: i32,
}

fn unix_time(time: SystemTime) -> Result<(i64, u32)> {
    let ns = match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    };
    let secs =
        i64::try_from(ns.div_euclid(1_000_000_000)).map_err(|_| Error::Invalid("system time"))?;
    Ok((secs, ns.rem_euclid(1_000_000_000) as u32))
}

impl DateTime {
    pub fn from_unix(secs: i64, nanos: u32, offset: i32) -> Result<Self> {
        if nanos >= 1_000_000_000 || offset.unsigned_abs() >= 86400 {
            return Err(Error::Invalid("unix time"));
        }
        let local = secs
            .checked_add(i64::from(offset))
            .ok_or(Error::Invalid("unix time"))?;
        let clock = local.rem_euclid(86400);
        Ok(Self {
            date: Date::from_days(local.div_euclid(86400))?,
            hour: (clock / 3600) as u8,
            minute: (clock / 60 % 60) as u8,
            second: (clock % 60) as u8,
            nanos,
            offset,
        })
    }
    pub fn to_unix(&self) -> (i64, u32) {
        (
            self.date.to_days() * 86400
                + i64::from(self.hour) * 3600
                + i64::from(self.minute) * 60
                + i64::from(self.second)
                - i64::from(self.offset),
            self.nanos,
        )
    }
    pub fn local(secs: i64, nanos: u32) -> Result<Self> {
        Self::from_unix(
            secs,
            nanos,
            kestrel_sys::time::local_offset(secs).map_err(Error::Sys)?,
        )
    }
    pub fn now_utc() -> Result<Self> {
        let (secs, nanos) = unix_time(SystemTime::now())?;
        Self::from_unix(secs, nanos, 0)
    }
    pub fn now_local() -> Result<Self> {
        let (secs, nanos) = unix_time(SystemTime::now())?;
        Self::local(secs, nanos)
    }
    fn validate_rfc3339(&self) -> Result<()> {
        let Date { year, month, day } = self.date;
        Date::new(year, month, day)?;
        if self.hour > 23
            || self.minute > 59
            || self.second > 59
            || self.nanos >= 1_000_000_000
            || self.offset.unsigned_abs() >= 86400
            || self.offset % 60 != 0
        {
            return Err(Error::Invalid("RFC 3339"));
        }
        Ok(())
    }
    pub fn to_rfc3339(&self) -> Result<String> {
        self.validate_rfc3339()?;
        let mut s = format!(
            "{}T{:02}:{:02}:{:02}",
            self.date, self.hour, self.minute, self.second
        );
        let n = self.nanos;
        if n != 0 {
            let width = if n.is_multiple_of(1_000_000) {
                3
            } else if n.is_multiple_of(1000) {
                6
            } else {
                9
            };
            s.push('.');
            s.extend(format!("{n:09}").chars().take(width));
        }
        if self.offset == 0 {
            s.push('Z')
        } else {
            let v = self.offset.abs();
            s.push(if self.offset < 0 { '-' } else { '+' });
            s.push_str(&format!("{:02}:{:02}", v / 3600, v / 60 % 60));
        }
        Ok(s)
    }
    pub fn parse_rfc3339(s: &str) -> Result<Self> {
        if s.len() > 64 {
            return Err(Error::Limit("RFC 3339"));
        }
        let mut input = s;
        let date = Date::take(&mut input)?;
        input = input
            .strip_prefix(['T', 't'])
            .ok_or(Error::Invalid("date separator"))?;
        let hour = digits(&mut input, 2)? as u8;
        let minute = pair(&mut input, ':')?;
        let second = pair(&mut input, ':')?;
        let mut nanos = 0;
        if let Some(rest) = input.strip_prefix('.') {
            input = rest;
            let count = input.bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=9).contains(&count) {
                return Err(Error::Invalid("fraction"));
            }
            nanos = digits(&mut input, count)? * 10u32.pow(9 - count as u32);
        }
        let offset = if matches!(input, "Z" | "z") {
            0
        } else {
            let sign = if input.starts_with('-') { -1 } else { 1 };
            input = input
                .strip_prefix(['+', '-'])
                .ok_or(Error::Invalid("offset"))?;
            let h = digits(&mut input, 2)? as i32;
            let m = pair(&mut input, ':')?;
            if !input.is_empty() || h > 23 || m > 59 {
                return Err(Error::Invalid("offset"));
            }
            sign * (h * 3600 + i32::from(m) * 60)
        };
        let value = Self {
            date,
            hour,
            minute,
            second,
            nanos,
            offset,
        };
        value.validate_rfc3339()?;
        Ok(value)
    }
}

fn digits(input: &mut &str, count: usize) -> Result<u32> {
    let (part, rest) = input
        .split_at_checked(count)
        .ok_or(Error::Invalid("digits"))?;
    *input = rest;
    if !part.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Invalid("digits"));
    }
    part.parse().map_err(|_| Error::Invalid("digits"))
}

fn pair(input: &mut &str, separator: char) -> Result<u8> {
    *input = input
        .strip_prefix(separator)
        .ok_or(Error::Invalid("separator"))?;
    Ok(digits(input, 2)? as u8)
}
