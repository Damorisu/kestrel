use kestrel_agent::{SHORTENED, is_key_line, picture, visible_chars};
use kestrel_proto::MAX_COMMAND;
use kestrel_text::hangul::to_nfc;
use std::ops::Range;

pub const HIDDEN: &str = "•••";
const PASSWORDS: [&str; 6] = [
    "PASSW",
    "PASSPHRASE",
    "PASSCODE",
    "비밀번호",
    "패스워드",
    "비번",
];
const STEMS: [&str; 18] = [
    "SECRET",
    "BEARER",
    "APIKEY",
    "ACCESSKEY",
    "PRIVATEKEY",
    "SIGNINGKEY",
    "ENCRYPTIONKEY",
    "MASTERKEY",
    "CREDENTIAL",
    "AUTHORIZATION",
    "COOKIE",
    "비밀키",
    "개인키",
    "API키",
    "액세스키",
    "암호키",
    "인증키",
    "시크릿",
];
const ENDS: [&str; 4] = ["TOKEN", "TOKENS", "토큰", "암호"];
const AMOUNTS: [&str; 8] = [
    "MAX", "MIN", "NUM", "N", "TOTAL", "BUDGET", "LIMIT", "COUNT",
];
const SECONDS: [&str; 6] = ["KEY", "WORD", "PHRASE", "CODE", "키", "번호"];
const DISTINCT: [&str; 13] = [
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "AKIA",
    "AIza",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxs-",
];
const PREFIXES: [&str; 5] = ["npm_", "hf_", "sk-", "ASIA", "eyJ"];
const SCHEMES: [&str; 3] = ["bearer", "basic", "token"];
const QUOTES: [char; 2] = ['"', '\''];
const BLANKS: [char; 2] = [' ', '\t'];
const UNREAD: [char; 5] = ['"', '\'', '\\', '$', '`'];
const FILES: [char; 2] = ['<', '>'];
const USERS: [&str; 4] = ["--user=", "--proxy-user=", "-u", "-U"];
const BREAKS: &str = ";|&()";
const OPENS: &str = "([{<（［｛＜【〔〖〘〚「『《〈«‹⟨⟪⟦";
const CLOSES: &str = ")]}>）］｝＞】〕〗〙〛」』》〉»›⟩⟫⟧";
const SHORTEST: usize = 12;
const LONG: usize = 40;
const STRIDE: usize = 8;
const EACH: usize = 4;
const RARE: usize = 13;
const KEY_BEGINS: &str = "-----BEGIN ";
const KEY_ENDS: &str = "-----END ";
const KEY_EDGE: &str = "-----";
const KEY: &str = "PRIVATE KEY";
const KEY_NOTES: [&str; 7] = [
    "Proc-Type:",
    "DEK-Info:",
    "Version:",
    "Comment:",
    "MessageID:",
    "Hash:",
    "Charset:",
];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-')
}

fn narrow(c: char) -> char {
    match c {
        '！'..='～' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
        _ => c,
    }
}

fn is_name(c: char) -> bool {
    let c = narrow(c);
    c.is_alphanumeric() || matches!(c, '_' | '-')
}

fn is_sign(c: char) -> bool {
    matches!(c, '=' | ':' | '＝' | '：')
}

fn is_base64(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '/')
}

fn spread(name: &str, humps: bool) -> String {
    let (mut out, mut before) = (String::new(), None::<char>);
    let whole = to_nfc(name);
    let mut chars = whole.chars().map(narrow).peekable();
    while let Some(c) = chars.next() {
        let starts = chars.peek().is_some_and(|next| next.is_lowercase());
        let hump = before.is_some_and(|before| !before.is_uppercase() || starts);
        if c == '-' || humps && c.is_uppercase() && hump {
            out.push('_');
        }
        if c != '-' {
            out.extend(c.to_uppercase());
        }
        before = Some(c);
    }
    let parts = out
        .split('_')
        .map(|part| part.trim_end_matches(char::is_numeric));
    let parts = parts.collect::<Vec<_>>().join("_");
    parts.trim_end_matches('_').to_owned()
}

