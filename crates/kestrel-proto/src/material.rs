use crate::project::is_plain;
use crate::{MAX_EXCERPTS, Read, Refusal, number, object, read_id, read_number, read_text, text};
use kestrel_base::id::Id;
use kestrel_json::{Object, Value};

const MAX_NAMES: usize = 4 << 10;
const MAX_FORMS: usize = 8;
const MAX_FORM: usize = 20;
const MAX_DAYS: u32 = 366;
pub(crate) const MAX_FOLDER: usize = 1_023;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Material {
    Notes(Vec<String>),
    Folder(String),
    Days(u32),
    Agent(Id),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organizing {
    pub from: Material,
    pub forms: Vec<String>,
}

pub(crate) fn is_inside(path: &str) -> bool {
    let inside = |part: &str| !part.is_empty() && !part.starts_with('.');
    is_plain(path) && path.split('/').all(inside)
}

pub(crate) fn read_texts(value: &Value, most: usize) -> Read<Vec<String>> {
    let all = value.as_array().filter(|all| all.len() <= most);
    let all = all.ok_or(Refusal::Invalid)?.iter();
    all.map(|one| one.as_str().map(str::to_owned).ok_or(Refusal::Invalid))
        .collect()
}

pub(crate) fn is_form(name: &str) -> bool {
    (1..=MAX_FORM).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_lowercase())
}

impl Organizing {
    pub(crate) fn put(organizing: &Option<Self>, members: &mut Object) {
        let Some(Self { from, forms }) = organizing else {
            return;
        };
        let texts = |all: &[String]| Value::Array(all.iter().map(text).collect());
        let from = match from {
            Material::Notes(names) => ("notes", texts(names)),
            Material::Folder(folder) => ("folder", text(folder)),
            Material::Days(days) => ("days", number(u64::from(*days))),
            Material::Agent(id) => ("agent", text(id.to_string())),
        };
        members.insert("organizing".into(), object([from, ("forms", texts(forms))]));
    }

    pub(crate) fn read(value: &Value) -> Read<Option<Self>> {
        let Some(value) = value.get("organizing") else {
            return Ok(None);
        };
        let forms = read_texts(value.get("forms").ok_or(Refusal::Invalid)?, MAX_FORMS)?;
        let distinct = forms.iter().enumerate().all(|(at, form)| {
            let mut rest = forms.iter().skip(at + 1);
            is_form(form) && rest.all(|other| other != form)
        });
        let kinds = ["notes", "folder", "days", "agent"];
        let mut given = kinds.iter().filter(|key| value.get(key).is_some());
        let from = match (given.next(), given.next()) {
            (Some(&"notes"), None) => {
                let names = value.get("notes").ok_or(Refusal::Invalid)?;
                Material::Notes(read_texts(names, MAX_EXCERPTS)?)
            }
            (Some(&"folder"), None) => Material::Folder(read_text(value, "folder")?.to_owned()),
            (Some(&"days"), None) => {
                let days = u32::try_from(read_number(value, "days")?);
                Material::Days(days.map_err(|_| Refusal::Invalid)?)
            }
            (Some(&"agent"), None) => Material::Agent(read_id(value, "agent")?),
            _ => return Err(Refusal::Invalid),
        };
        let sound = match &from {
            Material::Notes(names) => {
                let bytes: usize = names.iter().map(String::len).sum();
                let sound = names.iter().all(|name| is_inside(name));
                !names.is_empty() && bytes <= MAX_NAMES && sound
            }
            Material::Folder(folder) => folder.len() <= MAX_FOLDER && is_inside(folder),
            Material::Days(days) => (1..=MAX_DAYS).contains(days),
            Material::Agent(_) => true,
        };
        let organizing = Self { from, forms };
        Ok(Some(
            (distinct && sound)
                .then_some(organizing)
                .ok_or(Refusal::Invalid)?,
        ))
    }
}
