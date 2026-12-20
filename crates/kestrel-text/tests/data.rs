use kestrel_base::{hex, sha256};
use std::{fs, path::Path};

#[test]
fn unicode_sources() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/unicode-18.0.0");
    let mut names = Vec::new();
    for item in fs::read_dir(&dir).unwrap() {
        let entry = item.unwrap();
        assert!(entry.file_type().unwrap().is_file());
        let name = entry.file_name().into_string().unwrap();
        if name != "SHA256SUMS" {
            names.push(name);
        }
    }
    names.sort();
    assert_eq!(names.len(), 8);
    let mut sums = Vec::new();
    for name in names {
        let bytes = fs::read(dir.join(&name)).unwrap();
        sums.push(format!("{}  {name}", hex::encode(&sha256::digest(&bytes))));
    }
    let manifest = fs::read_to_string(dir.join("SHA256SUMS")).unwrap();
    let mut lines: Vec<_> = manifest.lines().collect();
    lines.sort_by_key(|line| line.split_once("  ").unwrap().1);
    assert_eq!(lines, sums);
    assert_eq!(
        hex::encode(&sha256::digest(manifest.as_bytes())),
        "183d37c829cac9923bc320e393a091fcd5231ee9fa0541e4b01cd0e294dcbd1b"
    );
}

#[test]
fn derived_core_parts() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/unicode-18.0.0");
    let mut joined = Vec::new();
    for n in 1..=2 {
        let bytes = fs::read(dir.join(format!("DerivedCoreProperties-{n}.txt"))).unwrap();
        assert!(bytes.len() < 1024 * 1024);
        assert!(bytes.ends_with(b"\n"));
        joined.extend(bytes);
    }
    assert_eq!(
        hex::encode(&sha256::digest(&joined)),
        "09c928886a178fcafd93c29e4bd59073a058e5a100b716d425cb563ab50f68c9"
    );
}