fn names(before: &str, name: &str, judge: impl Fn(&str, &str) -> bool) -> bool {
    [true, false].into_iter().any(|humps| {
        let name = spread(name, humps);
        let before = match SECONDS.contains(&&*name) {
            true => spread(before, humps),
            false => String::new(),
        };
        judge(&[&*before, &*name].concat().replace('_', ""), &name)
    })
}

fn names_a_password(before: &str, name: &str) -> bool {
    let holds = |joined: &str, _: &str| PASSWORDS.iter().any(|one| joined.contains(one));
    names(before, name, holds)
}

fn names_an_amount(name: &str) -> bool {
    names("", name, |_, name| {
        name.ends_with("_TOKENS") && name.split('_').any(|part| AMOUNTS.contains(&part))
    })
}

fn names_a_secret(before: &str, name: &str) -> bool {
    let is_folder = name.chars().map(narrow).eq("PWD".chars());
    let is_amount = names_an_amount(name);
    names(before, name, |joined, name| {
        let ends = |part: &str| ENDS.iter().any(|end| part.ends_with(end));
        let last = name.rsplit('_').next().unwrap_or_default();
        let mut stems = STEMS.iter().chain(&PASSWORDS);
        stems.any(|stem| joined.contains(stem))
            || name.split('_').any(ends) && !is_amount
            || matches!(last, "PWD" | "PW") && !is_folder
            || matches!(last, "KEY" | "PASS" | "AUTH") && last != name
    })
}

#[derive(Clone, Copy)]
struct Named {
    password: bool,
    counts: bool,
    option: bool,
}

impl Named {
    fn both(one: Option<Self>, two: Option<Self>) -> Option<Self> {
        let Some((first, second)) = one.zip(two) else {
            return one.or(two);
        };
        Some(Self {
            password: first.password || second.password,
            counts: first.counts && second.counts,
            option: first.option || second.option,
        })
    }
}

fn judge(before: &str, name: &str) -> Option<Named> {
    let option = is_secret_option(name);
    (option || names_a_secret(before, name)).then(|| {
        let whole = spread(name, false);
        Named {
            password: names_a_password(before, name),
            counts: whole.ends_with("TOKENS") || whole.ends_with("토큰"),
            option,
        }
    })
}

fn number(value: &str) -> Option<usize> {
    let body = value.trim_start();
    let body = body.strip_prefix("**").unwrap_or(body).trim_start();
    let rest = body.trim_start_matches(|c: char| c.is_ascii_digit() || ".,_".contains(c));
    let rest = rest.strip_prefix(['k', 'K', 'M', '%']).unwrap_or(rest);
    let ends = |c: char| !c.is_ascii() || c.is_ascii_whitespace() || ")]};\"'`*|(<".contains(c);
    let whole = rest.chars().next().is_none_or(ends);
    let starts = body.starts_with(|c: char| c.is_ascii_digit());
    (starts && whole).then(|| value.len() - rest.len())
}

#[derive(Clone, Copy, PartialEq)]
enum Reading {
    Text,
    Quoted,
    Words,
}

