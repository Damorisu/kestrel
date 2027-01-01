use super::{overview, place, trouble};
use crate::Error;
use crate::link::{Trouble, Wire};
use kestrel_base::{id::Id, time::DateTime};
use kestrel_proto::{
    Act, Agent, Call, Condition, Manner, Moment, News, Overview, Provider, Refusal, Reply, Setup,
    Timeline, join_title,
};
use kestrel_ui::is_hidden;
use std::ffi::OsString;
use std::io::Write;

const SHORT: usize = 6;
const ASKING: u8 = 3;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Order {
    pub(crate) text: String,
    pub(crate) profile: Option<String>,
    pub(crate) provider: Option<Provider>,
    pub(crate) model: Option<String>,
    pub(crate) manner: Option<Manner>,
    pub(crate) cap: Option<Option<u64>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Errand {
    Run(Order, OsString),
    Profiles,
    List(OsString),
    Send(String, String),
    Halt(String),
    Shelve(String, bool),
    Describe(String, String, Vec<String>),
    Inspect(String),
    Logs(String, bool),
    Wait(String),
}

pub(super) fn short(id: Id) -> String {
    let mut whole = id.to_string();
    whole.split_off(whole.len() - SHORT)
}

fn find<'a>(seen: &'a Overview, ending: &str) -> Result<&'a Agent, Error> {
    let agents = seen.agents.iter();
    let mut alike = agents.filter(|agent| agent.id.to_string().ends_with(ending));
    match (alike.next(), alike.next()) {
        (Some(agent), None) => Ok(agent),
        (None, _) => Err(Error::Refused(Refusal::Missing)),
        _ => Err(Error::Usage("more than one agent ends like that")),
    }
}

fn condition(agent: &Agent) -> &'static str {
    match agent.condition {
        _ if !agent.asks.is_empty() => "asking",
        _ if agent.away => "away",
        condition => condition.name(),
    }
}

fn outcome(agent: &Agent) -> Option<u8> {
    match agent.condition {
        _ if !agent.asks.is_empty() => Some(ASKING),
        condition if condition.is_busy() => None,
        Condition::Resting => Some(0),
        _ => Some(1),
    }
}

fn plain(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\t' => shown.push_str("    "),
            ch if is_hidden(ch) => shown.push_str(&format!("<U+{:04X}>", u32::from(ch))),
            ch => shown.push(ch),
        }
    }
    shown
}

fn local(at: u64) -> Option<DateTime> {
    DateTime::local((at / 1_000).cast_signed(), 0).ok()
}

fn clock(time: &DateTime) -> String {
    format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second)
}

fn tell(moment: &Moment) -> String {
    let (kind, text) = match &moment.act {
        Act::Told(text) => ("told", text.clone()),
        Act::Said(text) => ("said", text.clone()),
        Act::Thought(text) => ("thought", text.clone()),
        Act::Called { deed, what, .. } => (deed.name(), what.clone()),
        Act::Returned {
            text, failed: true, ..
        } => ("error", text.clone()),
        Act::Returned { text, .. } => ("result", format!("{} lines", text.lines().count())),
        Act::Changed {
            path,
            added,
            removed,
            ..
        } => ("changed", format!("{path} +{added} -{removed}")),
        Act::Asked(ask) => ("asked", format!("{} {}", ask.deed.name(), ask.what)),
        Act::Settled { allowed, judge, .. } => {
            let kind = if *allowed { "allowed" } else { "refused" };
            (kind, judge.name().to_owned())
        }
        Act::Turned {
            end,
            input,
            output,
            took,
        } => {
            let tokens = input.saturating_add(*output);
            (end.name(), format!("{}s {tokens} tokens", took / 1_000))
        }
        Act::Trouble(text) => ("trouble", text.clone()),
    };
    let time = local(moment.at).map_or_else(|| "-".to_owned(), |time| clock(&time));
    let lines: Vec<_> = text.lines().map(plain).collect();
    format!("{time}\t{kind}\t{}", lines.join("\n\t\t"))
}

