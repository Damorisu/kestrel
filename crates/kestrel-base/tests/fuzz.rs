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