fn values(
    line: &str,
    reading: Reading,
    touches: impl Fn(usize) -> bool,
) -> impl Iterator<Item = usize> {
    let written = reading != Reading::Words;
    let (mut at, mut asked, mut spaced, mut guarded) = (0, false, false, false);
    let (mut prior, mut last, mut outer) = ("", None, None);
    let mut option = None;
    let mut opened = Vec::new();
    std::iter::from_fn(move || {
        loop {
            let rest = line.get(at..)?;
            let c = rest.chars().next()?;
            let name = rest.split(|c| !is_name(c)).next()?;
            if !name.is_empty() {
                let told = Named::both(last, outer);
                asked |= written && spaced && told.is_some_and(|told| told.password);
                let (head, tail) = (line.get(..at)?, rest.get(name.len()..)?);
                let runs = head.ends_with("$(") && tail.starts_with(')')
                    || head.ends_with('`') && tail.starts_with('`');
                let folder = runs && name == "pwd";
                (last, outer) = (judge(prior, name).filter(|_| !folder), None);
                guarded |= last.is_some_and(|last| last.password);
                (option, spaced) = (last.filter(|last| last.option), false);
                prior = name;
                at += name.len();
                continue;
            }
            at += c.len_utf8();
            let after = line.get(at..)?;
            let free = reading == Reading::Text && !guarded;
            let counted = |named: Option<Named>| {
                let named = named.filter(|named| named.counts && free);
                named.and_then(|_| Some(line.len() - after.len() + number(after)?))
            };
            let option = option.take();
            if is_sign(c) {
                let named = Named::both(last.take(), outer.take());
                prior = "";
                let leads_on = |c: char| c.is_alphabetic() || "_{*<".contains(c);
                let joins = |next: &str| c == ':' && after.starts_with(next) && touches(at);
                let address = joins("//") && touches(at + 1);
                let is_option = named.is_some_and(|named| named.option);
                let path = after.get(1..).filter(|_| joins(":") && !is_option);
                if path.is_some_and(|rest| rest.starts_with(leads_on)) {
                    at += 1;
                } else if let Some(end) = counted(named) {
                    at = end;
                } else if named.is_some() || asked && !address {
                    return Some(at);
                }
            } else if OPENS.contains(c) {
                opened.push(Named::both(outer, last));
            } else if CLOSES.contains(c) {
                outer = Named::both(opened.pop().flatten(), outer);
            } else if c.is_whitespace() {
                spaced = true;
                if written && option.is_some() && counted(option).is_none() {
                    return Some(at);
                }
            }
        }
    })
}

fn is_scheme(word: &str) -> bool {
    SCHEMES.iter().any(|one| word.eq_ignore_ascii_case(one))
}

fn cover(text: &str, mut marks: Vec<Range<usize>>) -> String {
    marks.sort_by_key(|mark| mark.start);
    let mut out = String::new();
    let mut hidden = None;
    for mark in marks.into_iter().filter(|mark| !mark.is_empty()) {
        let end = hidden.unwrap_or(0);
        if hidden.is_none() || mark.start > end {
            out.push_str(text.get(end..mark.start).unwrap_or_default());
            out.push_str(HIDDEN);
        }
        hidden = Some(end.max(mark.end));
    }
    out.push_str(text.get(hidden.unwrap_or(0)..).unwrap_or_default());
    out
}

fn is_random_code(part: &[u8]) -> bool {
    let kind = |byte: &u8| match byte {
        b'a'..=b'z' => 'a',
        b'A'..=b'Z' => 'A',
        b'0'..=b'9' => '0',
        _ => '/',
    };
    let count = |wanted| part.iter().filter(|byte| kind(byte) == wanted).count();
    let pairs = part.iter().map(kind).zip(part.iter().skip(1).map(kind));
    let is_rare = |pair: &(char, char)| {
        let usual = matches!(pair, ('a' | 'A', 'a') | ('0', '0') | ('/', _) | (_, '/'));
        !usual
    };
    count('a') >= EACH && count('A') >= EACH && pairs.filter(is_rare).count() >= RARE
}

fn is_key_body(run: &str) -> bool {
    let mut parts = run.as_bytes().windows(LONG).step_by(STRIDE);
    parts.any(is_random_code)
}

fn is_secret(run: &str) -> bool {
    if run.len() < SHORTEST {
        return false;
    }
    let enough = |at| at <= run.len() - SHORTEST;
    if DISTINCT
        .iter()
        .any(|prefix| run.find(prefix).is_some_and(enough))
    {
        return true;
    }
    let known = PREFIXES.iter().any(|prefix| run.starts_with(prefix));
    let has = |kind: fn(&u8) -> bool| run.bytes().any(|byte| kind(&byte));
    let mixed =
        has(u8::is_ascii_uppercase) && has(u8::is_ascii_lowercase) && has(u8::is_ascii_digit);
    known || mixed && run.len() >= LONG
}

