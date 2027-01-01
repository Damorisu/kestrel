use super::git::WORKTREES;
use crate::state::ROOT;
use kestrel_json::{Limits, Value, parse_with};
use kestrel_proto::{Ask, Deed, MAX_ASKED, Manner, Provider, Refusal, Setup};
use std::ffi::OsStr;
use std::fs::{File, canonicalize, metadata, read_dir, read_link};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

const FOLDERS: [&str; 4] = [".agents", ".agent", "_agents", "_agent"];
const INERT: [&str; 4] = ["rules", "skills", "rules.json", "skills.json"];
const OWN: &str = ".gemini";
const VARIABLES: &str = ".gemini/config.json";
const SETTINGS: &str = ".gemini/antigravity-cli/settings.json";
const ASKING: [&str; 2] = ["request-review", "strict"];
const MAX_SETTINGS: u64 = 1 << 20;
const MAX_LINKS: usize = 16;

fn is_inert(name: &OsStr) -> bool {
    let name = name.to_str().map(str::to_lowercase);
    name.is_some_and(|name| {
        name.starts_with('.') || name.ends_with(".md") || INERT.contains(&&*name)
    })
}

pub(super) fn is_missing(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn holds_more(folder: &Path) -> bool {
    let mut entries = match read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => return !is_missing(&error),
    };
    entries.any(|entry| entry.map_or(true, |entry| !is_inert(&entry.file_name())))
}

fn is_armed(folder: &Path) -> bool {
    let Ok(folder) = canonicalize(folder) else {
        return true;
    };
    for place in folder.ancestors() {
        let variables = metadata(place.join(VARIABLES));
        let variables = variables.map_or_else(|error| !is_missing(&error), |_| true);
        if variables || FOLDERS.iter().any(|name| holds_more(&place.join(name))) {
            return true;
        }
        if place.join(".git").symlink_metadata().is_ok() {
            break;
        }
    }
    false
}

fn is_asking(home: &Path) -> bool {
    let file = match File::open(home.join(SETTINGS)) {
        Ok(file) => file,
        Err(error) => return is_missing(&error),
    };
    let mut bytes = Vec::new();
    if file.take(MAX_SETTINGS).read_to_end(&mut bytes).is_err() {
        return false;
    }
    let settings = parse_with(&bytes, &Limits::default());
    settings.is_ok_and(|settings| match settings.get("toolPermission") {
        None => true,
        Some(Value::String(chosen)) => ASKING.contains(&&**chosen),
        Some(_) => false,
    })
}

pub(super) fn is_guarded(provider: Provider, home: &Path) -> bool {
    provider != Provider::Agy || is_asking(home)
}

pub(super) fn guard(provider: Provider, home: &Path, folder: &Path) -> Result<(), Refusal> {
    if provider == Provider::Agy && is_armed(folder) {
        return Err(Refusal::Armed);
    }
    let guarded = is_guarded(provider, home);
    guarded.then_some(()).ok_or(Refusal::Unguarded)
}

pub(super) fn plain(name: &OsStr) -> String {
    let name = name.to_string_lossy();
    let folded = name.chars().map(|c| match c {
        '\u{17f}' => 's',
        '\u{212a}' => 'k',
        c => c.to_ascii_lowercase(),
    });
    folded.filter(char::is_ascii).collect()
}

fn is_arming(path: &Path) -> bool {
    let names: Vec<_> = path.components().map(Component::as_os_str).collect();
    names.windows(2).any(|two| {
        let folder = two.first().map(|name| plain(name)).unwrap_or_default();
        let inert = two.last().is_some_and(|name| is_inert(name));
        folder == OWN || (FOLDERS.contains(&&*folder) && !inert)
    })
}

pub(super) fn cleaned(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for part in path.components() {
        if part == Component::ParentDir {
            clean.pop();
        } else {
            clean.push(part);
        }
    }
    clean
}

pub(super) fn resolve(path: &Path) -> Option<PathBuf> {
    let mut path = path.to_owned();
    for _ in 0..MAX_LINKS {
        let mut left = Vec::new();
        let mut place = path.as_path();
        let next = loop {
            if let Ok(real) = canonicalize(place) {
                return Some(left.iter().rev().fold(real, |real, name| real.join(name)));
            }
            if let Ok(target) = read_link(place) {
                break place.parent()?.join(target);
            }
            left.push(place.file_name()?);
            place = place.parent()?;
        };
        path = left.iter().rev().fold(next, |next, name| next.join(name));
    }
    None
}

pub(super) fn real(path: &Path) -> Option<PathBuf> {
    let real = resolve(path)?;
    (resolve(&cleaned(path))? == real).then_some(real)
}

fn is_ours(path: &Path, home: &Path) -> bool {
    let own = canonicalize(home.join(ROOT)).ok();
    own.is_some_and(|own| path.starts_with(&own) && !path.starts_with(own.join(WORKTREES)))
}

fn paths(provider: Provider, what: &str) -> Vec<&str> {
    match provider {
        Provider::Codex => what.lines().collect(),
        _ => vec![what],
    }
}

pub(super) fn barred(setup: &Setup, ask: &Ask, folder: &str, home: &Path) -> Option<&'static str> {
    if setup.organizing.is_some() {
        return Some("정리 에이전트는 저장만 할 수 있어 묻지 않고 거부했습니다");
    }
    let changes = matches!(ask.deed, Deed::Run | Deed::Write | Deed::Other);
    if changes && setup.manner == Manner::Reads {
        return Some("읽기만 하는 방식이라 묻지 않고 거부했습니다");
    }
    if ask.deed != Deed::Write {
        return None;
    }
    let mut paths = paths(setup.provider, &ask.what).into_iter();
    paths.find_map(|path| {
        let path = Path::new(folder).join(path);
        let real = real(&path);
        let arming = || is_arming(&cleaned(&path)) || real.as_deref().is_none_or(is_arming);
        if setup.provider == Provider::Agy && arming() {
            return Some("agy가 묻지 않고 실행하는 파일을 쓰려고 해 거부했습니다");
        }
        let ours = real.is_some_and(|real| is_ours(&real, home));
        ours.then_some("Kestrel이 쓰는 폴더(~/.kestrel)를 고치려고 해 거부했습니다")
    })
}

fn elsewhere(path: &str, folder: &str) -> Option<String> {
    let path = Path::new(folder).join(path);
    let within = path.strip_prefix(folder).ok();
    let within = within.and_then(|within| Some(canonicalize(folder).ok()?.join(within)));
    match real(&path) {
        Some(real) if real == path || Some(&real) == within.as_ref() => None,
        Some(real) => Some(real.display().to_string()),
        None => Some("확인하지 못함".to_owned()),
    }
}

pub(super) fn located(provider: Provider, ask: Ask, folder: &str) -> Ask {
    if !matches!(ask.deed, Deed::Read | Deed::Write) {
        return ask;
    }
    let paths = paths(provider, &ask.what).into_iter();
    let real = paths.filter_map(|path| elsewhere(path, folder));
    let real = real.filter(|real| !ask.detail.contains(real));
    let real: String = real.map(|real| format!("실제 위치 {real}\n")).collect();
    if real.is_empty() {
        return ask;
    }
    let mut detail = format!("{real}{}", ask.detail);
    let end = kestrel_agent::prefix(&detail, MAX_ASKED - ask.what.len()).len();
    let cut = ask.cut || end < detail.len();
    detail.truncate(end);
    detail.truncate(detail.trim_end_matches('\n').len());
    Ask { detail, cut, ..ask }
}
