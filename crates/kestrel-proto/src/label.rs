use crate::project::{clean_name, is_plain};
use crate::{Read, Refusal, text};
use kestrel_json::{Object, Value};
use std::collections::HashSet;

const MAX_LABELS: usize = 5;
const MAX_LABEL: usize = 20;
const MARK: char = '#';

fn is_label(label: &str) -> bool {
    let apart = |c: char| c == MARK || c.is_whitespace();
    is_plain(label) && !label.contains(apart) && label.chars().count() <= MAX_LABEL
}

fn are_labels(labels: &[String]) -> bool {
    let distinct: HashSet<_> = labels.iter().collect();
    let distinct = distinct.len() == labels.len();
    labels.len() <= MAX_LABELS && distinct && labels.iter().all(|label| is_label(label))
}

pub fn split_title(written: &str) -> Option<(String, Vec<String>)> {
    let mut title = written.trim();
    let mut labels = Vec::new();
    while let Some((before, last)) = title.rsplit_once(char::is_whitespace) {
        let label = last.strip_prefix(MARK).filter(|label| !label.is_empty());
        let Some(label) = label.filter(|_| labels.len() <= MAX_LABELS) else {
            break;
        };
        if !labels.iter().any(|one| one == label) {
            labels.insert(0, label.to_owned());
        }
        title = before.trim_end();
    }
    let title = clean_name(title)?.to_owned();
    are_labels(&labels).then_some((title, labels))
}

pub fn join_title(title: &str, labels: &[String]) -> String {
    let labels = labels.iter().map(|label| format!(" {MARK}{label}"));
    [title.to_owned()].into_iter().chain(labels).collect()
}

pub(crate) fn put_labels(members: &mut Object, labels: &[String]) {
    if !labels.is_empty() {
        let labels = labels.iter().map(text).collect();
        members.insert("labels".into(), Value::Array(labels));
    }
}

pub(crate) fn read_title(value: &Value) -> Read<String> {
    let title = value.get("title").and_then(Value::as_str);
    let title = title.filter(|title| clean_name(title) == Some(*title));
    title.map(str::to_owned).ok_or(Refusal::Invalid)
}

pub(crate) fn read_labels(value: &Value) -> Read<Vec<String>> {
    let Some(labels) = value.get("labels") else {
        return Ok(Vec::new());
    };
    let labels = labels.as_array().ok_or(Refusal::Invalid)?.iter();
    let labels = labels.map(|label| label.as_str().map(str::to_owned));
    let labels: Option<Vec<_>> = labels.collect();
    let labels = labels.filter(|labels| are_labels(labels));
    labels.ok_or(Refusal::Invalid)
}