fn runs(
    text: &str,
    is_part: fn(char) -> bool,
    is_hidden: fn(&str) -> bool,
) -> impl Iterator<Item = Range<usize>> {
    let mut end = 0;
    let pieces = text.split_inclusive(move |c| !is_part(c));
    pieces.filter_map(move |piece| {
        let start = end;
        end += piece.len();
        let run = piece.trim_end_matches(|c| !is_part(c));
        is_hidden(run).then_some(start..start + run.len())
    })
}

fn users(line: &str, spaced: bool) -> impl Iterator<Item = Range<usize>> {
    line.match_indices("://").filter_map(move |(at, sign)| {
        let from = at + sign.len();
        let ends =
            |c: char| c.is_whitespace() && !spaced || matches!(c, '/' | '?' | '#' | '"' | '\'');
        let place = line.get(from..)?.split(ends).next()?;
        let user = place.rfind('@')?;
        Some(from..from + user)
    })
}

fn borne(line: &str) -> Vec<Range<usize>> {
    let mut marks = Vec::new();
    let (mut end, mut bearer) = (0, false);
    for part in line.split_inclusive(char::is_whitespace) {
        let start = end;
        end += part.len();
        let word = part.trim_end();
        if word.is_empty() {
            continue;
        }
        let core = word.trim_end_matches(['"', '\'', '`', ',', ';']);
        if bearer && core.chars().count() >= SHORTEST {
            marks.push(start..start + core.len());
        }
        let word = word.rsplit(|c| !is_word(c)).next().unwrap_or_default();
        let word = word.trim_start_matches(|c: char| !c.is_ascii_alphabetic());
        bearer = word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic");
    }
    marks
}

fn shaped(line: &str) -> Vec<Range<usize>> {
    let mut marks = borne(line);
    marks.extend(users(line, false));
    marks.extend(runs(line, is_base64, is_key_body));
    marks.extend(runs(line, is_word, is_secret));
    marks
}

fn separates(c: char) -> bool {
    BLANKS.contains(&c) || BREAKS.contains(c) || FILES.contains(&c)
}

fn unquoted(line: &str) -> (String, Vec<usize>) {
    let (mut bare, mut places) = (String::new(), Vec::new());
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let quotes = chars.peek().is_some_and(|(_, next)| QUOTES.contains(next));
        if !(QUOTES.contains(&c) || c == '\\' || c == '$' && quotes) {
            bare.push(c);
            places.extend(at..at + c.len_utf8());
        }
    }
    (bare, places)
}

fn put_back(places: &[usize], mark: Range<usize>) -> Option<Range<usize>> {
    let last = places.get(mark.end.checked_sub(1)?)?;
    Some(*places.get(mark.start)?..last + 1)
}

struct View<'a> {
    line: &'a str,
    places: Option<&'a [usize]>,
}

impl View<'_> {
    fn from(&self, at: usize) -> usize {
        let Some(places) = self.places else { return at };
        let before = at.checked_sub(1).and_then(|before| places.get(before));
        before.map_or(0, |place| place + 1)
    }

    fn place(&self, at: usize) -> usize {
        let Some(places) = self.places else { return at };
        places.get(at).copied().unwrap_or(usize::MAX)
    }

    fn values(&self, from: usize, text: &str, reading: Reading) -> impl Iterator<Item = usize> {
        values(text, reading, move |at| {
            self.place(from + at) == self.from(from + at)
        })
    }

    fn part(&self, raw: &Range<usize>) -> (usize, &str) {
        let at = |raw: usize| match self.places {
            Some(places) => places.partition_point(|place| *place < raw),
            None => raw,
        };
        let start = at(raw.start);
        let text = self.line.get(start..at(raw.end));
        (start, text.unwrap_or_default())
    }
}

struct Word {
    range: Range<usize>,
    whole: bool,
}

fn is_number_glob(rest: &str) -> bool {
    let ends = |c: char| !c.is_ascii_digit() && c != '-';
    let (range, rest) = rest.split_at(rest.find(ends).unwrap_or(rest.len()));
    rest.starts_with('>') && range.matches('-').count() == 1
}

