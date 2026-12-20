use kestrel_json::{parse, to_string};

#[test]
#[ignore]
fn fuzz_json() {
    kestrel_base::fuzz::run(
        "json",
        &[
            b"null",
            br#"{"a":[true,false,null,-1.2e3]}"#,
            br#""\uD834\uDD1E""#,
            b"[]",
            b"0",
        ],
        |bytes| {
            if let Ok(value) = parse(bytes) {
                let output = to_string(&value).unwrap();
                assert_eq!(parse(output.as_bytes()).unwrap(), value);
            }
            Ok(())
        },
    )
    .unwrap();
}
