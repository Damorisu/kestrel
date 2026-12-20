use kestrel_base::{base64, fuzz, hex};

fn roundtrip(
    name: &str,
    encode: fn(&[u8]) -> String,
    decode: fn(&str) -> kestrel_base::Result<Vec<u8>>,
    fold: bool,
) -> Result<(), fuzz::Failure> {
    fuzz::run(
        name,
        &[b"", b"AA==", b"ff", b"+/8=", b"-_8", b"QR=="],
        |bytes| {
            assert_eq!(decode(&encode(bytes)).map_err(|e| e.to_string())?, bytes);
            if let Ok(text) = std::str::from_utf8(bytes)
                && let Ok(decoded) = decode(text)
            {
                let canonical = encode(&decoded);
                if fold {
                    assert!(canonical.eq_ignore_ascii_case(text))
                } else {
                    assert_eq!(canonical, text)
                }
            }
            Ok(())
        },
    )
    .map(|_| ())
}

#[test]
#[ignore]
fn fuzz_base64() -> Result<(), fuzz::Failure> {
    roundtrip("base64", base64::encode, base64::decode, false)
}
#[test]
#[ignore]
fn fuzz_base64_url() -> Result<(), fuzz::Failure> {
    roundtrip("base64_url", base64::encode_url, base64::decode_url, false)
}
#[test]
#[ignore]
fn fuzz_hex() -> Result<(), fuzz::Failure> {
    roundtrip("hex", hex::encode, hex::decode, true)
}

#[test]
#[ignore]
fn fuzz_rfc3339() -> Result<(), fuzz::Failure> {
    use kestrel_base::time::DateTime;
    fuzz::run(
        "rfc3339",
        &[
            b"1985-04-12T23:20:50.52Z",
            b"0001-01-01t00:00:00-23:59",
            b"9999-12-31T23:59:59.999999999+00:20",
        ],
        |bytes| {
            if let Ok(s) = std::str::from_utf8(bytes)
                && let Ok(value) = DateTime::parse_rfc3339(s)
            {
                let text = value.to_rfc3339().map_err(|e| e.to_string())?;
                assert_eq!(
                    DateTime::parse_rfc3339(&text).map_err(|e| e.to_string())?,
                    value
                );
            }
            Ok(())
        },
    )
    .map(|_| ())
}

#[test]
#[ignore]
fn fuzz_id() -> Result<(), fuzz::Failure> {
    use kestrel_base::id::Id;
    fuzz::run(
        "id",
        &[
            b"00000000000000000000000000",
            b"7ZZZZZZZZZZZZZZZZZZZZZZZZZ",
            b"01ARZ3NDEKTSV4RRFFQ69G5FAV",
        ],
        |bytes| {
            if let Ok(s) = std::str::from_utf8(bytes)
                && let Ok(id) = Id::parse(s)
            {
                assert_eq!(id.to_string(), s);
            }
            Ok(())
        },
    )
    .map(|_| ())
}

fn cron_field(field: &str, actual: u8, first: u8, names: &str) -> bool {
    let value = |s: &str| {
        s.parse::<u8>().ok().or_else(|| {
            names
                .split_whitespace()
                .position(|name| s.eq_ignore_ascii_case(name))
                .map(|i| first + i as u8)
        })
    };
    field.split(',').any(|item| {
        let (range, step) = item.split_once('/').unwrap_or((item, "1"));
        let Ok(step) = step.parse::<u8>() else {
            return false;
        };
        let start = if range == "*" {
            first
        } else if let Some((a, b)) = range.split_once('-') {
            let (Some(a), Some(b)) = (value(a), value(b)) else {
                return false;
            };
            if actual > b {
                return false;
            }
            a
        } else {
            return value(range) == Some(actual);
        };
        actual >= start && (actual - start).is_multiple_of(step)
    })
}

fn cron_matches(s: &str, dt: kestrel_base::time::DateTime) -> bool {
    let date = dt.date;
    let w = date.weekday();
    let midnight = dt.hour == 0 && dt.minute == 0;
    match s.split_ascii_whitespace().collect::<Vec<_>>().as_slice() {
        ["@hourly"] => dt.minute == 0,
        ["@daily" | "@midnight"] => midnight,
        ["@weekly"] => midnight && w == 0,
        ["@monthly"] => midnight && date.day == 1,
        ["@yearly" | "@annually"] => midnight && date.day == 1 && date.month == 1,
        [m, h, d, month, weekday] => {
            let day = cron_field(d, date.day, 1, "");
            let dow = cron_field(weekday, w, 0, "Sun Mon Tue Wed Thu Fri Sat")
                || (w == 0 && cron_field(weekday, 7, 0, "Sun Mon Tue Wed Thu Fri Sat"));
            let either = !d.starts_with('*') && !weekday.starts_with('*');
            cron_field(m, dt.minute, 0, "")
                && cron_field(h, dt.hour, 0, "")
                && cron_field(
                    month,
                    date.month,
                    1,
                    "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec",
                )
                && ((day && dow) || (either && (day || dow)))
        }
        _ => false,
    }
}

#[test]
#[ignore]
fn fuzz_cron() -> Result<(), fuzz::Failure> {
    use kestrel_base::{cron::Cron, hash, time::DateTime};
    fuzz::run(
        "cron",
        &[
            b"* * * * *",
            b"*/15 * * * *",
            b"0 9 * JAN-DEC MON-FRI",
            b"0 0 29 2 *",
            b"0 0 */2 * MON",
            b"0 0 1 * 7",
            b"1,3-9/2 * * * *",
            b"@daily",
        ],
        |bytes| {
            if let Ok(s) = std::str::from_utf8(bytes)
                && let Ok(cron) = Cron::parse(s)
            {
                let t = i64::from(hash::fnv1a32(bytes)) - 1_000_000_000;
                if let Some(u) = cron.next_after(t, |_| Ok(0)).map_err(|e| e.to_string())? {
                    let dt = DateTime::from_unix(u, 0, 0).map_err(|e| e.to_string())?;
                    assert!(u > t && dt.second == 0 && cron_matches(s, dt));
                }
            }
            Ok(())
        },
    )
    .map(|_| ())
}