fn names_a_variable(body: &str) -> bool {
    let ends = |c: char| !c.is_alphanumeric() && c != '_';
    let (name, rest) = body.split_at(body.find(ends).unwrap_or(body.len()));
    !name.is_empty() && rest.starts_with('}')
}

fn words(line: &str) -> Option<Vec<Word>> {
    let unread = ["$(", "$[", "$'", "$\"", "`"];
    if line.ends_with('\\')
        || unread.iter().any(|sign| line.contains(sign))
        || !line.split("${").skip(1).all(names_a_variable)
    {
        return None;
    }
    let mut words = Vec::new();
    let (mut start, mut quote, mut escaped, mut closed) = (0, None, false, None);
    let mut begins = true;
    let mut keep = |range: Range<usize>, closed: Option<usize>| {
        let quoted = line.get(range.clone())?.starts_with(QUOTES);
        let whole = quoted && closed == Some(range.end);
        (!range.is_empty()).then(|| words.push(Word { range, whole }))
    };
    for (at, c) in line.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' && quote != Some('\'') {
            escaped = true;
        } else if quote == Some(c) {
            quote = None;
            closed.get_or_insert(at + 1);
        } else if quote.is_none() && QUOTES.contains(&c) {
            quote = Some(c);
        } else if quote.is_none() && separates(c) {
            begins &= keep(start..at, closed.take()).is_none();
            start = at + c.len_utf8();
            if c == '(' && !begins || c == '<' && is_number_glob(line.get(start..)?) {
                return None;
            }
            begins |= BREAKS.contains(c);
        }
    }
    keep(start..line.len(), closed);
    quote.is_none().then_some(words)
}

fn asks_for_user(word: &str) -> bool {
    let letters = |flags: &str| flags.chars().all(|c| c.is_ascii_alphanumeric() || c == '#');
    let short = word.strip_prefix('-').filter(|flags| letters(flags));
    let short = short.is_some_and(|flags| flags.ends_with(['u', 'U']));
    short || matches!(word, "--user" | "--proxy-user")
}

fn is_secret_option(word: &str) -> bool {
    if word.chars().next().map(narrow) != Some('-') {
        return false;
    }
    let ends = |c| is_sign(c) || is_edge(c) || separates(c) || c.is_whitespace();
    let name = word.replace(|c| !is_name(c), "_");
    let names = names_a_secret("", &name) || spread(&name, false).ends_with("PASS");
    names && !word.contains(ends)
}

fn split_option(word: &str) -> (&str, Option<usize>) {
    let sign = word.char_indices().find(|(_, c)| is_sign(*c));
    let option = sign.and_then(|(at, _)| word.get(..at)).unwrap_or(word);
    let end = sign.map(|(at, sign)| at + sign.len_utf8());
    (option, end)
}

fn user_secret(word: &str, asked: bool) -> Option<usize> {
    let (user, _) = word.split_once(':')?;
    let holds = user == "pass" || USERS.iter().any(|one| user.starts_with(one));
    (asked || holds).then_some(user.len() + 1)
}

fn user_flag(word: &str) -> Option<usize> {
    let attached = || USERS.iter().find(|flag| word.starts_with(**flag));
    let whole = asks_for_user(word).then_some(word.len());
    whole.or_else(|| attached().map(|flag| flag.len()))
}

fn is_edge(c: char) -> bool {
    BLANKS.contains(&c) || QUOTES.contains(&c) || c == '\\'
}

fn needs_more(value: &str) -> bool {
    let is_blank = |c: char| is_sign(c) || is_edge(c);
    let bare = value.chars().filter(|c| !is_blank(*c));
    let bare: String = bare.take(7).collect();
    bare.is_empty() || is_scheme(&bare)
}

fn opens_file(rest: &str) -> bool {
    rest.starts_with(FILES) || rest.starts_with("&>")
}

fn is_next_command(gap: &str) -> bool {
    let mut chars = gap.chars().peekable();
    let mut redirects = false;
    while let Some(c) = chars.next() {
        redirects = match c {
            '&' => redirects || chars.peek() == Some(&'>'),
            '|' => redirects,
            _ => FILES.contains(&c),
        };
        if BREAKS.contains(c) && !redirects {
            return true;
        }
    }
    false
}

