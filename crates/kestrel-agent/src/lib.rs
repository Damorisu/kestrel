mod acp;
mod calls;
mod claude;
mod codex;
mod plain;
mod value;
mod writing;

pub use acp::Acp;
pub use claude::Claude;
pub use codex::Codex;
pub use plain::{Errand, Plain, SHORTENED, Screen, errand};

use calls::{Seen, share};
use kestrel_json::{Number, Value, to_string};
use kestrel_mcp::offers;
pub use kestrel_proto::is_session;
use kestrel_proto::{
    Act, Ask, Deed, Grant, MAX_ASKED, MAX_MODELS, Manner, Model, Provider, clean_name, is_model,
};
use std::ffi::OsString;
use std::path::Path;
pub use writing::{bounded, is_key_line, picture, prefix, visible_chars};

pub const MAX_OUTPUT: usize = 16 << 10;
pub const MAX_CALLS: usize = 1_000;
const MAX_NUMBER: usize = 100;

const MISNUMBERED: Unfit = Unfit("요청 번호가 겹치거나 알아볼 수 없어 멈췄습니다");

#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    Known { version: String, models: Vec<Model> },
    SignedOut,
    Visit(String),
    Ready,
    Session { id: String, model: String },
    Act(Act),
    Ask(Ask),
    Withdrawn(u64),
    Used(u64),
    Reply(Value),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    Reply(Value),
    Run(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unfit(pub &'static str);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Fence {
    pub scratch: String,
    pub readable: Vec<String>,
    pub closed: Vec<String>,
    pub guides: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look<'a> {
    pub deed: Deed,
    pub what: &'a str,
    pub place: &'a str,
    pub own: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Except(String),
    Ask(String),
}

pub type Guard<'a> = dyn Fn(&Look) -> Verdict + 'a;

pub trait Adapter: Send {
    fn greet(&self) -> Value;
    fn say(&mut self, said: &str, now: u64) -> Value;
    fn stop(&mut self) -> Option<Value>;
    fn settle(&mut self, ask: u64, allowed: bool, why: &str) -> Option<Answer>;
    fn report(&mut self, _: u64, _: &str, _: Option<i32>, _: u64) -> Vec<Heard> {
        Vec::new()
    }
    fn hear(&mut self, message: &Value, now: u64, guard: &Guard) -> Result<Vec<Heard>, Unfit>;
    fn in_turn(&self) -> bool;
    fn has_background(&self) -> bool;
}

#[derive(Debug, Clone, Copy)]
pub struct Opening<'a> {
    pub tools: Option<&'a Path>,
    pub grant: Grant,
    pub home: &'a str,
    pub folder: &'a str,
    pub session: Option<&'a str>,
    pub copied: bool,
    pub model: Option<&'a str>,
    pub manner: Manner,
    pub instructions: Option<&'a Path>,
    pub watch: Option<&'a Path>,
    pub fence: Option<&'a Fence>,
}

#[derive(Default)]
struct Server {
    command: Option<String>,
    grant: Grant,
}

impl Server {
    fn new(opening: Option<&Opening>) -> Self {
        Self {
            command: opening.and_then(|o| o.tools?.to_str()).map(str::to_owned),
            grant: opening.map(|o| o.grant).unwrap_or_default(),
        }
    }

    fn owns(&self, name: &str) -> bool {
        self.command.is_some() && offers(self.grant, name)
    }

    fn failed(reason: &str) -> Heard {
        Heard::Act(Act::Trouble(format!(
            "노트 도구를 붙이지 못했습니다. {reason}"
        )))
    }
}

pub fn arguments(provider: Provider, opening: Option<&Opening>) -> Vec<OsString> {
    match provider {
        Provider::Claude => Claude::arguments(opening),
        Provider::Agy => Acp::arguments(opening),
        Provider::Codex => Codex::arguments(opening),
        Provider::Plain => Vec::new(),
    }
}

pub const fn environment(provider: Provider) -> &'static [(&'static str, &'static str)] {
    match provider {
        Provider::Claude => &Claude::ENVIRONMENT,
        Provider::Agy => &[],
        Provider::Codex => &Codex::ENVIRONMENT,
        Provider::Plain => &[("TERM", "dumb"), ("NO_COLOR", "1")],
    }
}

pub fn adapter(provider: Provider, first_ask: u64, opening: Option<&Opening>) -> Box<dyn Adapter> {
    match provider {
        Provider::Claude => Box::new(Claude::new(first_ask, opening)),
        Provider::Agy => Box::new(Acp::new(first_ask, opening)),
        Provider::Codex => Box::new(Codex::new(first_ask, opening)),
        Provider::Plain => Box::new(Plain),
    }
}

pub fn signing_in(provider: Provider) -> Option<Box<dyn Adapter>> {
    match provider {
        Provider::Codex => Some(Box::new(Codex::signing_in())),
        Provider::Claude | Provider::Agy | Provider::Plain => None,
    }
}

pub fn forgetting(provider: Provider, session: &str) -> Option<Box<dyn Adapter>> {
    match provider {
        Provider::Codex => Some(Box::new(Codex::forgetting(session))),
        Provider::Claude | Provider::Agy | Provider::Plain => None,
    }
}

pub const fn reopening(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Claude => Some("--resume"),
        Provider::Agy => Some("--conversation"),
        Provider::Codex | Provider::Plain => None,
    }
}

pub const fn watch(provider: Provider) -> Option<(&'static str, &'static str)> {
    match provider {
        Provider::Agy => Some(Acp::WATCH),
        Provider::Claude | Provider::Codex | Provider::Plain => None,
    }
}

pub const fn listing(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Agy => Some("models"),
        Provider::Claude | Provider::Codex | Provider::Plain => None,
    }
}

pub fn listed(output: &str) -> Vec<Model> {
    let models = output.lines().filter_map(|line| {
        let (id, name) = line.split_once('\t')?;
        let (id, name) = (id.trim(), clean_name(name.trim())?);
        is_model(id).then(|| Model {
            id: id.to_owned(),
            name: name.to_owned(),
        })
    });
    models.take(MAX_MODELS).collect()
}

#[derive(Default)]
struct Requests(Seen);

impl Requests {
    fn note(&mut self, id: &Value) -> Result<(), Unfit> {
        let told = match id {
            Value::String(id) => id,
            Value::Number(id) => Number::as_str(id),
            _ => "",
        };
        let known = to_string(id).unwrap_or_default();
        if !(1..=MAX_NUMBER).contains(&told.len()) || self.0.has(&known) {
            return Err(MISNUMBERED);
        }
        self.0.check(share(&known))?;
        self.0.add(known, ());
        Ok(())
    }
}

fn shown(id: u64, at: u64, deed: Deed, what: &str, detail: &str) -> Option<Ask> {
    if what.len() > MAX_ASKED || what.is_empty() {
        return None;
    }
    let kept = prefix(detail, MAX_ASKED - what.len());
    Some(Ask {
        id,
        at,
        deed,
        what: what.to_owned(),
        detail: kept.to_owned(),
        cut: kept.len() < detail.len(),
    })
}

fn unshown() -> Heard {
    let trouble = "보여 줄 수 없는 요청이라 묻지 않고 거부했습니다";
    Heard::Act(Act::Trouble(trouble.to_owned()))
}

fn unknown(request: &str) -> Heard {
    let trouble = format!("모르는 요청을 거부했습니다: {request}");
    Heard::Act(Act::Trouble(trouble))
}
