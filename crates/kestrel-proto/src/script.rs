use crate::agent::read_name;
use crate::material::read_texts;
use crate::organized::read_digest;
use crate::project::{is_path, is_plain};
use crate::{Read, Refusal, number, object, read_flag, read_id, read_number, read_text};
use crate::{read_word, text, word};
use kestrel_base::id::Id;
use kestrel_json::{Object, Value};

pub const MAX_SERVERS: usize = 8;
const MAX_WORDS: usize = 64;
const MAX_WORD: usize = 1_024;
const MAX_VARIABLE: usize = 64;
const MAX_HEALTH: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    Never,
    OnFailure,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Setup,
    Archive,
    Server,
}

const RESTARTS: [(Restart, &str); 3] = [
    (Restart::Never, "never"),
    (Restart::OnFailure, "on_failure"),
    (Restart::Always, "always"),
];
const PARTS: [(Part, &str); 3] = [
    (Part::Setup, "setup"),
    (Part::Archive, "archive"),
    (Part::Server, "server"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watch {
    pub variable: Option<String>,
    pub port: Option<u16>,
    pub health: Option<String>,
    pub restart: Restart,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub part: Part,
    pub name: String,
    pub program: String,
    pub command: Vec<String>,
    pub watch: Watch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scripts {
    pub space: Id,
    pub digest: String,
    pub trusted: bool,
    pub all: Vec<Script>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub part: Part,
    pub name: String,
    pub port: Option<u16>,
    pub healthy: Option<bool>,
    pub restarts: u64,
}

impl Restart {
    pub fn named(name: &str) -> Option<Self> {
        let mut known = RESTARTS.into_iter();
        known.find(|(_, known)| *known == name).map(|(one, _)| one)
    }

    pub const fn follows(self, code: u8) -> bool {
        match self {
            Self::Never => false,
            Self::OnFailure => code != 0,
            Self::Always => true,
        }
    }
}

impl Watch {
    pub const fn nothing() -> Self {
        Self {
            variable: None,
            port: None,
            health: None,
            restart: Restart::Never,
        }
    }

    fn put(&self, members: &mut Object) {
        for (key, value) in [("variable", &self.variable), ("health", &self.health)] {
            if let Some(value) = value {
                members.insert(key.into(), text(value));
            }
        }
        if let Some(port) = self.port {
            members.insert("port".into(), number(u64::from(port)));
        }
        members.insert("restart".into(), text(word(&RESTARTS, &self.restart)));
    }

    fn read(value: &Value) -> Read<Self> {
        let given = |key: &str, is_sound: fn(&str) -> bool| {
            let given = value.get(key).map(|_| read_text(value, key)).transpose()?;
            let sound = given.is_none_or(is_sound);
            sound
                .then(|| given.map(str::to_owned))
                .ok_or(Refusal::Invalid)
        };
        Ok(Self {
            variable: given("variable", is_variable)?,
            health: given("health", is_health)?,
            port: read_port(value)?,
            restart: read_word(value, "restart", &RESTARTS)?,
        })
    }

    pub(crate) fn encode(&self) -> Value {
        let mut members = Object::new();
        self.put(&mut members);
        Value::Object(members)
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        Self::read(value)
    }
}

fn read_port(value: &Value) -> Read<Option<u16>> {
    let port = value.get("port").map(|_| read_number(value, "port"));
    let port = port.transpose()?.map(u16::try_from);
    port.transpose().map_err(|_| Refusal::Invalid)
}

pub fn is_variable(name: &str) -> bool {
    let known = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_';
    let own = ["KESTREL", "DYLD", "LD", "GIT", "SSH", "CODEX", "CLAUDE"];
    let kept = ["PATH", "HOME", "SHELL", "USER", "LOGNAME", "TMPDIR", "IFS"];
    let head = name.split('_').next().unwrap_or_default();
    (1..=MAX_VARIABLE).contains(&name.len())
        && name.bytes().all(known)
        && !name.starts_with(|ch: char| ch.is_ascii_digit())
        && !own.contains(&head)
        && !kept.contains(&name)
}

pub fn is_health(path: &str) -> bool {
    path.starts_with('/') && path.len() <= MAX_HEALTH && path.bytes().all(|b| b.is_ascii_graphic())
}

pub fn is_words(words: &[String]) -> bool {
    let sound = |word: &String| word.len() <= MAX_WORD && !word.contains('\0');
    (1..=MAX_WORDS).contains(&words.len())
        && words.iter().all(sound)
        && words.first().is_some_and(|program| is_plain(program))
}

impl Script {
    fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("part".into(), text(word(&PARTS, &self.part)));
        members.insert("name".into(), text(&self.name));
        members.insert("program".into(), text(&self.program));
        let command = self.command.iter().map(text).collect();
        members.insert("command".into(), Value::Array(command));
        self.watch.put(&mut members);
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let command = value.get("command").ok_or(Refusal::Invalid)?;
        let command = Some(read_texts(command, MAX_WORDS)?).filter(|all| is_words(all));
        let program = Some(read_text(value, "program")?).filter(|path| is_path(path));
        Ok(Self {
            part: read_word(value, "part", &PARTS)?,
            name: read_name(value, "name")?,
            program: program.ok_or(Refusal::Invalid)?.to_owned(),
            command: command.ok_or(Refusal::Invalid)?,
            watch: Watch::read(value)?,
        })
    }
}

impl Scripts {
    pub(crate) fn encode(all: Option<&Self>) -> Value {
        let Some(all) = all else {
            return object([]);
        };
        let scripts = all.all.iter().map(Script::encode).collect();
        object([
            ("space", text(all.space.to_string())),
            ("digest", text(&all.digest)),
            ("trusted", Value::Bool(all.trusted)),
            ("scripts", Value::Array(scripts)),
        ])
    }

    pub(crate) fn decode(value: &Value) -> Read<Option<Self>> {
        let Some(scripts) = value.get("scripts") else {
            return Ok(None);
        };
        let scripts = scripts.as_array();
        let scripts = scripts.filter(|all| all.len() <= MAX_SERVERS + 2);
        let scripts = scripts.ok_or(Refusal::Invalid)?.iter().map(Script::decode);
        Ok(Some(Self {
            space: read_id(value, "space")?,
            digest: read_digest(value, "digest")?,
            trusted: read_flag(value, "trusted")?.ok_or(Refusal::Invalid)?,
            all: scripts.collect::<Read<_>>()?,
        }))
    }
}

impl Service {
    pub(crate) fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("part".into(), text(word(&PARTS, &self.part)));
        members.insert("name".into(), text(&self.name));
        if let Some(port) = self.port {
            members.insert("port".into(), number(u64::from(port)));
        }
        if let Some(healthy) = self.healthy {
            members.insert("healthy".into(), Value::Bool(healthy));
        }
        if self.restarts > 0 {
            members.insert("restarts".into(), number(self.restarts));
        }
        Value::Object(members)
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        let restarts = value
            .get("restarts")
            .map(|_| read_number(value, "restarts"));
        Ok(Self {
            part: read_word(value, "part", &PARTS)?,
            name: read_name(value, "name")?,
            port: read_port(value)?,
            healthy: read_flag(value, "healthy")?,
            restarts: restarts.transpose()?.unwrap_or_default(),
        })
    }
}
