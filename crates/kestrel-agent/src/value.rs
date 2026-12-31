use kestrel_base::sha256::digest;
use kestrel_json::{Object, Value, to_string};
use std::collections::BTreeMap;

const MAX_VERSION: usize = 64;

pub(crate) fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    let mut object = Object::new();
    for (key, value) in members {
        object.insert(key.into(), value);
    }
    Value::Object(object)
}

pub(crate) fn text(text: &str) -> Value {
    Value::String(text.to_owned())
}

pub(crate) fn member<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

pub(crate) fn within<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(value, |value, key| value.get(key))
}

pub(crate) fn number(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        _ => None,
    }
}

pub(crate) fn count(value: &Value, key: &str) -> u64 {
    let number = value.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_u64(),
        _ => None,
    });
    number.unwrap_or(0)
}

pub(crate) fn total(value: &Value, keys: &[&str]) -> u64 {
    let counts = keys.iter().map(|key| count(value, key));
    counts.fold(0, u64::saturating_add)
}

pub(crate) fn is_true(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool) == Some(true)
}

pub(crate) fn items<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    let items = value.get(key).and_then(Value::as_array);
    items.unwrap_or_default()
}

pub(crate) type Print = [u8; 32];
pub(crate) type Part<'a> = (&'static str, &'a Value);

pub(crate) fn parts<'a, const N: usize>(told: &'a Value, keys: [&'static str; N]) -> [Part<'a>; N] {
    keys.map(|key| (key, told.get(key).unwrap_or(&Value::Null)))
}

pub(crate) fn print(value: &Value) -> Print {
    let mut told = String::new();
    spell(value, &mut told);
    digest(told.as_bytes())
}

fn spell(value: &Value, told: &mut String) {
    match value {
        Value::Object(members) => {
            let members: BTreeMap<_, _> = members.iter().collect();
            told.push('{');
            for (key, value) in members {
                spell(&text(key), told);
                spell(value, told);
            }
            told.push('}');
        }
        Value::Array(items) => {
            told.push('[');
            for item in items {
                spell(item, told);
            }
            told.push(']');
        }
        plain => {
            told.push_str(&to_string(plain).unwrap_or_default());
            told.push(',');
        }
    }
}

pub(crate) fn is_known(version: &str, major: u32, minor: u32) -> bool {
    let plain = version.len() <= MAX_VERSION && version.bytes().all(|byte| byte.is_ascii_graphic());
    let core = version
        .split_once(['-', '+'])
        .map_or(version, |(core, _)| core);
    let mut parts = core.split('.');
    let (Some(a), Some(b), Some(c), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    plain
        && [a, b, c]
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        && a.parse() == Ok(major)
        && b.parse::<u32>().is_ok_and(|n| n >= minor)
}

#[test]
fn versions_need_three_numbers() {
    for v in ["2-99", "2.1", "2.1.0x", "2.1.0.4", "2.1.", "2.+1.0"] {
        assert!(!is_known(v, 2, 1));
    }
    for v in ["2.1.0", "2.1.0-beta.1", "2.1.0+build"] {
        assert!(is_known(v, 2, 1));
    }
}