fn put(out: &mut dyn Write, text: &str) -> Result<(), Error> {
    let written = writeln!(out, "{text}").and_then(|()| out.flush());
    written.map_err(|_| Error::Output("stdout"))
}

fn record(out: &mut dyn Write, next: &mut u64, timeline: &Timeline) -> Result<(), Error> {
    if timeline.first > *next {
        put(out, "…")?;
    }
    let known = next.saturating_sub(timeline.first);
    let known = usize::try_from(known).unwrap_or(usize::MAX);
    for moment in timeline.moments.iter().skip(known) {
        put(out, &tell(moment))?;
    }
    let end = timeline.first + timeline.moments.len() as u64;
    *next = end.max(*next);
    Ok(())
}

fn timeline(wire: &mut Wire, id: Id) -> Result<Timeline, Error> {
    match wire.ask_patiently(Call::Follow { id }).map_err(trouble)? {
        Reply::Timeline(timeline) => Ok(timeline),
        _ => Err(trouble(Trouble::Broken)),
    }
}

fn follow(wire: &mut Wire, out: &mut dyn Write, agent: &Agent) -> Result<(), Error> {
    let (id, mut next, mut busy) = (agent.id, 0, agent.condition.is_busy());
    record(out, &mut next, &timeline(wire, id)?)?;
    while busy {
        match wire.listen().map_err(trouble)? {
            News::Moments(who, timeline) if who == id => record(out, &mut next, &timeline)?,
            News::Overview(seen) => busy = known(&seen, id)?.condition.is_busy(),
            _ => {}
        }
    }
    record(out, &mut next, &timeline(wire, id)?)
}

fn known(seen: &Overview, id: Id) -> Result<&Agent, Error> {
    let agent = seen.agents.iter().find(|agent| agent.id == id);
    agent.ok_or(Error::Refused(Refusal::Missing))
}

fn wait(wire: &mut Wire, mut seen: Overview, id: Id) -> Result<(u8, &'static str), Error> {
    loop {
        let agent = known(&seen, id)?;
        if let Some(code) = outcome(agent) {
            return Ok((code, condition(agent)));
        }
        if let News::Overview(new) = wire.listen().map_err(trouble)? {
            seen = new;
        }
    }
}

