use kestrel_agent::{Answer, Heard};
use kestrel_json::{Value, parse, to_string};
use kestrel_proto::{Access, Act, Ask, Deed, End, Grant, Manner};

pub const NOTE_CASES: [(&str, &str, bool, Manner, bool); 9] = [
    ("kestrel", "read_note", false, Manner::Reads, true),
    ("kestrel", "append_to_note", true, Manner::Asks, true),
    ("kestrel", "append_to_note", false, Manner::Asks, false),
    ("kestrel", "append_to_note", true, Manner::Reads, false),
    ("kestrel", "read_notE", true, Manner::Asks, false),
    ("kestreL", "read_note", true, Manner::Asks, false),
    ("kestrel", "list_agents", false, Manner::Reads, true),
    ("kestrel", "list_notes", false, Manner::Asks, true),
    ("kestrel", "search_notes", false, Manner::Reads, true),
];

pub fn value(text: &str) -> Value {
    parse(text.as_bytes()).unwrap()
}

pub fn replied(answer: Option<Answer>) -> Option<String> {
    match answer? {
        Answer::Reply(reply) => to_string(&reply).ok(),
        Answer::Run(command) => panic!("{command}"),
    }
}

pub fn sent(heard: &[Heard]) -> Vec<String> {
    let replies = heard.iter().filter_map(|heard| match heard {
        Heard::Reply(reply) => Some(to_string(reply).unwrap()),
        _ => None,
    });
    replies.collect()
}

pub fn turned(end: End, input: u64, output: u64, took: u64) -> Heard {
    Heard::Act(Act::Turned {
        end,
        input,
        output,
        took,
    })
}

pub fn ask(id: u64, deed: Deed, what: &str, detail: &str) -> Heard {
    Heard::Ask(Ask {
        id,
        at: 5,
        deed,
        what: what.into(),
        detail: detail.into(),
        cut: false,
    })
}

pub fn called(call: &str, deed: Deed, what: &str) -> Heard {
    Heard::Act(Act::Called {
        call: call.into(),
        deed,
        what: what.into(),
    })
}

pub fn returned(call: &str, text: &str, failed: bool) -> Heard {
    Heard::Act(Act::Returned {
        call: call.into(),
        text: text.into(),
        failed,
    })
}

pub fn changed(call: &str, added: u64, removed: u64, patch: &str) -> Heard {
    Heard::Act(Act::Changed {
        call: call.into(),
        path: "/합성/a.txt".into(),
        added,
        removed,
        patch: patch.into(),
    })
}

fn is_quiet(key: &str, member: &Value) -> bool {
    match key {
        "run_in_background" => *member == Value::Bool(false),
        "replace_all" | "IsDaemon" | "Overwrite" | "Append" => matches!(member, Value::Bool(_)),
        "WaitMsBeforeAsync" | "NotificationTimeoutSeconds" => matches!(member, Value::Number(_)),
        _ => false,
    }
}

pub fn is_told(value: &Value, shown: &str) -> bool {
    match value {
        Value::String(text) => {
            let quoted = to_string(value).unwrap();
            let mut lines = text.split('\n');
            shown.contains(&quoted) || lines.all(|line| shown.contains(line))
        }
        Value::Array(items) => items.iter().all(|item| is_told(item, shown)),
        Value::Object(members) => members.iter().all(|(key, member)| match member {
            _ if is_quiet(key, member) => true,
            Value::Bool(_) | Value::Number(_) => {
                let key = to_string(&Value::String(key.to_owned())).unwrap();
                shown.contains(&format!("{key}: {}", to_string(member).unwrap()))
            }
            _ => is_told(member, shown),
        }),
        _ => shown.contains(&to_string(value).unwrap()),
    }
}

pub enum Event {
    Start,
    Ask(u64),
    Cancel(u64),
    Finish,
    Turn,
}

