use crate::project::{is_hidden, is_plain};
use crate::{Read, Refusal, object, read_text, text};
use kestrel_json::{Object, Value};

pub const MAX_EXCERPTS: usize = 16;
pub const MAX_EXCERPT: usize = 64 << 10;
pub const MAX_ATTACHED: usize = 128 << 10;
const MAX_NAME: usize = 1_024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt {
    pub name: String,
    pub text: String,
}

pub(crate) fn is_writing(text: &str) -> bool {
    let mut parts = text.split(['\n', '\t']).filter(|part| !part.is_empty());
    parts.all(is_plain)
}

fn is_sound(attached: &[Excerpt]) -> bool {
    let fits = |excerpt: &Excerpt| {
        let named = is_plain(&excerpt.name) && excerpt.name.len() <= MAX_NAME;
        let filled = !excerpt.text.trim().is_empty() && excerpt.text.len() <= MAX_EXCERPT;
        named && filled && is_writing(&excerpt.text)
    };
    let whole: usize = attached.iter().map(|excerpt| excerpt.text.len()).sum();
    attached.len() <= MAX_EXCERPTS && whole <= MAX_ATTACHED && attached.iter().all(fits)
}

pub(crate) fn put_attached(members: &mut Object, attached: &[Excerpt]) {
    if attached.is_empty() {
        return;
    }
    let one =
        |excerpt: &Excerpt| object([("name", text(&excerpt.name)), ("text", text(&excerpt.text))]);
    let all = attached.iter().map(one).collect();
    members.insert("attached".into(), Value::Array(all));
}

pub(crate) fn read_attached(value: &Value) -> Read<Vec<Excerpt>> {
    let Some(all) = value.get("attached") else {
        return Ok(Vec::new());
    };
    let all = all.as_array().filter(|all| !all.is_empty());
    let one = |value: &Value| {
        Ok(Excerpt {
            name: read_text(value, "name")?.to_owned(),
            text: read_text(value, "text")?.to_owned(),
        })
    };
    let all = all.ok_or(Refusal::Invalid)?.iter().map(one);
    let all: Vec<Excerpt> = all.collect::<Read<_>>()?;
    is_sound(&all).then_some(all).ok_or(Refusal::Invalid)
}

impl Excerpt {
    pub fn new(name: &str, text: &str) -> Self {
        let name = name.replace(is_hidden, " ");
        let kept = |c: &char| matches!(c, '\n' | '\t') || !is_hidden(*c);
        Self {
            name,
            text: text.trim().chars().filter(kept).collect(),
        }
    }
}
