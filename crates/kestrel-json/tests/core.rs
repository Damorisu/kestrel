use kestrel_json::{ErrorKind as K, *};
use std::io;

fn nested(n: usize) -> String {
    format!("{}0{}", "[".repeat(n), "]".repeat(n))
}

#[test]
fn limits() {
    let mut limits = Limits::default();
    assert_eq!(
        limits,
        Limits {
            max_depth: 64,
            max_bytes: 16 << 20
        }
    );
    assert!(parse(nested(64).as_bytes()).is_ok());
    assert_eq!(
        parse(nested(65).as_bytes()),
        Err(Error {
            kind: K::Depth,
            offset: 64
        })
    );
    for depth in [0, 257, usize::MAX] {
        limits.max_depth = depth;
        assert_eq!(parse_with(b"0", &limits).unwrap_err().kind, K::Depth)
    }
    limits.max_depth = 1;
    assert!(parse_with(b"[0]", &limits).is_ok());
    assert_eq!(
        parse_with(br#"{"a":[]}"#, &limits).unwrap_err().kind,
        K::Depth
    );
    limits.max_bytes = 3;
    assert!(parse_with(b"[0]", &limits).is_ok());
    assert_eq!(
        parse_with(b"[0]\xff", &limits),
        Err(Error {
            kind: K::Size,
            offset: 3
        })
    );
    limits.max_bytes = 1 << 30;
    assert!(parse_with(b"0", &limits).is_ok());
    limits.max_bytes += 1;
    assert_eq!(parse_with(b"0", &limits).unwrap_err().kind, K::Size);
}

#[test]
fn whitespace_and_controls() {
    assert_eq!(parse(b" \t\r\nnull\n\r\t "), Ok(Value::Null));
    for c in 0..=31 {
        assert_eq!(parse(&[b'"', c, b'"']).unwrap_err().kind, K::ControlChar);
        let space = matches!(c, b'\t' | b'\r' | b'\n');
        assert_eq!(parse(&[c, b'0']).is_ok(), space);
        assert_eq!(parse(&[b'0', c]).is_ok(), space);
    }
}

#[test]
fn object_depth() {
    let limits = Limits {
        max_depth: 256,
        ..Limits::default()
    };
    let input = format!("{}0{}", r#"{"k":"#.repeat(256), "}".repeat(256));
    let value = parse_with(input.as_bytes(), &limits).unwrap();
    assert_eq!(to_string(&value).unwrap(), input);
    let deeper = format!(r#"{{"k":{input}}}"#);
    assert_eq!(
        parse_with(deeper.as_bytes(), &limits).unwrap_err().kind,
        K::Depth
    );
    let mut object = Object::new();
    object.insert("k".into(), value);
    let mut out = Vec::new();
    assert_eq!(
        write(&mut out, &Value::Object(object)).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(out.is_empty());
}

#[test]
fn many_keys() {
    let mut input = String::from("{");
    for k in 0..19999 {
        use std::fmt::Write;
        write!(input, "\"{k}\":0,").unwrap()
    }
    let unique = format!("{input}\"19999\":0}}");
    let v = parse(unique.as_bytes()).unwrap();
    assert_eq!(v.as_object().unwrap().len(), 20000);
    input.push_str(r#""\u0030":1}"#);
    assert_eq!(parse(input.as_bytes()).unwrap_err().kind, K::DuplicateKey);
}

#[test]
fn numbers() {
    for n in [i64::MIN, 0, i64::MAX] {
        assert_eq!(Number::from_i64(n).as_i64(), Some(n))
    }
    assert_eq!(Number::from_u64(u64::MAX).as_u64(), Some(u64::MAX));
    let two63 = 9_223_372_036_854_775_808.0;
    let two64 = 18_446_744_073_709_551_616.0;
    for (s, i, u, f) in [
        (
            "9223372036854775807",
            Some(i64::MAX),
            Some(i64::MAX as u64),
            Some(two63),
        ),
        ("9223372036854775808", None, Some(1 << 63), Some(two63)),
        ("-9223372036854775808", Some(i64::MIN), None, Some(-two63)),
        ("-9223372036854775809", None, None, Some(-two63)),
        ("18446744073709551615", None, Some(u64::MAX), Some(two64)),
        ("18446744073709551616", None, None, Some(two64)),
        ("1.0", None, None, Some(1.0)),
        ("1e2", None, None, Some(100.0)),
        ("1E+02", None, None, Some(100.0)),
        ("1e400", None, None, None),
    ] {
        let Value::Number(n) = parse(s.as_bytes()).unwrap() else {
            panic!()
        };
        assert_eq!(n.as_str(), s);
        assert_eq!((n.as_i64(), n.as_u64()), (i, u));
        assert_eq!(n.as_f64(), f, "{s}");
    }
    for n in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(Number::from_f64(n), None)
    }
    for (n, expected) in [(-0.0, "-0.0"), (1.5, "1.5"), (1e100, "1e100")] {
        assert_eq!(Number::from_f64(n).unwrap().as_str(), expected)
    }
}

#[test]
fn offsets() {
    for (s, kind, offset) in [
        ("", K::Eof, 0),
        ("tru", K::Eof, 3),
        ("[,]", K::Syntax, 1),
        ("\u{feff}0", K::Bom, 0),
        ("\"한\"x", K::Trailing, 5),
        ("\"한\n\"", K::ControlChar, 4),
        (r#""\q""#, K::Escape, 1),
        (r#""\ud800""#, K::LoneSurrogate, 1),
        ("01", K::Number, 1),
        ("1.", K::Number, 2),
        ("1e+", K::Number, 3),
        (r#"{"a":1,"a":2}"#, K::DuplicateKey, 7),
    ] {
        assert_eq!(parse(s.as_bytes()), Err(Error { kind, offset }), "{s}");
    }
    let err = parse(b" \xff").unwrap_err();
    assert_eq!(err.kind, K::Utf8);
    assert_eq!(err.to_string(), "json: Utf8 at byte 1");
    assert_eq!(parse(br#""\ud834\udd1e""#).unwrap().as_str(), Some("𝄞"));
}

#[test]
fn object_access() {
    let mut o = Object::new();
    assert!(o.is_empty());
    assert_eq!(o.insert("z".into(), Value::Null), None);
    o.insert("a".into(), Value::Array(vec![]));
    assert_eq!(o.insert("z".into(), Value::Bool(true)), Some(Value::Null));
    assert_eq!(o.iter().map(|(k, _)| k).collect::<Vec<_>>(), ["z", "a"]);
    assert_eq!(o.get("z").unwrap().as_bool(), Some(true));
    *o.get_mut("z").unwrap() = Value::Null;
    assert!(o.remove("z").unwrap().is_null());
    assert_eq!(o.remove("z"), None);
    let v = Value::Object(o);
    assert!(v.get("a").unwrap().as_array().unwrap().is_empty());
    assert!(v.as_bool().is_none());
}

#[test]
fn escapes_and_pretty() {
    let mut raw = String::from_iter('\0'..='\x1f');
    raw.push_str("\"\\/한");
    let quoted = r#""\u0000\u0001\u0002\u0003\u0004\u0005\u0006\u0007\b\t\n\u000b\f\r\u000e\u000f\u0010\u0011\u0012\u0013\u0014\u0015\u0016\u0017\u0018\u0019\u001a\u001b\u001c\u001d\u001e\u001f\"\\/한""#;
    let value = Value::String(raw);
    assert_eq!(to_string(&value).unwrap(), quoted);
    assert_eq!(parse(quoted.as_bytes()), Ok(value));
    let compact = r#"{"a\"":[true,false,null,{},[]]}"#;
    let value = parse(compact.as_bytes()).unwrap();
    assert_eq!(
        to_string_pretty(&value).unwrap(),
        r#"{
  "a\"": [
    true,
    false,
    null,
    {},
    []
  ]
}"#
    );
    let mut bytes = Vec::new();
    write(&mut bytes, &value).unwrap();
    assert_eq!(bytes, compact.as_bytes());
    assert_eq!(
        write(&mut &mut [0u8; 1][..], &value).unwrap_err().kind(),
        io::ErrorKind::WriteZero
    );
}

#[test]
fn output_depth() {
    let input = nested(256);
    let v = parse_with(
        input.as_bytes(),
        &Limits {
            max_depth: 256,
            ..Limits::default()
        },
    )
    .unwrap();
    assert_eq!(to_string(&v).unwrap(), input);
    let v = Value::Array(vec![Value::Null, v]);
    let depth = Error {
        kind: K::Depth,
        offset: 0,
    };
    assert_eq!(to_string(&v), Err(depth));
    assert_eq!(to_string_pretty(&v), Err(depth));
    let mut out = Vec::new();
    let err = write(&mut out, &v).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert_eq!(err.get_ref().unwrap().downcast_ref::<Error>(), Some(&depth));
    assert!(out.is_empty());
}