fn ordered(view: &View, raw: &str, words: &[Word], marks: &mut Vec<Range<usize>>) {
    let part = |range: Range<usize>| raw.get(range).unwrap_or_default();
    let tail = |word: &Word, at: usize| {
        let (from, end) = (view.from(at), word.range.end - usize::from(word.whole));
        let value = part(from..end);
        let lead = value.len() - value.trim_start_matches(BLANKS).len();
        let start = if value.chars().all(is_edge) {
            from
        } else {
            from + lead
        };
        start..end
    };
    let signed = |word: &Word, at: usize| {
        let (mark, from) = (tail(word, at), view.from(at));
        if !needs_more(part(mark.clone())) {
            return mark;
        }
        let rest = part(from..raw.len()).trim_start_matches(BLANKS);
        let next = raw.len() - rest.len();
        if from < mark.end {
            from..raw.len()
        } else {
            next..raw.len()
        }
    };
    let goes_on = |one: &Word, next: &Word| !is_next_command(part(one.range.end..next.range.start));
    for command in words.chunk_by(goes_on) {
        let mut iter = command.iter().peekable();
        let from = iter.peek().map_or(0, |word| word.range.start);
        let end = command.last().map_or(from, |word| word.range.end);
        let (start, own) = view.part(&(from..end));
        for at in view.values(start, own, Reading::Words) {
            let from = view.from(start + at);
            while iter.next_if(|word| word.range.end < from).is_some() {}
            marks.extend(iter.peek().map(|word| signed(word, start + at)));
        }
    }
    let mut searched = false;
    for (n, word) in words.iter().enumerate() {
        let (start, own) = view.part(&word.range);
        if own.contains(char::is_whitespace) {
            let values = view.values(start, own, Reading::Quoted);
            marks.extend(values.map(|at| signed(word, start + at)));
        }
        let (option, end) = split_option(own);
        let end = end.filter(|_| is_secret_option(option));
        marks.extend(end.map(|at| signed(word, start + at)));
        marks.extend(user_secret(own, false).map(|at| tail(word, start + at)));
        let users = users(own, true);
        marks.extend(users.map(|user| view.from(start + user.start)..view.place(start + user.end)));
        let Some(next) = words.get(n + 1) else {
            continue;
        };
        let (gap, value) = (
            part(word.range.end..next.range.start),
            part(next.range.clone()),
        );
        let is_number = value.bytes().all(|byte| byte.is_ascii_digit())
            || value.starts_with('{') && value.ends_with('}');
        let numbered = is_number && opens_file(part(next.range.end..raw.len()));
        let redirects = numbered || gap.contains(FILES);
        if is_next_command(gap) {
            continue;
        }
        let (at, seen) = view.part(&next.range);
        if asks_for_user(own) && !redirects {
            marks.extend(user_secret(seen, true).map(|size| tail(next, at + size)));
        } else if asks_for_user(own) && !searched {
            let rest = view.line.get(at..).unwrap_or_default();
            marks.extend(user_secret(rest, true).map(|size| view.from(at + size)..raw.len()));
            searched = true;
        }
        if is_secret_option(own) || own.eq_ignore_ascii_case("bearer") {
            let end = if redirects || needs_more(value) {
                raw.len()
            } else {
                next.range.end
            };
            marks.push(next.range.start..end);
        }
    }
}

