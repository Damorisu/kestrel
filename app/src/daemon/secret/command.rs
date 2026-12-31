use super::options::{GREP, Given, JQ, RG};
use super::words::{Word, parts};
use super::{MAX_SEEN, Search, View, git, secret};
use crate::daemon::git::Git;
use crate::daemon::guard::{cleaned, is_missing, plain};
use std::cell::Cell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

const NAMING: [&str; 23] = [
    "[", "basename", "df", "dirname", "du", "echo", "false", "hostname", "id", "ls", "printf",
    "pwd", "readlink", "realpath", "seq", "sleep", "stat", "test", "true", "type", "uname",
    "which", "whoami",
];
const READING: [&str; 28] = [
    "cat", "cksum", "cmp", "column", "comm", "cut", "date", "diff", "file", "fold", "head",
    "hexdump", "join", "md5", "nl", "od", "paste", "rev", "sed", "shasum", "sort", "strings",
    "tac", "tail", "tr", "tree", "uniq", "wc",
];
const ENTERING: [&str; 2] = ["diff", "file"];
const DEEP: [&str; 4] = ["r", "R", "--recursive", "--dereference-recursive"];
const FOLLOWING: [&str; 5] = ["L", "R", "S", "--follow", "--dereference-recursive"];
const UNHIDING: [&str; 8] = [
    "u",
    ".",
    "g",
    "--glob",
    "--hidden",
    "--iglob",
    "--no-ignore",
    "--unrestricted",
];
const NARROWING: [&str; 4] = ["--include", "g", "--glob", "--iglob"];
const PATTERNS: [&str; 4] = ["e", "f", "--regexp", "--file"];
const LISTS: [&str; 2] = ["f", "--file"];
const MAX_WORDS: usize = 200;
const MAX_LETTERS: usize = 32;
const MAX_PLACES: usize = 8;

struct Eyes<'a> {
    git: &'a Git,
    seen: Cell<usize>,
}

fn named(text: &str, place: &Path, inner: Option<&Search>) -> View {
    let path = place.join(text);
    if path.symlink_metadata().is_err() {
        return View::Plain;
    }
    match (secret(&path), inner) {
        (Some(secret), _) => View::Secret(secret),
        (None, Some(inner)) if path.is_dir() => inner.within(&path),
        _ => View::Plain,
    }
}

fn becomes_option(word: &Word, place: &Path, seen: &Cell<usize>) -> bool {
    let Some(end) = word.open_end() else {
        return false;
    };
    let entries = match place.read_dir() {
        Ok(entries) => entries,
        Err(error) => return !is_missing(&error),
    };
    let room = MAX_SEEN.saturating_sub(seen.get());
    let mut entries = entries.take(room).inspect(|_| seen.set(seen.get() + 1));
    let found = entries.any(|entry| {
        let name = entry.map(|entry| plain(&entry.file_name()));
        name.map_or(true, |name| name.starts_with('-') && name.ends_with(&end))
    });
    found || seen.get() >= MAX_SEEN
}

fn spread(word: &Word, place: &Path, inner: Option<&Search>, seen: &Cell<usize>) -> View {
    let Some(spread) = word.spread() else {
        return View::Plain;
    };
    let search = Search {
        hidden: true,
        follow: true,
        depth: spread.depth,
        keep: vec![spread.names],
        inner,
        seen,
    };
    let found = search.within(&place.join(spread.folder));
    let left = if spread.climbs {
        View::Unclear
    } else {
        View::Plain
    };
    found.or(left)
}

fn narrowed(glob: &str) -> String {
    let odd = glob.contains(['?', '[', '{', '\\', '/', ',']);
    let simple = !odd && glob.matches('*').count() < 2;
    let known = simple.then(|| plain(OsStr::new(glob)));
    known.unwrap_or_else(|| "*".to_owned())
}

fn searching(given: &Given, rg: bool, place: &Path, seen: &Cell<usize>) -> View {
    if given.has(&["--files"]) {
        return View::Plain;
    }
    let walks = |glob: &str| glob.contains('/');
    let deep = rg || given.has(&DEEP) || given.values(&NARROWING).any(walks);
    let globs = given.values(&NARROWING);
    let globs = globs.filter(|glob| !glob.starts_with(['!', '^']));
    let search = Search {
        hidden: !rg || given.has(&UNHIDING),
        follow: given.has(&FOLLOWING),
        depth: usize::MAX,
        keep: globs.map(narrowed).collect(),
        inner: None,
        seen,
    };
    let pattern = usize::from(!given.has(&PATTERNS));
    let mut found = View::Plain;
    for (at, word) in given.rest.iter().enumerate() {
        if at >= pattern {
            found = found.or(named(&word.text, place, Some(&search)));
        }
        found = found.or(spread(word, place, Some(&search), seen));
    }
    for file in given.files() {
        found = found.or(named(file, place, None));
    }
    let absent = |word: &&Word| place.join(&word.text).symlink_metadata().is_err();
    let lone = given.has(&LISTS) && given.rest.len() == 1 && given.rest.iter().all(absent);
    if deep && (lone || given.rest.len() <= pattern) {
        found = found.or(search.within(place));
    }
    found
}

