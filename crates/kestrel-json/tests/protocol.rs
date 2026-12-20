#![allow(clippy::unwrap_used)]
use kestrel_json::{Limits, Value, jsonl, parse, rpc::*, to_string};
use std::io::{self, Read};

struct Pieces<'a>(&'a [u8], usize);
impl Read for Pieces<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.1.min(out.len());
        self.0.read(out.split_at_mut(n).0)
    }
}

#[test]
fn line_boundaries() {
    let input = b"\r\n \t\r\n123\r\n1234\n1\r\r\n2\r";
    for size in 1..=input.len() {
        let mut r = jsonl::Reader::new(Pieces(input, size), 3).unwrap();
        assert_eq!(
            r.next_value(&Limits::default()).unwrap(),
            Some((parse(b"123").unwrap(), true))
        );
        assert!(matches!(r.next_line(), Err(jsonl::Error::LineTooLong)));
        for (bytes, terminated) in [(b"1\r", true), (b"2\r", false)] {
            assert_eq!(
                r.next_line().unwrap(),
                Some(jsonl::Line {
                    bytes: bytes.to_vec(),
                    terminated
                })
            );
        }
        assert!(r.next_line().unwrap().is_none());
    }
    assert!(jsonl::Reader::new(io::empty(), 64 << 20).is_ok());
    assert!(matches!(
        jsonl::Reader::new(io::empty(), (64 << 20) + 1),
        Err(jsonl::Error::LineTooLong)
    ));
    for input in [b"123\r".as_slice(), b"123\rx\n", b"1234"] {
        let mut r = jsonl::Reader::new(Pieces(input, 1), 3).unwrap();
        assert!(matches!(r.next_line(), Err(jsonl::Error::LineTooLong)));
        assert!(r.next_line().unwrap().is_none());
    }
}

#[test]
fn value_lines() {
    let mut out = Vec::new();
    let v = Value::String("a\nb".into());
    jsonl::write(&mut out, &v).unwrap();
    assert_eq!(out, b"\"a\\nb\"\n");
    out.extend_from_slice(b"[]\nnull");
    let mut r = jsonl::Reader::from(out.as_slice());
    assert_eq!(r.next_value(&Limits::default()).unwrap(), Some((v, true)));
    assert!(matches!(
        r.next_value(&Limits {
            max_bytes: 1,
            ..Limits::default()
        }),
        Err(jsonl::Error::Json(_))
    ));
    assert_eq!(
        r.next_value(&Limits::default()).unwrap(),
        Some((Value::Null, false))
    );
    assert!(jsonl::write(&mut &mut [][..], &Value::Null).is_err());
}

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap()
}