fn uncertain(view: &View, raw: &str) -> Option<usize> {
    let splits = |c| separates(c) || QUOTES.contains(&c) || c == '`';
    let (line, mut end, mut asked) = (view.line, 0, false);
    let told = line.split_inclusive(splits).filter_map(|piece| {
        let start = end;
        end += piece.len();
        let word = piece.trim_end_matches(splits);
        let (option, end) = split_option(word);
        if is_secret_option(option) || word.eq_ignore_ascii_case("bearer") {
            return Some(view.from(start + end.unwrap_or(word.len())));
        }
        if let Some(at) = user_secret(word, false) {
            return Some(view.from(start + at));
        }
        let from = view.from(start + user_flag(word).filter(|_| !asked)?);
        let flag = raw.get(view.from(start).saturating_sub(1)..from)?;
        let rest = raw.get(from..)?;
        let value = rest.trim_start_matches(BLANKS);
        let next = value.split(separates).next()?;
        let end = value.get(next.len()..)?;
        let redirects = opens_file(end) || end.starts_with('(');
        asked = redirects || flag.contains(UNREAD) || next.contains(UNREAD);
        let at = if asked { value } else { next }.find(':')?;
        Some(from + rest.len() - value.len() + at + 1)
    });
    let told = told.min();
    let opened = line.match_indices("${").find_map(|(at, sign)| {
        let from = at + sign.len();
        let ends = |c| !is_name(c) || narrow(c) == '-';
        let name = line.get(from..)?.split(ends).next()?;
        let end = from + name.len();
        let closes = line.get(end..)?.starts_with('}');
        (!closes && judge("", name).is_some()).then_some(end)
    });
    let named = view.values(0, line, Reading::Quoted).next();
    let mut users = users(line, true);
    let user = users.find(|user| view.from(user.start) < view.place(user.end));
    let user = user.map(|user| user.start);
    let found = [opened, named, user].into_iter().flatten();
    let found = found.map(|at| view.from(at)).chain(told);
    let follows = |at: &usize| {
        let (head, rest) = raw.split_at_checked(*at).unwrap_or_default();
        !rest.trim_matches(BLANKS).is_empty() || head.ends_with(is_sign)
    };
    found.filter(follows).min()
}

fn key_edges(line: &str) -> Vec<(Range<usize>, bool)> {
    let find = |edge: &'static str| {
        line.match_indices(edge).filter_map(move |(at, _)| {
            let from = at + edge.len();
            let label = line.get(from..)?.split(KEY_EDGE).next()?;
            let end = line.len().min(from + label.len() + KEY_EDGE.len());
            label.contains(KEY).then_some((at..end, edge == KEY_BEGINS))
        })
    };
    let mut edges: Vec<_> = find(KEY_BEGINS).chain(find(KEY_ENDS)).collect();
    edges.sort_by_key(|(edge, _)| edge.start);
    edges
}

fn unmarked(line: &str) -> &str {
    line.strip_suffix(SHORTENED).unwrap_or(line)
}

fn keys(text: &str, within: &mut bool) -> Vec<Range<usize>> {
    let mut marks = Vec::new();
    let (mut from, mut body, mut start) = (within.then_some(0), None, 0);
    for line in text.split('\n') {
        let edges = key_edges(line);
        let goes_on = edges.is_empty() && from.is_none() && is_key_line(unmarked(line));
        let mut left = body.unwrap_or(start);
        for (edge, begins) in edges {
            if begins {
                from.get_or_insert(start + edge.start);
            } else {
                marks.push(from.take().unwrap_or(left)..start + edge.end);
            }
            left = start + edge.end;
        }
        body = goes_on.then(|| body.unwrap_or(start));
        start += line.len() + 1;
    }
    marks.extend(from.map(|from| from..text.len()));
    *within = from.is_some();
    marks
}

fn lines(text: &str, keys: &[Range<usize>]) -> Vec<Range<usize>> {
    let (mut found, mut start) = (Vec::new(), 0);
    let mut keys = keys.iter().peekable();
    for (at, _) in text.match_indices('\n') {
        while keys.next_if(|key| key.end <= at).is_some() {}
        if keys.peek().is_none_or(|key| at < key.start) {
            found.push(start..at);
            start = at + 1;
        }
    }
    found.push(start..text.len());
    found
}

fn plain(text: &str) -> String {
    visible_chars(text).map(|(_, c)| c).collect()
}

pub fn mask_text(text: &str) -> String {
    mask_lines(&plain(text), &mut false)
}

