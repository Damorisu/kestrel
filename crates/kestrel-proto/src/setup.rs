use crate::agent::{flag, is_on};
use crate::material::{MAX_FOLDER, Organizing};
use crate::project::{is_plain, read_name};
use crate::terminal::read_command;
use crate::{
    Read, Refusal, is_path, number, object, read_flag, read_number, read_text, read_word, text,
    word,
};
use kestrel_json::{Object, Value};
use std::collections::HashSet;

pub const MAX_PROFILES: usize = 50;
pub const MAX_NOTE: usize = 200;
const MAX_MODEL: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Claude,
    Agy,
    Codex,
    Plain,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Manner {
    #[default]
    Asks,
    Reads,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Reads,
    Adds,
    Saves,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Grant {
    pub notes: Option<Access>,
    pub helpers: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notes {
    pub vault: String,
    pub folder: String,
    pub adds: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    pub notes: Option<Notes>,
    pub provider: Provider,
    pub model: Option<String>,
    pub manner: Manner,
    pub cap: Option<u64>,
    pub command: Option<String>,
    pub organizing: Option<Organizing>,
    pub helpers: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub note: String,
    pub setup: Setup,
}

pub(crate) const PROVIDERS: [(Provider, &str); 4] = [
    (Provider::Claude, "claude"),
    (Provider::Agy, "agy"),
    (Provider::Codex, "codex"),
    (Provider::Plain, "command"),
];
const MANNERS: [(Manner, &str); 2] = [(Manner::Asks, "ask"), (Manner::Reads, "read")];
pub(crate) const ACCESSES: [(Access, &str); 3] = [
    (Access::Reads, "reads"),
    (Access::Adds, "adds"),
    (Access::Saves, "saves"),
];

pub fn is_model(id: &str) -> bool {
    let known = |c: u8| c.is_ascii_alphanumeric() || b"-_.:/[]".contains(&c);
    (1..=MAX_MODEL).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(known)
}

pub fn clean_note(note: &str) -> Option<&str> {
    let note = note.trim();
    let plain = note.is_empty() || is_plain(note);
    (plain && note.chars().count() <= MAX_NOTE).then_some(note)
}

pub(crate) fn read_model(value: &Value, key: &str) -> Read<Option<String>> {
    if value.get(key).is_none() {
        return Ok(None);
    }
    let model = Some(read_text(value, key)?).filter(|model| is_model(model));
    model
        .map(|model| Some(model.to_owned()))
        .ok_or(Refusal::Invalid)
}

pub(crate) fn read_cap(value: &Value) -> Read<Option<u64>> {
    if value.get("cap").is_none() {
        return Ok(None);
    }
    let cap = Some(read_number(value, "cap")?).filter(|cap| *cap > 0);
    cap.map(Some).ok_or(Refusal::Invalid)
}

pub(crate) fn put_cap(members: &mut Object, cap: Option<u64>) {
    if let Some(cap) = cap {
        members.insert("cap".into(), number(cap));
    }
}

pub(crate) fn read_manner(value: &Value) -> Read<Manner> {
    match value.get("manner") {
        None => Ok(Manner::Asks),
        Some(_) => read_word(value, "manner", &MANNERS),
    }
}

pub(crate) fn put_manner(members: &mut Object, manner: Manner) {
    if manner != Manner::Asks {
        members.insert("manner".into(), text(word(&MANNERS, &manner)));
    }
}

impl Notes {
    pub(crate) fn put(notes: &Option<Self>, members: &mut Object) {
        if let Some(notes) = notes {
            members.insert(
                "notes".into(),
                object([
                    ("vault", text(&notes.vault)),
                    ("folder", text(&notes.folder)),
                    ("adds", Value::Bool(notes.adds)),
                ]),
            );
        }
    }
    pub(crate) fn read(value: &Value) -> Read<Option<Self>> {
        let Some(notes) = value.get("notes") else {
            return Ok(None);
        };
        let vault = read_text(notes, "vault")?;
        let folder = read_text(notes, "folder")?;
        if !is_path(vault)
            || folder.len() > MAX_FOLDER
            || folder.starts_with('.')
            || folder.contains('/')
            || (!folder.is_empty() && !is_plain(folder))
        {
            return Err(Refusal::Invalid);
        }
        Ok(Some(Self {
            vault: vault.into(),
            folder: folder.into(),
            adds: read_flag(notes, "adds")?.ok_or(Refusal::Invalid)?,
        }))
    }
}

impl From<Access> for Grant {
    fn from(access: Access) -> Self {
        Self {
            notes: Some(access),
            helpers: false,
        }
    }
}

impl Grant {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub(crate) fn encode(&self) -> Value {
        let mut members = Object::new();
        if let Some(access) = &self.notes {
            members.insert("access".into(), text(word(&ACCESSES, access)));
        }
        flag(&mut members, "helpers", self.helpers);
        Value::Object(members)
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        let notes = value.get("access");
        let notes = notes.map(|_| read_word(value, "access", &ACCESSES));
        Ok(Self {
            notes: notes.transpose()?,
            helpers: is_on(value, "helpers")?,
        })
    }
}

impl Provider {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Agy, Self::Codex];

    pub fn name(&self) -> &'static str {
        word(&PROVIDERS, self)
    }

    pub const fn organizes(self) -> bool {
        matches!(self, Self::Claude | Self::Codex)
    }
}

