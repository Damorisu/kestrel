use crate::material::is_form;
use crate::{Read, Refusal, is_path, number, object, read_id, read_number, read_text, text};
use kestrel_base::id::Id;
use kestrel_json::{Object, Value};

const MAX_ALL: usize = 5_000;
const MAX_SOURCES: usize = 200;
const DIGEST: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organized {
    pub id: Id,
    pub vault: String,
    pub path: String,
    pub form: String,
    pub agent: Id,
    pub sources: Vec<String>,
    pub created: u64,
    pub kept: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shelf {
    pub folder: String,
    pub all: Vec<Organized>,
}

pub(crate) fn read_folder(value: &Value) -> Read<String> {
    let folder = read_text(value, "folder")?;
    let plain = |part: &str| !part.is_empty() && !part.starts_with('.');
    let sound = folder.split('/').all(plain) && is_path(&format!("/{folder}"));
    sound.then(|| folder.to_owned()).ok_or(Refusal::Invalid)
}

pub(crate) fn read_note_path(value: &Value) -> Read<String> {
    let path = read_text(value, "path")?;
    let inside = |part: &str| !matches!(part, "" | "." | "..");
    let sound = path.split('/').all(inside) && is_path(&format!("/{path}"));
    sound.then(|| path.to_owned()).ok_or(Refusal::Invalid)
}

pub(crate) fn read_digest(value: &Value, key: &str) -> Read<String> {
    let digest = read_text(value, key)?;
    let hex = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    let sound = digest.len() == DIGEST && digest.bytes().all(hex);
    sound.then(|| digest.to_owned()).ok_or(Refusal::Invalid)
}

impl Organized {
    fn encode(&self) -> Value {
        let mut members = Object::new();
        for (key, value) in [
            ("id", text(self.id.to_string())),
            ("vault", text(&self.vault)),
            ("path", text(&self.path)),
            ("form", text(&self.form)),
            ("agent", text(self.agent.to_string())),
            ("created", number(self.created)),
        ] {
            members.insert(key.into(), value);
        }
        if !self.sources.is_empty() {
            let sources = self.sources.iter().map(text).collect();
            members.insert("sources".into(), Value::Array(sources));
        }
        if let Some(kept) = &self.kept {
            members.insert("kept".into(), text(kept));
        }
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let sources = value.get("sources").map(|sources| {
            let sources = sources.as_array().filter(|all| all.len() <= MAX_SOURCES);
            let sources = sources.ok_or(Refusal::Invalid)?.iter();
            let source = |source: &Value| {
                let source = source.as_str().filter(|one| is_path(&format!("/{one}")));
                source.map(str::to_owned).ok_or(Refusal::Invalid)
            };
            sources.map(source).collect::<Read<Vec<_>>>()
        });
        let vault = read_text(value, "vault")?;
        let form = read_text(value, "form")?;
        if !is_path(vault) || !is_form(form) {
            return Err(Refusal::Invalid);
        }
        Ok(Self {
            id: read_id(value, "id")?,
            vault: vault.to_owned(),
            path: read_note_path(value)?,
            form: form.to_owned(),
            agent: read_id(value, "agent")?,
            sources: sources.transpose()?.unwrap_or_default(),
            created: read_number(value, "created")?,
            kept: value
                .get("kept")
                .map(|_| read_digest(value, "kept"))
                .transpose()?,
        })
    }
}

pub fn encode_organized(all: &[Organized]) -> Value {
    Value::Array(all.iter().map(Organized::encode).collect())
}

pub fn decode_organized(value: &Value) -> Option<Vec<Organized>> {
    let all = value.as_array().filter(|all| all.len() <= MAX_ALL)?;
    let all = all.iter().map(Organized::decode);
    all.collect::<Read<_>>().ok()
}

pub(crate) fn encode_reply(shelf: &Shelf) -> Value {
    let folder = ("folder", text(&shelf.folder));
    object([folder, ("organized", encode_organized(&shelf.all))])
}

pub(crate) fn decode_reply(value: &Value) -> Read<Shelf> {
    let all = value.get("organized").and_then(decode_organized);
    Ok(Shelf {
        folder: read_folder(value)?,
        all: all.ok_or(Refusal::Invalid)?,
    })
}
