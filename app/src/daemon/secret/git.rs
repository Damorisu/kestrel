use super::words::Word;
use super::{View, is_secret, secret};
use crate::daemon::git::Git;
use crate::daemon::guard::cleaned;
use std::path::Path;

const KNOWN: [&str; 19] = [
    "blame",
    "branch",
    "cat-file",
    "describe",
    "diff",
    "for-each-ref",
    "log",
    "ls-files",
    "ls-tree",
    "merge-base",
    "reflog",
    "remote",
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "status",
    "tag",
    "worktree",
];
const SHOWING: [&str; 4] = ["blame", "cat-file", "diff", "show"];

pub(super) fn view(words: &[Word], place: &Path, git: &Git) -> View {
    let words = match words {
        [first, rest @ ..] if first.text == "--no-pager" => rest,
        words => words,
    };
    let Some((command, words)) = words.split_first() else {
        return View::Unclear;
    };
    let command = &*command.text;
    let mut all = place.ancestors();
    let top = all.find(|folder| folder.join(".git").symlink_metadata().is_ok());
    let beside = words.iter().any(|word| word.is_long("--no-index"));
    let Some(top) = top.filter(|_| KNOWN.contains(&command) && !beside) else {
        return View::Unclear;
    };
    for text in words.iter().flat_map(Word::paths) {
        let kept = text.rsplit_once(':').map(|(_, path)| Path::new(path));
        if let Some(path) = kept.filter(|path| is_secret(path)) {
            return View::Secret(path.to_owned());
        }
        let path = place.join(text);
        if let Some(secret) = secret(&path) {
            return View::Secret(secret);
        }
        if !cleaned(&path).starts_with(top) && path.symlink_metadata().is_ok() {
            return View::Unclear;
        }
    }
    let wordy = |word: &Word| word.cluster().contains('v') || word.is_long("--verbose");
    let shows = SHOWING.contains(&command) || command == "status" && words.iter().any(wordy);
    if !shows {
        return View::Plain;
    }
    let Ok(changed) = git.uncommitted(top) else {
        return View::Unclear;
    };
    let mut changed = changed.split('\0').map(Path::new);
    let found = changed.find(|path| is_secret(path));
    found.map_or(View::Plain, |path| View::Secret(top.join(path)))
}
