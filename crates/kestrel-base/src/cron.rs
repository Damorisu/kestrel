use crate::time::{Date, DateTime};
use crate::{Error, Result};

const DAY: i64 = 86_400;
const MONTHS: &[&str] = &[
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];
const WEEKDAYS: &[&str] = &["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

#[derive(Debug)]
struct Field(u64);

fn number(s: &str) -> Result<u8> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Error::Invalid("cron number"));
    }
    s.parse().map_err(|_| Error::Invalid("cron number"))
}

impl Field {
    fn parse(s: &str, min: u8, max: u8, names: &[&str]) -> Result<Self> {
        let value = |text: &str| {
            if let Some(index) = names
                .iter()
                .position(|name| name.eq_ignore_ascii_case(text))
            {
                return Ok(min + index as u8);
            }
            let n = number(text)?;
            if !(min..=max).contains(&n) {
                return Err(Error::Invalid("cron value"));
            }
            Ok(n)
        };
        let mut bits = 0;
        for (index, item) in s.split(',').enumerate() {
            if index >= 64 {
                return Err(Error::Limit("cron items"));
            }
            let (span, step) = match item.split_once('/') {
                Some((span, n)) => {
                    let step = number(n)?;
                    if !(1..=max - min + 1).contains(&step) {
                        return Err(Error::Invalid("cron step"));
                    }
                    (span, step)
                }
                None => (item, 1),
            };
            let (start, end) = if span == "*" {
                (min, max)
            } else if let Some((a, b)) = span.split_once('-') {
                (value(a)?, value(b)?)
            } else if span == item {
                let n = value(span)?;
                (n, n)
            } else {
                return Err(Error::Invalid("cron step target"));
            };
            if start > end {
                return Err(Error::Invalid("cron range"));
            }
            for n in (start..=end).step_by(usize::from(step)) {
                bits |= 1u64 << n;
            }
        }
        Ok(Self(bits))
    }

    fn has(&self, n: u8) -> bool {
        self.0 & (1u64 << n) != 0
    }
}

#[derive(Debug)]
pub struct Cron {
    minutes: Field,
    hours: Field,
    days: Field,
    months: Field,
    weekdays: Field,
    require_both: bool,
}

impl Cron {
    pub fn parse(text: &str) -> Result<Self> {
        if text.len() > 256 {
            return Err(Error::Limit("cron bytes"));
        }
        let expression = match text.trim_matches([' ', '\t']) {
            "@yearly" | "@annually" => "0 0 1 1 *",
            "@monthly" => "0 0 1 * *",
            "@weekly" => "0 0 * * 0",
            "@daily" | "@midnight" => "0 0 * * *",
            "@hourly" => "0 * * * *",
            s => s,
        };
        let mut fields = expression.split([' ', '\t']).filter(|s| !s.is_empty());
        let (Some(m), Some(h), Some(d), Some(month), Some(w), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Err(Error::Invalid("cron fields"));
        };
        Ok(Self {
            minutes: Field::parse(m, 0, 59, &[])?,
            hours: Field::parse(h, 0, 23, &[])?,
            days: Field::parse(d, 1, 31, &[])?,
            months: Field::parse(month, 1, 12, MONTHS)?,
            weekdays: Field::parse(w, 0, 7, WEEKDAYS)?,
            require_both: d.starts_with('*') || w.starts_with('*'),
        })
    }

    fn matches_date(&self, date: Date) -> bool {
        if !self.months.has(date.month) {
            return false;
        }
        let day = self.days.has(date.day);
        let w = date.weekday();
        let weekday = self.weekdays.has(w) || (w == 0 && self.weekdays.has(7));
        if self.require_both {
            day && weekday
        } else {
            day || weekday
        }
    }

    pub fn next_after(
        &self,
        after: i64,
        offset_at: impl Fn(i64) -> Result<i32>,
    ) -> Result<Option<i64>> {
        let offset = |t| {
            let seconds = i64::from(offset_at(t)?);
            if seconds.abs() >= DAY {
                return Err(Error::Invalid("cron offset"));
            }
            Ok(seconds)
        };
        let start = DateTime::from_unix(after, 0, offset(after)? as i32)?;
        let first = start.date.to_days();
        for day in first..first + 1830 {
            let date = Date::from_days(day)?;
            if !self.matches_date(date) {
                continue;
            }
            for hour in (0..24).filter(|&h| self.hours.has(h)) {
                for minute in (0..60).filter(|&m| self.minutes.has(m)) {
                    if day == first && (hour, minute) <= (start.hour, start.minute) {
                        continue;
                    }
                    let wall = day * DAY + i64::from(hour) * 3600 + i64::from(minute) * 60;
                    let mut earliest = None;
                    for delta in [offset(wall - DAY)?, offset(wall + DAY)?] {
                        let t = wall - delta;
                        if offset(t)? == delta {
                            earliest = Some(earliest.map_or(t, |prev: i64| prev.min(t)));
                        }
                    }
                    if let Some(t) = earliest
                        && t > after
                    {
                        return Ok(Some(t));
                    }
                }
            }
        }
        Ok(None)
    }

    pub fn next_local(&self, after: i64) -> Result<Option<i64>> {
        self.next_after(after, |t| {
            kestrel_sys::time::local_offset(t).map_err(Error::Sys)
        })
    }
}
