use super::words::Word;

pub(super) struct Options {
    flags: &'static str,
    valued: &'static str,
    long: &'static [&'static str],
    long_valued: &'static [&'static str],
}

#[derive(Default)]
pub(super) struct Given<'a> {
    flags: Vec<&'a str>,
    values: Vec<(&'a str, &'a str)>,
    pub(super) rest: Vec<&'a Word>,
}

pub(super) const GREP: Options = Options {
    flags: "EFGHILPRSUVabchilnoqrsuvwxy",
    valued: "ABCefm",
    long: &[
        "--color",
        "--colour",
        "--count",
        "--dereference-recursive",
        "--extended-regexp",
        "--files-with-matches",
        "--files-without-match",
        "--fixed-strings",
        "--ignore-case",
        "--invert-match",
        "--line-number",
        "--line-regexp",
        "--no-filename",
        "--no-messages",
        "--only-matching",
        "--perl-regexp",
        "--quiet",
        "--recursive",
        "--silent",
        "--text",
        "--with-filename",
        "--word-regexp",
    ],
    long_valued: &[
        "--after-context",
        "--before-context",
        "--context",
        "--exclude",
        "--exclude-dir",
        "--file",
        "--include",
        "--max-count",
        "--regexp",
    ],
};
pub(super) const RG: Options = Options {
    flags: ".0FHILNPSUVabchilnopqsuvwxz",
    valued: "ABCEMTdefgjmrt",
    long: &[
        "--case-sensitive",
        "--column",
        "--count",
        "--count-matches",
        "--files",
        "--files-with-matches",
        "--files-without-match",
        "--fixed-strings",
        "--follow",
        "--heading",
        "--hidden",
        "--ignore-case",
        "--invert-match",
        "--line-number",
        "--multiline",
        "--no-filename",
        "--no-heading",
        "--no-ignore",
        "--no-line-number",
        "--no-messages",
        "--only-matching",
        "--pcre2",
        "--quiet",
        "--smart-case",
        "--stats",
        "--trim",
        "--unrestricted",
        "--with-filename",
        "--word-regexp",
    ],
    long_valued: &[
        "--after-context",
        "--before-context",
        "--color",
        "--context",
        "--file",
        "--glob",
        "--iglob",
        "--max-columns",
        "--max-count",
        "--max-depth",
        "--regexp",
        "--replace",
        "--sort",
        "--type",
        "--type-not",
    ],
};
pub(super) const JQ: Options = Options {
    flags: "CMRSacejnrs",
    valued: "",
    long: &[
        "--compact-output",
        "--exit-status",
        "--join-output",
        "--monochrome-output",
        "--null-input",
        "--raw-input",
        "--raw-output",
        "--slurp",
        "--sort-keys",
        "--tab",
    ],
    long_valued: &["--indent"],
};

impl Options {
    pub(super) fn given<'a>(&self, words: &'a [Word]) -> Option<Given<'a>> {
        let mut given = Given::default();
        let mut owing = None;
        let mut ended = false;
        for word in words {
            let text = &*word.text;
            if let Some(name) = owing.take() {
                word.is_plain().then_some(())?;
                given.values.push((name, text));
            } else if ended || !word.is_option() {
                given.rest.push(word);
            } else if text == "--" {
                ended = true;
            } else if text.starts_with("--") {
                let (name, value) = match text.split_once('=') {
                    Some((name, value)) => (name, Some(value)),
                    None => (text, None),
                };
                let valued = self.long_valued.contains(&name);
                (valued || self.long.contains(&name)).then_some(())?;
                match value {
                    Some(value) => given.values.push((name, value)),
                    None if valued => owing = Some(name),
                    None => given.flags.push(name),
                }
            } else {
                owing = self.letters(text.strip_prefix('-')?, &mut given)?;
            }
        }
        Some(given)
    }

    fn letters<'a>(&self, letters: &'a str, given: &mut Given<'a>) -> Option<Option<&'a str>> {
        for (at, letter) in letters.char_indices() {
            let (name, value) = letters.get(at..)?.split_at(letter.len_utf8());
            if self.valued.contains(letter) {
                if value.is_empty() {
                    return Some(Some(name));
                }
                given.values.push((name, value));
                return Some(None);
            }
            self.flags.contains(letter).then_some(())?;
            given.flags.push(name);
        }
        Some(None)
    }
}

impl<'a> Given<'a> {
    pub(super) fn has(&self, names: &[&str]) -> bool {
        self.flags.iter().any(|flag| names.contains(flag)) || self.values(names).next().is_some()
    }

    pub(super) fn values(&self, names: &[&str]) -> impl Iterator<Item = &'a str> {
        let values = self.values.iter();
        let values = values.filter(|(name, _)| names.contains(name));
        values.map(|(_, value)| *value)
    }

    pub(super) fn files(&self) -> impl Iterator<Item = &'a str> {
        let left = |name: &str| !name.starts_with("--exclude");
        let values = self.values.iter().filter(move |(name, _)| left(name));
        values.map(|(_, value)| *value)
    }
}
