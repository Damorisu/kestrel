mod command;
mod git;
mod options;
mod words;

use super::git::Git;
use super::guard::{cleaned, is_missing, plain, real, resolve};
use kestrel_agent::{Look, Verdict};
use kestrel_proto::{Deed, Provider};
use std::cell::Cell;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs::{canonicalize, read_dir};
use std::path::{Path, PathBuf};

const NAMES: [&str; 49] = [
    "*.env",
    ".env.*",
    ".env-*",
    ".env_*",
    ".envrc",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".pgpass",
    ".htpasswd",
    ".git-credentials",
    ".bash_history",
    ".zsh_history",
    ".ssh",
    ".aws",
    ".gnupg",
    ".kube",
    "id_rsa",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "*.pem",
    "*.key",
    "*.p8",
    "*.p12",
    "*.pfx",
    "*.ppk",
    "*.jks",
    "*.kdbx",
    "*.keystore",
    "*.keychain-db",
    "*.tfvars",
    "*.tfstate",
    "*credentials.json",
    "credentials.yml",
    "credentials.yaml",
    "credentials.toml",
    "credentials.csv",
    "secrets.json",
    "secrets.yml",
    "secrets.yaml",
    "secrets.toml",
    "service-account*.json",
    "service_account*.json",
    "client_secret*.json",
    "kubeconfig",
    "auth.json",
    "oauth_creds.json",
    "*oauth-token",
];
const SAMPLES: [&str; 4] = [".example", ".sample", ".template", ".dist"];
const SKIPPED: [&str; 2] = [".git", "node_modules"];
const CACHE: &str = "CACHEDIR.TAG";
const MAX_SEEN: usize = 20_000;
const MAX_FOUND: usize = 200;

#[derive(Debug, PartialEq, Eq)]
enum View {
    Plain,
    Unclear,
    Secret(PathBuf),
}

struct Search<'a> {
    hidden: bool,
    follow: bool,
    depth: usize,
    keep: Vec<String>,
    inner: Option<&'a Search<'a>>,
    seen: &'a Cell<usize>,
}

impl View {
    fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Secret(path), _) | (_, Self::Secret(path)) => Self::Secret(path),
            (Self::Plain, Self::Plain) => Self::Plain,
            _ => Self::Unclear,
        }
    }
}

fn matches(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, end)) => {
            let room = name.len() >= start.len() + end.len();
            room && name.starts_with(start) && name.ends_with(end)
        }
    }
}

fn is_named(name: &OsStr) -> bool {
    let name = plain(name);
    let sample = SAMPLES.iter().any(|end| name.ends_with(end));
    !sample && NAMES.iter().any(|pattern| matches(pattern, &name))
}

pub(crate) fn is_secret(path: &Path) -> bool {
    path.iter().any(is_named)
}

pub(super) fn names() -> impl Iterator<Item = &'static str> {
    NAMES.into_iter()
}

pub(super) fn within(root: &Path) -> Option<Vec<PathBuf>> {
    let mut left = VecDeque::from([root.to_owned()]);
    let (mut seen, mut found) = (0, Vec::new());
    while let Some(folder) = left.pop_front() {
        let Ok(entries) = read_dir(&folder) else {
            continue;
        };
        let entries: Vec<_> = entries.flatten().take(MAX_SEEN + 1).collect();
        seen += entries.len();
        if seen > MAX_SEEN {
            return None;
        }
        let holds_copies = entries.iter().any(|entry| entry.file_name() == CACHE);
        for entry in entries {
            let (name, path) = (entry.file_name(), entry.path());
            if is_named(&name) {
                found.push(canonicalize(&path).unwrap_or(path));
                continue;
            }
            let deeper = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let deeper = deeper && !SKIPPED.iter().any(|skipped| name == *skipped);
            if deeper && (folder == root || !holds_copies) {
                left.push_back(path);
            }
        }
    }
    (found.len() <= MAX_FOUND).then_some(found)
}

fn secret(path: &Path) -> Option<PathBuf> {
    let clean = cleaned(path);
    let places = [resolve(&clean), resolve(path)];
    let mut places = [Some(clean)].into_iter().chain(places).flatten();
    places.find(|place| is_secret(place))
}

