use crate::agent::{is_call, read_name};
use crate::{Read, Refusal, number, object, read_number, read_text, text};
use kestrel_json::Value;

pub const MAX_SESSIONS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub changed: u64,
}

pub fn is_session(id: &str) -> bool {
    is_call(id) && !id.starts_with('-')
}

pub(crate) fn read_session(value: &Value) -> Read<String> {
    let id = Some(read_text(value, "session")?).filter(|id| is_session(id));
    id.map(str::to_owned).ok_or(Refusal::Invalid)
}

impl Session {
    fn encode(&self) -> Value {
        object([
            ("session", text(&self.id)),
            ("title", text(&self.title)),
            ("changed", number(self.changed)),
        ])
    }

    fn decode(value: &Value) -> Read<Self> {
        Ok(Self {
            id: read_session(value)?,
            title: read_name(value, "title")?,
            changed: read_number(value, "changed")?,
        })
    }
}

pub(crate) fn encode_reply(all: &[Session]) -> Value {
    let all = all.iter().map(Session::encode).collect();
    object([("sessions", Value::Array(all))])
}

pub(crate) fn decode_reply(value: &Value) -> Read<Vec<Session>> {
    let all = value.get("sessions").and_then(Value::as_array);
    let all = all.filter(|all| all.len() <= MAX_SESSIONS);
    let all = all.ok_or(Refusal::Invalid)?.iter();
    all.map(Session::decode).collect()
}