pub fn mask_next(text: &str, within: &mut bool) -> String {
    let text = plain(text);
    let goes_on = |line: &&str| {
        let line = unmarked(line.trim_end());
        let is_note = KEY_NOTES.iter().any(|note| line.starts_with(note));
        line.trim().is_empty() || is_key_line(line) || is_note && key_edges(line).is_empty()
    };
    let body = text.split_inclusive('\n').take_while(goes_on);
    let body = if *within { body.map(str::len).sum() } else { 0 };
    let (body, rest) = text.split_at_checked(body).unwrap_or_default();
    let next = rest.split('\n').next().unwrap_or_default();
    let ends = key_edges(next).iter().any(|(_, begins)| !begins);
    *within &= rest.is_empty() || ends;
    let mut marks = keys(&text, within);
    if marks.first().is_none_or(|key| key.start > 0) {
        marks.insert(0, 0..body.strip_suffix('\n').unwrap_or(body).len());
    }
    cover(&text, all_marks(&text, marks))
}

fn all_marks(text: &str, keys: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let lines = lines(text, &keys);
    let mut marks = keys;
    for range in lines {
        let line = text.get(range.clone()).unwrap_or_default();
        let line = unmarked(line).trim_end();
        let value = values(line, Reading::Text, |_| true).next();
        let value = value.and_then(|at| line.get(at..));
        let value = value.map(|value| line.len() - value.trim_start().len()..line.len());
        let found = shaped(line).into_iter().chain(value);
        marks.extend(found.map(|mark| range.start + mark.start..range.start + mark.end));
    }
    marks
}

pub fn mask_lines(text: &str, within: &mut bool) -> String {
    let goes_on = *within;
    let keys = keys(text, within);
    let hidden = keys.first().filter(|_| goes_on).map_or(0, |key| key.end);
    let marks = all_marks(text, keys).into_iter();
    let marks = marks.filter(|mark| mark.end > hidden);
    let marks = marks.map(|mark| mark.start.max(hidden) - hidden..mark.end - hidden);
    let shown = cover(text.get(hidden..).unwrap_or_default(), marks.collect());
    let after = shown.strip_prefix('\n').filter(|_| hidden > 0);
    after.unwrap_or(&shown).to_owned()
}

fn joined(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            if next != '\n' {
                out.push(c);
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn mask_command(command: &str) -> String {
    let command: String = command.chars().map(picture).collect();
    let text = joined(&command);
    let (bare, places) = unquoted(&text);
    let keys = keys(&bare, &mut false).into_iter();
    let mut marks: Vec<_> = keys.filter_map(|mark| put_back(&places, mark)).collect();
    let mut sure = true;
    for range in lines(&text, &marks) {
        let line = text.get(range.clone()).unwrap_or_default();
        let (bare, places) = unquoted(line);
        let mut found = shaped(line);
        let bare_found = shaped(&bare).into_iter();
        found.extend(bare_found.filter_map(|mark| put_back(&places, mark)));
        let plain = View { line, places: None };
        let bared = View {
            line: &bare,
            places: Some(&places),
        };
        let views = [plain, bared];
        let words = if sure { words(line) } else { None };
        sure = words.is_some();
        if let Some(words) = words {
            for view in &views {
                ordered(view, line, &words, &mut found);
            }
        }
        let found = found.into_iter();
        marks.extend(found.map(|mark| range.start + mark.start..range.start + mark.end));
        let doubts = views.iter().map(|view| uncertain(view, line));
        if !sure && let Some(at) = doubts.flatten().min() {
            let (head, rest) = line.split_at_checked(at).unwrap_or_default();
            let value = rest.trim_start_matches(BLANKS);
            let is_whole = head.ends_with(is_sign) && value.chars().next().is_none_or(is_edge);
            let value = if is_whole { rest } else { value };
            marks.push(range.end - value.len()..text.len());
            break;
        }
    }
    if marks.iter().all(Range::is_empty) {
        command
    } else {
        cover(&text, marks)
    }
}

pub fn mask(command: &str) -> String {
    let mut out = mask_command(command);
    if out.len() > MAX_COMMAND {
        out.truncate(out.floor_char_boundary(MAX_COMMAND - HIDDEN.len()));
        out.push_str(HIDDEN);
    }
    out.truncate(out.trim_end().len());
    out
}

#[cfg(test)]
mod tests;
