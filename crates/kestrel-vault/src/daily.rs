use crate::{Entry, Error, Kind, MAX_NOTE_BYTES, Result, fold, split};
use kestrel_base::time::Date;

const DAY_FOLDER: &str = "데일리";
const DAY_TEMPLATES: [&str; 2] = ["데일리", "daily"];
const TEMPLATE_FOLDERS: [&str; 2] = ["템플릿", "templates"];

pub fn day_folder(entries: &[Entry], today: Date) -> &str {
    let day = |entry: &&Entry| Date::parse(&entry.title).ok().filter(|day| *day < today);
    let notes = entries.iter().filter(|entry| entry.kind == Kind::Note);
    let last = notes.filter(|entry| day(entry).is_some()).max_by_key(day);
    last.map_or(DAY_FOLDER, |entry| split(&entry.path).0)
}

pub fn templates(entries: &[Entry]) -> impl Iterator<Item = &Entry> {
    entries.iter().filter(|entry| {
        let top = entry.path.split_once('/').map(|(top, _)| fold(top));
        let inside = top.is_some_and(|top| TEMPLATE_FOLDERS.contains(&top.as_str()));
        inside && entry.kind == Kind::Note
    })
}

pub fn day_template(entries: &[Entry]) -> Option<&Entry> {
    templates(entries).find(|entry| DAY_TEMPLATES.contains(&fold(&entry.title).as_str()))
}

pub fn fill(template: &str, title: &str, today: Date) -> Result<String> {
    let today = today.to_string();
    let marks = [
        ("{{date}}", today.as_str()),
        ("{{title}}", title),
        ("{", "{"),
    ];
    let (mut filled, mut rest) = (String::new(), template);
    while !rest.is_empty() && filled.len() <= MAX_NOTE_BYTES {
        let (before, marked) = rest.split_at(rest.find('{').unwrap_or(rest.len()));
        filled.push_str(before);
        rest = marked;
        if let Some((mark, text)) = marks.iter().find(|(mark, _)| marked.starts_with(mark)) {
            filled.push_str(text);
            rest = marked.get(mark.len()..).unwrap_or_default();
        }
    }
    if filled.len() > MAX_NOTE_BYTES {
        return Err(Error::Limit("note bytes"));
    }
    Ok(filled)
}
