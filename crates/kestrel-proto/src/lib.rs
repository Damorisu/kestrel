mod agent;
mod excerpt;
mod label;
mod ledger;
mod material;
mod organized;
mod project;
mod schedule;
mod script;
mod session;
mod setup;
mod source;
mod terminal;
mod wire;

pub use agent::{
    Act, Agent, Ask, Bond, Checkup, Condition, Deed, End, Judge, Kin, MAX_AGENTS, MAX_ASKED,
    MAX_ASKS, MAX_BRIEF, MAX_DETAIL, MAX_INSTRUCTION, MAX_MODELS, MAX_MOMENTS, MAX_PULLS,
    MAX_TRAIL, MAX_WRITING, Model, Moment, Noted, Past, Pull, Timeline, clean_instruction, is_call,
};
pub use excerpt::{Excerpt, MAX_ATTACHED, MAX_EXCERPT, MAX_EXCERPTS};
pub use label::{join_title, split_title};
pub use ledger::{
    Judged, Ledger, MAX_EVIDENCE, MAX_JUDGED, MAX_PROPOSALS, Proposal, Verdict, clean_evidence,
    clean_item,
};
pub use material::{Material, Organizing};
pub use organized::{Organized, Shelf, decode_organized, encode_organized};
pub use project::{
    MAX_FAMILY, MAX_PROJECTS, MAX_SPACES, Project, Space, clean_name, decode_projects,
    encode_projects, is_branch, is_path,
};
pub use schedule::{
    Cadence, MAX_ERROR, MAX_INTERVAL, MAX_LIFETIME, MAX_RUNS, MAX_SCHEDULES, Schedule,
    ScheduleState, Target, decode_schedules, encode_schedules,
};
pub use script::{
    MAX_SERVERS, Part, Restart, Script, Scripts, Service, Watch, is_health, is_variable, is_words,
};
pub use session::{MAX_SESSIONS, Session, is_session};
pub use setup::{
    Access, Grant, MAX_NOTE, MAX_PROFILES, Manner, Notes, Profile, Provider, Setup, clean_note,
    decode_profiles, encode_profiles, is_model,
};
pub use source::{MAX_BRANCHES, Source, clean_branch, clean_repository, repository_name};
pub use terminal::{
    Ending, MAX_COMMAND, MAX_TERMINALS, Stage, Terminal, clean_command, decode_terminals,
    encode_terminals,
};
pub use wire::{
    Incoming, MAX_LONG_REQUEST, MAX_REPLY, MAX_REQUEST, MAX_TOOL_REQUEST, answer, notice,
    read_incoming, read_request, request,
};