#[test]
fn section_seven() {
    for params in [
        "[42,23]",
        "[23,42]",
        r#"{"subtrahend":23,"minuend":42}"#,
        r#"{"minuend":42,"subtrahend":23}"#,
    ] {
        let input = format!(r#"{{"jsonrpc":"2.0","method":"subtract","params":{params},"id":1}}"#);
        assert_eq!(
            decode(json(&input), Mode::Strict).unwrap(),
            Message::Request {
                id: Id::Int(1),
                method: "subtract".into(),
                params: Some(json(params))
            }
        );
    }
    assert_eq!(
        decode(
            json(r#"{"jsonrpc":"2.0","method":"update","params":[1,2,3,4,5]}"#),
            Mode::Strict
        )
        .unwrap(),
        Message::Notification {
            method: "update".into(),
            params: Some(json("[1,2,3,4,5]"))
        }
    );
    assert_eq!(
        decode(
            json(
                r#"{"jsonrpc":"2.0","error":{"code":-32601,"message":"Method not found"},"id":"1"}"#
            ),
            Mode::Strict
        )
        .unwrap(),
        Message::ErrorResponse {
            id: Some(Id::Str("1".into())),
            error: RpcError {
                code: METHOD_NOT_FOUND,
                message: "Method not found".into(),
                data: None
            }
        }
    );
    assert!(parse(br#"{"jsonrpc":"2.0","method":"foobar","params":"bar","baz]"#).is_err());
    for input in [
        "[]",
        "[1,2,3]",
        r#"[{"jsonrpc":"2.0","method":"notify_hello","params":[7]}]"#,
    ] {
        assert_eq!(decode(json(input), Mode::Strict), Err(Error::Batch));
    }
}

#[test]
fn mode_roundtrip() {
    for body in [
        r#""id":1,"method":"m","params":{}"#,
        r#""method":"m""#,
        r#""id":"a","result":null"#,
        r#""id":null,"error":{"code":-32700,"message":"bad"}"#,
        r#""id":0,"error":{"code":1,"message":"","data":null}"#,
    ] {
        let strict = json(&format!(r#"{{"jsonrpc":"2.0",{body}}}"#));
        let m = decode(strict.clone(), Mode::Strict).unwrap();
        assert_eq!(decode(strict, Mode::Omit).unwrap(), m);
        for (mode, prefix) in [(Mode::Strict, r#""jsonrpc":"2.0","#), (Mode::Omit, "")] {
            let wire = encode(&m, mode);
            assert_eq!(to_string(&wire).unwrap(), format!("{{{prefix}{body}}}"));
            assert_eq!(decode(wire, mode).unwrap(), m);
        }
    }
}

#[test]
fn invalid_messages() {
    for input in [
        "null",
        "{}",
        r#"{"id":1}"#,
        r#"{"id":1,"error":false}"#,
        r#"{"id":1,"error":{"message":"m"}}"#,
        r#"{"id":1,"error":{"code":1,"message":2}}"#,
        r#"{"id":1,"result":null,"error":{"code":1,"message":"m"}}"#,
        r#"{"method":3}"#,
        r#"{"method":""}"#,
        r#"{"method":"m","params":"s"}"#,
        r#"{"method":"m","params":null}"#,
        r#"{"method":"m","result":null}"#,
        r#"{"method":"m","error":null}"#,
        r#"{"id":1,"result":1,"error":{}}"#,
        r#"{"result":1}"#,
        r#"{"id":null,"result":1}"#,
        r#"{"error":{"code":1,"message":"m"}}"#,
        r#"{"id":1,"error":{"code":1.0,"message":"m"}}"#,
        r#"{"id":1,"error":{"code":1}}"#,
        r#"{"jsonrpc":"1.0","method":"m"}"#,
    ] {
        assert!(
            matches!(decode(json(input), Mode::Omit), Err(Error::Invalid(_))),
            "{input}"
        );
    }
    for id in [
        "null",
        "true",
        "[]",
        "{}",
        "1.0",
        "1e2",
        "9223372036854775808",
    ] {
        assert!(decode(json(&format!(r#"{{"id":{id},"method":"m"}}"#)), Mode::Omit).is_err());
    }
    for input in [r#"{"method":"m"}"#, r#"{"jsonrpc":"1.0","method":"m"}"#] {
        assert!(decode(json(input), Mode::Strict).is_err());
    }
    for n in [128, 129] {
        let s = "é".repeat(n);
        for body in [
            format!(r#""method":"{s}""#),
            format!(r#""method":"m","id":"{s}""#),
        ] {
            assert_eq!(
                decode(json(&format!(r#"{{{body},"extra":true}}"#)), Mode::Omit).is_ok(),
                n == 128
            );
        }
    }
}

#[test]
fn pending_table() {
    for cap in [0, 65537] {
        assert!(matches!(Pending::<()>::new(cap), Err(Error::Invalid(_))))
    }
    assert!(Pending::<()>::new(65536).is_ok());
    let mut p = Pending::new(1).unwrap();
    let id = p.next_id();
    assert_eq!(id, Id::Int(1));
    assert_eq!(p.next_id(), Id::Int(2));
    p.insert(id.clone(), 1).unwrap();
    assert!(matches!(p.insert(id.clone(), 2), Err(Error::Invalid(_))));
    assert_eq!(p.insert(Id::Int(2), 3), Err(Error::Limit));
    assert_eq!(p.len(), 1);
    assert_eq!(p.take(&id), Some(1));
    assert_eq!(p.take(&id), None);
    assert!(p.is_empty());
    let mut p = Pending::default();
    assert!(matches!(
        p.insert(Id::Str("a".repeat(257)), ()),
        Err(Error::Invalid(_))
    ));
    p.insert(Id::Int(1), ()).unwrap();
    assert_eq!(p.next_id(), Id::Int(1));
    assert!(matches!(p.insert(Id::Int(1), ()), Err(Error::Invalid(_))));
    assert_eq!(p.take(&Id::Int(1)), Some(()));
    for i in 0..1024 {
        p.insert(Id::Int(i), ()).unwrap();
    }
    assert_eq!(p.insert(Id::Int(1024), ()), Err(Error::Limit));
    assert!(matches!(
        p.insert(Id::Str("a".repeat(257)), ()),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn error_codes() {
    assert_eq!(
        [
            PARSE_ERROR,
            INVALID_REQUEST,
            METHOD_NOT_FOUND,
            INVALID_PARAMS,
            INTERNAL_ERROR
        ],
        [-32700, -32600, -32601, -32602, -32603]
    );
}

#[test]
fn zero_limit() {
    let mut r = jsonl::Reader::new(&b"\n\r\n \n"[..], 0).unwrap();
    assert!(matches!(r.next_line(), Err(jsonl::Error::LineTooLong)));
    assert!(r.next_line().unwrap().is_none());
}

#[test]
fn encode_preserves_fields() {
    let m = Message::Notification {
        method: String::new(),
        params: Some(Value::Null),
    };
    assert_eq!(
        encode(&m, Mode::Omit),
        json(r#"{"method":"","params":null}"#)
    );
}

#[test]
fn read_errors() {
    struct Broken(bool);
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            if std::mem::take(&mut self.0) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Err(io::Error::other("read"))
        }
    }
    let mut r = jsonl::Reader::from(Broken(true));
    assert!(matches!(r.next_line(), Err(jsonl::Error::Io(e)) if e.kind() == io::ErrorKind::Other));
}
