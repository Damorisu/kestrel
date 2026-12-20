use kestrel_base::{Error, Result, cron::Cron};

#[test]
fn rejects_invalid_fields() {
    for s in [
        "60 * * * *",
        "0 24 * * *",
        "0 0 0 * *",
        "0 0 * 13 *",
        "0 0 * * 8",
        "5-1 * * * *",
        "*/0 * * * *",
        "*/61 * * * *",
        "* * * *",
        "* * * * * *",
        "",
        "@reboot",
        "@other",
        "@DAILY",
        "* * * * *\n",
        "1/2 * * * *",
        "1,,2 * * * *",
        "+1 * * * *",
        "* * * DEC-JAN *",
        "* * * * Monday",
        "* * * * */9",
        "0 0 * * MON/1",
    ] {
        assert!(matches!(Cron::parse(s), Err(Error::Invalid(_))), "{s:?}");
    }
}

#[test]
fn parser_limits() {
    assert!(Cron::parse(&format!("{:256}", "@daily")).is_ok());
    assert!(matches!(
        Cron::parse(&format!("{:257}", "@daily")),
        Err(Error::Limit(_))
    ));
    let list = |n| format!("{} * * * *", vec!["1"; n].join(","));
    assert!(Cron::parse(&list(64)).is_ok());
    assert!(matches!(Cron::parse(&list(65)), Err(Error::Limit(_))));
}

#[test]
fn utc_schedule() -> Result<()> {
    for (s, t, u) in [
        ("* * * * *", -1, 0),
        ("* * * * *", 0, 60),
        ("000-000/60 00 * * */8", 0, 259200),
        ("*/15 * * * *", 900, 1800),
        ("0 9 * * MON-FRI", 118800, 378000),
        ("0 0 29 2 *", 0, 68169600),
        ("0 0 1 * MON", 0, 345600),
        ("0 0 1 * MON", 2505600, 2678400),
        ("0 0 */2 * MON", 345600, 1555200),
        ("0 0 1 * */2", 0, 2678400),
        ("0 0 * * 7", 0, 259200),
        ("\t0,5-20/3  0 * jAn-mar sUn", 259500, 259680),
    ] {
        assert_eq!(Cron::parse(s)?.next_after(t, |_| Ok(0))?, Some(u), "{s}");
    }
    assert_eq!(Cron::parse("0 0 30 2 *")?.next_after(0, |_| Ok(0))?, None);
    Ok(())
}

#[test]
fn aliases() -> Result<()> {
    assert_eq!(
        Cron::parse("\t@daily  ")?.next_after(0, |_| Ok(0))?,
        Some(86400)
    );
    for (s, u) in [
        ("@yearly", 31536000),
        ("@annually", 31536000),
        ("@monthly", 2678400),
        ("@weekly", 259200),
        ("@daily", 86400),
        ("@midnight", 86400),
        ("@hourly", 3600),
    ] {
        assert_eq!(Cron::parse(s)?.next_after(0, |_| Ok(0))?, Some(u), "{s}");
    }
    Ok(())
}

#[test]
fn search_window() -> Result<()> {
    let leap = kestrel_base::time::Date::new(2104, 2, 29)?.to_days() * 86400;
    let cron = Cron::parse("0 0 29 2 *")?;
    assert_eq!(cron.next_after(leap - 1829 * 86400, |_| Ok(0))?, Some(leap));
    assert_eq!(cron.next_after(leap - 1830 * 86400, |_| Ok(0))?, None);
    assert!(matches!(
        cron.next_after(2932896 * 86400, |_| Ok(0)),
        Err(Error::Invalid(_))
    ));
    Ok(())
}

#[test]
fn local_schedule() -> Result<()> {
    let cron = Cron::parse("@daily")?;
    let local = |t| kestrel_sys::time::local_offset(t).map_err(Error::Sys);
    assert_eq!(cron.next_local(0)?, cron.next_after(0, local)?);
    if local(i64::MAX).is_err() {
        assert!(matches!(cron.next_local(i64::MAX), Err(Error::Sys(_))));
    }
    Ok(())
}

#[test]
fn dst_gap_and_fold() -> Result<()> {
    let zone = |t| Ok(if (7200..871200).contains(&t) { 3600 } else { 0 });
    let cron = Cron::parse("30 2 * * *")?;
    assert_eq!(cron.next_after(0, zone)?, Some(91800));
    assert_eq!(cron.next_after(864000, zone)?, Some(869400));
    assert_eq!(cron.next_after(869400, zone)?, Some(959400));
    assert_eq!(cron.next_after(871200, zone)?, Some(959400));
    Ok(())
}

#[test]
fn offsets_and_errors() -> Result<()> {
    let cron = Cron::parse("* * * * *")?;
    assert_eq!(cron.next_after(0, |_| Ok(-1))?, Some(1));
    for invalid in [-86400, 86400, i32::MIN] {
        for at in [0, 60 - 86400, 60 + 86400, 60] {
            assert!(matches!(
                cron.next_after(0, |t| Ok(if t == at { invalid } else { 0 })),
                Err(Error::Invalid(_))
            ));
        }
    }
    assert!(matches!(
        cron.next_after(0, |_| Err(Error::Limit("zone"))),
        Err(Error::Limit("zone"))
    ));
    for t in [i64::MIN, i64::MAX] {
        assert!(matches!(
            cron.next_after(t, |_| Ok(0)),
            Err(Error::Invalid(_))
        ));
    }
    Ok(())
}