use kestrel_base::id::Id;
use kestrel_json::{Number, Object, Value, rpc};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Tools,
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
    Hello {
        mode: Mode,
    },
    Status,
    Stop,
    Watch,
    Look,
    Add {
        path: String,
    },
    Rename {
        id: Id,
        name: String,
    },
    Remove {
        id: Id,
    },
    Clone {
        repository: String,
        path: String,
    },
    Branches {
        project: Id,
    },
    Make {
        project: Id,
        source: Source,
    },
    Archive {
        id: Id,
        archived: bool,
    },
    Open {
        space: Id,
        command: Option<String>,
    },
    Show {
        id: Id,
    },
    Begin {
        id: Id,
    },
    Finish {
        id: Id,
        code: u8,
    },
    Check,
    SignIn {
        provider: Provider,
    },
    Run {
        space: Id,
        setup: Setup,
        text: String,
        attached: Vec<Excerpt>,
    },
    Cap {
        id: Id,
        cap: Option<u64>,
    },
    Notes {
        agent: Id,
        notes: Option<Notes>,
    },
    Tool {
        name: String,
        arguments: Value,
    },
    Manner {
        id: Id,
        manner: Manner,
    },
    Say {
        id: Id,
        text: String,
        attached: Vec<Excerpt>,
    },
    Halt {
        id: Id,
    },
    Shelve {
        id: Id,
        archived: bool,
    },
    Describe {
        id: Id,
        title: String,
        labels: Vec<String>,
    },
    Erase {
        id: Id,
    },
    Follow {
        id: Id,
    },
    Settle {
        id: Id,
        ask: u64,
        allowed: bool,
    },
    ScheduleAdd {
        name: Option<String>,
        target: Target,
        cadence: Cadence,
        text: String,
        max_runs: Option<u32>,
        expires_at: Option<u64>,
    },
    ScheduleSet {
        id: Id,
        active: bool,
    },
    ScheduleDelete {
        id: Id,
    },
    Keep {
        profile: Profile,
    },
    Forget {
        name: String,
    },
    Journal {
        vault: Option<String>,
    },
    Helpers {
        id: Id,
        allowed: bool,
    },
    Recipe {
        of: Id,
        bond: Bond,
        setup: Setup,
        text: String,
    },
    Answer {
        id: Id,
    },
    Reopen {
        id: Id,
    },
    Sessions {
        space: Id,
    },
    Adopt {
        space: Id,
        session: String,
    },
    Organized {
        vault: String,
    },
    Shelf {
        vault: String,
        folder: String,
    },
    Confirm {
        id: Id,
        path: String,
        digest: String,
    },
    Ledger {
        vault: String,
    },
    Judge(Judged),
    Dismiss {
        ids: Vec<Id>,
    },
    Scripts {
        space: Id,
    },
    Trust {
        space: Id,
        digest: String,
    },
    Launch {
        space: Id,
        name: String,
        digest: String,
    },
    Again {
        id: Id,
    },
    Pulse {
        id: Id,
        healthy: bool,
    },
    End {
        id: Id,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub pid: i32,
    pub started: u64,
    pub windows: u64,
    pub projects: u64,
    pub schedules: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overview {
    pub projects: Vec<Project>,
    pub terminals: Vec<Terminal>,
    pub agents: Vec<Agent>,
    pub checkups: Vec<Checkup>,
    pub profiles: Vec<Profile>,
    pub schedules: Vec<Schedule>,
    pub journal: Option<String>,
    pub organized: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Done,
    Welcome(Role),
    Tools(Grant),
    Tool {
        text: String,
        failed: bool,
    },
    Status(Status),
    Overview(Overview),
    Added(Id),
    Branches(Vec<String>),
    Begun {
        folder: String,
        command: Option<String>,
        program: Vec<String>,
        watch: Option<Watch>,
    },
    Timeline(Timeline),
    Organized(Shelf),
    Answer(String),
    Sessions(Vec<Session>),
    Ledger(Ledger),
    Scripts(Option<Scripts>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    Overview(Overview),
    Moments(Id, Timeline),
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
    Uninstalled,
    Armed,
    Unguarded,
    Busy,
    Unstarted,
    Spent,
    Working,
    Away,
    Untrusted,
    Unknown,
    Invalid,
}

const MODES: [(Mode, &str); 3] = [
    (Mode::Tools, "tools"),
    (Mode::Window, "window"),
    (Mode::Command, "command"),
];
const ROLES: [(Role, &str); 3] = [
    (Role::App, "app"),
    (Role::Client, "client"),
    (Role::Tool, "tool"),
];
const PLAIN_REFUSALS: [Refusal; 28] = [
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
    Refusal::Uninstalled,
    Refusal::Armed,
    Refusal::Unguarded,
    Refusal::Busy,
    Refusal::Unstarted,
    Refusal::Spent,
    Refusal::Working,
    Refusal::Away,
    Refusal::Untrusted,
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
            Self::Check => "agent.check",
            Self::SignIn { .. } => "agent.sign_in",
            Self::Run { .. } => "agent.run",
            Self::Cap { .. } => "agent.cap",
            Self::Notes { .. } => "agent.notes",
            Self::Tool { .. } => "tool.call",
            Self::Manner { .. } => "agent.manner",
            Self::Say { .. } => "agent.say",
            Self::Halt { .. } => "agent.stop",
            Self::Shelve { .. } => "agent.archive",
            Self::Describe { .. } => "agent.describe",
            Self::Erase { .. } => "agent.delete",
            Self::Follow { .. } => "agent.follow",
            Self::Settle { .. } => "agent.settle",
            Self::ScheduleAdd { .. } => "schedule.add",
            Self::ScheduleSet { .. } => "schedule.set",
            Self::ScheduleDelete { .. } => "schedule.delete",
            Self::Keep { .. } => "profile.keep",
            Self::Forget { .. } => "profile.forget",
            Self::Journal { .. } => "journal.set",
            Self::Helpers { .. } => "agent.helpers",
            Self::Recipe { .. } => "agent.recipe",
            Self::Answer { .. } => "agent.answer",
            Self::Reopen { .. } => "agent.reopen",
            Self::Sessions { .. } => "session.list",
            Self::Adopt { .. } => "session.adopt",
            Self::Organized { .. } => "organized.list",
            Self::Shelf { .. } => "organized.place",
            Self::Confirm { .. } => "organized.keep",
            Self::Ledger { .. } => "ledger.list",
            Self::Judge(_) => "ledger.judge",
            Self::Dismiss { .. } => "ledger.dismiss",
            Self::Scripts { .. } => "script.list",
            Self::Trust { .. } => "script.trust",
            Self::Launch { .. } => "script.run",
            Self::Again { .. } => "terminal.again",
            Self::Pulse { .. } => "terminal.pulse",
            Self::End { .. } => "terminal.end",
        }
    }

    pub fn allows(&self, role: Role) -> bool {
        match self {
            Self::Tool { .. } => role == Role::Tool,
            Self::Hello { .. } | Self::Status => true,
            Self::ScheduleAdd { .. }
            | Self::ScheduleDelete { .. }
            | Self::ScheduleSet { active: true, .. }
            | Self::Settle { .. }
            | Self::SignIn { .. }
            | Self::Cap { .. }
            | Self::Notes { .. }
            | Self::Manner { .. }
            | Self::Erase { .. }
            | Self::Keep { .. }
            | Self::Forget { .. }
            | Self::Journal { .. }
            | Self::Helpers { .. }
            | Self::Recipe { .. }
            | Self::Reopen { .. }
            | Self::Sessions { .. }
            | Self::Adopt { .. }
            | Self::Organized { .. }
            | Self::Shelf { .. }
            | Self::Confirm { .. }
            | Self::Ledger { .. }
            | Self::Judge(_)
            | Self::Dismiss { .. }
            | Self::Scripts { .. }
            | Self::Trust { .. }
            | Self::Launch { .. } => role == Role::App,
            Self::Run { setup, .. } if setup.is_plain() || !setup.grant().is_empty() => {
                role == Role::App
            }
            Self::Run { attached, .. } | Self::Say { attached, .. } if !attached.is_empty() => {
                role == Role::App
            }
            _ => role != Role::Tool,
        }
    }

    fn encode(&self) -> Option<Value> {
        Some(match self {
            Self::Status | Self::Stop | Self::Watch | Self::Look | Self::Check => return None,
            Self::Hello { mode } => object([("mode", text(word(&MODES, mode)))]),
            Self::Add { path } => object([("path", text(path))]),
            Self::Rename { id, name } => {
                object([("id", text(id.to_string())), ("name", text(name))])
            }
            Self::Remove { id }
            | Self::Show { id }
            | Self::Begin { id }
            | Self::Halt { id }
            | Self::Erase { id }
            | Self::Follow { id } => object([("id", text(id.to_string()))]),
            Self::Clone { repository, path } => {
                object([("repository", text(repository)), ("path", text(path))])
            }
            Self::Branches { project } => object([("project", text(project.to_string()))]),
            Self::Make { project, source } => {
                object([("project", text(project.to_string())), source.encode()])
            }
            Self::Archive { id, archived } | Self::Shelve { id, archived } => object([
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
            Self::Run {
                space,
                setup,
                text: said,
                attached,
            } => {
                let mut members = Object::new();
                members.insert("space".into(), text(space.to_string()));
                setup.put(&mut members, "model");
                members.insert("text".into(), text(said));
                excerpt::put_attached(&mut members, attached);
                Value::Object(members)
            }
            Self::SignIn { provider } => object([("provider", text(provider.name()))]),
            Self::Cap { id, cap } => {
                let mut members = Object::new();
                members.insert("id".into(), text(id.to_string()));
                setup::put_cap(&mut members, *cap);
                Value::Object(members)
            }
            Self::Notes { agent, notes } => {
                let mut m = Object::new();
                m.insert("agent".into(), text(agent.to_string()));
                Notes::put(notes, &mut m);
                Value::Object(m)
            }
            Self::Tool { name, arguments } => {
                object([("name", text(name)), ("arguments", arguments.clone())])
            }
            Self::Manner { id, manner } => {
                let mut members = Object::new();
                members.insert("id".into(), text(id.to_string()));
                setup::put_manner(&mut members, *manner);
                Value::Object(members)
            }
            Self::Say {
                id,
                text: said,
                attached,
            } => {
                let mut members = Object::new();
                members.insert("id".into(), text(id.to_string()));
                members.insert("text".into(), text(said));
                excerpt::put_attached(&mut members, attached);
                Value::Object(members)
            }
            Self::Describe { id, title, labels } => {
                let mut members = Object::new();
                members.insert("id".into(), text(id.to_string()));
                members.insert("title".into(), text(title));
                label::put_labels(&mut members, labels);
                Value::Object(members)
            }
            Self::Settle { id, ask, allowed } => object([
                ("id", text(id.to_string())),
                ("ask", number(*ask)),
                ("allowed", Value::Bool(*allowed)),
            ]),
            Self::ScheduleAdd {
                name,
                target,
                cadence,
                text,
                max_runs,
                expires_at,
            } => Value::Object(schedule::fields(
                name.as_ref(),
                target,
                cadence,
                text,
                *max_runs,
                *expires_at,
            )),
            Self::ScheduleSet { id, active } => object([
                ("id", text(id.to_string())),
                ("active", Value::Bool(*active)),
            ]),
            Self::ScheduleDelete { id } => object([("id", text(id.to_string()))]),
            Self::Keep { profile } => profile.encode(),
            Self::Forget { name } => object([("name", text(name))]),
            Self::Journal { vault } => {
                let mut members = Object::new();
                if let Some(vault) = vault {
                    members.insert("vault".into(), text(vault));
                }
                Value::Object(members)
            }
            Self::Recipe {
                of,
                bond,
                setup,
                text: said,
            } => {
                let mut members = Object::new();
                members.insert("of".into(), text(of.to_string()));
                members.insert("bond".into(), text(bond.name()));
                setup.put(&mut members, "model");
                members.insert("text".into(), text(said));
                Value::Object(members)
            }
            Self::Answer { id } | Self::Reopen { id } => object([("id", text(id.to_string()))]),
            Self::Sessions { space } => object([("space", text(space.to_string()))]),
            Self::Adopt { space, session } => object([
                ("space", text(space.to_string())),
                ("session", text(session)),
            ]),
            Self::Helpers { id, allowed } => object([
                ("id", text(id.to_string())),
                ("allowed", Value::Bool(*allowed)),
            ]),
            Self::Organized { vault } => object([("vault", text(vault))]),
            Self::Shelf { vault, folder } => {
                object([("vault", text(vault)), ("folder", text(folder))])
            }
            Self::Confirm { id, path, digest } => object([
                ("id", text(id.to_string())),
                ("path", text(path)),
                ("digest", text(digest)),
            ]),
            Self::Ledger { vault } => object([("vault", text(vault))]),
            Self::Judge(judged) => judged.encode(),
            Self::Dismiss { ids } => {
                let ids = ids.iter().map(|id| text(id.to_string())).collect();
                object([("ids", Value::Array(ids))])
            }
            Self::Scripts { space } => object([("space", text(space.to_string()))]),
            Self::Trust { space, digest } => {
                object([("space", text(space.to_string())), ("digest", text(digest))])
            }
            Self::Launch {
                space,
                name,
                digest,
            } => object([
                ("space", text(space.to_string())),
                ("name", text(name)),
                ("digest", text(digest)),
            ]),
            Self::Again { id } | Self::End { id } => object([("id", text(id.to_string()))]),
            Self::Pulse { id, healthy } => object([
                ("id", text(id.to_string())),
                ("healthy", Value::Bool(*healthy)),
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
                path: project::read_path(params, "path")?,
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
                path: project::read_path(params, "path")?,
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
            "agent.check" => Self::Check,
            "agent.sign_in" => Self::SignIn {
                provider: read_word(params, "provider", &setup::PROVIDERS)?,
            },
            "agent.run" => Self::Run {
                space: read_id(params, "space")?,
                setup: Setup::read(params, "model")?,
                text: agent::read_instruction(params)?,
                attached: excerpt::read_attached(params)?,
            },
            "agent.cap" => Self::Cap {
                id: read_id(params, "id")?,
                cap: setup::read_cap(params)?,
            },
            "agent.notes" => Self::Notes {
                agent: read_id(params, "agent")?,
                notes: Notes::read(params)?,
            },
            "tool.call" => {
                let arguments = params
                    .get("arguments")
                    .filter(|v| v.as_object().is_some())
                    .ok_or(Refusal::Invalid)?;
                if !params.as_object().is_some_and(|o| o.len() == 2) {
                    return Err(Refusal::Invalid);
                }
                Self::Tool {
                    name: read_text(params, "name")?.into(),
                    arguments: arguments.clone(),
                }
            }
            "agent.manner" => Self::Manner {
                id: read_id(params, "id")?,
                manner: setup::read_manner(params)?,
            },
            "agent.say" => Self::Say {
                id: read_id(params, "id")?,
                text: agent::read_instruction(params)?,
                attached: excerpt::read_attached(params)?,
            },
            "agent.stop" => Self::Halt {
                id: read_id(params, "id")?,
            },
            "agent.archive" => Self::Shelve {
                id: read_id(params, "id")?,
                archived: read_flag(params, "archived")?.ok_or(Refusal::Invalid)?,
            },
            "agent.describe" => Self::Describe {
                id: read_id(params, "id")?,
                title: label::read_title(params)?,
                labels: label::read_labels(params)?,
            },
            "agent.delete" => Self::Erase {
                id: read_id(params, "id")?,
            },
            "agent.follow" => Self::Follow {
                id: read_id(params, "id")?,
            },
            "agent.settle" => Self::Settle {
                id: read_id(params, "id")?,
                ask: read_number(params, "ask")?,
                allowed: read_flag(params, "allowed")?.ok_or(Refusal::Invalid)?,
            },
            "schedule.add" => schedule::add(params)?,
            "schedule.set" => Self::ScheduleSet {
                id: read_id(params, "id")?,
                active: read_flag(params, "active")?.ok_or(Refusal::Invalid)?,
            },
            "schedule.delete" => Self::ScheduleDelete {
                id: read_id(params, "id")?,
            },
            "profile.keep" => Self::Keep {
                profile: Profile::decode(params)?,
            },
            "profile.forget" => Self::Forget {
                name: project::read_name(params)?,
            },
            "journal.set" => Self::Journal {
                vault: read_vault(params, "vault")?,
            },
            "agent.recipe" => {
                let Kin { of, bond } = Kin::decode(params)?;
                let setup = Setup::read(params, "model")?;
                let reads = setup.manner == Manner::Reads && !setup.helpers;
                let fits = match bond {
                    Bond::Helper => false,
                    Bond::Advisor | Bond::Member => reads,
                    Bond::Heir => true,
                };
                let open = !setup.is_plain() && setup.organizing.is_none();
                (fits && open).then_some(()).ok_or(Refusal::Invalid)?;
                Self::Recipe {
                    of,
                    bond,
                    setup,
                    text: agent::read_instruction(params)?,
                }
            }
            "agent.answer" => Self::Answer {
                id: read_id(params, "id")?,
            },
            "agent.reopen" => Self::Reopen {
                id: read_id(params, "id")?,
            },
            "session.list" => Self::Sessions {
                space: read_id(params, "space")?,
            },
            "session.adopt" => Self::Adopt {
                space: read_id(params, "space")?,
                session: session::read_session(params)?,
            },
            "agent.helpers" => Self::Helpers {
                id: read_id(params, "id")?,
                allowed: read_flag(params, "allowed")?.ok_or(Refusal::Invalid)?,
            },
            "organized.place" => Self::Shelf {
                vault: project::read_path(params, "vault")?,
                folder: organized::read_folder(params)?,
            },
            "organized.list" => Self::Organized {
                vault: project::read_path(params, "vault")?,
            },
            "organized.keep" => Self::Confirm {
                id: read_id(params, "id")?,
                path: organized::read_note_path(params)?,
                digest: organized::read_digest(params, "digest")?,
            },
            "ledger.list" => Self::Ledger {
                vault: project::read_path(params, "vault")?,
            },
            "ledger.judge" => Self::Judge(Judged::decode(params)?),
            "ledger.dismiss" => Self::Dismiss {
                ids: ledger::read_ids(params)?,
            },
            "script.list" => Self::Scripts {
                space: read_id(params, "space")?,
            },
            "script.trust" => Self::Trust {
                space: read_id(params, "space")?,
                digest: organized::read_digest(params, "digest")?,
            },
            "script.run" => Self::Launch {
                space: read_id(params, "space")?,
                name: agent::read_name(params, "name")?,
                digest: organized::read_digest(params, "digest")?,
            },
            "terminal.again" => Self::Again {
                id: read_id(params, "id")?,
            },
            "terminal.pulse" => Self::Pulse {
                id: read_id(params, "id")?,
                healthy: read_flag(params, "healthy")?.ok_or(Refusal::Invalid)?,
            },
            "terminal.end" => Self::End {
                id: read_id(params, "id")?,
            },
            _ => return Err(Refusal::Unknown),
        })
    }
}

fn read_vault(value: &Value, key: &str) -> Read<Option<String>> {
    value
        .get(key)
        .map(|_| project::read_path(value, key))
        .transpose()
}

impl Overview {
    fn encode(&self) -> Value {
        let mut members = Object::new();
        for (key, value) in [
            ("projects", encode_projects(&self.projects)),
            ("terminals", encode_terminals(&self.terminals)),
            ("agents", agent::encode_agents(&self.agents)),
            ("checkups", agent::encode_checkups(&self.checkups)),
            ("schedules", encode_schedules(&self.schedules)),
            ("profiles", encode_profiles(&self.profiles)),
        ] {
            members.insert(key.into(), value);
        }
        if let Some(journal) = &self.journal {
            members.insert("journal".into(), text(journal));
        }
        if self.organized > 0 {
            members.insert("organized".into(), number(self.organized));
        }
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let projects = value.get("projects").and_then(decode_projects);
        let terminals = value.get("terminals").and_then(decode_terminals);
        let profiles = value.get("profiles").and_then(decode_profiles);
        Ok(Self {
            projects: projects.ok_or(Refusal::Invalid)?,
            terminals: terminals.ok_or(Refusal::Invalid)?,
            agents: agent::decode_agents(value.get("agents").ok_or(Refusal::Invalid)?)?,
            checkups: agent::decode_checkups(value.get("checkups").ok_or(Refusal::Invalid)?)?,
            schedules: value
                .get("schedules")
                .and_then(decode_schedules)
                .ok_or(Refusal::Invalid)?,
            profiles: profiles.ok_or(Refusal::Invalid)?,
            journal: read_vault(value, "journal")?,
            organized: match value.get("organized") {
                None => 0,
                Some(_) => read_number(value, "organized")?,
            },
        })
    }
}

impl Reply {
    fn encode(&self) -> Value {
        match self {
            Self::Done => object([]),
            Self::Tools(grant) => grant.encode(),
            Self::Tool { text: t, failed } => {
                object([("text", text(t)), ("failed", Value::Bool(*failed))])
            }
            Self::Welcome(role) => object([("role", text(role.name()))]),
            Self::Status(status) => object([
                ("pid", number(u64::from(status.pid.unsigned_abs()))),
                ("started", number(status.started)),
                ("windows", number(status.windows)),
                ("projects", number(status.projects)),
                ("schedules", number(status.schedules)),
            ]),
            Self::Overview(overview) => overview.encode(),
            Self::Added(id) => object([("id", text(id.to_string()))]),
            Self::Branches(branches) => object([("branches", source::encode_branches(branches))]),
            Self::Begun {
                folder,
                command,
                program,
                watch,
            } => {
                let mut begun = with_command("path", folder.clone(), command.as_ref());
                if let Value::Object(members) = &mut begun
                    && !program.is_empty()
                {
                    let program = program.iter().map(text).collect();
                    members.insert("program".into(), Value::Array(program));
                    if let Some(watch) = watch {
                        members.insert("watch".into(), watch.encode());
                    }
                }
                begun
            }
            Self::Timeline(timeline) => object(timeline.encode()),
            Self::Organized(shelf) => organized::encode_reply(shelf),
            Self::Answer(said) => object([("text", text(said))]),
            Self::Sessions(all) => session::encode_reply(all),
            Self::Ledger(ledger) => ledger.encode(),
            Self::Scripts(scripts) => Scripts::encode(scripts.as_ref()),
        }
    }

    pub fn decode(call: &Call, value: &Value) -> Read<Self> {
        Ok(match call {
            Call::Hello { mode: Mode::Tools } => Self::Tools(Grant::decode(value)?),
            Call::Tool { .. } => Self::Tool {
                text: read_text(value, "text")?.into(),
                failed: read_flag(value, "failed")?.ok_or(Refusal::Invalid)?,
            },
            Call::Hello { .. } => Self::Welcome(read_word(value, "role", &ROLES)?),
            Call::Status => Self::Status(Status {
                pid: i32::try_from(read_number(value, "pid")?).map_err(|_| Refusal::Invalid)?,
                started: read_number(value, "started")?,
                windows: read_number(value, "windows")?,
                projects: read_number(value, "projects")?,
                schedules: read_number(value, "schedules")?,
            }),
            Call::Watch => Self::Overview(Overview::decode(value)?),
            Call::ScheduleAdd { .. }
            | Call::Add { .. }
            | Call::Clone { .. }
            | Call::Make { .. }
            | Call::Open { .. }
            | Call::Recipe { .. }
            | Call::Reopen { .. }
            | Call::Adopt { .. }
            | Call::Launch { .. }
            | Call::Run { .. } => Self::Added(read_id(value, "id")?),
            Call::Follow { .. } => Self::Timeline(Timeline::decode(value)?),
            Call::Organized { .. } => Self::Organized(organized::decode_reply(value)?),
            Call::Answer { .. } => Self::Answer(read_text(value, "text")?.to_owned()),
            Call::Sessions { .. } => Self::Sessions(session::decode_reply(value)?),
            Call::Scripts { .. } => Self::Scripts(Scripts::decode(value)?),
            Call::Ledger { .. } => Self::Ledger(Ledger::decode(value).ok_or(Refusal::Invalid)?),
            Call::Branches { .. } => Self::Branches(source::read_branches(value)?),
            Call::Begin { .. } => Self::Begun {
                folder: project::read_path(value, "path")?,
                command: terminal::read_command(value)?,
                program: terminal::read_program(value)?,
                watch: value.get("watch").map(Watch::read).transpose()?,
            },
            Call::ScheduleSet { .. }
            | Call::ScheduleDelete { .. }
            | Call::Stop
            | Call::Look
            | Call::Check
            | Call::SignIn { .. }
            | Call::Rename { .. }
            | Call::Remove { .. }
            | Call::Archive { .. }
            | Call::Show { .. }
            | Call::Finish { .. }
            | Call::Cap { .. }
            | Call::Notes { .. }
            | Call::Manner { .. }
            | Call::Say { .. }
            | Call::Journal { .. }
            | Call::Shelf { .. }
            | Call::Confirm { .. }
            | Call::Judge(_)
            | Call::Dismiss { .. }
            | Call::Trust { .. }
            | Call::Again { .. }
            | Call::Pulse { .. }
            | Call::End { .. }
            | Call::Helpers { .. }
            | Call::Halt { .. }
            | Call::Shelve { .. }
            | Call::Describe { .. }
            | Call::Erase { .. }
            | Call::Settle { .. }
            | Call::Keep { .. }
            | Call::Forget { .. } => Self::Done,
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
            Self::Uninstalled => 19,
            Self::Busy => 20,
            Self::Unstarted => 21,
            Self::Armed => 22,
            Self::Unguarded => 23,
            Self::Spent => 24,
            Self::Working => 25,
            Self::Away => 26,
            Self::Untrusted => 27,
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
            Self::Missing => "no such project, workspace, terminal or agent",
            Self::Taken(_) => "already a project",
            Self::Unusable => "not a folder that can be opened",
            Self::Full => "too many projects, workspaces, terminals or agents",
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
            Self::Uninstalled => "the agent program is not installed",
            Self::Armed => "the workspace holds files the agent would run without asking",
            Self::Unguarded => "the agent program is set to run without asking",
            Self::Busy => "a different build of kestrel is running agents",
            Self::Unstarted => "the agent could not be started",
            Self::Spent => "the agent has reached its token cap",
            Self::Working => "the agent is working",
            Self::Away => "the agent is open in Ghostty",
            Self::Untrusted => "the scripts of this workspace are not trusted",
            Self::Unknown => "unknown request",
            Self::Invalid => "invalid request",
        })
    }
}
