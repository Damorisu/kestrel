use crate::{
    Call, Read, Refusal, Setup, clean_instruction, clean_name, number, object, read_id,
    read_number, read_text, read_word, text, word,
};
use kestrel_base::{cron::Cron, id::Id};
use kestrel_json::{Object, Value};
use std::collections::HashSet;

pub const MAX_SCHEDULES: usize = 50;
pub const MAX_INTERVAL: u64 = 30 * 86_400_000;
pub const MAX_LIFETIME: u64 = 1830 * 86_400_000;
pub const MAX_RUNS: u32 = 10_000;
pub const MAX_ERROR: usize = 8192;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cadence {
    Cron(String),
    Every(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Space { space: Id, setup: Setup },
    Agent { agent: Id },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleState {
    Active,
    Paused,
    Ended,
}

const STATES: [(ScheduleState, &str); 3] = [
    (ScheduleState::Active, "active"),
    (ScheduleState::Paused, "paused"),
    (ScheduleState::Ended, "ended"),
];

impl ScheduleState {
    pub fn name(&self) -> &'static str {
        word(&STATES, self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    pub id: Id,
    pub name: String,
    pub target: Target,
    pub cadence: Cadence,
    pub text: String,
    pub max_runs: Option<u32>,
    pub expires_at: Option<u64>,
    pub state: ScheduleState,
    pub runs: u32,
    pub failures: u8,
    pub created: u64,
    pub next_at: Option<u64>,
    pub last_at: Option<u64>,
    pub last_agent: Option<Id>,
    pub last_error: Option<String>,
}

impl Cadence {
    pub fn parse(s: &str) -> Option<Self> {
        (s.len() <= 256 && !s.chars().any(char::is_control) && Cron::parse(s).is_ok())
            .then(|| Self::Cron(s.into()))
    }

    pub fn label(&self) -> String {
        match self {
            Self::Cron(s) => s.clone(),
            Self::Every(ms) if ms.is_multiple_of(3600000) => format!("{}h", ms / 3600000),
            Self::Every(ms) if ms.is_multiple_of(60000) => format!("{}m", ms / 60000),
            Self::Every(ms) => format!("{ms}ms"),
        }
    }
}

pub(super) fn fields(
    name: Option<&String>,
    target: &Target,
    cadence: &Cadence,
    instruction: &str,
    max: Option<u32>,
    expires: Option<u64>,
) -> Object {
    let mut m = Object::new();
    if let Some(name) = name {
        m.insert("name".into(), text(name));
    }
    let target = match target {
        Target::Space { space, setup } => {
            let mut t = Object::new();
            t.insert("space".into(), text(space.to_string()));
            setup.put(&mut t, "model");
            Value::Object(t)
        }
        Target::Agent { agent } => object([("agent", text(agent.to_string()))]),
    };
    m.insert("target".into(), target);
    m.insert(
        "cadence".into(),
        match cadence {
            Cadence::Cron(s) => object([("cron", text(s))]),
            Cadence::Every(ms) => object([("every", number(*ms))]),
        },
    );
    m.insert("text".into(), text(instruction));
    for (key, n) in [("max_runs", max.map(u64::from)), ("expires_at", expires)] {
        if let Some(n) = n {
            m.insert(key.into(), number(n));
        }
    }
    m
}

fn optional(v: &Value, k: &str) -> Read<Option<u64>> {
    v.get(k).map(|_| read_number(v, k)).transpose()
}

pub(super) fn add(v: &Value) -> Read<Call> {
    let bad = Refusal::Invalid;
    let t = v.get("target").ok_or(bad)?;
    let c = v.get("cadence").ok_or(bad)?;
    let target = match (t.get("space"), t.get("agent")) {
        (Some(_), None) => {
            let setup = Setup::read(t, "model")?;
            if setup.is_plain() || setup.cap.is_none() {
                return Err(bad);
            }
            Target::Space {
                space: read_id(t, "space")?,
                setup,
            }
        }
        (None, Some(_)) => Target::Agent {
            agent: read_id(t, "agent")?,
        },
        _ => return Err(bad),
    };
    let cadence = match (c.get("cron"), optional(c, "every")?) {
        (Some(_), None) => Cadence::parse(read_text(c, "cron")?).ok_or(bad)?,
        (None, Some(ms @ 60000..=MAX_INTERVAL)) if matches!(target, Target::Agent { .. }) => {
            Cadence::Every(ms)
        }
        _ => return Err(bad),
    };
    let name = v.get("name").map(|_| read_text(v, "name")).transpose()?;
    let instruction = read_text(v, "text")?;
    let max = optional(v, "max_runs")?;
    if name.is_some_and(|n| clean_name(n) != Some(n))
        || clean_instruction(instruction) != Some(instruction)
        || max.is_some_and(|n| !(1..=u64::from(MAX_RUNS)).contains(&n))
    {
        return Err(bad);
    }
    Ok(Call::ScheduleAdd {
        name: name.map(String::from),
        target,
        cadence,
        text: instruction.into(),
        max_runs: max.map(|n| n as u32),
        expires_at: optional(v, "expires_at")?,
    })
}

fn encode(s: &Schedule) -> Value {
    let mut m = fields(
        Some(&s.name),
        &s.target,
        &s.cadence,
        &s.text,
        s.max_runs,
        s.expires_at,
    );
    m.insert("id".into(), text(s.id.to_string()));
    m.insert("state".into(), text(s.state.name()));
    for (key, n) in [
        ("runs", Some(s.runs.into())),
        ("failures", Some(s.failures.into())),
        ("created", Some(s.created)),
        ("next_at", s.next_at),
        ("last_at", s.last_at),
    ] {
        if let Some(n) = n {
            m.insert(key.into(), number(n));
        }
    }
    if let Some(id) = s.last_agent {
        m.insert("last_agent".into(), text(id.to_string()));
    }
    if let Some(error) = &s.last_error {
        m.insert("last_error".into(), text(error));
    }
    Value::Object(m)
}

fn decode(v: &Value) -> Read<Schedule> {
    let bad = Refusal::Invalid;
    let Call::ScheduleAdd {
        name: Some(name),
        target,
        cadence,
        text,
        max_runs,
        expires_at,
    } = add(v)?
    else {
        return Err(bad);
    };
    let state = read_word(v, "state", &STATES)?;
    let next_at = optional(v, "next_at")?;
    let created = read_number(v, "created")?;
    let runs = read_number(v, "runs")?.try_into().map_err(|_| bad)?;
    let last_error = v
        .get("last_error")
        .map(|_| read_text(v, "last_error"))
        .transpose()?;
    if (state == ScheduleState::Active) != next_at.is_some()
        || last_error
            .is_some_and(|e| e.len() > MAX_ERROR || e.chars().any(crate::project::is_hidden))
        || expires_at.is_some_and(|e| {
            e <= created || e - created > MAX_LIFETIME || next_at.is_some_and(|n| n > e)
        })
        || max_runs.is_some_and(|m| runs > m || runs == m && state != ScheduleState::Ended)
    {
        return Err(bad);
    }
    Ok(Schedule {
        id: read_id(v, "id")?,
        name,
        target,
        cadence,
        text,
        max_runs,
        expires_at,
        state,
        runs,
        failures: read_number(v, "failures")?.try_into().map_err(|_| bad)?,
        created,
        next_at,
        last_at: optional(v, "last_at")?,
        last_agent: v
            .get("last_agent")
            .map(|_| read_id(v, "last_agent"))
            .transpose()?,
        last_error: last_error.map(String::from),
    })
}

pub fn encode_schedules(all: &[Schedule]) -> Value {
    Value::Array(all.iter().map(encode).collect())
}

pub fn decode_schedules(v: &Value) -> Option<Vec<Schedule>> {
    let list = v.as_array()?;
    if list.len() > MAX_SCHEDULES {
        return None;
    }
    let mut ids = HashSet::new();
    let mut active = HashSet::new();
    list.iter()
        .map(|v| {
            let s = decode(v).ok()?;
            if s.state == ScheduleState::Active
                && let Target::Agent { agent } = s.target
                && !active.insert(agent)
            {
                return None;
            }
            ids.insert(s.id).then_some(s)
        })
        .collect()
}
