use crate::plain::words;
use crate::value::{is_true, items, member};
use crate::writing::{OVERWRITES, whole};
use kestrel_json::{Value, to_string};
use kestrel_proto::MAX_ASKED;

const SHELLS: [&str; 3] = ["/bin/zsh", "/bin/bash", "/bin/sh"];
const MOVED: &str = "\n\nMoved to: ";
const ANYWHERE: &str = "파일을 어디든 쓸 수 있음 (네트워크와 비밀 파일은 막힘)";
const EACH_FILE: usize = 256;
const OUTSIDE: &str = "샌드박스 밖에서 실행함 (네트워크, 저장된 로그인, 비밀 파일을 쓸 수 있음)";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    Add,
    Delete,
    Update,
}

#[derive(Default)]
pub(super) struct Changes {
    pub files: Vec<File>,
    pub names: String,
    patches: String,
}

pub(super) struct File {
    path: String,
    target: Option<String>,
    change: Change,
    lines: String,
}

pub(super) fn script(command: &str) -> String {
    let words = words(command).unwrap_or_default();
    match words.as_slice() {
        [shell, flag, script] if SHELLS.contains(&&**shell) && flag == "-c" => script.clone(),
        _ => command.to_owned(),
    }
}

fn joined<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let parts = parts.into_iter().filter(|part| !part.is_empty());
    parts.collect::<Vec<_>>().join("\n")
}

fn is_only(value: &Value, known: &[&str]) -> bool {
    let members = value.as_object();
    members.is_some_and(|members| {
        let mut extra = members.iter().filter(|(key, _)| !known.contains(key));
        extra.all(|(_, value)| matches!(value, Value::Null))
    })
}

fn place(entry: &Value) -> Option<(&str, &str)> {
    let path = entry.get("path")?;
    let plain = is_only(entry, &["access", "path"]) && is_only(path, &["type", "path"]);
    let (kind, path) = (member(path, "type"), member(path, "path"));
    let (access, known) = (member(entry, "access"), kind == "path" && !path.is_empty());
    let known = known && plain && matches!(access, "read" | "write");
    known.then_some((access, path))
}

fn places(files: &Value) -> Option<Vec<(&str, &str)>> {
    let mut places = Vec::new();
    for access in ["read", "write"] {
        for path in items(files, access) {
            places.push((access, path.as_str()?));
        }
    }
    let mut seen: std::collections::HashSet<_> = places.iter().copied().collect();
    for entry in items(files, "entries") {
        let place = place(entry)?;
        if seen.insert(place) {
            places.push(place);
        }
    }
    is_only(files, &["read", "write", "entries"]).then_some(places)
}

fn powers(asked: &Value) -> Option<String> {
    let mut told = Vec::new();
    let network = asked.get("network").unwrap_or(&Value::Null);
    if is_true(network, "enabled") {
        told.push("네트워크를 씀".to_owned());
    }
    let files = asked.get("fileSystem").unwrap_or(&Value::Null);
    let mut places = match files {
        Value::Null => Vec::new(),
        files => places(files)?,
    };
    places.sort_by(|one, other| other.0.cmp(one.0));
    told.extend(places.into_iter().map(|(access, path)| match access {
        "write" => format!("더 쓸 곳 {path}"),
        _ => format!("더 읽을 곳 {path}"),
    }));
    let network = matches!(network, Value::Null) || is_only(network, &["enabled"]);
    let known = network && is_only(asked, &["network", "fileSystem"]) && !told.is_empty();
    known.then(|| told.join("\n"))
}

pub(super) fn command(params: &Value, notice: &str, folder: &str) -> String {
    let powers = match params.get("additionalPermissions") {
        None | Some(Value::Null) => ANYWHERE.to_owned(),
        Some(asked) => powers(asked)
            .unwrap_or_else(|| format!("권한 {}", to_string(asked).unwrap_or_default())),
    };
    let place = Some(member(params, "cwd")).filter(|place| *place != folder);
    let place = place.map(|place| format!("실행 위치 {place}"));
    let place = place.unwrap_or_default();
    joined([notice, &powers, &place, member(params, "reason")])
}

pub(super) fn errand(why: &str, notice: &str) -> String {
    joined([notice, OUTSIDE, why])
}

