use crate::rng::Rng;
use crate::{Error, base64::*, hash::*, hex, sha256};
use std::{fs, path::PathBuf};

#[test]
fn fnv_vectors() {
    assert_eq!(fnv1a32(b""), 0x811c9dc5);
    assert_eq!(fnv1a64(b""), 0xcbf29ce484222325);
    assert_eq!(fnv1a32(b"a"), 0xe40c292c);
    assert_eq!(fnv1a64(b"a"), 0xaf63dc4c8601ec8c);
}

#[test]
fn crc_vector_and_splits() {
    let bytes = b"123456789";
    assert_eq!(crc32(bytes), 0xcbf43926);
    assert_eq!(crc32(b""), 0);
    for split in 0..=bytes.len() {
        let (left, right) = bytes.split_at(split);
        let mut crc = Crc32::new();
        crc.update(left);
        crc.update(right);
        assert_eq!(crc.finish(), crc32(bytes));
    }
}

#[test]
fn sha_fips() {
    for (input, expected) in [
        (
            "",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
    ] {
        assert_eq!(hex::encode(&sha256::digest(input.as_bytes())), expected);
    }
}

#[test]
fn sha_million_a() {
    assert_eq!(
        hex::encode(&sha256::digest(&vec![b'a'; 1_000_000])),
        "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
    );
}

#[test]
fn sha_boundaries() {
    for len in [55, 56, 63, 64, 65] {
        let bytes: Vec<u8> = (0..len).collect();
        let mut hash = sha256::Sha256::new();
        for byte in &bytes {
            hash.update(std::slice::from_ref(byte));
        }
        assert_eq!(hash.finish(), sha256::digest(&bytes));
    }
}

#[test]
fn rfc4648() -> crate::Result<()> {
    for (bytes, standard, url) in [
        (b"".as_slice(), "", ""),
        (b"f", "Zg==", "Zg"),
        (b"fo", "Zm8=", "Zm8"),
        (b"foo", "Zm9v", "Zm9v"),
        (b"foob", "Zm9vYg==", "Zm9vYg"),
        (b"fooba", "Zm9vYmE=", "Zm9vYmE"),
        (b"foobar", "Zm9vYmFy", "Zm9vYmFy"),
        (&[251, 255], "+/8=", "-_8"),
    ] {
        assert_eq!(encode(bytes), standard);
        assert_eq!(encode_url(bytes), url);
        assert_eq!(decode(standard)?, bytes);
        assert_eq!(decode_url(url)?, bytes);
    }
    Ok(())
}

#[test]
fn base64_roundtrip() -> crate::Result<()> {
    for len in 0..=300 {
        let bytes: Vec<_> = (0..len).map(|i| (i * 73 + 19) as u8).collect();
        assert_eq!(decode(&encode(&bytes))?, bytes);
        assert_eq!(decode_url(&encode_url(&bytes))?, bytes);
    }
    Ok(())
}

fn reject(standard: &[&str], url: &[&str]) {
    for input in standard {
        assert!(matches!(decode(input), Err(Error::Invalid(_))), "{input:?}");
    }
    for input in url {
        assert!(
            matches!(decode_url(input), Err(Error::Invalid(_))),
            "{input:?}"
        );
    }
}

#[test]
fn reject_space() {
    reject(&["AA A", "AAA\n", "\tAAA"], &["AA A", "AAA\n", "\tAAA"]);
}
#[test]
fn reject_bits() {
    reject(&["QR==", "Zm9="], &["QR", "Zm9"]);
}
#[test]
fn reject_padding() {
    reject(
        &["A=AA", "AA==AAAA", "A===", "===="],
        &["A=AA", "QQ==", "Zm8="],
    );
}
#[test]
fn reject_alphabet() {
    reject(&["-AAA", "_AAA", "éAA"], &["+AAA", "/AAA", "éAA"]);
}
#[test]
fn reject_length() {
    reject(&["A", "QQ", "QQ=", "Zm8", "AAAAA"], &["A", "AAAAA"]);
}

#[test]
fn hex_roundtrip() -> crate::Result<()> {
    let bytes: Vec<_> = (0..=255).collect();
    assert_eq!(hex::encode(&[0, 171, 255]), "00abff");
    assert_eq!(hex::decode("00AbFf")?, [0, 171, 255]);
    assert_eq!(hex::decode(&hex::encode(&bytes))?, bytes);
    assert!(hex::decode("")?.is_empty());
    Ok(())
}

#[test]
fn hex_invalid() {
    for input in ["a", "000", "0g", "g0", " 0", "é"] {
        assert!(matches!(hex::decode(input), Err(Error::Invalid(_))));
    }
}

#[test]
fn error_display_and_sources() {
    use std::error::Error as _;

    for error in [Error::Invalid("digit"), Error::Limit("size")] {
        assert!(!error.to_string().is_empty());
        assert!(error.source().is_none());
    }
    for error in [
        Error::Sys(kestrel_sys::Error::Invalid("path")),
        Error::Io(std::io::Error::other("read")),
    ] {
        assert_eq!(error.to_string(), error.source().unwrap().to_string());
    }
}

pub(crate) struct Temp(pub PathBuf);
impl Temp {
    pub fn new() -> Self {
        let path = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "kestrel-check-{:016x}",
            Rng::from_entropy().unwrap().next_u64()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
