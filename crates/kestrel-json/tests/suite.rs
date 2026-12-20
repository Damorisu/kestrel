#![allow(clippy::unwrap_used, clippy::panic)]
use kestrel_base::{hex, sha256};
use kestrel_json::{ErrorKind as K, parse, to_string};
use std::{collections::BTreeSet, fs, path::Path};

fn expected(name: &str) -> Result<(), K> {
    match name {
        "i_number_double_huge_neg_exp" => Ok(()),
        "i_number_huge_exp" => Ok(()),
        "i_number_neg_int_huge_exp" => Ok(()),
        "i_number_pos_double_huge_exp" => Ok(()),
        "i_number_real_neg_overflow" => Ok(()),
        "i_number_real_pos_overflow" => Ok(()),
        "i_number_real_underflow" => Ok(()),
        "i_number_too_big_neg_int" => Ok(()),
        "i_number_too_big_pos_int" => Ok(()),
        "i_number_very_big_negative_int" => Ok(()),
        "i_object_key_lone_2nd_surrogate" => Err(K::LoneSurrogate),
        "i_string_1st_surrogate_but_2nd_missing" => Err(K::LoneSurrogate),
        "i_string_1st_valid_surrogate_2nd_invalid" => Err(K::LoneSurrogate),
        "i_string_UTF-16LE_with_BOM" => Err(K::Utf8),
        "i_string_UTF-8_invalid_sequence" => Err(K::Utf8),
        "i_string_UTF8_surrogate_U+D800" => Err(K::Utf8),
        "i_string_incomplete_surrogate_and_escape_valid" => Err(K::LoneSurrogate),
        "i_string_incomplete_surrogate_pair" => Err(K::LoneSurrogate),
        "i_string_incomplete_surrogates_escape_valid" => Err(K::LoneSurrogate),
        "i_string_invalid_lonely_surrogate" => Err(K::LoneSurrogate),
        "i_string_invalid_surrogate" => Err(K::LoneSurrogate),
        "i_string_invalid_utf-8" => Err(K::Utf8),
        "i_string_inverted_surrogates_U+1D11E" => Err(K::LoneSurrogate),
        "i_string_iso_latin_1" => Err(K::Utf8),
        "i_string_lone_second_surrogate" => Err(K::LoneSurrogate),
        "i_string_lone_utf8_continuation_byte" => Err(K::Utf8),
        "i_string_not_in_unicode_range" => Err(K::Utf8),
        "i_string_overlong_sequence_2_bytes" => Err(K::Utf8),
        "i_string_overlong_sequence_6_bytes" => Err(K::Utf8),
        "i_string_overlong_sequence_6_bytes_null" => Err(K::Utf8),
        "i_string_truncated-utf-8" => Err(K::Utf8),
        "i_string_utf16BE_no_BOM" => Err(K::Utf8),
        "i_string_utf16LE_no_BOM" => Err(K::Utf8),
        "i_structure_500_nested_arrays" => Err(K::Depth),
        "i_structure_UTF-8_BOM_empty_object" => Err(K::Bom),
        _ => panic!("unknown case {name}"),
    }
}

fn files(dir: &Path) -> BTreeSet<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

#[test]
fn suite_hashes_outcomes_and_roundtrips() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/data/JSONTestSuite");
    assert_eq!(
        files(&root),
        BTreeSet::from(["LICENSE".into(), "SHA256SUMS".into(), "test_parsing".into()])
    );
    let mut paths = files(&root.join("test_parsing"))
        .into_iter()
        .map(|f| format!("test_parsing/{f}"))
        .collect::<BTreeSet<_>>();
    paths.insert("LICENSE".into());
    let mut cases = Vec::new();
    for line in fs::read_to_string(root.join("SHA256SUMS")).unwrap().lines() {
        let (hash, path) = line.split_once("  ").unwrap();
        assert!(paths.remove(path));
        let bytes = fs::read(root.join(path)).unwrap();
        assert_eq!(hex::encode(&sha256::digest(&bytes)), hash, "{path}");
        if path != "LICENSE" {
            cases.push((path.to_owned(), bytes))
        }
    }
    assert!(paths.is_empty());
    let (mut y, mut n, mut i, mut duplicates) = (0, 0, 0, 0);
    for (path, bytes) in cases {
        let name = path
            .strip_prefix("test_parsing/")
            .unwrap()
            .strip_suffix(".json")
            .unwrap();
        let result = parse(&bytes);
        if name.starts_with("y_") {
            y += 1;
            if matches!(
                name,
                "y_object_duplicated_key" | "y_object_duplicated_key_and_value"
            ) {
                duplicates += 1;
                assert_eq!(result.unwrap_err().kind, K::DuplicateKey);
            } else {
                let v = result.unwrap_or_else(|e| panic!("{name} {e}"));
                assert_eq!(parse(to_string(&v).unwrap().as_bytes()), Ok(v), "{name}");
            }
        } else if name.starts_with("n_") {
            n += 1;
            assert!(result.is_err(), "{name}")
        } else {
            i += 1;
            assert_eq!(
                result.map(|_| ()).map_err(|e| e.kind),
                expected(name),
                "{name}"
            )
        }
    }
    assert_eq!((y, n, i, duplicates), (95, 188, 35, 2));
}
