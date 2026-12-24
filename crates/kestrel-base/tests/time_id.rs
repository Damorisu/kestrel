use kestrel_base::{
    Error, Result,
    id::Id,
    time::{Date, DateTime},
};

#[test]
fn all_dates() -> Result<()> {
    let mut days = -719162;
    for year in 1..=9999 {
        let leap = year % 400 == 0 || (year % 4 == 0 && year % 100 != 0);
        let lengths = [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        for (month, length) in (1..=12).zip(lengths) {
            for day in 1..=length {
                let date = Date::new(year, month, day)?;
                assert_eq!(date.to_days(), days);
                assert_eq!(Date::from_days(days)?, date);
                days += 1;
            }
            assert!(matches!(
                Date::new(year, month, length + 1),
                Err(Error::Invalid(_))
            ));
        }
    }
    assert_eq!(days, 2932897);
    Ok(())
}

#[test]
fn dates_are_written_and_read_the_same_way() -> Result<()> {
    for (date, text) in [
        (Date::new(2026, 12, 23)?, "2026-12-23"),
        (Date::new(1, 1, 1)?, "0001-01-01"),
        (Date::new(9999, 12, 31)?, "9999-12-31"),
    ] {
        assert_eq!(date.to_string(), text);
        assert_eq!(Date::parse(text)?, date);
    }
    let wrong = [
        "",
        "2026",
        "2026-12",
        "2026-12-",
        "2026-1-2",
        "2026-02-30",
        "2026-13-01",
        "0000-01-01",
        "2026-12-23 ",
        " 2026-12-23",
        "2026/12/23",
        "+026-12-23",
        "2026-12-23T",
        "이천이십육",
    ];
    for text in wrong {
        assert!(
            matches!(Date::parse(text), Err(Error::Invalid(_))),
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn date_anchors() -> Result<()> {
    let epoch = Date::new(1970, 1, 1)?;
    assert_eq!(epoch.to_days(), 0);
    assert_eq!(epoch.weekday(), 4);
    assert_eq!(Date::from_days(-4)?.weekday(), 0);
    assert_eq!(Date::new(1, 1, 1)?.weekday(), 1);
    assert_eq!(Date::new(2000, 3, 1)?.to_days(), 11017);
    assert_eq!(Date::new(9999, 12, 31)?.to_days(), 2932896);
    assert!(Date::new(2000, 2, 29).is_ok());
    for (y, m, d) in [
        (1900, 2, 29),
        (0, 1, 1),
        (10000, 1, 1),
        (1, 0, 1),
        (1, 1, 0),
    ] {
        assert!(matches!(Date::new(y, m, d), Err(Error::Invalid(_))));
    }
    for d in [i64::MIN, -719163, 2932897, i64::MAX] {
        assert!(Date::from_days(d).is_err())
    }
    Ok(())
}

#[test]
fn rfc_examples() -> Result<()> {
    for (s, canonical) in [
        ("1985-04-12T23:20:50.52Z", "1985-04-12T23:20:50.520Z"),
        ("1970-01-01T00:00:00.1+00:00", "1970-01-01T00:00:00.100Z"),
        ("1996-12-19T16:39:57-08:00", "1996-12-19T16:39:57-08:00"),
        (
            "1937-01-01T12:00:27.87+00:20",
            "1937-01-01T12:00:27.870+00:20",
        ),
        ("0001-01-01t00:00:00.00001z", "0001-01-01T00:00:00.000010Z"),
        (
            "9999-12-31T23:59:59.000000001-00:00",
            "9999-12-31T23:59:59.000000001Z",
        ),
    ] {
        let v = DateTime::parse_rfc3339(s)?;
        let written = v.to_rfc3339()?;
        assert_eq!(written, canonical);
        assert_eq!(DateTime::parse_rfc3339(&written)?, v);
        let (secs, nanos) = v.to_unix();
        assert_eq!(DateTime::from_unix(secs, nanos, v.offset)?, v);
    }
    for s in ["1990-12-31T23:59:60Z", "1990-12-31T15:59:60-08:00"] {
        assert!(matches!(DateTime::parse_rfc3339(s), Err(Error::Invalid(_))));
    }
    Ok(())
}

#[test]
fn reject_rfc() {
    for s in [
        "2026-13-01T00:00:00Z",
        "2026-02-30T00:00:00Z",
        "2026-1-01T00:00:00Z",
        "2026/01/01T00:00:00Z",
        "2026-01-01 00:00:00Z",
        "2026-01-01T00:00:00+24:00",
        "2026-01-01T00:00:00-00:60",
        "2026-01-01T00:00:00.1234567890Z",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:60:00Z",
        "2026-01-01T00:00:00",
        "2026-01-01T00:00:00Z ",
        "202가",
        "+026-01-01T00:00:00Z",
    ] {
        assert!(
            matches!(DateTime::parse_rfc3339(s), Err(Error::Invalid(_))),
            "{s}"
        );
    }
    assert!(matches!(
        DateTime::parse_rfc3339(&"0".repeat(64)),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        DateTime::parse_rfc3339(&"0".repeat(65)),
        Err(Error::Limit(_))
    ));
}

#[test]
fn wall_date_limits() -> Result<()> {
    for (s, offset, text) in [
        (-719162 * 86400i64, 86340, "0001-01-01T00:00:00+23:59"),
        (2932897 * 86400i64 - 1, -86340, "9999-12-31T23:59:59-23:59"),
    ] {
        let unix = s - i64::from(offset);
        let value = DateTime::from_unix(unix, 0, offset)?;
        assert_eq!(value.to_rfc3339()?, text);
        assert_eq!(DateTime::parse_rfc3339(text)?.to_unix(), (unix, 0));
        assert!(matches!(
            DateTime::from_unix(unix, 0, offset - offset.signum()),
            Err(Error::Invalid(_))
        ));
    }
    Ok(())
}

#[test]
fn reject_invalid_fields() -> Result<()> {
    let v = DateTime::from_unix(0, 0, 0)?;
    for invalid in [
        DateTime {
            date: Date { day: 0, ..v.date },
            ..v
        },
        DateTime { hour: 24, ..v },
        DateTime { minute: 60, ..v },
        DateTime { second: 60, ..v },
        DateTime {
            nanos: 1_000_000_000,
            ..v
        },
        DateTime { offset: 86400, ..v },
    ] {
        assert!(matches!(invalid.to_rfc3339(), Err(Error::Invalid(_))));
    }
    Ok(())
}

#[test]
fn unix_bounds() -> Result<()> {
    assert_eq!(
        DateTime::from_unix(-1, 1, 0)?.to_rfc3339()?,
        "1969-12-31T23:59:59.000000001Z"
    );
    assert_eq!(
        DateTime::parse_rfc3339("1970-01-01T00:00:00+01:00")?.to_unix(),
        (-3600, 0)
    );
    for offset in [-86399, 86399] {
        let v = DateTime::from_unix(-1, 999999999, offset)?;
        assert_eq!(v.to_unix(), (-1, 999999999));
        assert!(matches!(v.to_rfc3339(), Err(Error::Invalid(_))));
    }
    for (s, n, o) in [
        (i64::MAX, 0, 1),
        (i64::MIN, 0, -1),
        (0, 0, i32::MIN),
        (0, 0, 86400),
        (0, 0, -86400),
        (0, 1000000000, 0),
    ] {
        assert!(DateTime::from_unix(s, n, o).is_err());
    }
    assert_eq!(DateTime::now_utc()?.offset, 0);
    let local = DateTime::now_local()?;
    let (s, n) = local.to_unix();
    assert_eq!(local, DateTime::local(s, n)?);
    assert_eq!(
        local.offset,
        kestrel_sys::time::local_offset(s).map_err(Error::Sys)?
    );
    Ok(())
}

#[test]
fn ordered_ids() -> Result<()> {
    let mut previous = None;
    for _ in 0..10000 {
        let id = Id::new()?;
        assert_eq!(Id::parse(&id.to_string())?, id);
        if let Some(last) = previous {
            assert!(last < id)
        }
        previous = Some(id);
    }
    for (s, ms) in [
        ("00000000000000000000000000", 0),
        ("00000000010000000000000000", 1),
        ("7ZZZZZZZZZZZZZZZZZZZZZZZZZ", (1 << 48) - 1),
    ] {
        let id = Id::parse(s)?;
        assert_eq!(id.timestamp_ms(), ms);
        assert_eq!(id.to_string(), s);
    }
    Ok(())
}

#[test]
fn reject_ids() {
    for s in [
        "0".repeat(25),
        "0".repeat(27),
        format!("8{}", "0".repeat(25)),
    ]
    .into_iter()
    .chain("aILOU-".chars().map(|ch| format!("{}{ch}", "0".repeat(25))))
    {
        assert!(matches!(Id::parse(&s), Err(Error::Invalid(_))));
    }
}
