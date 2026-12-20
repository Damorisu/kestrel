use kestrel_base::rng::Rng;
use kestrel_json::{jsonl, rpc};
use kestrel_json::{parse, to_string};
use std::io::{self, Read};

struct Chunks<'a>(&'a [u8], Rng);
impl Read for Chunks<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let len = out.len().min(1 + self.1.below(32) as usize);
        self.0.read(out.split_at_mut(len).0)
    }
}

#[test]
#[ignore]
fn fuzz_jsonl() {
    kestrel_base::fuzz::run("jsonl", &[b"1\r\n2\n", b" \t\nabc\r"], |bytes| {
        let mut rng = Rng::from_seed(kestrel_base::hash::fnv1a64(bytes));
        let limit = rng.below(128) as usize;
        let mut whole = jsonl::Reader::new(bytes, limit).unwrap();
        let mut pieces = jsonl::Reader::new(Chunks(bytes, rng), limit).unwrap();
        for _ in 0..=bytes.len() {
            match (whole.next_line(), pieces.next_line()) {
                (Ok(None), Ok(None)) => return Ok(()),
                (Ok(Some(a)), Ok(Some(b))) if a == b => {}
                (Err(jsonl::Error::LineTooLong), Err(jsonl::Error::LineTooLong)) => {}
                _ => return Err("inconsistent lines".into()),
            }
        }
        Err("missing eof".into())
    })
    .unwrap();
}

#[test]
#[ignore]
fn fuzz_rpc() {
    kestrel_base::fuzz::run(
        "rpc",
        &[
            br#"{"jsonrpc":"2.0","method":"m","id":1}"#,
            br#"{"id":null,"error":{"code":1,"message":""}}"#,
            b"[]",
        ],
        |bytes| {
            if let Ok(value) = parse(bytes) {
                for mode in [rpc::Mode::Strict, rpc::Mode::Omit] {
                    if let Ok(message) = rpc::decode(value.clone(), mode) {
                        assert_eq!(rpc::decode(rpc::encode(&message, mode), mode), Ok(message));
                    }
                }
            }
            Ok(())
        },
    )
    .unwrap();
}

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
