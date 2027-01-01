use crate::{
    Call, Read, Refusal, Setup,
    agent::{read_instruction, read_name},
    number, object, read_id, read_number, read_text, read_word, text, word,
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
    pub fn parse(expression: &str) -> Option<Self> {
        (expression.len() <= 256
            && !expression.chars().any(char::is_control)
            && Cron::parse(expression).is_ok())
        .then(|| Self::Cron(expression.into()))
    }

    pub fn label(&self) -> String {
        match self {
            Self::Cron(expression) => expression.clone(),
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
    let mut members = Object::new();
    if let Some(name) = name {
        members.insert("name".into(), text(name));
    }
    let target = match target {
        Target::Space { space, setup } => {
            let mut target_fields = Object::new();
            target_fields.insert("space".into(), text(space.to_string()));
            setup.put(&mut target_fields, "model");
            Value::Object(target_fields)
        }
        Target::Agent { agent } => object([("agent", text(agent.to_string()))]),
    };
    members.insert("target".into(), target);
    members.insert(
        "cadence".into(),
        match cadence {
            Cadence::Cron(expression) => object([("cron", text(expression))]),
            Cadence::Every(ms) => object([("every", number(*ms))]),
        },
    );
    members.insert("text".into(), text(instruction));
    for (key, amount) in [("max_runs", max.map(u64::from)), ("expires_at", expires)] {
        if let Some(amount) = amount {
            members.insert(key.into(), number(amount));
        }
    }
    members
}

fn optional(value: &Value, key: &str) -> Read<Option<u64>> {
    value.get(key).map(|_| read_number(value, key)).transpose()
}

pub(super) fn add(value: &Value) -> Read<Call> {
    let bad = Refusal::Invalid;
    let target_fields = value.get("target").ok_or(bad)?;
    let cadence_fields = value.get("cadence").ok_or(bad)?;
    let target = match (target_fields.get("space"), target_fields.get("agent")) {
        (Some(_), None) => {
            let setup = Setup::read(target_fields, "model")?;
            if setup.is_plain() || setup.cap.is_none() {
                return Err(bad);
            }
            Target::Space {
                space: read_id(target_fields, "space")?,
                setup,
            }
        }
        (None, Some(_)) => Target::Agent {
            agent: read_id(target_fields, "agent")?,
        },
        _ => return Err(bad),
    };
    let cadence = match (
        cadence_fields.get("cron"),
        optional(cadence_fields, "every")?,
    ) {
        (Some(_), None) => Cadence::parse(read_text(cadence_fields, "cron")?).ok_or(bad)?,
        (None, Some(ms @ 60000..=MAX_INTERVAL)) if matches!(target, Target::Agent { .. }) => {
            Cadence::Every(ms)
        }
        _ => return Err(bad),
    };
    let name = value
        .get("name")
        .map(|_| read_name(value, "name"))
        .transpose()?;
    let instruction = read_instruction(value)?;
    let max = optional(value, "max_runs")?;
    if max.is_some_and(|count| !(1..=u64::from(MAX_RUNS)).contains(&count)) {
        return Err(bad);
    }
    Ok(Call::ScheduleAdd {
        name,
        target,
        cadence,
        text: instruction,
        max_runs: max.map(|count| count as u32),
        expires_at: optional(value, "expires_at")?,
    })
}

impl Schedule {
    fn encode(&self) -> Value {
        let mut members = fields(
            Some(&self.name),
            &self.target,
            &self.cadence,
            &self.text,
            self.max_runs,
            self.expires_at,
        );
        members.insert("id".into(), text(self.id.to_string()));
        members.insert("state".into(), text(self.state.name()));
        for (key, amount) in [
            ("runs", Some(self.runs.into())),
            ("failures", Some(self.failures.into())),
            ("created", Some(self.created)),
            ("next_at", self.next_at),
            ("last_at", self.last_at),
        ] {
            if let Some(amount) = amount {
                members.insert(key.into(), number(amount));
            }
        }
        if let Some(id) = self.last_agent {
            members.insert("last_agent".into(), text(id.to_string()));
        }
        if let Some(error) = &self.last_error {
            members.insert("last_error".into(), text(error));
        }
        Value::Object(members)
    }

    fn decode(value: &Value) -> Read<Self> {
        let bad = Refusal::Invalid;
        let Call::ScheduleAdd {
            name: Some(name),
            target,
            cadence,
            text,
            max_runs,
            expires_at,
        } = add(value)?
        else {
            return Err(bad);
        };
        let state = read_word(value, "state", &STATES)?;
        let next_at = optional(value, "next_at")?;
        let created = read_number(value, "created")?;
        let runs = read_number(value, "runs")?.try_into().map_err(|_| bad)?;
        let last_error = value
            .get("last_error")
            .map(|_| read_text(value, "last_error"))
            .transpose()?;
        if (state == ScheduleState::Active) != next_at.is_some()
            || last_error.is_some_and(|error| {
                error.len() > MAX_ERROR || error.chars().any(crate::project::is_hidden)
            })
            || expires_at.is_some_and(|expiry| {
                expiry <= created
                    || expiry - created > MAX_LIFETIME
                    || next_at.is_some_and(|next| next > expiry)
            })
            || max_runs
                .is_some_and(|limit| runs > limit || runs == limit && state != ScheduleState::Ended)
        {
            return Err(bad);
        }
        Ok(Schedule {
            id: read_id(value, "id")?,
            name,
            target,
            cadence,
            text,
            max_runs,
            expires_at,
            state,
            runs,
            failures: read_number(value, "failures")?
                .try_into()
                .map_err(|_| bad)?,
            created,
            next_at,
            last_at: optional(value, "last_at")?,
            last_agent: value
                .get("last_agent")
                .map(|_| read_id(value, "last_agent"))
                .transpose()?,
            last_error: last_error.map(String::from),
        })
    }
}

pub fn encode_schedules(all: &[Schedule]) -> Value {
    Value::Array(all.iter().map(Schedule::encode).collect())
}

pub fn decode_schedules(value: &Value) -> Option<Vec<Schedule>> {
    let list = value.as_array()?;
    if list.len() > MAX_SCHEDULES {
        return None;
    }
    let mut ids = HashSet::new();
    let mut active = HashSet::new();
    list.iter()
        .map(|value| {
            let schedule = Schedule::decode(value).ok()?;
            if schedule.state == ScheduleState::Active
                && let Target::Agent { agent } = schedule.target
                && !active.insert(agent)
            {
                return None;
            }
            ids.insert(schedule.id).then_some(schedule)
        })
        .collect()
}
