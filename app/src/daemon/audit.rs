use super::store::append;
use kestrel_json::{Number, Object, Value, to_string};
use kestrel_proto::{Act, Agent, Ask, Judge, Manner, Moment};
use kestrel_sys::fs::Dir;

pub(super) const FOLDER: &str = "audit";
const FILES: [&str; 2] = ["decisions.jsonl", "decisions.old.jsonl"];

pub(super) enum Decision<'a> {
    Settled(&'a Ask, bool, Judge, &'a str),
    Capped(Option<u64>),
    Adapted(Manner),
    Launched(&'a str),
    Expelled(&'a str),
    Erased,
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
        Decision::Erased => begin("erased", at),
    };
    line.insert("agent".into(), text(&agent.id.to_string()));
    line.insert("space".into(), text(&agent.space.to_string()));
    line.insert("provider".into(), text(agent.setup.provider.name()));
    let line = to_string(&Value::Object(line)).ok()?;
    append(dir, FILES, format!("{line}\n").as_bytes())
}