impl Manner {
    pub fn name(&self) -> &'static str {
        word(&MANNERS, self)
    }
}

impl Setup {
    pub const fn usual(provider: Provider) -> Self {
        Self {
            provider,
            notes: None,
            model: None,
            manner: Manner::Asks,
            cap: None,
            command: None,
            organizing: None,
            helpers: false,
        }
    }

    pub fn is_plain(&self) -> bool {
        self.provider == Provider::Plain
    }

    pub fn grant(&self) -> Grant {
        let adds = |notes: &Notes| match notes.adds && self.manner != Manner::Reads {
            _ if self.organizing.is_some() => Access::Saves,
            true => Access::Adds,
            false => Access::Reads,
        };
        Grant {
            notes: self.notes.as_ref().map(adds),
            helpers: self.helpers,
        }
    }

    pub(crate) fn put(&self, members: &mut Object, model: &str) {
        members.insert("provider".into(), text(self.provider.name()));
        for (key, value) in [(model, &self.model), ("command", &self.command)] {
            if let Some(value) = value {
                members.insert(key.into(), text(value));
            }
        }
        Notes::put(&self.notes, members);
        put_manner(members, self.manner);
        put_cap(members, self.cap);
        Organizing::put(&self.organizing, members);
        flag(members, "helpers", self.helpers);
    }

    fn is_closed(&self) -> bool {
        let whole = |notes: &Notes| notes.folder.is_empty() && !notes.adds;
        let vault = self.notes.as_ref().is_some_and(whole);
        let alone = !self.helpers && self.provider.organizes();
        vault && alone && self.manner == Manner::Reads
    }

    pub(crate) fn read(value: &Value, model: &str) -> Read<Self> {
        let setup = Self {
            notes: Notes::read(value)?,
            provider: read_word(value, "provider", &PROVIDERS)?,
            model: read_model(value, model)?,
            manner: read_manner(value)?,
            cap: read_cap(value)?,
            command: read_command(value)?,
            organizing: Organizing::read(value)?,
            helpers: is_on(value, "helpers")?,
        };
        let bare = Self {
            command: setup.command.clone(),
            ..Self::usual(Provider::Plain)
        };
        let sound = setup.is_plain() == setup.command.is_some();
        let sound = sound && (!setup.is_plain() || setup == bare);
        let sound = sound && (setup.organizing.is_none() || setup.is_closed());
        sound.then_some(setup).ok_or(Refusal::Invalid)
    }
}

impl Profile {
    pub(crate) fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("name".into(), text(&self.name));
        if !self.note.is_empty() {
            members.insert("note".into(), text(&self.note));
        }
        self.setup.put(&mut members, "model");
        Value::Object(members)
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        let note = value.get("note").map(|_| read_text(value, "note"));
        let note = clean_note(note.transpose()?.unwrap_or_default());
        let setup = Setup::read(value, "model")?;
        if setup.organizing.is_some() {
            return Err(Refusal::Invalid);
        }
        Ok(Self {
            name: read_name(value)?,
            note: note.ok_or(Refusal::Invalid)?.to_owned(),
            setup,
        })
    }
}

pub fn encode_profiles(profiles: &[Profile]) -> Value {
    Value::Array(profiles.iter().map(Profile::encode).collect())
}

pub fn decode_profiles(value: &Value) -> Option<Vec<Profile>> {
    let profiles = value.as_array().filter(|all| all.len() <= MAX_PROFILES)?;
    let profiles = profiles.iter().map(Profile::decode);
    let profiles: Vec<_> = profiles.collect::<Read<_>>().ok()?;
    let mut seen = HashSet::new();
    let distinct = profiles.iter().all(|one| seen.insert(&one.name));
    distinct.then_some(profiles)
}
