use crate::daemon::guard::plain;
use std::ffi::OsStr;
use std::iter::Peekable;
use std::str::Chars;

#[derive(Default)]
pub(super) struct Word {
    pub(super) text: String,
    wild: Vec<usize>,
}

pub(super) struct Spread<'a> {
    pub(super) folder: &'a str,
    pub(super) depth: usize,
    pub(super) names: String,
    pub(super) climbs: bool,
}

impl Word {
    pub(super) fn is_plain(&self) -> bool {
        self.wild.is_empty()
    }

    pub(super) fn open_end(&self) -> Option<String> {
        let name = self.text.split('/').next()?;
        let own = self.wild.iter().copied().filter(|at| *at < name.len());
        let (start, end) = edges(name, &own.collect::<Vec<_>>())?;
        end.filter(|_| start.is_empty())
            .map(|end| plain(OsStr::new(end)))
    }

    pub(super) fn is_option(&self) -> bool {
        self.text.starts_with('-') && self.text.len() > 1
    }

    pub(super) fn cluster(&self) -> &str {
        let letters = self.text.strip_prefix('-').unwrap_or_default();
        if letters.starts_with('-') {
            ""
        } else {
            letters
        }
    }

    pub(super) fn is_long(&self, option: &str) -> bool {
        let name = self.text.split('=').next().unwrap_or_default();
        name.len() > 2 && option.starts_with(name)
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &str> {
        let value = self.text.split_once('=').map(|(_, value)| value);
        let letters = self.cluster();
        let ends = letters.char_indices().skip(1);
        let ends = ends.filter_map(move |(at, _)| letters.get(at..));
        let own = [Some(&*self.text), value.filter(|_| self.is_option())];
        let all = own.into_iter().flatten().chain(ends);
        all.filter(|text| !text.is_empty())
    }

    pub(super) fn spread(&self) -> Option<Spread<'_>> {
        let text = self.text.trim_end_matches('/');
        let (near, far) = text.split_at_checked(*self.wild.first()?)?;
        let folder = near.rfind('/').and_then(|at| near.get(..=at));
        let start = text.rfind('/').map_or(0, |at| at + 1);
        let name = text.get(start..)?;
        let own = self.wild.iter().filter_map(|at| at.checked_sub(start));
        let (first, end) = edges(name, &own.collect::<Vec<_>>())?;
        let odd = first.contains('*') || end.is_some_and(|end| end.contains('*'));
        let names = match end {
            _ if odd => "*".to_owned(),
            Some(end) => format!("{first}*{end}"),
            None => first.to_owned(),
        };
        let dotted = |at: &usize| {
            let before = text.get(..*at).unwrap_or_default();
            matches!(before.rsplit('/').next(), Some("." | ".."))
        };
        let up = far.split('/').any(|part| matches!(part, "." | ".."));
        Some(Spread {
            climbs: up || self.wild.iter().any(dotted),
            folder: folder.unwrap_or_default(),
            depth: match far.contains("**") {
                true => usize::MAX,
                false => far.matches('/').count() + 1,
            },
            names: plain(OsStr::new(&names)),
        })
    }
}

fn edges<'a>(name: &'a str, wild: &[usize]) -> Option<(&'a str, Option<&'a str>)> {
    let [first, ..] = wild else {
        return Some((name, None));
    };
    let any = |at: &usize| matches!(name.as_bytes().get(*at), Some(b'*' | b'?'));
    let end = name.get(wild.last()? + 1..)?;
    let end = if wild.iter().all(any) { end } else { "" };
    Some((name.get(..*first)?, Some(end)))
}

fn is_gap(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | ';' | '|' | '&')
}

fn into_nothing(chars: &mut Peekable<Chars>) -> Option<()> {
    chars.next_if_eq(&'>');
    if chars.next_if_eq(&'&').is_some() {
        return chars.next().filter(char::is_ascii_digit).map(drop);
    }
    while chars.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
    let mut target = String::new();
    while let Some(c) = chars.next_if(|c| !is_gap(*c)) {
        target.push(c);
    }
    (target == "/dev/null").then_some(())
}

fn quoted(chars: &mut Peekable<Chars>, quote: char, text: &mut String) -> Option<()> {
    loop {
        match chars.next()? {
            c if c == quote => return Some(()),
            '$' | '`' if quote == '"' => return None,
            '\\' if quote == '"' => match chars.next()? {
                '\n' => return None,
                c @ ('$' | '`' | '"' | '\\') => text.push(c),
                c => text.extend(['\\', c]),
            },
            c => text.push(c),
        }
    }
}

pub(super) fn parts(command: &str) -> Option<Vec<Vec<Word>>> {
    let mut parts = vec![Vec::new()];
    let mut word: Option<Word> = None;
    let mut bare = true;
    let mut chars = command.chars().peekable();
    loop {
        let c = chars.next();
        if c.is_none_or(|c| is_gap(c) || c == '>')
            && let Some(done) = word.take()
        {
            let stream = matches!(done.text.as_bytes(), [b'0'..=b'9']) && bare;
            if !(stream && c == Some('>')) {
                parts.last_mut()?.push(done);
            }
        }
        let Some(c) = c else {
            return Some(parts);
        };
        let first = parts.last().is_none_or(Vec::is_empty);
        match c {
            ' ' | '\t' => continue,
            '>' => {
                into_nothing(&mut chars)?;
                continue;
            }
            '&' if chars.next_if_eq(&'>').is_some() => {
                into_nothing(&mut chars)?;
                continue;
            }
            c if is_gap(c) => {
                parts.push(Vec::new());
                continue;
            }
            '#' if word.is_none() && first => {
                while chars.next_if(|c| *c != '\n').is_some() {}
                continue;
            }
            '~' | '=' | '#' if word.is_none() => return None,
            '$' | '`' | '(' | ')' | '{' | '}' | '<' | '!' => return None,
            c if c.is_control() => return None,
            _ => {}
        }
        bare |= word.is_none();
        let word = word.get_or_insert_default();
        match c {
            '\'' | '"' => {
                bare = false;
                quoted(&mut chars, c, &mut word.text)?;
            }
            '\\' => {
                bare = false;
                word.text.push(chars.next().filter(|c| *c != '\n')?);
            }
            '~' if word.text.ends_with(['=', ':']) => return None,
            '*' | '?' | '[' | '^' | '#' | '~' => {
                word.wild.push(word.text.len());
                word.text.push(c);
            }
            c => word.text.push(c),
        }
    }
}