fn list(seen: &Overview, folder: &OsString) -> Result<String, Error> {
    let (project, _) = place(seen, folder, false)?;
    let lines = seen.agents.iter().filter_map(|agent| {
        let mut spaces = project.spaces.iter();
        let space = spaces.find(|space| space.id == agent.space && !agent.archived)?;
        Some(format!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            short(agent.id),
            condition(agent),
            agent.setup.provider.name(),
            agent.tokens,
            space.name,
            plain(&join_title(&agent.title, &agent.labels))
        ))
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

fn number(cap: Option<u64>) -> String {
    cap.map(|cap| cap.to_string()).unwrap_or_default()
}

fn dashed(fact: String) -> String {
    if fact.is_empty() {
        "-".to_owned()
    } else {
        fact
    }
}

fn manner(setup: &Setup) -> String {
    if setup.is_plain() {
        "unasked".to_owned()
    } else {
        setup.manner.name().to_owned()
    }
}

fn asks(setup: Setup) -> Result<Setup, Error> {
    if setup.is_plain() {
        Err(Error::Unasked)
    } else {
        Ok(setup)
    }
}

fn profiles(seen: &Overview) -> String {
    let lines = seen.profiles.iter().map(|profile| {
        let setup = &profile.setup;
        let what = setup.command.as_ref().or(setup.model.as_ref());
        let facts = [
            plain(&profile.name),
            setup.provider.name().to_owned(),
            plain(what.map_or("", String::as_str)),
            manner(setup),
            number(setup.cap),
            plain(&profile.note),
        ];
        facts.map(dashed).join("\t")
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn inspect(seen: &Overview, agent: &Agent) -> String {
    let space = seen.projects.iter().find_map(|project| {
        let mut spaces = project.spaces.iter();
        let space = spaces.find(|space| space.id == agent.space)?;
        Some([&project.name, &space.name, &space.path].map(String::clone))
    });
    let [project, space, folder] = space.unwrap_or_else(|| ["-"; 3].map(str::to_owned));
    let day = |at| {
        let time = local(at);
        time.map_or_else(|| "-".to_owned(), |t| format!("{} {}", t.date, clock(&t)))
    };
    let deeds: Vec<_> = agent.asks.iter().map(|ask| ask.deed.name()).collect();
    let setup = &agent.setup;
    let model = agent.model.as_ref().or(setup.model.as_ref());
    let command = setup.command.as_deref().unwrap_or_default();
    let facts = [
        ("agent", agent.id.to_string()),
        ("title", plain(&agent.title)),
        ("labels", agent.labels.join(" ")),
        ("condition", condition(agent).to_owned()),
        ("asks", deeds.join(" ")),
        ("tool", setup.provider.name().to_owned()),
        ("command", plain(command)),
        ("model", model.cloned().unwrap_or_default()),
        ("manner", manner(setup)),
        ("tokens", agent.tokens.to_string()),
        ("cap", number(setup.cap)),
        ("project", project),
        ("space", space),
        ("folder", folder),
        ("opened", day(agent.opened)),
        ("changed", day(agent.changed)),
        (
            "archived",
            if agent.archived { "yes" } else { "no" }.to_owned(),
        ),
    ];
    let facts = facts.map(|(name, fact)| format!("{name}\t{}", dashed(fact)));
    facts.join("\n")
}

fn base(seen: &Overview, profile: Option<&str>) -> Result<Setup, Error> {
    let Some(name) = profile else {
        let agents = seen.agents.iter();
        let agents = agents.filter(|agent| !agent.setup.is_plain());
        let newest = agents.max_by_key(|agent| agent.opened);
        let newest = newest.map(|agent| agent.setup.clone());
        return Ok(newest.unwrap_or(Setup::usual(Provider::Claude)));
    };
    let mut profiles = seen.profiles.iter();
    let profile = profiles.find(|profile| profile.name == name);
    let setup = profile.map(|profile| profile.setup.clone());
    setup.ok_or(Error::Usage("no profile has that name"))
}

fn order(seen: &Overview, order: Order, space: Id) -> Result<Call, Error> {
    let base = base(seen, order.profile.as_deref())?;
    let provider = order.provider.unwrap_or(base.provider);
    let same = provider == base.provider;
    let setup = Setup {
        notes: base.notes,
        provider,
        model: order.model.or(base.model.filter(|_| same)),
        manner: order.manner.unwrap_or(base.manner),
        cap: order.cap.unwrap_or(base.cap),
        command: base.command.filter(|_| same),
        organizing: None,
        helpers: base.helpers && same,
    };
    let text = order.text;
    let setup = asks(setup)?;
    Ok(Call::Run {
        space,
        setup,
        text,
        attached: Vec::new(),
    })
}

pub(crate) fn perform(wire: &mut Wire, errand: Errand, out: &mut dyn Write) -> Result<u8, Error> {
    let seen = overview(wire)?;
    let id = |ending: &str| find(&seen, ending).map(|agent| agent.id);
    let call = match errand {
        Errand::Run(given, folder) => order(&seen, given, place(&seen, &folder, false)?.1.id)?,
        Errand::Send(ending, text) => {
            let agent = find(&seen, &ending)?;
            asks(agent.setup.clone())?;
            Call::Say {
                id: agent.id,
                text,
                attached: Vec::new(),
            }
        }
        Errand::Halt(ending) => Call::Halt { id: id(&ending)? },
        Errand::Shelve(ending, archived) => Call::Shelve {
            id: id(&ending)?,
            archived,
        },
        Errand::Describe(ending, title, labels) => Call::Describe {
            id: id(&ending)?,
            title,
            labels,
        },
        Errand::Profiles => {
            let told = profiles(&seen);
            if !told.is_empty() {
                put(out, &told)?;
            }
            return Ok(0);
        }
        Errand::List(folder) => {
            let told = list(&seen, &folder)?;
            if !told.is_empty() {
                put(out, &told)?;
            }
            return Ok(0);
        }
        Errand::Inspect(ending) => {
            put(out, &inspect(&seen, find(&seen, &ending)?))?;
            return Ok(0);
        }
        Errand::Logs(ending, true) => {
            follow(wire, out, find(&seen, &ending)?)?;
            return Ok(0);
        }
        Errand::Logs(ending, false) => {
            let timeline = timeline(wire, id(&ending)?)?;
            record(out, &mut 0, &timeline)?;
            return Ok(0);
        }
        Errand::Wait(ending) => {
            let id = id(&ending)?;
            let (code, told) = wait(wire, seen, id)?;
            put(out, told)?;
            return Ok(code);
        }
    };
    if let Reply::Added(id) = wire.ask_patiently(call).map_err(trouble)? {
        put(out, &short(id))?;
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_proto::{Past, Profile};

    fn agent(id: &str, provider: Provider, opened: u64) -> Agent {
        Agent {
            id: Id::parse(id).unwrap(),
            space: Id::new().unwrap(),
            setup: Setup {
                model: Some(format!("model-{opened}")),
                cap: Some(opened),
                ..Setup::usual(provider)
            },
            title: "일".to_owned(),
            labels: Vec::new(),
            condition: Condition::Resting,
            opened,
            changed: opened,
            model: None,
            tokens: 0,
            asks: Vec::new(),
            trail: Vec::new(),
            past: Past::default(),
            archived: false,
            away: false,
            note: None,
            pulls: Vec::new(),
            kin: None,
        }
    }

    fn plain_setup() -> Setup {
        Setup {
            command: Some("sh a.sh".to_owned()),
            ..Setup::usual(Provider::Plain)
        }
    }

    fn asked(call: Result<Call, Error>) -> Setup {
        match call {
            Ok(Call::Run { setup, .. }) => setup,
            other => panic!("{other:?}"),
        }
    }

    fn seen() -> Overview {
        Overview {
            agents: vec![
                agent("01MAPER8CM35P5ST1DPYCWDR1C", Provider::Agy, 2),
                agent("01MAPER8CN35P5ST1DPYCWDR1C", Provider::Claude, 1),
                agent("01MAPER8CN35P5ST1DPYCWDR1D", Provider::Claude, 0),
            ],
            ..Overview::default()
        }
    }

    #[test]
    fn an_ending_names_one_agent_or_none() {
        let seen = seen();
        assert_eq!(find(&seen, "DR1D").unwrap().opened, 0);
        assert_eq!(find(&seen, "01MAPER8CN35P5ST1DPYCWDR1C").unwrap().opened, 1);
        let unclear = find(&seen, "CWDR1C");
        assert!(matches!(unclear, Err(Error::Usage(_))), "{unclear:?}");
        let missing = Error::Refused(Refusal::Missing);
        for wrong in ["DR1E", "01MAPER8CM"] {
            assert_eq!(find(&seen, wrong).unwrap_err(), missing);
        }
    }

    #[test]
    fn a_new_agent_starts_as_the_last_one_did() {
        let space = Id::new().unwrap();
        let ask = |seen: &Overview, provider, model: Option<&str>, cap| {
            let given = Order {
                provider,
                model: model.map(str::to_owned),
                cap,
                ..Order::default()
            };
            let setup = asked(order(seen, given, space));
            (setup.provider, setup.model, setup.cap)
        };
        let model = |name: &str| Some(name.to_owned());
        let (claude, agy) = (Provider::Claude, Provider::Agy);
        let none = Overview::default();
        assert_eq!(ask(&none, None, None, None), (claude, None, None));
        let usual = ask(&seen(), None, None, None);
        assert_eq!(usual, (agy, model("model-2"), Some(2)));
        let other = ask(&seen(), Some(claude), None, Some(None));
        assert_eq!(other, (claude, None, None));
        let named = ask(&seen(), Some(agy), Some("m"), Some(Some(9)));
        assert_eq!(named, (agy, model("m"), Some(9)));
        let mut seen = seen();
        seen.agents[0].setup = plain_setup();
        assert_eq!(ask(&seen, None, None, None).1, model("model-1"));
    }

    #[test]
    fn a_profile_is_used_as_it_was_kept_but_for_what_is_named() {
        let space = Id::new().unwrap();
        let review = Setup {
            model: Some("b-2".to_owned()),
            manner: Manner::Reads,
            cap: Some(9),
            ..Setup::usual(Provider::Agy)
        };
        let keep = |name: &str, setup: &Setup| Profile {
            name: name.to_owned(),
            note: String::new(),
            setup: setup.clone(),
        };
        let seen = Overview {
            profiles: vec![keep("검토", &review), keep("둘", &plain_setup())],
            ..seen()
        };
        let ask = |name: &str, given: Order| {
            let profile = Some(name.to_owned());
            order(&seen, Order { profile, ..given }, space)
        };
        assert_eq!(asked(ask("검토", Order::default())), review);
        let unasked = ask("둘", Order::default());
        assert!(matches!(unasked, Err(Error::Unasked)), "{unasked:?}");
        let given = Order {
            manner: Some(Manner::Asks),
            cap: Some(None),
            ..Order::default()
        };
        let mixed = Setup {
            manner: Manner::Asks,
            cap: None,
            ..review.clone()
        };
        assert_eq!(asked(ask("검토", given)), mixed);
        let given = || Order {
            provider: Some(Provider::Claude),
            ..Order::default()
        };
        let moved = Setup {
            provider: Provider::Claude,
            model: None,
            ..review
        };
        assert_eq!(asked(ask("검토", given())), moved);
        assert_eq!(asked(ask("둘", given())), Setup::usual(Provider::Claude));
        let missing = ask("없음", Order::default());
        assert!(matches!(missing, Err(Error::Usage(_))), "{missing:?}");
        assert_eq!(
            profiles(&seen),
            "검토\tagy\tb-2\tread\t9\t-\n둘\tcommand\tsh a.sh\tunasked\t-\t-"
        );
    }

    #[test]
    fn a_failure_is_told_in_full_and_a_success_by_its_length() {
        let returned = |failed| {
            let act = Act::Returned {
                call: "t1".to_owned(),
                text: "하나\n둘".to_owned(),
                failed,
            };
            let told = tell(&Moment { at: 0, act });
            told.split_once('\t').unwrap().1.to_owned()
        };
        assert_eq!(returned(false), "result\t2 lines");
        assert_eq!(returned(true), "error\t하나\n\t\t둘");
    }

    #[test]
    fn a_long_line_is_told_whole() {
        let act = Act::Said("\t가".repeat(16_384));
        let told = tell(&Moment { at: 0, act });
        assert_eq!(told.matches('가').count(), 16_384);
    }

    #[test]
    fn a_moment_never_moves_the_terminal() {
        let said = "하나\u{1b}[2J\r\n둘\t셋\u{202e}";
        let act = Act::Said(said.to_owned());
        let told = tell(&Moment { at: 0, act });
        assert!(!told.contains(['\u{1b}', '\r', '\u{202e}']), "{told:?}");
        assert!(told.contains("\tsaid\t하나"), "{told:?}");
        assert!(told.contains("\n\t\t둘    셋"), "{told:?}");
    }
}