pub fn shuffled<A: kestrel_agent::Adapter>(
    provider: kestrel_proto::Provider,
    runs_outside: bool,
    new: fn() -> A,
    message: impl Fn(Event, &str) -> String,
) {
    use kestrel_proto::Provider;
    let mut rng = kestrel_base::rng::Rng::from_seed(5261);
    let is_codex = provider == Provider::Codex;
    for _ in 0..500 {
        let mut agent = new();
        let mut open = [None; 3];
        let mut tried = [false; 3];
        let mut barred = [false; 3];
        let mut pending = std::collections::BTreeMap::<u64, (usize, u64)>::new();
        let mut running = std::collections::BTreeMap::new();
        let mut next = 7;
        let mut turn = true;
        for request in 100..140 {
            let index = rng.below(3) as usize;
            let id = format!("c-{index}");
            let ask = rng.below(next - 6) + 7;
            let mut send = |event| {
                agent
                    .hear(&value(&message(event, &id)), 5, &|_| {
                        kestrel_agent::Verdict::Pass
                    })
                    .unwrap()
            };
            let mut before = pending.clone();
            let heard = match rng.below(12) {
                0 | 1 => {
                    if turn || !is_codex {
                        open[index].get_or_insert(true);
                    }
                    send(Event::Start)
                }
                2..=5 => {
                    if !is_codex {
                        open[index].get_or_insert(true);
                    }
                    let heard = send(Event::Ask(request));
                    let again = runs_outside && tried[index];
                    let fits = *open[index].get_or_insert(false) && !again;
                    barred[index] = true;
                    if fits && pending.len() < kestrel_proto::MAX_ASKS {
                        tried[index] = true;
                        assert!(
                            heard
                                .iter()
                                .any(|h| matches!(h,Heard::Ask(a) if a.id==next))
                        );
                        pending.insert(next, (index, request));
                        next += 1;
                    } else {
                        assert!(matches!(
                            &heard[..],
                            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
                        ));
                    }
                    heard
                }
                6 => {
                    let allowed = rng.chance(1, 2);
                    let answer = agent.settle(ask, allowed, "");
                    before.remove(&ask);
                    let held = pending.remove(&ask);
                    assert_eq!(answer.is_some(), held.is_some());
                    if let Some((i, _)) = held {
                        barred[i] = !allowed || pending.values().any(|(j, _)| *j == i);
                    }
                    if let Some((i, _)) = held
                        && allowed
                        && runs_outside
                    {
                        assert!(matches!(answer, Some(Answer::Run(_))));
                        running.insert(ask, i);
                    }
                    Vec::new()
                }
                7 if provider != Provider::Agy => {
                    let request = pending.remove(&ask).map_or(request, |(_, r)| r);
                    send(Event::Cancel(request))
                }
                8 if open[index].is_some() => {
                    open[index] = Some(false);
                    send(Event::Finish)
                }
                9 if turn => {
                    turn = false;
                    if provider != Provider::Claude {
                        pending.clear();
                        let stays = |i| running.values().any(|v| *v == i);
                        let lasts = is_codex && !runs_outside;
                        for (i, state) in open.iter_mut().enumerate() {
                            if *state == Some(true) && (!lasts || barred[i]) && !stays(i) {
                                *state = Some(false);
                            }
                        }
                    }
                    send(Event::Turn)
                }
                10 => {
                    agent.stop();
                    Vec::new()
                }
                _ => {
                    if let Some(i) = running.remove(&ask) {
                        open[i] = Some(false);
                    }
                    agent.report(ask, "ok", Some(0), 6)
                }
            };
            pending.retain(|_, (i, _)| open[*i] == Some(true));
            let gone: Vec<_> = heard
                .iter()
                .filter_map(|h| {
                    if let Heard::Withdrawn(n) = h {
                        Some(*n)
                    } else {
                        None
                    }
                })
                .collect();
            let expected: Vec<_> = before
                .keys()
                .copied()
                .filter(|n| !pending.contains_key(n))
                .collect();
            for n in 7..=next {
                if !pending.contains_key(&n) {
                    assert_eq!(agent.settle(n, true, ""), None);
                }
            }
            assert_eq!(gone, expected);
        }
    }
}

pub fn granted(adds: bool, manner: Manner) -> Grant {
    let adds = adds && manner != Manner::Reads;
    Grant::from(if adds { Access::Adds } else { Access::Reads })
}