impl Search<'_> {
    fn keeps(&self, name: &OsStr) -> bool {
        let name = plain(name);
        self.keep.is_empty() || self.keep.iter().any(|pattern| matches(pattern, &name))
    }

    fn within(&self, root: &Path) -> View {
        if let Some(found) = secret(root) {
            return View::Secret(found);
        }
        let mut left = VecDeque::from([(root.to_owned(), self.depth)]);
        while let Some((folder, depth)) = left.pop_front() {
            let entries = match read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if is_missing(&error) => continue,
                Err(_) => return View::Unclear,
            };
            for entry in entries {
                self.seen.set(self.seen.get() + 1);
                let entry = entry.ok().filter(|_| self.seen.get() <= MAX_SEEN);
                let kind = entry.as_ref().and_then(|entry| entry.file_type().ok());
                let Some((entry, kind)) = entry.zip(kind) else {
                    return View::Unclear;
                };
                let (name, path) = (entry.file_name(), entry.path());
                if !self.hidden && name.as_encoded_bytes().starts_with(b".") {
                    continue;
                }
                let link = self.follow && kind.is_symlink();
                let folder = kind.is_dir() || link && path.is_dir();
                let kept = self.keeps(&name);
                let found = is_named(&name) || link && secret(&path).is_some();
                if found && (kept || folder && depth > 1) {
                    return View::Secret(path);
                }
                let inner = self.inner.filter(|_| folder && kept);
                let inner = inner.map_or(View::Plain, |inner| inner.within(&path));
                if inner != View::Plain {
                    return inner;
                }
                if folder && depth > 1 && !SKIPPED.iter().any(|skipped| name == *skipped) {
                    left.push_back((path, depth - 1));
                }
            }
        }
        View::Plain
    }
}

fn view(look: &Look, git: &Git) -> View {
    let place = Path::new(look.place);
    match look.deed {
        Deed::Write | Deed::Fetch | Deed::Other => View::Plain,
        _ if !place.is_absolute() => View::Unclear,
        Deed::Run => command::view(look.what, place, git),
        Deed::Read if look.what.is_empty() => View::Unclear,
        Deed::Read | Deed::Search => {
            secret(&place.join(look.what)).map_or(View::Plain, View::Secret)
        }
    }
}

fn is_within(folder: &Path, what: &str) -> bool {
    let path = folder.join(what);
    let sure = Path::new(what).is_absolute() || path.exists();
    let both = canonicalize(folder).ok().zip(real(&path));
    sure && both.is_some_and(|(folder, real)| real.starts_with(folder))
}

fn mentioned(text: &str, place: &Path) -> Option<PathBuf> {
    let apart = |c: char| c.is_whitespace() || "\"'`;|&()<>{}$=,:\\".contains(c);
    let sure = |word: &str| word.starts_with('.') || word.contains('/');
    let mut words = text.split(apart).filter(|word| !word.is_empty());
    let found = words.find(|word| {
        is_secret(Path::new(word)) && (sure(word) || place.join(word).symlink_metadata().is_ok())
    });
    found.map(PathBuf::from)
}

fn noticed(path: &Path, place: &Path) -> String {
    let short = path.strip_prefix(place).unwrap_or(path).display();
    let visible = |c: char| if c.is_control() { '\u{fffd}' } else { c };
    let short: String = short.to_string().chars().map(visible).collect();
    format!("비밀 파일일 수 있음: {short}")
}

fn except() -> String {
    let either = |c: char| match c.is_ascii_alphabetic() {
        true => format!("[{c}{}]", c.to_ascii_uppercase()),
        false => c.to_string(),
    };
    let names = NAMES.map(|name| name.chars().map(either).collect::<String>());
    format!("!**/{{{}}}", names.join(","))
}

pub(super) fn judge(provider: Provider, folder: &str, look: &Look, git: &Git) -> Verdict {
    let place = Path::new(look.place);
    let away = || provider == Provider::Agy && !is_within(Path::new(folder), look.what);
    let found = match (view(look, git), look.deed) {
        (View::Plain, Deed::Search) => return Verdict::Except(except()),
        (View::Plain, Deed::Read) if away() => None,
        (View::Plain, _) => return Verdict::Pass,
        (View::Secret(path), _) => Some(path),
        (View::Unclear, _) => mentioned(look.what, place),
    };
    Verdict::Ask(found.map_or(String::new(), |path| noticed(&path, place)))
}
