mod project;
mod wire;

pub use project::{
    MAX_PROJECTS, MAX_SPACES, Project, Space, clean_name, decode_projects, encode_projects,
    is_branch, is_path,
};
pub use wire::{
    Incoming, MAX_REPLY, MAX_REQUEST, answer, notice, read_incoming, read_request, request,
};

use kestrel_base::id::Id;
use kestrel_json::{Number, Object, Value, rpc};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Window,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    App,
    Client,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Hello { mode: Mode },
    Status,
    Stop,
    Watch,
    Look,
    Add { path: String },
    Rename { id: Id, name: String },
    Remove { id: Id },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub pid: i32,
    pub started: u64,
    pub windows: u64,
    pub projects: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Done,
    Welcome(Role),
    Status(Status),
    Overview(Vec<Project>),
    Added(Id),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Overview(Vec<Project>),
    Stopping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Denied,
    Missing,
    Taken(Id),
    Unusable,
    Full,
    Unsaved,
    Stranger,
    Unknown,
    Invalid,
}

const MODES: [(Mode, &str); 2] = [(Mode::Window, "window"), (Mode::Command, "command")];
const ROLES: [(Role, &str); 3] = [
    (Role::App, "app"),
    (Role::Client, "client"),
    (Role::Tool, "tool"),
];
const PLAIN_REFUSALS: [Refusal; 8] = [
    Refusal::Denied,
    Refusal::Missing,
    Refusal::Unusable,
    Refusal::Full,
    Refusal::Unsaved,
    Refusal::Stranger,
    Refusal::Unknown,
    Refusal::Invalid,
];

type Read<T> = Result<T, Refusal>;

fn object<const N: usize>(members: [(&str, Value); N]) -> Value {
    let mut object = Object::new();
    for (key, value) in members {
        object.insert(key.into(), value);
    }
    Value::Object(object)
}

fn text(value: impl Into<String>) -> Value {
    Value::String(value.into())
}

fn number(value: u64) -> Value {
    Value::Number(Number::from_u64(value))
}

impl Role {
    pub fn name(&self) -> &'static str {
        word(&ROLES, self)
    }
}

fn word<T: PartialEq>(all: &[(T, &'static str)], value: &T) -> &'static str {
    let found = all.iter().find(|(each, _)| each == value);
    found.map_or("", |(_, word)| word)
}

fn read_text<'a>(value: &'a Value, key: &str) -> Read<&'a str> {
    let found = value.get(key).and_then(Value::as_str);
    found.ok_or(Refusal::Invalid)
}

fn read_number(value: &Value, key: &str) -> Read<u64> {
    let Some(Value::Number(number)) = value.get(key) else {
        return Err(Refusal::Invalid);
    };
    number.as_u64().ok_or(Refusal::Invalid)
}

fn read_id(value: &Value, key: &str) -> Read<Id> {
    Id::parse(read_text(value, key)?).map_err(|_| Refusal::Invalid)
}

fn read_word<T: Copy>(value: &Value, key: &str, all: &[(T, &str)]) -> Read<T> {
    let text = read_text(value, key)?;
    let found = all.iter().find(|(_, word)| *word == text);
    found.map(|(each, _)| *each).ok_or(Refusal::Invalid)
}

impl Call {
    pub fn method(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::Status => "status",
            Self::Stop => "stop",
            Self::Watch => "watch",
            Self::Look => "look",
            Self::Add { .. } => "project.add",
            Self::Rename { .. } => "project.rename",
            Self::Remove { .. } => "project.remove",
        }
    }

    pub fn allows(&self, role: Role) -> bool {
        role != Role::Tool || matches!(self, Self::Hello { .. } | Self::Status)
    }

    fn encode(&self) -> Option<Value> {
        Some(match self {
            Self::Status | Self::Stop | Self::Watch | Self::Look => return None,
            Self::Hello { mode } => object([("mode", text(word(&MODES, mode)))]),
            Self::Add { path } => object([("path", text(path))]),
            Self::Rename { id, name } => {
                object([("id", text(id.to_string())), ("name", text(name))])
            }
            Self::Remove { id } => object([("id", text(id.to_string()))]),
        })
    }

    fn decode(method: &str, params: &Value) -> Read<Self> {
        Ok(match method {
            "hello" => Self::Hello {
                mode: read_word(params, "mode", &MODES)?,
            },
            "status" => Self::Status,
            "stop" => Self::Stop,
            "watch" => Self::Watch,
            "look" => Self::Look,
            "project.add" => Self::Add {
                path: project::read_path(params)?,
            },
            "project.rename" => Self::Rename {
                id: read_id(params, "id")?,
                name: project::read_name(params)?,
            },
            "project.remove" => Self::Remove {
                id: read_id(params, "id")?,
            },
            _ => return Err(Refusal::Unknown),
        })
    }
}

impl Reply {
    fn encode(&self) -> Value {
        match self {
            Self::Done => object([]),
            Self::Welcome(role) => object([("role", text(role.name()))]),
            Self::Status(status) => object([
                ("pid", number(u64::from(status.pid.unsigned_abs()))),
                ("started", number(status.started)),
                ("windows", number(status.windows)),
                ("projects", number(status.projects)),
            ]),
            Self::Overview(projects) => object([("projects", encode_projects(projects))]),
            Self::Added(id) => object([("id", text(id.to_string()))]),
        }
    }

    pub fn decode(call: &Call, value: &Value) -> Read<Self> {
        Ok(match call {
            Call::Hello { .. } => Self::Welcome(read_word(value, "role", &ROLES)?),
            Call::Status => Self::Status(Status {
                pid: i32::try_from(read_number(value, "pid")?).map_err(|_| Refusal::Invalid)?,
                started: read_number(value, "started")?,
                windows: read_number(value, "windows")?,
                projects: read_number(value, "projects")?,
            }),
            Call::Watch => Self::Overview(project::read_projects(value)?),
            Call::Add { .. } => Self::Added(read_id(value, "id")?),
            Call::Stop | Call::Look | Call::Rename { .. } | Call::Remove { .. } => Self::Done,
        })
    }
}

impl Refusal {
    fn code(self) -> i64 {
        match self {
            Self::Denied => 1,
            Self::Missing => 2,
            Self::Taken(_) => 3,
            Self::Unusable => 4,
            Self::Full => 5,
            Self::Unsaved => 6,
            Self::Stranger => 7,
            Self::Unknown => rpc::METHOD_NOT_FOUND,
            Self::Invalid => rpc::INVALID_PARAMS,
        }
    }

    fn encode(self) -> rpc::RpcError {
        let data = match self {
            Self::Taken(id) => Some(object([("id", text(id.to_string()))])),
            _ => None,
        };
        rpc::RpcError {
            code: self.code(),
            message: self.to_string(),
            data,
        }
    }

    fn decode(error: &rpc::RpcError) -> Self {
        let owner = error
            .data
            .as_ref()
            .and_then(|data| read_id(data, "id").ok());
        let taken = owner.map(Self::Taken);
        let mut all = taken.into_iter().chain(PLAIN_REFUSALS);
        let found = all.find(|refusal| refusal.code() == error.code);
        found.unwrap_or(Self::Invalid)
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stranger => "a different build of kestrel is running",
            Self::Denied => "not allowed from an agent or an unknown terminal",
            Self::Missing => "no such project",
            Self::Taken(_) => "already a project",
            Self::Unusable => "not a folder that can be opened",
            Self::Full => "too many projects",
            Self::Unsaved => "the project list cannot be saved",
            Self::Unknown => "unknown request",
            Self::Invalid => "invalid request",
        })
    }
}
