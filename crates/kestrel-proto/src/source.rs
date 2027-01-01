use crate::project::is_branch;
use crate::{Read, Refusal, number, read_number, read_text, text};
use kestrel_json::Value;

pub const MAX_BRANCHES: usize = 500;
const MAX_PART: usize = 100;
pub(crate) const GITHUB: &str = "https://github.com/";
const SSH: &str = "git@github.com:";
const SUFFIX: &str = ".git";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    New(String),
    Branch(String),
    Pull(u32),
}

pub fn clean_branch(name: &str) -> Option<&str> {
    let name = name.trim();
    let is_part =
        |part: &str| !part.is_empty() && !part.starts_with('.') && !part.ends_with(".lock");
    let whole = is_branch(name)
        && !name.starts_with('-')
        && !name.ends_with('.')
        && !matches!(name, "@" | "HEAD")
        && !name.contains("..")
        && !name.contains("@{")
        && !name.contains([' ', '~', '^', ':', '?', '*', '[', '\\'])
        && name.split('/').all(is_part);
    whole.then_some(name)
}

pub fn clean_repository(address: &str) -> Option<String> {
    let address = address.trim();
    let (base, path) = match address.strip_prefix(SSH) {
        Some(path) => (SSH, path),
        None => (GITHUB, address.strip_prefix(GITHUB).unwrap_or(address)),
    };
    let path = path.strip_suffix('/').unwrap_or(path);
    let (owner, name) = path.strip_suffix(SUFFIX).unwrap_or(path).split_once('/')?;
    let is_part = |part: &str, marks: &str| {
        let plain = |c: char| c.is_ascii_alphanumeric() || marks.contains(c);
        (1..=MAX_PART).contains(&part.len()) && !part.starts_with('-') && part.chars().all(plain)
    };
    let whole = is_part(owner, "-_") && is_part(name, "-_.") && !matches!(name, "." | "..");
    whole.then(|| format!("{base}{owner}/{name}{SUFFIX}"))
}

pub fn repository_name(address: &str) -> &str {
    let name = address.rsplit('/').next().unwrap_or_default();
    name.strip_suffix(SUFFIX).unwrap_or(name)
}

pub(crate) fn read_repository(value: &Value) -> Read<String> {
    let address = read_text(value, "repository")?;
    let clean = clean_repository(address).filter(|clean| clean == address);
    clean.ok_or(Refusal::Invalid)
}

fn branch(name: &str) -> Read<String> {
    let clean = clean_branch(name).filter(|clean| *clean == name);
    clean.map(str::to_owned).ok_or(Refusal::Invalid)
}

pub(crate) fn encode_branches(branches: &[String]) -> Value {
    Value::Array(branches.iter().map(text).collect())
}

pub(crate) fn read_branches(value: &Value) -> Read<Vec<String>> {
    let branches = value.get("branches").and_then(Value::as_array);
    let branches = branches.filter(|all| all.len() <= MAX_BRANCHES);
    let branches = branches.ok_or(Refusal::Invalid)?.iter();
    let read = |one: &Value| branch(one.as_str().ok_or(Refusal::Invalid)?);
    branches.map(read).collect()
}

impl Source {
    pub(crate) fn encode(&self) -> (&'static str, Value) {
        match self {
            Self::New(name) => ("new", text(name)),
            Self::Branch(name) => ("branch", text(name)),
            Self::Pull(pull) => ("pull", number(u64::from(*pull))),
        }
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        let has = |key: &str| value.get(key).is_some();
        match (has("new"), has("branch"), has("pull")) {
            (true, false, false) => branch(read_text(value, "new")?).map(Self::New),
            (false, true, false) => branch(read_text(value, "branch")?).map(Self::Branch),
            (false, false, true) => {
                let pull = u32::try_from(read_number(value, "pull")?).ok();
                let pull = pull.filter(|pull| *pull > 0);
                pull.map(Self::Pull).ok_or(Refusal::Invalid)
            }
            _ => Err(Refusal::Invalid),
        }
    }
}
