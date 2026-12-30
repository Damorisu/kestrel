use crate::{Number, Object, Value};
use std::{collections::HashMap, fmt};

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL_ERROR: i64 = -32603;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Batch,
    Invalid(&'static str),
    Limit,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Batch => f.write_str("rpc: unsupported batch"),
            Self::Invalid(field) => write!(f, "rpc: invalid {field}"),
            Self::Limit => f.write_str("rpc: pending limit"),
        }
    }
}
impl std::error::Error for Error {}
type Result<T> = std::result::Result<T, Error>;
use Error::Invalid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Strict,
    Omit,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Id {
    Int(i64),
    Str(String),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Request {
        id: Id,
        method: String,
        params: Option<Value>,
    },
    Notification {
        method: String,
        params: Option<Value>,
    },
    Response {
        id: Id,
        result: Value,
    },
    ErrorResponse {
        id: Option<Id>,
        error: RpcError,
    },
}

fn id(value: Value) -> Result<Id> {
    match value {
        Value::String(s) if s.len() <= 256 => Ok(Id::Str(s)),
        Value::Number(n) => n.as_i64().map(Id::Int).ok_or(Invalid("id")),
        _ => Err(Invalid("id")),
    }
}

fn rpc_error(value: Value) -> Result<RpcError> {
    let Value::Object(mut obj) = value else {
        return Err(Invalid("error"));
    };
    let Some(Value::Number(code)) = obj.remove("code") else {
        return Err(Invalid("code"));
    };
    let Some(Value::String(message)) = obj.remove("message") else {
        return Err(Invalid("message"));
    };
    Ok(RpcError {
        code: code.as_i64().ok_or(Invalid("code"))?,
        message,
        data: obj.remove("data"),
    })
}

pub fn decode(value: Value, mode: Mode) -> Result<Message> {
    let mut obj = match value {
        Value::Object(o) => o,
        Value::Array(_) => return Err(Error::Batch),
        _ => return Err(Invalid("message")),
    };
    match obj.remove("jsonrpc") {
        Some(Value::String(s)) if s == "2.0" => {}
        None if mode == Mode::Omit => {}
        _ => return Err(Invalid("jsonrpc")),
    }
    let key = obj.remove("id");
    let result = obj.remove("result");
    let error = obj.remove("error");
    if let Some(method) = obj.remove("method") {
        let Value::String(method) = method else {
            return Err(Invalid("method"));
        };
        if method.is_empty() || method.len() > 256 {
            return Err(Invalid("method"));
        }
        if result.is_some() || error.is_some() {
            return Err(Invalid("request"));
        }
        let params = obj.remove("params");
        if !matches!(params, None | Some(Value::Array(_) | Value::Object(_))) {
            return Err(Invalid("params"));
        }
        return Ok(match key {
            Some(k) => Message::Request {
                id: id(k)?,
                method,
                params,
            },
            None => Message::Notification { method, params },
        });
    }
    let key = key.ok_or(Invalid("id"))?;
    match (result, error) {
        (Some(result), None) => Ok(Message::Response {
            id: id(key)?,
            result,
        }),
        (None, Some(e)) => Ok(Message::ErrorResponse {
            id: if key.is_null() { None } else { Some(id(key)?) },
            error: rpc_error(e)?,
        }),
        _ => Err(Invalid("response")),
    }
}

fn integer(n: i64) -> Value {
    Value::Number(Number::from_i64(n))
}
fn encode_id(key: &Id) -> Value {
    match key {
        Id::Int(n) => integer(*n),
        Id::Str(s) => Value::String(s.clone()),
    }
}

pub fn encode(message: &Message, mode: Mode) -> Value {
    let mut obj = Object::new();
    if mode == Mode::Strict {
        obj.insert("jsonrpc".into(), Value::String("2.0".into()));
    }
    match message {
        Message::Request { method, params, .. } | Message::Notification { method, params } => {
            if let Message::Request { id, .. } = message {
                obj.insert("id".into(), encode_id(id));
            }
            obj.insert("method".into(), Value::String(method.clone()));
            if let Some(p) = params {
                obj.insert("params".into(), p.clone());
            }
        }
        Message::Response { id, result } => {
            obj.insert("id".into(), encode_id(id));
            obj.insert("result".into(), result.clone());
        }
        Message::ErrorResponse { id, error } => {
            obj.insert("id".into(), id.as_ref().map_or(Value::Null, encode_id));
            let mut e = Object::new();
            e.insert("code".into(), integer(error.code));
            e.insert("message".into(), Value::String(error.message.clone()));
            if let Some(data) = &error.data {
                e.insert("data".into(), data.clone());
            }
            obj.insert("error".into(), Value::Object(e));
        }
    }
    Value::Object(obj)
}

#[derive(Debug)]
pub struct Pending<T> {
    capacity: usize,
    last: i64,
    entries: HashMap<Id, T>,
}
impl<T> Default for Pending<T> {
    fn default() -> Self {
        Self {
            capacity: 1024,
            last: 0,
            entries: HashMap::new(),
        }
    }
}
impl<T> Pending<T> {
    pub fn new(capacity: usize) -> Result<Self> {
        if !(1..=65536).contains(&capacity) {
            return Err(Invalid("capacity"));
        }
        Ok(Self {
            capacity,
            ..Self::default()
        })
    }
    pub fn next_id(&mut self) -> Id {
        self.last = self.last.checked_add(1).unwrap_or(1);
        Id::Int(self.last)
    }
    pub fn insert(&mut self, id: Id, value: T) -> Result<()> {
        if matches!(&id,Id::Str(s) if s.len()>256) || self.entries.contains_key(&id) {
            return Err(Invalid("id"));
        }
        if self.len() >= self.capacity {
            return Err(Error::Limit);
        }
        self.entries.insert(id, value);
        Ok(())
    }
    pub fn take(&mut self, id: &Id) -> Option<T> {
        self.entries.remove(id)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn into_values(self) -> impl Iterator<Item = T> {
        self.entries.into_values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_wrap() {
        let mut p = Pending::<()> {
            last: i64::MAX,
            ..Pending::default()
        };
        assert_eq!(p.next_id(), Id::Int(1));
    }
}