fn querying(given: &Given, place: &Path, seen: &Cell<usize>) -> View {
    let apart = |c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '.'));
    let outside = |word: &str| {
        let first = word.split('.').next();
        matches!(first, Some("env" | "$ENV" | "import" | "include"))
    };
    let mut found = View::Plain;
    for (at, word) in given.rest.iter().enumerate() {
        if at == 0 && word.text.split(apart).any(outside) {
            return View::Unclear;
        } else if at > 0 {
            found = found.or(named(&word.text, place, None));
        }
        found = found.or(spread(word, place, None, seen));
    }
    found
}

fn reading(program: &str, words: &[Word], place: &Path, seen: &Cell<usize>) -> View {
    let whole = Search {
        hidden: true,
        follow: true,
        depth: usize::MAX,
        keep: Vec::new(),
        inner: None,
        seen,
    };
    let inner = ENTERING.contains(&program).then_some(&whole);
    let mut found = View::Plain;
    for word in words {
        for text in word.paths() {
            found = found.or(named(text, place, inner));
        }
        found = found.or(spread(word, place, inner, seen));
        if word.text.starts_with('@') {
            found = found.or(View::Unclear);
        }
    }
    found
}

fn prints(words: &[Word]) -> bool {
    let mut options = words.iter().filter(|word| word.is_option());
    let script = words.iter().find(|word| !word.is_option());
    let plain = |c: char| c.is_ascii_digit() || matches!(c, ',' | '$' | 'p' | ';' | ' ');
    let plain = script.is_some_and(|script| script.text.chars().all(plain));
    plain && options.all(|option| matches!(&*option.text, "-n" | "-E"))
}

fn part(words: &[Word], places: &mut Vec<PathBuf>, eyes: &Eyes) -> View {
    let Some((program, words)) = words.split_first() else {
        return View::Plain;
    };
    let seen = &eyes.seen;
    let every = |look: &dyn Fn(&Path) -> View| {
        let looks = places.iter().map(|place| look(place));
        looks.fold(View::Plain, View::or)
    };
    let starts = |starts: &[&str]| {
        let mut words = words.iter();
        words.any(|word| starts.iter().any(|start| word.text.starts_with(start)))
    };
    if words.iter().any(|word| word.cluster().len() > MAX_LETTERS) {
        return View::Unclear;
    }
    let odd = |place: &Path| words.iter().any(|word| becomes_option(word, place, seen));
    if places.iter().any(|place| odd(place)) {
        return View::Unclear;
    }
    let listed = words.iter().any(|word| word.is_long("--files0-from"));
    match (&*program.text, words) {
        ("cd", [to]) if to.is_plain() && to.text != "-" && places.len() < MAX_PLACES => {
            let more = places.iter().map(|place| cleaned(&place.join(&to.text)));
            let more: Vec<_> = more.collect();
            places.extend(more);
            View::Plain
        }
        ("git", _) => every(&|place| git::view(words, place, eyes.git)),
        ("find", _) if !starts(&["-exec", "-ok", "-delete", "-f"]) => View::Plain,
        ("sed", _) if !prints(words) => View::Unclear,
        (name @ ("grep" | "egrep" | "fgrep" | "rg"), _) => {
            let rg = name == "rg";
            let given = if rg { &RG } else { &GREP }.given(words);
            given.map_or(View::Unclear, |given| {
                every(&|place| searching(&given, rg, place, seen))
            })
        }
        ("jq", _) => JQ.given(words).map_or(View::Unclear, |given| {
            every(&|place| querying(&given, place, seen))
        }),
        (name, _) if NAMING.contains(&name) && !listed => View::Plain,
        (name, _) if READING.contains(&name) && !listed => {
            every(&|place| reading(name, words, place, seen))
        }
        _ => View::Unclear,
    }
}

pub(super) fn view(command: &str, place: &Path, git: &Git) -> View {
    let few = |parts: &Vec<Vec<Word>>| {
        let count = parts.iter().map(Vec::len).sum();
        (1..=MAX_WORDS).contains(&count)
    };
    let Some(parts) = parts(command).filter(few) else {
        return View::Unclear;
    };
    let seen = Cell::new(0);
    let (mut places, eyes) = (vec![place.to_owned()], Eyes { git, seen });
    let views = parts.iter().map(|words| part(words, &mut places, &eyes));
    views.fold(View::Plain, View::or)
}
