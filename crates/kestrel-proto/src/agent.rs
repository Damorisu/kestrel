use crate::excerpt::is_writing;
use crate::label::{put_labels, read_labels};
use crate::organized::read_note_path;
use crate::project::{clean_name, is_path};
use crate::setup::{PROVIDERS, Provider, Setup, read_model};
use crate::source::{GITHUB, clean_repository};
use crate::{Read, Refusal, number, read_flag, read_id, read_number, read_text, read_word};
use crate::{object, text, word};
use kestrel_base::id::Id;
use kestrel_json::{Object, Value};
use std::collections::HashSet;

pub const MAX_AGENTS: usize = 200;
pub const MAX_ASKS: usize = 12;
pub const MAX_INSTRUCTION: usize = 24 << 10;
pub const MAX_WRITING: usize = 64 << 10;
pub const MAX_DETAIL: usize = 8 << 10;
pub const MAX_ASKED: usize = 32 << 10;
pub const MAX_MOMENTS: usize = 400;
pub const MAX_MODELS: usize = 64;
pub const MAX_TRAIL: usize = 60;
pub const MAX_BRIEF: usize = 64;
pub const MAX_PULLS: usize = 8;
const MAX_CALL: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkup {
    pub provider: Provider,
    pub path: Option<String>,
    pub version: Option<String>,
    pub models: Vec<Model>,
    pub trouble: Option<String>,
    pub signed_out: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Condition {
    Waiting,
    Starting,
    Working,
    Resting,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    Run,
    Read,
    Search,
    Write,
    Fetch,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Judge {
    Person,
    Time,
    Rule,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Done,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ask {
    pub id: u64,
    pub at: u64,
    pub deed: Deed,
    pub what: String,
    pub detail: String,
    pub cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: Id,
    pub space: Id,
    pub setup: Setup,
    pub title: String,
    pub labels: Vec<String>,
    pub condition: Condition,
    pub opened: u64,
    pub changed: u64,
    pub model: Option<String>,
    pub tokens: u64,
    pub asks: Vec<Ask>,
    pub trail: Vec<Moment>,
    pub past: Past,
    pub archived: bool,
    pub away: bool,
    pub note: Option<Noted>,
    pub pulls: Vec<Pull>,
    pub kin: Option<Kin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pull {
    pub at: u64,
    pub repository: String,
    pub number: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bond {
    Helper,
    Advisor,
    Member,
    Heir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kin {
    pub of: Id,
    pub bond: Bond,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Noted {
    pub vault: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Past {
    pub told: u64,
    pub turned: u64,
    pub asked: u64,
    pub settled: u64,
    pub called: u64,
    pub returned: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Told(String),
    Said(String),
    Thought(String),
    Called {
        call: String,
        deed: Deed,
        what: String,
    },
    Returned {
        call: String,
        text: String,
        failed: bool,
    },
    Changed {
        call: String,
        path: String,
        added: u64,
        removed: u64,
        patch: String,
    },
    Asked(Ask),
    Settled {
        ask: u64,
        allowed: bool,
        judge: Judge,
    },
    Turned {
        end: End,
        input: u64,
        output: u64,
        took: u64,
    },
    Trouble(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moment {
    pub at: u64,
    pub act: Act,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    pub first: u64,
    pub moments: Vec<Moment>,
}

const CONDITIONS: [(Condition, &str); 6] = [
    (Condition::Waiting, "waiting"),
    (Condition::Starting, "starting"),
    (Condition::Working, "working"),
    (Condition::Resting, "resting"),
    (Condition::Stopped, "stopped"),
    (Condition::Failed, "failed"),
];
const BONDS: [(Bond, &str); 4] = [
    (Bond::Helper, "helper"),
    (Bond::Advisor, "advisor"),
    (Bond::Member, "member"),
    (Bond::Heir, "heir"),
];
const DEEDS: [(Deed, &str); 6] = [
    (Deed::Run, "run"),
    (Deed::Read, "read"),
    (Deed::Search, "search"),
    (Deed::Write, "write"),
    (Deed::Fetch, "fetch"),
    (Deed::Other, "other"),
];
const JUDGES: [(Judge, &str); 4] = [
    (Judge::Person, "person"),
    (Judge::Time, "time"),
    (Judge::Rule, "rule"),
    (Judge::End, "end"),
];
const ENDS: [(End, &str); 3] = [
    (End::Done, "done"),
    (End::Stopped, "stopped"),
    (End::Failed, "failed"),
];

pub fn clean_instruction(text: &str) -> Option<&str> {
    let text = text.trim();
    let fits = (1..=MAX_INSTRUCTION).contains(&text.len());
    (fits && is_writing(text)).then_some(text)
}

pub fn is_call(call: &str) -> bool {
    let known = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    (1..=MAX_CALL).contains(&call.len()) && call.bytes().all(known)
}

pub(crate) fn read_instruction(value: &Value) -> Read<String> {
    let text = read_text(value, "text")?;
    let clean = clean_instruction(text).filter(|clean| *clean == text);
    clean.map(str::to_owned).ok_or(Refusal::Invalid)
}

fn read_long(value: &Value, key: &str, longest: usize) -> Read<String> {
    let text = Some(read_text(value, key)?).filter(|text| text.len() <= longest);
    text.map(str::to_owned).ok_or(Refusal::Invalid)
}

pub(crate) fn read_name(value: &Value, key: &str) -> Read<String> {
    let name = read_text(value, key)?;
    let clean = clean_name(name).filter(|clean| *clean == name);
    clean.map(str::to_owned).ok_or(Refusal::Invalid)
}

fn read_call(value: &Value) -> Read<String> {
    let call = Some(read_text(value, "call")?).filter(|call| is_call(call));
    call.map(str::to_owned).ok_or(Refusal::Invalid)
}

pub(crate) fn flag(members: &mut Object, key: &str, on: bool) {
    if on {
        members.insert(key.into(), Value::Bool(true));
    }
}

pub(crate) fn is_on(value: &Value, key: &str) -> Read<bool> {
    Ok(read_flag(value, key)?.unwrap_or(false))
}

impl Model {
    fn encode(&self) -> Value {
        object([("id", text(&self.id)), ("name", text(&self.name))])
    }

    fn decode(value: &Value) -> Read<Self> {
        let id = read_model(value, "id")?.ok_or(Refusal::Invalid)?;
        let name = read_name(value, "name")?;
        Ok(Self { id, name })
    }
}

impl Checkup {
    fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("provider".into(), text(self.provider.name()));
        let told = [
            ("path", &self.path),
            ("version", &self.version),
            ("trouble", &self.trouble),
        ];
        for (key, value) in told {
            if let Some(value) = value {
                members.insert(key.into(), text(value));
            }
        }
        let models = self.models.iter().map(Model::encode).collect();
        members.insert("models".into(), Value::Array(models));
        flag(&mut members, "signed_out", self.signed_out);
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let told = |key: &str| {
            let told = value.get(key).map(|_| read_long(value, key, MAX_DETAIL));
            told.transpose()
        };
        let models = value.get("models").and_then(Value::as_array);
        let models = models.filter(|all| all.len() <= MAX_MODELS);
        let models = models.ok_or(Refusal::Invalid)?.iter().map(Model::decode);
        Ok(Self {
            provider: read_word(value, "provider", &PROVIDERS)?,
            path: told("path")?,
            version: told("version")?,
            models: models.collect::<Read<_>>()?,
            trouble: told("trouble")?,
            signed_out: is_on(value, "signed_out")?,
        })
    }
}

pub(crate) fn encode_checkups(checkups: &[Checkup]) -> Value {
    Value::Array(checkups.iter().map(Checkup::encode).collect())
}

pub(crate) fn decode_checkups(value: &Value) -> Read<Vec<Checkup>> {
    let checkups = value.as_array().ok_or(Refusal::Invalid)?;
    let checkups: Vec<_> = checkups.iter().map(Checkup::decode).collect::<Read<_>>()?;
    let twice = |at: usize, one: &Checkup| {
        let mut before = checkups.iter().take(at);
        before.any(|other| other.provider == one.provider)
    };
    let distinct = !checkups.iter().enumerate().any(|(at, one)| twice(at, one));
    distinct.then_some(checkups).ok_or(Refusal::Invalid)
}

impl Condition {
    pub fn name(&self) -> &'static str {
        word(&CONDITIONS, self)
    }

    pub const fn is_busy(self) -> bool {
        matches!(self, Self::Waiting | Self::Starting | Self::Working)
    }
}

impl Deed {
    pub fn name(&self) -> &'static str {
        word(&DEEDS, self)
    }
}

impl Judge {
    pub fn name(&self) -> &'static str {
        word(&JUDGES, self)
    }
}

impl End {
    pub fn name(&self) -> &'static str {
        word(&ENDS, self)
    }
}

impl Ask {
    pub fn encode(&self) -> Value {
        let mut members = Object::new();
        members.insert("id".into(), number(self.id));
        members.insert("at".into(), number(self.at));
        members.insert("deed".into(), text(word(&DEEDS, &self.deed)));
        members.insert("what".into(), text(&self.what));
        members.insert("detail".into(), text(&self.detail));
        flag(&mut members, "cut", self.cut);
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let what = read_long(value, "what", MAX_ASKED)?;
        Ok(Self {
            id: read_number(value, "id")?,
            at: read_number(value, "at")?,
            deed: read_word(value, "deed", &DEEDS)?,
            detail: read_long(value, "detail", MAX_ASKED - what.len())?,
            what,
            cut: is_on(value, "cut")?,
        })
    }
}

impl Noted {
    fn read(value: &Value) -> Read<Self> {
        let vault = Some(read_text(value, "vault")?).filter(|vault| is_path(vault));
        Ok(Self {
            vault: vault.ok_or(Refusal::Invalid)?.to_owned(),
            path: read_note_path(value)?,
        })
    }
}

impl Past {
    const fn members(self) -> [(&'static str, u64); 6] {
        [
            ("told", self.told),
            ("turned", self.turned),
            ("asked", self.asked),
            ("settled", self.settled),
            ("called", self.called),
            ("returned", self.returned),
        ]
    }

    const fn count(&mut self, act: &Act) {
        let count = match act {
            Act::Told(_) => &mut self.told,
            Act::Turned { .. } => &mut self.turned,
            Act::Asked(_) => &mut self.asked,
            Act::Settled { .. } => &mut self.settled,
            Act::Called { .. } => &mut self.called,
            Act::Returned { .. } => &mut self.returned,
            _ => return,
        };
        *count = count.saturating_add(1);
    }

    fn read(value: Option<&Value>) -> Read<Self> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        let count = |key| read_number(value, key);
        Ok(Self {
            told: count("told")?,
            turned: count("turned")?,
            asked: count("asked")?,
            settled: count("settled")?,
            called: count("called")?,
            returned: count("returned")?,
        })
    }
}

impl Act {
    pub const fn is_command(&self) -> bool {
        matches!(self, Self::Called { .. } | Self::Returned { .. })
    }

    fn is_brief(&self) -> bool {
        let is_brief = |text: &str| text.chars().nth(MAX_BRIEF).is_none();
        match self {
            Self::Told(text) | Self::Called { what: text, .. } | Self::Returned { text, .. } => {
                is_brief(text)
            }
            Self::Asked(ask) => is_brief(&ask.what) && ask.detail.is_empty(),
            Self::Settled { .. } | Self::Turned { .. } => true,
            _ => false,
        }
    }
}

impl Bond {
    pub fn name(&self) -> &'static str {
        word(&BONDS, self)
    }
}

impl Kin {
    pub(crate) fn decode(value: &Value) -> Read<Self> {
        Ok(Self {
            of: read_id(value, "of")?,
            bond: read_word(value, "bond", &BONDS)?,
        })
    }
}

impl Pull {
    pub fn found(at: u64, line: &str) -> Option<Self> {
        let (_, path) = line.split_once(GITHUB)?;
        let mut parts = path.splitn(4, '/');
        let (owner, name) = parts.next().zip(parts.next())?;
        let number = parts
            .next()
            .filter(|kind| *kind == "pull")
            .and(parts.next())?;
        let end = number.find(|c: char| !c.is_ascii_digit());
        let (number, rest) = number.split_at(end.unwrap_or(number.len()));
        let more = |c: char| c.is_alphanumeric() || "/_-".contains(c);
        let number = number.parse().ok().filter(|number| *number > 0)?;
        let repository = format!("{owner}/{name}");
        let known = clean_repository(&repository)?;
        let whole = known == format!("{GITHUB}{repository}.git") && !rest.starts_with(more);
        whole.then_some(Self {
            at,
            repository,
            number,
        })
    }

    pub fn address(&self) -> String {
        format!("{GITHUB}{}/pull/{}", self.repository, self.number)
    }

    pub fn is_same(&self, other: &Self) -> bool {
        self.repository == other.repository && self.number == other.number
    }

    fn encode(&self) -> Value {
        object([("at", number(self.at)), ("address", text(self.address()))])
    }

    fn decode(value: &Value) -> Read<Self> {
        let address = read_text(value, "address")?;
        let pull = Self::found(read_number(value, "at")?, address);
        let pull = pull.filter(|pull| pull.address() == address);
        pull.ok_or(Refusal::Invalid)
    }
}

impl Agent {
    pub fn takes_notes(&self) -> bool {
        self.takes_helpers() && !self.condition.is_busy()
    }

    pub fn takes_helpers(&self) -> bool {
        let helper = self.kin.is_some_and(|kin| kin.bond == Bond::Helper);
        !self.setup.is_plain() && self.setup.organizing.is_none() && !helper
    }

    pub fn is_spent(&self) -> bool {
        self.setup.cap.is_some_and(|cap| self.tokens >= cap)
    }

    pub fn trace(&mut self, moment: Moment) {
        let alike = |old: &Moment| old.act.is_command() == moment.act.is_command();
        if self.trail.iter().filter(|old| alike(old)).count() >= MAX_TRAIL / 2
            && let Some(oldest) = self.trail.iter().position(alike)
        {
            self.past.count(&self.trail.remove(oldest).act);
        }
        self.trail.push(moment);
    }

    pub fn fold(&mut self) {
        for moment in std::mem::take(&mut self.trail) {
            self.past.count(&moment.act);
        }
    }

    pub fn encode(&self) -> Value {
        let mut members = Object::new();
        for (key, value) in [
            ("id", text(self.id.to_string())),
            ("space", text(self.space.to_string())),
            ("title", text(&self.title)),
            ("condition", text(self.condition.name())),
            ("opened", number(self.opened)),
            ("changed", number(self.changed)),
            ("tokens", number(self.tokens)),
        ] {
            members.insert(key.into(), value);
        }
        put_labels(&mut members, &self.labels);
        self.setup.put(&mut members, "choice");
        if let Some(model) = &self.model {
            members.insert("model".into(), text(model));
        }
        if !self.asks.is_empty() {
            let asks = self.asks.iter().map(Ask::encode).collect();
            members.insert("asks".into(), Value::Array(asks));
        }
        if !self.trail.is_empty() {
            let trail = self
                .trail
                .iter()
                .map(|moment| Value::Object(moment.encode()));
            members.insert("trail".into(), Value::Array(trail.collect()));
        }
        if self.past != Past::default() {
            let past = self.past.members().map(|(key, count)| (key, number(count)));
            members.insert("past".into(), object(past));
        }
        flag(&mut members, "archived", self.archived);
        flag(&mut members, "away", self.away);
        if let Some(note) = &self.note {
            let note = object([("vault", text(&note.vault)), ("path", text(&note.path))]);
            members.insert("note".into(), note);
        }
        if !self.pulls.is_empty() {
            let pulls = self.pulls.iter().map(Pull::encode).collect();
            members.insert("pulls".into(), Value::Array(pulls));
        }
        if let Some(Kin { of, bond }) = &self.kin {
            let kin = [("of", text(of.to_string())), ("bond", text(bond.name()))];
            members.insert("kin".into(), object(kin));
        }
        Value::Object(members)
    }

    pub fn decode(value: &Value) -> Option<Self> {
        Self::read(value).ok()
    }

    fn read(value: &Value) -> Read<Self> {
        let asks = match value.get("asks") {
            None => Vec::new(),
            Some(asks) => {
                let asks = asks.as_array().filter(|asks| asks.len() <= MAX_ASKS);
                let asks = asks.ok_or(Refusal::Invalid)?.iter().map(Ask::decode);
                let asks: Vec<Ask> = asks.collect::<Read<_>>()?;
                let mut seen = HashSet::new();
                let distinct = asks.iter().all(|ask| seen.insert(ask.id));
                distinct.then_some(asks).ok_or(Refusal::Invalid)?
            }
        };
        let trail = match value.get("trail") {
            None => Vec::new(),
            Some(trail) => {
                let trail = trail.as_array().filter(|trail| trail.len() <= MAX_TRAIL);
                let trail = trail.ok_or(Refusal::Invalid)?.iter();
                let trail = trail.map(|moment| {
                    let moment = Moment::decode(moment)?;
                    moment.act.is_brief().then_some(moment)
                });
                let trail = trail.collect::<Option<Vec<_>>>().ok_or(Refusal::Invalid)?;
                let commands = trail.iter().filter(|m| m.act.is_command()).count();
                if commands.max(trail.len() - commands) > MAX_TRAIL / 2 {
                    return Err(Refusal::Invalid);
                }
                trail
            }
        };
        let model = value.get("model").map(|_| read_name(value, "model"));
        Ok(Self {
            id: read_id(value, "id")?,
            space: read_id(value, "space")?,
            setup: Setup::read(value, "choice")?,
            title: read_name(value, "title")?,
            labels: read_labels(value)?,
            condition: read_word(value, "condition", &CONDITIONS)?,
            opened: read_number(value, "opened")?,
            changed: read_number(value, "changed")?,
            model: model.transpose()?,
            tokens: read_number(value, "tokens")?,
            asks,
            trail,
            past: Past::read(value.get("past"))?,
            archived: is_on(value, "archived")?,
            away: is_on(value, "away")?,
            note: value.get("note").map(Noted::read).transpose()?,
            pulls: match value.get("pulls") {
                None => Vec::new(),
                Some(pulls) => {
                    let pulls = pulls.as_array().filter(|all| all.len() <= MAX_PULLS);
                    let pulls = pulls.ok_or(Refusal::Invalid)?.iter().map(Pull::decode);
                    pulls.collect::<Read<_>>()?
                }
            },
            kin: value.get("kin").map(Kin::decode).transpose()?,
        })
    }
}

pub(crate) fn encode_agents(agents: &[Agent]) -> Value {
    Value::Array(agents.iter().map(Agent::encode).collect())
}

pub(crate) fn decode_agents(value: &Value) -> Read<Vec<Agent>> {
    let agents = value.as_array().filter(|all| all.len() <= MAX_AGENTS);
    let agents = agents.ok_or(Refusal::Invalid)?.iter().map(Agent::read);
    let agents: Vec<_> = agents.collect::<Read<_>>()?;
    let mut seen = HashSet::new();
    let asks: usize = agents.iter().map(|agent| agent.asks.len()).sum();
    let distinct = agents.iter().all(|agent| seen.insert(agent.id)) && asks <= MAX_ASKS;
    distinct.then_some(agents).ok_or(Refusal::Invalid)
}

impl Act {
    fn encode(&self, members: &mut Object) {
        let mut put = |key: &str, value: Value| {
            members.insert(key.into(), value);
        };
        let kind = match self {
            Self::Told(said) => {
                put("text", text(said));
                "told"
            }
            Self::Said(said) => {
                put("text", text(said));
                "said"
            }
            Self::Thought(said) => {
                put("text", text(said));
                "thought"
            }
            Self::Called { call, deed, what } => {
                put("call", text(call));
                put("deed", text(word(&DEEDS, deed)));
                put("what", text(what));
                "called"
            }
            Self::Returned {
                call,
                text: said,
                failed,
            } => {
                put("call", text(call));
                put("text", text(said));
                put("failed", Value::Bool(*failed));
                "returned"
            }
            Self::Changed {
                call,
                path,
                added,
                removed,
                patch,
            } => {
                put("call", text(call));
                put("path", text(path));
                put("added", number(*added));
                put("removed", number(*removed));
                put("patch", text(patch));
                "changed"
            }
            Self::Asked(ask) => {
                put("ask", ask.encode());
                "asked"
            }
            Self::Settled {
                ask,
                allowed,
                judge,
            } => {
                put("ask", number(*ask));
                put("allowed", Value::Bool(*allowed));
                put("judge", text(word(&JUDGES, judge)));
                "settled"
            }
            Self::Turned {
                end,
                input,
                output,
                took,
            } => {
                put("end", text(word(&ENDS, end)));
                put("input", number(*input));
                put("output", number(*output));
                put("took", number(*took));
                "turned"
            }
            Self::Trouble(said) => {
                put("text", text(said));
                "trouble"
            }
        };
        put("act", text(kind));
    }

    fn decode(value: &Value) -> Read<Self> {
        let said = || read_long(value, "text", MAX_WRITING);
        Ok(match read_text(value, "act")? {
            "told" => Self::Told(said()?),
            "said" => Self::Said(said()?),
            "thought" => Self::Thought(said()?),
            "trouble" => Self::Trouble(said()?),
            "called" => Self::Called {
                call: read_call(value)?,
                deed: read_word(value, "deed", &DEEDS)?,
                what: read_long(value, "what", MAX_DETAIL)?,
            },
            "returned" => Self::Returned {
                call: read_call(value)?,
                text: said()?,
                failed: read_flag(value, "failed")?.ok_or(Refusal::Invalid)?,
            },
            "changed" => Self::Changed {
                call: read_call(value)?,
                path: read_long(value, "path", MAX_DETAIL)?,
                added: read_number(value, "added")?,
                removed: read_number(value, "removed")?,
                patch: read_long(value, "patch", MAX_WRITING)?,
            },
            "asked" => {
                let ask = value.get("ask").ok_or(Refusal::Invalid)?;
                Self::Asked(Ask::decode(ask)?)
            }
            "settled" => Self::Settled {
                ask: read_number(value, "ask")?,
                allowed: read_flag(value, "allowed")?.ok_or(Refusal::Invalid)?,
                judge: read_word(value, "judge", &JUDGES)?,
            },
            "turned" => Self::Turned {
                end: read_word(value, "end", &ENDS)?,
                input: read_number(value, "input")?,
                output: read_number(value, "output")?,
                took: read_number(value, "took")?,
            },
            _ => return Err(Refusal::Invalid),
        })
    }
}

impl Moment {
    pub fn encode(&self) -> Object {
        let mut members = Object::new();
        members.insert("at".into(), number(self.at));
        self.act.encode(&mut members);
        members
    }

    pub fn decode(value: &Value) -> Option<Self> {
        Self::read(value).ok()
    }

    fn read(value: &Value) -> Read<Self> {
        Ok(Self {
            at: read_number(value, "at")?,
            act: Act::decode(value)?,
        })
    }
}

impl Timeline {
    pub(crate) fn encode(&self) -> [(&'static str, Value); 2] {
        let moments = self.moments.iter();
        let moments = moments.map(|moment| Value::Object(moment.encode()));
        [
            ("first", number(self.first)),
            ("moments", Value::Array(moments.collect())),
        ]
    }

    pub(crate) fn decode(value: &Value) -> Read<Self> {
        let moments = value.get("moments").and_then(Value::as_array);
        let moments = moments.filter(|all| all.len() <= MAX_MOMENTS);
        let moments = moments.ok_or(Refusal::Invalid)?.iter().map(Moment::read);
        Ok(Self {
            first: read_number(value, "first")?,
            moments: moments.collect::<Read<_>>()?,
        })
    }
}
