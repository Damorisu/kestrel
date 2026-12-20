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
