use kestrel_agent::is_session;
use kestrel_base::time::DateTime;
use kestrel_json::{Value, parse};
use kestrel_proto::{Act, MAX_SESSIONS, Moment, Session};
use kestrel_sys::fs::Dir;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const RECORDS: &str = ".claude/projects";
const RECORD: &str = "jsonl";
const GLANCE: u64 = 256 << 10;
const RECALL: u64 = 2 << 20;
const MAX_RECALLED: usize = 60;
const MAX_WORDS: usize = 16 << 10;

#[derive(Default)]
struct Talk {
    here: bool,
    given: Option<String>,
    made: Option<String>,
    moments: Vec<Moment>,
}

fn records(home: &Path, folder: &str) -> Option<Dir> {
    let plain = |unit: u16| {
        let ch = u8::try_from(unit).map(char::from).ok();
        ch.filter(char::is_ascii_alphanumeric).unwrap_or('-')
    };
    let name: String = folder.encode_utf16().map(plain).collect();
    Dir::open(&home.join(RECORDS).join(name)).ok()
}

fn tail(mut file: File, most: u64) -> Option<String> {
    let start = file.metadata().ok()?.len().saturating_sub(most);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let whole = match start {
        0 => &*text,
        _ => text.split_once('\n')?.1,
    };
    Some(whole.to_owned())
}

fn member<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn words(record: &Value) -> String {
    let content = record.get("message").and_then(|one| one.get("content"));
    let parts = content.and_then(Value::as_array).unwrap_or_default();
    let parts = parts.iter().filter(|part| member(part, "type") == "text");
    let parts: Vec<_> = parts.map(|part| member(part, "text")).collect();
    let whole = content.and_then(Value::as_str);
    let text = whole.map_or_else(|| parts.join("\n\n"), str::to_owned);
    let text = text.trim();
    let end = text.floor_char_boundary(MAX_WORDS);
    text.get(..end).unwrap_or_default().to_owned()
}

fn time(written: &str) -> Option<u64> {
    let (seconds, nanos) = DateTime::parse_rfc3339(written).ok()?.to_unix();
    let whole = u64::try_from(seconds).ok()?.checked_mul(1_000)?;
    whole.checked_add(u64::from(nanos / 1_000_000))
}

fn read(text: &str, folder: &str) -> Talk {
    let mut talk = Talk::default();
    for record in text.lines().filter_map(|line| parse(line.as_bytes()).ok()) {
        let is_on = |key: &str| record.get(key).and_then(Value::as_bool) == Some(true);
        if ["isSidechain", "isMeta", "isCompactSummary"]
            .into_iter()
            .any(is_on)
        {
            continue;
        }
        talk.here |= Path::new(member(&record, "cwd")).starts_with(folder);
        let name = |key: &str| Some(member(&record, key).to_owned());
        let act = match member(&record, "type") {
            "custom-title" => {
                talk.given = name("customTitle");
                continue;
            }
            "ai-title" => {
                talk.made = name("aiTitle");
                continue;
            }
            "user" => Act::Told(words(&record)),
            "assistant" => Act::Said(words(&record)),
            _ => continue,
        };
        let is_speech = match &act {
            Act::Told(text) => !text.is_empty() && !text.starts_with('<'),
            Act::Said(text) => !text.is_empty(),
            _ => false,
        };
        if let Some(at) = time(member(&record, "timestamp")).filter(|_| is_speech) {
            talk.moments.push(Moment { at, act });
        }
    }
    talk
}

impl Talk {
    fn title(self) -> Option<String> {
        let told = self.moments.into_iter().find_map(|one| match one.act {
            Act::Told(text) => Some(text),
            _ => None,
        });
        let names = [self.given, self.made, told].into_iter().flatten();
        let mut names = names.filter(|name| !name.trim().is_empty());
        names.next().filter(|_| self.here)
    }
}

pub(super) fn find(home: &Path, folder: &str, known: &HashSet<String>) -> Vec<Session> {
    let Some(dir) = records(home, folder) else {
        return Vec::new();
    };
    let files = dir.entries().unwrap_or_default().into_iter();
    let files = files.filter_map(|entry| {
        let path = Path::new(&entry.name);
        let is_record = path.extension().is_some_and(|ending| ending == RECORD);
        let id = path.file_stem()?.to_str()?;
        let is_new = is_record && is_session(id) && !known.contains(id);
        let (seconds, nanos) = dir.metadata(path).ok().filter(|_| is_new)?.modified;
        let whole = u64::try_from(seconds).ok()?.checked_mul(1_000)?;
        let changed = whole.checked_add(u64::from(nanos / 1_000_000))?;
        Some((changed, id.to_owned()))
    });
    let mut files: Vec<_> = files.collect();
    files.sort_by_key(|(changed, _)| std::cmp::Reverse(*changed));
    let sessions = files.into_iter().filter_map(|(changed, id)| {
        let file = dir.open_file(Path::new(&format!("{id}.{RECORD}"))).ok()?;
        let title = read(&tail(file, GLANCE)?, folder).title()?;
        Some(Session { id, title, changed })
    });
    sessions.take(MAX_SESSIONS).collect()
}

