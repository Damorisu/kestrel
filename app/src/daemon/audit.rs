use super::store::append;
use kestrel_base::id::Id;
use kestrel_json::{Number, Object, Value, to_string};
use kestrel_proto::{Act, Agent, Ask, Judge, Judged, Manner, Moment, Organized};
use kestrel_sys::fs::Dir;

pub(super) const FOLDER: &str = "audit";
const FILES: [&str; 2] = ["decisions.jsonl", "decisions.old.jsonl"];

pub(super) enum Decision<'a> {
    Settled(&'a Ask, bool, Judge, &'a str),
    Capped(Option<u64>),
    Adapted(Manner),
    Launched(&'a str),
    Expelled(&'a str),
    Notes(Option<kestrel_proto::Notes>),
    Erased,
    Helpers(bool),
    Spawned(&'a str, u64),
    Reopened,
}

fn text(text: &str) -> Value {
    Value::String(text.to_owned())
}

fn number(number: u64) -> Value {
    Value::Number(Number::from_u64(number))
}

fn begin(act: &str, at: u64) -> Object {
    let mut line = Object::new();
    line.insert("at".into(), number(at));
    line.insert("act".into(), text(act));
    line
}

pub(super) fn record(dir: &Dir, agent: &Agent, decision: &Decision, at: u64) -> Option<()> {
    let mut line = match decision {
        Decision::Settled(ask, allowed, judge, why) => {
            let act = Act::Settled {
                ask: ask.id,
                allowed: *allowed,
                judge: *judge,
            };
            let mut line = Moment { at, act }.encode();
            line.insert("ask".into(), ask.encode());
            line.insert("why".into(), text(why));
            line
        }
        Decision::Capped(cap) => {
            let mut line = begin("capped", at);
            line.insert("cap".into(), cap.map_or(Value::Null, number));
            line
        }
        Decision::Adapted(manner) => {
            let mut line = begin("adapted", at);
            line.insert("manner".into(), text(manner.name()));
            line
        }
        Decision::Launched(command) => {
            let mut line = begin("launched", at);
            line.insert("command".into(), text(command));
            line
        }
        Decision::Expelled(why) => {
            let mut line = begin("expelled", at);
            line.insert("why".into(), text(why));
            line
        }
        Decision::Notes(notes) => {
            let mut line = begin("notes", at);
            line.insert(
                "notes".into(),
                notes.as_ref().map_or(Value::Null, |n| {
                    let mut value = Object::new();
                    value.insert("vault".into(), text(&n.vault));
                    value.insert("folder".into(), text(&n.folder));
                    value.insert("adds".into(), Value::Bool(n.adds));
                    Value::Object(value)
                }),
            );
            line
        }
        Decision::Erased => begin("erased", at),
        Decision::Reopened => begin("reopened", at),
        Decision::Helpers(allowed) => {
            let mut line = begin("helpers", at);
            line.insert("allowed".into(), Value::Bool(*allowed));
            line
        }
        Decision::Spawned(tool, cap) => {
            let mut line = begin("spawned", at);
            line.insert("tool".into(), text(tool));
            line.insert("cap".into(), number(*cap));
            line
        }
    };
    line.insert("agent".into(), text(&agent.id.to_string()));
    line.insert("space".into(), text(&agent.space.to_string()));
    line.insert("provider".into(), text(agent.setup.provider.name()));
    let line = to_string(&Value::Object(line)).ok()?;
    append(dir, FILES, format!("{line}\n").as_bytes())
}

pub(super) fn confirmed(dir: &Dir, entry: &Organized, digest: &str, at: u64) -> Option<()> {
    let members = [
        ("organized", entry.id.to_string()),
        ("agent", entry.agent.to_string()),
        ("vault", entry.vault.clone()),
        ("digest", digest.to_owned()),
    ];
    settle(dir, "confirmed", members, at)
}

pub(super) fn placed(dir: &Dir, vault: &str, folder: &str, at: u64) -> Option<()> {
    let members = [("vault", vault.to_owned()), ("folder", folder.to_owned())];
    settle(dir, "placed", members, at)
}

pub(super) fn settled(dir: &Dir, judged: &Judged, at: u64) -> Option<()> {
    let members = [
        ("vault", judged.vault.clone()),
        ("path", judged.path.clone()),
        ("item", judged.item.clone()),
        ("digest", judged.digest.clone()),
    ];
    settle(dir, "judged", members, at)
}

pub(super) fn trusted(dir: &Dir, project: Id, digest: &str, at: u64) -> Option<()> {
    let members = [
        ("project", project.to_string()),
        ("digest", digest.to_owned()),
    ];
    settle(dir, "trusted", members, at)
}

fn settle<const N: usize>(
    dir: &Dir,
    act: &str,
    members: [(&str, String); N],
    at: u64,
) -> Option<()> {
    let mut line = begin(act, at);
    for (key, value) in members {
        line.insert(key.into(), Value::String(value));
    }
    let line = to_string(&Value::Object(line)).ok()?;
    append(dir, FILES, format!("{line}\n").as_bytes())
}

#[derive(Default)]
pub(super) struct Refusals {
    last: Option<u64>,
    count: u64,
}

impl Refusals {
    pub(super) fn record(&mut self, dir: &Dir, pid: i32, at: u64, kind: &str) -> Option<()> {
        self.count = self.count.saturating_add(1);
        if self
            .last
            .is_some_and(|last| at.saturating_sub(last) < 60000)
        {
            return None;
        }
        let mut line = begin("refused", at);
        line.insert("count".into(), number(self.count));
        line.insert("kind".into(), text(kind));
        line.insert("pid".into(), number(u64::from(pid.unsigned_abs())));
        let line = to_string(&Value::Object(line)).ok()?;
        append(dir, FILES, format!("{line}\n").as_bytes())?;
        self.last = Some(at);
        self.count = 0;
        Some(())
    }
}

pub(super) fn record_schedule(
    dir: &Dir,
    s: &kestrel_proto::Schedule,
    act: &str,
    at: u64,
) -> Option<()> {
    let mut line = begin(act, at);
    line.insert("schedule".into(), text(&s.id.to_string()));
    line.insert("state".into(), text(s.state.name()));
    line.insert("runs".into(), number(s.runs.into()));
    if let Some(error) = &s.last_error {
        line.insert("why".into(), text(error));
    }
    let line = to_string(&Value::Object(line)).ok()?;
    append(dir, FILES, format!("{line}\n").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::tests::Place;
    #[test]
    fn repeated_refusals_preserve_previous_decisions() {
        let place = Place::new();
        let dir = Dir::open(&place.0).unwrap();
        let previous = b"{\"act\":\"settled\",\"allowed\":true}\n";
        append(&dir, FILES, previous).unwrap();
        let mut refusals = Refusals::default();
        for at in 0..10000 {
            refusals.record(&dir, 123, at, "call");
        }
        refusals.record(&dir, 123, 60000, "call").unwrap();
        let log = std::fs::read_to_string(place.0.join(FILES[0])).unwrap();
        assert!(log.as_bytes().starts_with(previous));
        assert_eq!(log.lines().count(), 3);
        assert!(log.contains("\"count\":10000"));
    }
}