fn file(change: &Value) -> Option<File> {
    let kind = change.get("kind")?;
    let target = kind.get("move_path").and_then(Value::as_str);
    let lines = member(change, "diff");
    let lines = target.map_or(lines, |target| {
        let lines = lines.strip_suffix(target);
        let lines = lines.and_then(|lines| lines.strip_suffix(MOVED));
        lines.unwrap_or(member(change, "diff"))
    });
    let file = File {
        path: member(change, "path").to_owned(),
        target: target.map(str::to_owned),
        change: match member(kind, "type") {
            "add" => Change::Add,
            "delete" => Change::Delete,
            "update" => Change::Update,
            _ => return None,
        },
        lines: lines.to_owned(),
    };
    let known = |path: &str| path.starts_with('/') && !path.contains(char::is_control);
    let known = file.paths().all(known);
    known.then_some(file)
}

fn enough(text: &str) -> String {
    let end = text.floor_char_boundary(MAX_ASKED + 4);
    text.get(..end).unwrap_or(text).to_owned()
}

impl Changes {
    pub(super) fn of(item: &Value) -> Self {
        let files = items(item, "changes").iter().map(file);
        let files: Vec<_> = files.collect::<Option<_>>().unwrap_or_default();
        Self {
            names: enough(&names(&files)),
            patches: enough(&patches(&files)),
            files,
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let files = self.files.iter().map(File::bytes).sum::<usize>();
        files + self.names.len() + self.patches.len()
    }

    pub(super) fn detail(&self, why: &str) -> String {
        joined([why, &self.patches])
    }
}

impl File {
    fn bytes(&self) -> usize {
        let target = self.target.as_ref().map_or(0, String::len);
        EACH_FILE + self.path.len() + target + self.lines.len()
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        let target = self.target.as_deref();
        [&*self.path].into_iter().chain(target)
    }

    pub(super) fn name(&self) -> &str {
        self.target.as_deref().unwrap_or(&self.path)
    }

    pub(super) fn patch(&self) -> String {
        match self.change {
            Change::Add => whole('+', &self.lines),
            Change::Delete => whole('-', &self.lines),
            Change::Update => format!("{}\n", self.lines.trim_end_matches('\n')),
        }
    }

    pub(super) fn counts(&self) -> (u64, u64) {
        let patch = self.patch();
        let count = |mark: char| patch.lines().filter(|line| line.starts_with(mark)).count();
        (count('+') as u64, count('-') as u64)
    }

    fn told(&self) -> &'static str {
        match (self.change, &self.target) {
            (Change::Add, _) => "새 파일",
            (Change::Delete, _) => "지울 파일",
            (Change::Update, Some(_)) => "옮길 파일",
            (Change::Update, None) => "고칠 파일",
        }
    }

    fn detail(&self) -> String {
        let over = if self.change == Change::Add {
            OVERWRITES
        } else {
            ""
        };
        let moved = self.target.as_ref();
        let moved = moved.map_or(String::new(), |target| format!("옮길 곳 {target}\n"));
        format!("{over}{moved}{}", self.patch())
    }
}

fn names(files: &[File]) -> String {
    let names = files.iter().flat_map(File::paths);
    names.collect::<Vec<_>>().join("\n")
}

fn patches(files: &[File]) -> String {
    let parts = files.iter().map(|file| match files {
        [_] if file.change != Change::Delete => file.detail(),
        _ => format!("{} {}\n{}", file.told(), file.path, file.detail()),
    });
    let parts: Vec<_> = parts
        .map(|part| part.trim_end_matches('\n').to_owned())
        .collect();
    parts.join("\n\n")
}

#[test]
fn many_entries_keep_order() {
    let entries = (0..50_000)
        .map(|n| format!(r#"{{"access":"read","path":{{"type":"path","path":"/{n}"}}}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let files = format!(r#"{{"read":["/1"],"entries":[{entries}]}}"#);
    let files = kestrel_json::parse(files.as_bytes()).unwrap();
    let start = std::time::Instant::now();
    let paths = places(&files).unwrap();
    let limit = std::time::Duration::from_secs(1);
    assert!(kestrel_base::speed::is_within(
        "50,000 entries",
        start.elapsed(),
        limit
    ));
    assert_eq!(paths.len(), 50_000);
    assert_eq!(paths[0].1, "/1");
    assert_eq!(paths[1].1, "/0");
}