pub(super) fn recall(home: &Path, folder: &str, session: &str, since: u64) -> Vec<Moment> {
    let file = format!("{session}.{RECORD}");
    let file = records(home, folder).and_then(|dir| dir.open_file(Path::new(&file)).ok());
    let text = file.and_then(|file| tail(file, RECALL));
    let mut moments = text.map_or_else(Vec::new, |text| read(&text, folder).moments);
    moments.retain(|one| one.at >= since);
    moments.drain(..moments.len().saturating_sub(MAX_RECALLED));
    moments
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "/일감/매";

    fn line(kind: &str, more: &str) -> String {
        format!(
            "{{\"type\":\"{kind}\",\"cwd\":\"{HERE}\",\"timestamp\":\"2027-01-01T00:00:01.5Z\"{more}}}\n"
        )
    }

    fn said(kind: &str, content: &str) -> String {
        line(kind, &format!(",\"message\":{{\"content\":{content}}}"))
    }

    #[test]
    fn sessions_already_taken_do_not_use_up_the_list() {
        let home = std::env::temp_dir().join(format!(
            "kestrel-adopt-{}",
            kestrel_base::id::Id::new().unwrap()
        ));
        let within = home.join(RECORDS).join("-----");
        std::fs::create_dir_all(&within).unwrap();
        let name = |number: usize| format!("s-{number:03}");
        for number in 0..MAX_SESSIONS + 7 {
            let path = within.join(format!("{}.{RECORD}", name(number)));
            std::fs::write(&path, said("user", "\"말\"")).unwrap();
            let changed =
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000 - number as u64);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(changed)
                .unwrap();
        }
        let known: HashSet<_> = (0..MAX_SESSIONS).map(name).collect();
        let found = find(&home, HERE, &known);
        let ids: Vec<_> = found.iter().map(|one| one.id.clone()).collect();
        assert_eq!(
            ids,
            (MAX_SESSIONS..MAX_SESSIONS + 7)
                .map(name)
                .collect::<Vec<_>>()
        );
        assert_eq!(found[0].changed, 950_000);
        let found = find(&home, HERE, &HashSet::new());
        assert_eq!((found.len(), &*found[0].id), (MAX_SESSIONS, "s-000"));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_what_was_said_is_read() {
        let whole = [
            "깨진 줄\n".to_owned(),
            said("user", "\"표를 만들어 줘\""),
            said("user", "\"<command-name>/clear</command-name>\""),
            said("user", "[{\"type\":\"tool_result\",\"content\":\"비밀\"}]"),
            line("user", ",\"isMeta\":true,\"message\":{\"content\":\"숨은 말\"}"),
            line(
                "assistant",
                ",\"isSidechain\":true,\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"곁가지\"}]}",
            ),
            said(
                "assistant",
                "[{\"type\":\"thinking\",\"thinking\":\"음\"},{\"type\":\"text\",\"text\":\"만들었습니다\"}]",
            ),
        ]
        .concat();
        let talk = read(&whole, HERE);
        let acts: Vec<_> = talk.moments.iter().map(|one| one.act.clone()).collect();
        let told = Act::Told("표를 만들어 줘".into());
        assert_eq!(acts, [told, Act::Said("만들었습니다".into())]);
        assert_eq!(talk.moments[0].at, 1_798_761_601_500);
        assert_eq!(talk.title().as_deref(), Some("표를 만들어 줘"));
        let named = whole.clone() + "{\"type\":\"ai-title\",\"aiTitle\":\"표 만들기\"}\n";
        assert_eq!(read(&named, HERE).title().as_deref(), Some("표 만들기"));
        let given = named + "{\"type\":\"custom-title\",\"customTitle\":\"내 표\"}\n";
        assert_eq!(read(&given, HERE).title().as_deref(), Some("내 표"));
        for elsewhere in ["/일감/매2", "/일감/다른 곳"] {
            assert_eq!(read(&whole, elsewhere).title(), None);
        }
        assert_eq!(
            read(&whole, "/일감").title().as_deref(),
            Some("표를 만들어 줘")
        );
    }
}
