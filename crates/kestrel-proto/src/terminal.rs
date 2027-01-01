use crate::material::read_texts;
use crate::project::is_plain;
use crate::{Read, Refusal, Service, number, read_id, read_number, text};
use kestrel_base::id::Id;
use kestrel_json::{Object, Value};
use std::collections::HashSet;

pub const MAX_TERMINALS: usize = 200;
pub const MAX_COMMAND: usize = 1_000;
const MAX_PROGRAM: usize = 65;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Opening,
    Running,
    Open,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ending {
    pub at: u64,
    pub code: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Terminal {
    pub id: Id,
    pub space: Id,
    pub number: u64,
    pub command: Option<String>,
    pub agent: Option<Id>,
    pub service: Option<Service>,
    pub opened: u64,
    pub began: Option<u64>,
    pub ended: Option<Ending>,
    pub closed: bool,
}

pub fn clean_command(command: &str) -> Option<&str> {
    let command = command.trim();
    (is_plain(command) && command.len() <= MAX_COMMAND).then_some(command)
}

pub(crate) fn read_command(value: &Value) -> Read<Option<String>> {
    match value.get("command") {
        None => Ok(None),
        Some(command) => {
            let command = command.as_str().and_then(clean_command);
            command
                .map(|text| Some(text.to_owned()))
                .ok_or(Refusal::Invalid)
        }
    }
}

pub(crate) fn read_program(value: &Value) -> Read<Vec<String>> {
    let program = value.get("program");
    program.map_or(Ok(Vec::new()), |words| read_texts(words, MAX_PROGRAM))
}

pub(crate) fn read_code(value: &Value) -> Read<u8> {
    u8::try_from(read_number(value, "code")?).map_err(|_| Refusal::Invalid)
}

fn read_some<T>(value: &Value, key: &str, read: impl FnOnce(&Value) -> Read<T>) -> Read<Option<T>> {
    value.get(key).map(|_| read(value)).transpose()
}

impl Terminal {
    pub fn stage(&self) -> Stage {
        let runs = self.command.is_some() || self.agent.is_some() || self.service.is_some();
        match (self.began, self.ended) {
            _ if self.closed => Stage::Closed,
            (None, _) => Stage::Opening,
            (Some(_), None) if runs => Stage::Running,
            _ => Stage::Open,
        }
    }

    fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("id".into(), text(self.id.to_string()));
        members.insert("space".into(), text(self.space.to_string()));
        members.insert("number".into(), number(self.number));
        members.insert("opened".into(), number(self.opened));
        if let Some(command) = &self.command {
            members.insert("command".into(), text(command));
        }
        if let Some(agent) = &self.agent {
            members.insert("agent".into(), text(agent.to_string()));
        }
        if let Some(service) = &self.service {
            members.insert("service".into(), service.encode());
        }
        if let Some(began) = self.began {
            members.insert("began".into(), number(began));
        }
        if let Some(Ending { at, code }) = self.ended {
            members.insert("ended".into(), number(at));
            if let Some(code) = code {
                members.insert("code".into(), number(u64::from(code)));
            }
        }
        if self.closed {
            members.insert("closed".into(), Value::Bool(true));
        }
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let closed = value.get("closed").map(Value::as_bool);
        let code = read_some(value, "code", read_code)?;
        let ended = read_some(value, "ended", |value| read_number(value, "ended"))?;
        Ok(Self {
            id: read_id(value, "id")?,
            space: read_id(value, "space")?,
            number: read_number(value, "number")?,
            command: read_command(value)?,
            agent: read_some(value, "agent", |value| read_id(value, "agent"))?,
            service: value.get("service").map(Service::decode).transpose()?,
            opened: read_number(value, "opened")?,
            began: read_some(value, "began", |value| read_number(value, "began"))?,
            ended: ended.map(|at| Ending { at, code }),
            closed: closed.unwrap_or(Some(false)).ok_or(Refusal::Invalid)?,
        })
    }
}

pub fn encode_terminals<'a>(terminals: impl IntoIterator<Item = &'a Terminal>) -> Value {
    Value::Array(terminals.into_iter().map(Terminal::encode).collect())
}

pub fn decode_terminals(value: &Value) -> Option<Vec<Terminal>> {
    let terminals = value.as_array()?;
    if terminals.len() > MAX_TERMINALS {
        return None;
    }
    let terminals = terminals.iter().map(Terminal::decode);
    let terminals: Vec<_> = terminals.collect::<Read<_>>().ok()?;
    let mut seen = HashSet::new();
    let distinct = terminals.iter().all(|terminal| seen.insert(terminal.id));
    distinct.then_some(terminals)
}
