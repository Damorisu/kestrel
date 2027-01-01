use crate::{Read, Refusal, object, read_flag, read_id, read_text, text};
use kestrel_base::id::Id;
use kestrel_json::{Object, Value};
use std::collections::HashSet;

pub const MAX_PROJECTS: usize = 200;
pub const MAX_SPACES: usize = 1_000;
pub const MAX_FAMILY: usize = 200;
const MAX_NAME: usize = 100;
const MAX_PATH: usize = 1_024;
const MAX_BRANCH: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: Id,
    pub name: String,
    pub spaces: Vec<Space>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Space {
    pub id: Id,
    pub name: String,
    pub path: String,
    pub branch: Option<String>,
    pub missing: bool,
    pub archived: bool,
}

pub(crate) fn is_hidden(c: char) -> bool {
    let turns = matches!(
        c,
        '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{2028}'..='\u{202E}'
    );
    turns || matches!(c, '\u{2066}'..='\u{2069}') || c.is_control()
}

pub(crate) fn is_plain(text: &str) -> bool {
    !text.is_empty() && !text.contains(is_hidden)
}

pub fn clean_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (is_plain(name) && name.chars().count() <= MAX_NAME).then_some(name)
}

pub fn is_path(path: &str) -> bool {
    path.starts_with('/') && path.len() <= MAX_PATH && is_plain(path)
}

pub fn is_branch(branch: &str) -> bool {
    branch.len() <= MAX_BRANCH && is_plain(branch)
}

pub(crate) fn read_name(value: &Value) -> Read<String> {
    let name = clean_name(read_text(value, "name")?);
    name.map(str::to_owned).ok_or(Refusal::Invalid)
}

pub(crate) fn read_path(value: &Value, key: &str) -> Read<String> {
    let path = read_text(value, key)?;
    is_path(path)
        .then(|| path.to_owned())
        .ok_or(Refusal::Invalid)
}

impl Space {
    fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("id".into(), text(self.id.to_string()));
        members.insert("name".into(), text(&self.name));
        members.insert("path".into(), text(&self.path));
        if let Some(branch) = &self.branch {
            members.insert("branch".into(), text(branch));
        }
        if self.missing {
            members.insert("missing".into(), Value::Bool(true));
        }
        if self.archived {
            members.insert("archived".into(), Value::Bool(true));
        }
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let branch = match value.get("branch") {
            None => None,
            Some(Value::String(branch)) if is_branch(branch) => Some(branch.clone()),
            Some(_) => return Err(Refusal::Invalid),
        };
        Ok(Self {
            id: read_id(value, "id")?,
            name: read_name(value)?,
            path: read_path(value, "path")?,
            branch,
            missing: read_flag(value, "missing")?.unwrap_or(false),
            archived: read_flag(value, "archived")?.unwrap_or(false),
        })
    }
}

impl Project {
    fn encode(&self) -> Value {
        let spaces = self.spaces.iter().map(Space::encode).collect();
        object([
            ("id", text(self.id.to_string())),
            ("name", text(&self.name)),
            ("spaces", Value::Array(spaces)),
        ])
    }

    fn decode(value: &Value) -> Read<Self> {
        let spaces = value.get("spaces").and_then(Value::as_array);
        let spaces = spaces.ok_or(Refusal::Invalid)?;
        Ok(Self {
            id: read_id(value, "id")?,
            name: read_name(value)?,
            spaces: spaces.iter().map(Space::decode).collect::<Read<_>>()?,
        })
    }
}

pub fn encode_projects(projects: &[Project]) -> Value {
    Value::Array(projects.iter().map(Project::encode).collect())
}

pub fn decode_projects(value: &Value) -> Option<Vec<Project>> {
    let projects = value.as_array()?;
    if projects.len() > MAX_PROJECTS {
        return None;
    }
    let projects: Vec<_> = projects
        .iter()
        .map(Project::decode)
        .collect::<Read<_>>()
        .ok()?;
    let spaces = || projects.iter().flat_map(|project| &project.spaces);
    let ids = projects.iter().map(|project| project.id);
    let mut seen = HashSet::new();
    let mut families = projects.iter().map(|project| project.spaces.len());
    let whole = families.all(|spaces| (1..=MAX_FAMILY).contains(&spaces))
        && spaces().count() <= MAX_SPACES
        && ids
            .chain(spaces().map(|space| space.id))
            .all(|id| seen.insert(id));
    whole.then_some(projects)
}
