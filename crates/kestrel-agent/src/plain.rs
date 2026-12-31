use crate::{Adapter, Answer, Guard, Heard, Unfit};
use kestrel_json::Value;
use kestrel_proto::{Act, MAX_WRITING};
use std::ffi::OsString;

const BLANK: &str = "{지시}";
const SYNTAX: &str = "|&;<>()$`*?[]";
const ESCAPED: &str = "\"\\$`";
pub const SHORTENED: &str = "… 줄임 …";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Errand {
    pub program: String,
    pub arguments: Vec<OsString>,
    pub input: Option<String>,
}

pub struct Plain;

#[derive(Default)]
enum Sight {
    #[default]
    Text,
    Escape,
    Control,
    Title,
}

#[derive(Default)]
pub struct Screen {
    tail: Vec<u8>,
    sight: Sight,
    line: String,
    dropped: Option<Dropped>,
    returned: bool,
    text: String,
}

fn quoted(rest: &mut impl Iterator<Item = char>, word: &mut String) -> Option<()> {
    loop {
        match rest.next()? {
            '"' => return Some(()),
            '$' | '`' => return None,
            '\\' => {
                let next = rest.next()?;
                if !ESCAPED.contains(next) {
                    word.push('\\');
                }
                word.push(next);
            }
            other => word.push(other),
        }
    }
}

pub(crate) fn words(command: &str) -> Option<Vec<String>> {
    let (mut words, mut word) = (Vec::new(), None::<String>);
    let mut rest = command.chars();
    while let Some(next) = rest.next() {
        if next.is_whitespace() {
            words.extend(word.take());
            continue;
        }
        let begins = word.is_none();
        let word = word.get_or_insert_default();
        match next {
            '\'' => loop {
                match rest.next()? {
                    '\'' => break,
                    other => word.push(other),
                }
            },
            '"' => quoted(&mut rest, word)?,
            '\\' => word.push(rest.next()?),
            '~' | '#' if begins => return None,
            other if SYNTAX.contains(other) => return None,
            other => word.push(other),
        }
    }
    words.extend(word);
    Some(words)
}

pub fn errand(command: &str, text: &str) -> Option<Errand> {
    let mut words = words(command)?.into_iter();
    let program = words.next()?;
    if program.is_empty() || program.contains('=') {
        return None;
    }
    let words: Vec<_> = words.collect();
    let named = words.iter().any(|word| word.contains(BLANK));
    let arguments = words.iter().map(|word| word.replace(BLANK, text).into());
    Some(Errand {
        program,
        arguments: arguments.collect(),
        input: (!named).then(|| format!("{text}\n")),
    })
}

#[derive(Default)]
struct Dropped {
    tail: String,
    edge: Option<&'static str>,
    key: bool,
}

impl Dropped {
    fn scan(&mut self, line: &str) {
        let begin = line.rfind("-----BEGIN ");
        let end = line.rfind("-----END ");
        if begin.is_some() || end.is_some() {
            self.edge = Some(if begin > end { "BEGIN" } else { "END" });
        }
        self.key |= line.contains("PRIVATE KEY");
        let from = line.floor_char_boundary(line.len().saturating_sub(11));
        self.tail = line.split_at(from).1.to_owned();
    }

    fn push(&mut self, c: char) {
        self.tail.push(c);
        if self.tail.len() >= 1024 {
            let text = std::mem::take(&mut self.tail);
            self.scan(&text);
        }
    }
}

impl Screen {
    pub fn put(&mut self, bytes: &[u8]) {
        let mut all = std::mem::take(&mut self.tail);
        all.extend(bytes);
        let mut chunks = all.utf8_chunks().peekable();
        while let Some(chunk) = chunks.next() {
            chunk.valid().chars().for_each(|c| self.see(c));
            let broken = chunk.invalid();
            let open = |error: std::str::Utf8Error| error.error_len().is_none();
            if chunks.peek().is_none() && std::str::from_utf8(broken).is_err_and(open) {
                self.tail = broken.to_vec();
            } else if !broken.is_empty() {
                self.see(char::REPLACEMENT_CHARACTER);
            }
        }
    }

    fn finish_line(&mut self) {
        if let Some(mut dropped) = self.dropped.take() {
            let tail = std::mem::take(&mut dropped.tail);
            dropped.scan(&tail);
            let boundary = dropped
                .edge
                .filter(|_| dropped.key)
                .map(|edge| format!("-----{edge} PRIVATE KEY-----"))
                .unwrap_or_default();
            let room = MAX_WRITING - SHORTENED.len() - boundary.len();
            let head = crate::prefix(&self.line, room);
            self.line.truncate(head.len());
            self.line.push_str(SHORTENED);
            self.line.push_str(&boundary);
        }
        self.text.push_str(&self.line);
        self.line.clear();
    }

    fn see(&mut self, c: char) {
        let next = match (&self.sight, c) {
            (_, '\n') => {
                self.finish_line();
                self.text.push('\n');
                self.returned = false;
                Sight::Text
            }
            (_, '\u{1b}') => Sight::Escape,
            (Sight::Text, _) => return self.show(c),
            (Sight::Escape, '[') => Sight::Control,
            (Sight::Escape, ']' | 'P' | 'X' | '^' | '_') => Sight::Title,
            (Sight::Escape, ' '..='/') => return,
            (Sight::Escape, _) | (Sight::Control, '@'..='~') | (Sight::Title, '\u{7}') => {
                Sight::Text
            }
            (Sight::Control | Sight::Title, _) => return,
        };
        self.sight = next;
    }

    fn show(&mut self, c: char) {
        if let Some(dropped) = &mut self.dropped {
            if !c.is_control() || c == '\t' {
                dropped.push(c);
            }
            return;
        }
        match c {
            '\r' => self.returned = true,
            '\u{8}' => drop(self.line.pop()),
            _ if c.is_control() && c != '\t' => {}
            _ => {
                if c != '\t' && std::mem::take(&mut self.returned) {
                    self.line.clear();
                }
                if self.line.len() + c.len_utf8() > MAX_WRITING {
                    let mut dropped = Dropped::default();
                    dropped.scan(&self.line);
                    dropped.push(c);
                    self.dropped = Some(dropped);
                    return;
                }
                self.line.push(c);
            }
        }
    }

    pub fn is_full(&self) -> bool {
        self.text.len() >= MAX_WRITING / 2
    }

    pub fn take(&mut self) -> String {
        std::mem::take(&mut self.text)
    }

    pub fn rest(mut self) -> String {
        if !self.tail.is_empty() {
            self.see(char::REPLACEMENT_CHARACTER);
        }
        self.finish_line();
        self.text
    }
}

impl Adapter for Plain {
    fn greet(&self) -> Value {
        Value::Null
    }

    fn say(&mut self, _: &str, _: u64) -> Value {
        Value::Null
    }

    fn stop(&mut self) -> Option<Value> {
        None
    }

    fn settle(&mut self, _: u64, _: bool, _: &str) -> Option<Answer> {
        None
    }

    fn hear(&mut self, message: &Value, _: u64, _: &Guard) -> Result<Vec<Heard>, Unfit> {
        let said = message.as_str().map(str::to_owned);
        Ok(said.map(Act::Said).map(Heard::Act).into_iter().collect())
    }

    fn in_turn(&self) -> bool {
        false
    }

    fn has_background(&self) -> bool {
        false
    }
}
