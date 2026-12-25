mod project;
mod source;
mod terminal;
mod wire;

pub use project::{
    MAX_FAMILY, MAX_PROJECTS, MAX_SPACES, Project, Space, clean_name, decode_projects,
    encode_projects, is_branch, is_path,
};
pub use source::{MAX_BRANCHES, Source, clean_branch, clean_repository, repository_name};
pub use terminal::{
    Ending, MAX_COMMAND, MAX_TERMINALS, Stage, Terminal, clean_command, decode_terminals,
    encode_terminals,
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
    Clone { repository: String, path: String },
    Branches { project: Id },
    Make { project: Id, source: Source },
    Archive { id: Id, archived: bool },
    Open { space: Id, command: Option<String> },
    Show { id: Id },
    Begin { id: Id },
    Finish { id: Id, code: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub pid: i32,
    pub started: u64,
    pub windows: u64,
    pub projects: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overview {
    pub projects: Vec<Project>,
    pub terminals: Vec<Terminal>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Done,
    Welcome(Role),
    Status(Status),
    Overview(Overview),
    Added(Id),
    Branches(Vec<String>),
    Begun {
        folder: String,
        command: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Overview(Overview),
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
    Absent,
    Barred,
    Disabled,
    Unopened,
    Exists,
    Unversioned,
    Unsafe,
    Offline,
    Unseen,
    Gitless,
    Failed,
    Unknown,
    Invalid,
}

const MODES: [(Mode, &str); 2] = [(Mode::Window, "window"), (Mode::Command, "command")];
const ROLES: [(Role, &str); 3] = [
    (Role::App, "app"),
    (Role::Client, "client"),
    (Role::Tool, "tool"),
];
const PLAIN_REFUSALS: [Refusal; 19] = [
    Refusal::Denied,
    Refusal::Missing,
    Refusal::Unusable,
    Refusal::Full,
    Refusal::Unsaved,
    Refusal::Stranger,
    Refusal::Absent,
    Refusal::Barred,
    Refusal::Disabled,
    Refusal::Unopened,
    Refusal::Exists,
    Refusal::Unversioned,
    Refusal::Unsafe,
    Refusal::Offline,
    Refusal::Unseen,
    Refusal::Gitless,
    Refusal::Failed,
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

fn with_command(key: &str, value: String, command: Option<&String>) -> Value {
    let mut members = Object::new();
    members.insert(key.into(), text(value));
    if let Some(command) = command {
        members.insert("command".into(), text(command));
    }
    Value::Object(members)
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

fn read_flag(value: &Value, key: &str) -> Read<Option<bool>> {
    let flag = value.get(key);
    let flag = flag.map(|flag| flag.as_bool().ok_or(Refusal::Invalid));
    flag.transpose()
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
            Self::Clone { .. } => "project.clone",
            Self::Branches { .. } => "space.branches",
            Self::Make { .. } => "space.make",
            Self::Archive { .. } => "space.archive",
            Self::Open { .. } => "terminal.open",
            Self::Show { .. } => "terminal.show",
            Self::Begin { .. } => "terminal.begin",
            Self::Finish { .. } => "terminal.finish",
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
            Self::Remove { id } | Self::Show { id } | Self::Begin { id } => {
                object([("id", text(id.to_string()))])
            }
            Self::Clone { repository, path } => {
                object([("repository", text(repository)), ("path", text(path))])
            }
            Self::Branches { project } => object([("project", text(project.to_string()))]),
            Self::Make { project, source } => {
                object([("project", text(project.to_string())), source.encode()])
            }
            Self::Archive { id, archived } => object([
                ("id", text(id.to_string())),
                ("archived", Value::Bool(*archived)),
            ]),
            Self::Open { space, command } => {
                with_command("space", space.to_string(), command.as_ref())
            }
            Self::Finish { id, code } => object([
                ("id", text(id.to_string())),
                ("code", number(u64::from(*code))),
            ]),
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
            "project.clone" => Self::Clone {
                repository: source::read_repository(params)?,
                path: project::read_path(params)?,
            },
            "space.branches" => Self::Branches {
                project: read_id(params, "project")?,
            },
            "space.make" => Self::Make {
                project: read_id(params, "project")?,
                source: Source::decode(params)?,
            },
            "space.archive" => Self::Archive {
                id: read_id(params, "id")?,
                archived: read_flag(params, "archived")?.ok_or(Refusal::Invalid)?,
            },
            "terminal.open" => Self::Open {
                space: read_id(params, "space")?,
                command: terminal::read_command(params)?,
            },
            "terminal.show" => Self::Show {
                id: read_id(params, "id")?,
            },
            "terminal.begin" => Self::Begin {
                id: read_id(params, "id")?,
            },
            "terminal.finish" => Self::Finish {
                id: read_id(params, "id")?,
                code: terminal::read_code(params)?,
            },
            _ => return Err(Refusal::Unknown),
        })
    }
}

impl Overview {
    fn encode(&self) -> Value {
        object([
            ("projects", encode_projects(&self.projects)),
            ("terminals", encode_terminals(&self.terminals)),
        ])
    }

    fn decode(value: &Value) -> Read<Self> {
        let projects = value.get("projects").and_then(decode_projects);
        let terminals = value.get("terminals").and_then(decode_terminals);
        Ok(Self {
            projects: projects.ok_or(Refusal::Invalid)?,
            terminals: terminals.ok_or(Refusal::Invalid)?,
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
            Self::Overview(overview) => overview.encode(),
            Self::Added(id) => object([("id", text(id.to_string()))]),
            Self::Branches(branches) => object([("branches", source::encode_branches(branches))]),
            Self::Begun { folder, command } => {
                with_command("path", folder.clone(), command.as_ref())
            }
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
            Call::Watch => Self::Overview(Overview::decode(value)?),
            Call::Add { .. } | Call::Clone { .. } | Call::Make { .. } | Call::Open { .. } => {
                Self::Added(read_id(value, "id")?)
            }
            Call::Branches { .. } => Self::Branches(source::read_branches(value)?),
            Call::Begin { .. } => Self::Begun {
                folder: project::read_path(value)?,
                command: terminal::read_command(value)?,
            },
            Call::Stop
            | Call::Look
            | Call::Rename { .. }
            | Call::Remove { .. }
            | Call::Archive { .. }
            | Call::Show { .. }
            | Call::Finish { .. } => Self::Done,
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
            Self::Absent => 8,
            Self::Barred => 9,
            Self::Disabled => 10,
            Self::Unopened => 11,
            Self::Exists => 12,
            Self::Unversioned => 13,
            Self::Unsafe => 14,
            Self::Offline => 15,
            Self::Unseen => 16,
            Self::Gitless => 17,
            Self::Failed => 18,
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
            Self::Missing => "no such project, workspace or terminal",
            Self::Taken(_) => "already a project",
            Self::Unusable => "not a folder that can be opened",
            Self::Full => "too many projects, workspaces or terminals",
            Self::Unsaved => "the project list cannot be saved",
            Self::Absent => "Ghostty is not installed",
            Self::Barred => "macOS does not let kestrel control Ghostty",
            Self::Disabled => "Ghostty is set not to be controlled",
            Self::Unopened => "Ghostty did not open the terminal",
            Self::Exists => "a branch or folder with that name exists",
            Self::Unversioned => "not the top folder of a git repository",
            Self::Unsafe => "the settings of the repository run programs or change connections",
            Self::Offline => "GitHub cannot be reached",
            Self::Unseen => "no such repository, branch or pull request, or no access to it",
            Self::Gitless => "git is not set up on this Mac",
            Self::Failed => "git could not do it",
            Self::Unknown => "unknown request",
            Self::Invalid => "invalid request",
        })
    }
}
