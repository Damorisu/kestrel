use super::super::guard::barred;
use super::agents::*;
use super::crew::shelve;
use super::*;
use crate::Error;
use crate::cli::agents::{Errand, perform};
use kestrel_proto::{
    Act, Ask, Condition, Deed, End, Judge, MAX_AGENTS, MAX_PROFILES, Manner, Profile, Provider,
    Setup,
};

const PLAIN: &str = include_str!("plain.sh");

fn equipped() -> Desk {
    let desk = Desk::new();
    let program = desk.place.0.join(".local/bin/tool");
    fs::write(&program, PLAIN).unwrap();
    fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
    desk
}

fn plain(command: &str) -> Setup {
    Setup {
        command: Some(command.to_owned()),
        ..Setup::usual(Provider::Plain)
    }
}

fn reads(provider: Provider) -> Setup {
    Setup {
        manner: Manner::Reads,
        ..Setup::usual(provider)
    }
}

fn named(name: &str, setup: Setup) -> Profile {
    Profile {
        name: name.to_owned(),
        note: "쓰는 때".to_owned(),
        setup,
    }
}

fn keep(wire: &mut Wire, profile: &Profile) -> Result<Reply, Trouble> {
    let profile = profile.clone();
    wire.ask(Call::Keep { profile })
}

fn forget(wire: &mut Wire, name: &str) -> Result<Reply, Trouble> {
    let name = name.to_owned();
    wire.ask(Call::Forget { name })
}

fn kept(wire: &mut Wire) -> Vec<Profile> {
    match wire.ask(Call::Watch) {
        Ok(Reply::Overview(overview)) => overview.profiles,
        other => panic!("{other:?}"),
    }
}

fn started(desk: &Desk, wire: &mut Wire, setup: Setup, text: &str) -> Id {
    let space = desk.space(wire);
    match wire.ask(begin(space, setup, text)) {
        Ok(Reply::Added(id)) => id,
        other => panic!("{other:?}"),
    }
}

pub(super) fn audited(desk: &Desk) -> String {
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    fs::read_to_string(audit).unwrap_or_default()
}

fn ends(acts: &[Act]) -> Vec<End> {
    let ends = acts.iter().filter_map(|act| match act {
        Act::Turned { end, .. } => Some(*end),
        _ => None,
    });
    ends.collect()
}

fn said(acts: &[Act]) -> Vec<&str> {
    let said = acts.iter().filter_map(|act| match act {
        Act::Said(text) => Some(text.as_str()),
        _ => None,
    });
    said.collect()
}

#[test]
fn a_profile_is_kept_by_a_window_and_outlives_the_daemon() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let mut client = desk.place.join(Mode::Command);
    let review = Setup {
        model: Some("b-2".to_owned()),
        cap: Some(1_000),
        ..reads(Provider::Agy)
    };
    let (review, tool) = (
        named("검토", review),
        named("도구", plain("tool --by {지시}")),
    );
    assert_eq!(refused(keep(&mut client, &review)), Refusal::Denied);
    for profile in [&review, &tool] {
        assert_eq!(keep(&mut wire, profile), Ok(Reply::Done));
    }
    assert_eq!(kept(&mut client), [review.clone(), tool.clone()]);
    drop((wire, client));
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let mut client = desk.place.join(Mode::Command);
    let changed = named("검토", reads(Provider::Claude));
    assert_eq!(keep(&mut wire, &changed), Ok(Reply::Done));
    assert_eq!(kept(&mut wire), [changed.clone(), tool]);
    assert_eq!(refused(forget(&mut client, "도구")), Refusal::Denied);
    assert_eq!(forget(&mut wire, "도구"), Ok(Reply::Done));
    assert_eq!(refused(forget(&mut wire, "도구")), Refusal::Missing);
    assert_eq!(kept(&mut wire), [changed]);
    let file = desk.place.0.join(".kestrel/config.json");
    let mode = fs::metadata(file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    drop((wire, client));
    daemon.stop();
}

#[test]
fn what_cannot_run_or_holds_a_key_is_never_kept() {
    let desk = equipped();
    let file = desk.place.0.join(".kestrel/config.json");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    for (command, refusal) in [
        ("tool --key=sk-0123456789abcdef0123", Refusal::Invalid),
        ("tool API_TOKEN=abcdef0123456789", Refusal::Invalid),
        ("tool | sh", Refusal::Invalid),
        ("tool $(id)", Refusal::Invalid),
        ("없는것", Refusal::Uninstalled),
        ("./tool", Refusal::Uninstalled),
        ("/bin", Refusal::Uninstalled),
    ] {
        let setup = plain(command);
        let profile = named("하나", setup.clone());
        assert_eq!(refused(keep(&mut wire, &profile)), refusal, "{command}");
        let run = wire.ask(begin(space, setup, "말해"));
        assert_eq!(refused(run), refusal, "{command}");
    }
    let key = "ghp_0123456789abcdef";
    let written = named("하나", plain("tool"));
    let name = key.to_owned();
    let note = format!("TOKEN={key}");
    let setup = Setup {
        model: Some(key.to_owned()),
        ..Setup::usual(Provider::Claude)
    };
    let run = wire.ask(begin(space, setup.clone(), "말해"));
    assert_eq!(refused(run), Refusal::Invalid);
    for profile in [
        Profile {
            name,
            ..written.clone()
        },
        Profile {
            note,
            ..written.clone()
        },
        Profile { setup, ..written },
    ] {
        let kept = keep(&mut wire, &profile);
        assert_eq!(refused(kept), Refusal::Invalid, "{profile:?}");
    }
    assert!(!file.exists() && desk.read("heard").is_empty());
    for number in 0..MAX_PROFILES {
        let profile = named(&number.to_string(), plain("tool"));
        assert_eq!(keep(&mut wire, &profile), Ok(Reply::Done));
    }
    let more = named("더", plain("tool"));
    assert_eq!(refused(keep(&mut wire, &more)), Refusal::Full);
    let same = named("7", plain("tool 다른"));
    assert_eq!(keep(&mut wire, &same), Ok(Reply::Done));
    assert_eq!(kept(&mut wire)[7], same);
    drop(wire);
    daemon.stop();
    fs::write(&file, "{").unwrap();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert_eq!(kept(&mut wire), []);
    assert_eq!(refused(keep(&mut wire, &same)), Refusal::Unsaved);
    assert_eq!(fs::read_to_string(&file).unwrap(), "{");
    drop(wire);
    daemon.stop();
}

#[test]
fn a_command_starts_anew_for_each_instruction() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, plain("tool --by"), "말해\n둘째 줄");
    let agent = rests(&mut wire, id, Condition::Resting);
    assert_eq!((agent.title.as_str(), agent.tokens), ("말해", 0));
    assert_eq!(desk.read("args"), "--by\n--\n");
    assert_eq!(desk.read("heard"), "말해\n둘째 줄 --by\n");
    let acts = follow(&mut wire, id);
    let answer = "알겠습니다\nTOKEN=•••";
    assert_eq!(acts[..2], [told("말해\n둘째 줄"), Act::Said(answer.into())]);
    assert_eq!((acts.len(), ends(&acts)), (3, vec![End::Done]));
    let env = desk.read("env");
    assert!(!env.contains("CLAUDE_CODE"), "{env}");
    assert_eq!(say(&mut wire, id, "말해 또"), Ok(Reply::Done));
    eventually(|| desk.read("heard").contains("또"));
    rests(&mut wire, id, Condition::Resting);
    assert_eq!(ends(&follow(&mut wire, id)), [End::Done, End::Done]);
    let launches = audited(&desk);
    let launched = "\"act\":\"launched\",\"command\":\"tool --by\"";
    assert_eq!(launches.matches(launched).count(), 2, "{launches}");
    drop(wire);
    daemon.stop();
}

#[test]
fn an_instruction_is_one_argument_whatever_it_holds() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let text = "--말해 'a' \"b\" $(touch 뚫림); touch 뚫림\n끝";
    let id = started(&desk, &mut wire, plain("tool -m {지시} -y"), text);
    rests(&mut wire, id, Condition::Resting);
    assert_eq!(desk.read("args"), format!("-m\n{text}\n-y\n--\n"));
    assert_eq!(desk.read("heard"), format!(" -m {text} -y\n"));
    assert!(!Path::new(&desk.folder).join("뚫림").exists());
    drop(wire);
    daemon.stop();
}

#[test]
fn only_a_window_starts_or_tells_a_command() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let mut client = desk.place.join(Mode::Command);
    let space = desk.space(&mut wire);
    let run = client.ask(begin(space, plain("tool"), "말해"));
    assert_eq!(refused(run), Refusal::Denied);
    let id = started(&desk, &mut wire, plain("tool"), "버텨");
    eventually(|| !desk.read("pid").is_empty());
    let agent = rests(&mut wire, id, Condition::Working);
    assert_eq!(refused(say(&mut client, id, "말해")), Refusal::Denied);
    let send = Errand::Send(id.to_string(), "말해".to_owned());
    let sent = perform(&mut client, send, &mut Vec::new());
    assert!(matches!(sent, Err(Error::Unasked)), "{sent:?}");
    assert_eq!(client.ask(Call::Halt { id }), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Stopped);
    desk.ends();
    assert_eq!(refused(say(&mut client, id, "말해")), Refusal::Denied);
    assert_eq!(ends(&follow(&mut wire, id)), [End::Stopped]);
    let cap = Call::Cap { id, cap: Some(9) };
    assert_eq!(refused(wire.ask(cap)), Refusal::Invalid);
    let manner = Manner::Reads;
    let manner = Call::Manner { id, manner };
    assert_eq!(refused(wire.ask(manner)), Refusal::Invalid);
    assert_eq!(agent.setup, plain("tool"));
    drop((wire, client));
    daemon.stop();
}

#[test]
fn a_command_tells_as_it_goes_and_why_it_failed() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, plain("tool"), "천천히");
    let start = Instant::now();
    while !said(&follow(&mut wire, id)).contains(&"하나") {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    let waits = [say(&mut wire, id, "죽어"), say(&mut wire, id, "말해")];
    assert_eq!(waits, [Ok(Reply::Done), Ok(Reply::Done)]);
    desk.mark("continue");
    eventually(|| desk.read("heard").contains("말해"));
    rests(&mut wire, id, Condition::Resting);
    let acts = follow(&mut wire, id);
    let answer = "알겠습니다\nTOKEN=•••";
    assert_eq!(said(&acts), ["하나", "둘", answer]);
    assert_eq!(ends(&acts), [End::Done, End::Failed, End::Done]);
    let trouble = "명령이 실패했습니다 (종료 3)\nboom API_TOKEN=•••";
    let trouble = Act::Trouble(trouble.to_owned());
    assert!(acts.contains(&trouble), "{acts:?}");
    drop(wire);
    daemon.stop();
}

#[test]
fn a_key_is_hidden_even_if_it_is_told_in_pieces() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, plain("tool"), "열쇠");
    rests(&mut wire, id, Condition::Resting);
    assert_eq!(said(&follow(&mut wire, id)), ["•••", "끝"]);
    drop(wire);
    daemon.stop();
}

#[test]
fn a_command_leaves_nothing_of_its_own_running() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    for (text, left) in [("남겨", "left"), ("쥐어", "held")] {
        let id = started(&desk, &mut wire, plain("tool"), text);
        rests(&mut wire, id, Condition::Resting);
        eventually(|| gone(&desk.read(left)));
        assert_eq!(ends(&follow(&mut wire, id)), [End::Done]);
    }
    drop(wire);
    daemon.stop();
}

#[test]
fn an_archived_agent_gives_way_only_to_one_that_begins() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let first = started(&desk, &mut wire, plain("tool"), "말해");
    rests(&mut wire, first, Condition::Resting);
    let space = desk.space(&mut wire);
    let daemon = {
        drop(wire);
        daemon.stop();
        let agents = desk.place.0.join(".kestrel/agents");
        let own = agents.join(first.to_string());
        let kept = fs::read_to_string(own.join("agent.json")).unwrap();
        for _ in 1..MAX_AGENTS {
            let id = Id::new().unwrap().to_string();
            fs::create_dir(agents.join(&id)).unwrap();
            let kept = kept.replace(&first.to_string(), &id);
            fs::write(agents.join(&id).join("agent.json"), kept).unwrap();
        }
        desk.place.start()
    };
    let mut wire = desk.place.join(Mode::Window);
    let mut run = || wire.ask(begin(space, plain("tool"), "말해"));
    assert_eq!(refused(run()), Refusal::Full);
    let mut other = desk.place.join(Mode::Window);
    shelve(&mut other, first);
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    let aside = audit.with_extension("aside");
    fs::rename(&audit, &aside).unwrap();
    fs::create_dir(&audit).unwrap();
    assert_eq!(refused(run()), Refusal::Unsaved);
    assert!(seen(&mut other, first).is_some());
    fs::remove_dir(&audit).unwrap();
    assert!(run().is_ok());
    assert_eq!(seen(&mut other, first), None);
    let own = desk.place.0.join(".kestrel/agents").join(first.to_string());
    assert!(own.join("agent.json").exists());
    assert_eq!(refused(run()), Refusal::Full);
    drop((wire, other));
    daemon.stop();
}

#[test]
fn halting_a_command_drops_what_was_waiting() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, plain("tool"), "버텨");
    eventually(|| !desk.read("pid").is_empty());
    assert_eq!(say(&mut wire, id, "말해"), Ok(Reply::Done));
    assert_eq!(wire.ask(Call::Halt { id }), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Stopped);
    desk.ends();
    thread::sleep(Duration::from_millis(300));
    assert!(!desk.read("heard").contains("말해"));
    assert_eq!(rests(&mut wire, id, Condition::Stopped).id, id);
    drop(wire);
    daemon.stop();
}

#[test]
fn a_halted_command_has_time_to_tidy_up() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, plain("tool"), "정리");
    let start = Instant::now();
    while !said(&follow(&mut wire, id)).contains(&"시작") {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(wire.ask(Call::Halt { id }), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Stopped);
    assert_eq!(desk.read("tidied"), "정리\n");
    drop(wire);
    daemon.stop();
}

#[test]
fn output_beyond_its_limit_is_only_counted() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, plain("tool"), "쏟아");
    rests(&mut wire, id, Condition::Resting);
    let acts = follow(&mut wire, id);
    let texts = said(&acts);
    let (last, shown) = texts.split_last().unwrap();
    let gone = last.strip_prefix("… ").unwrap();
    let gone = gone.strip_suffix("줄 줄임 …").unwrap();
    let lines = shown.iter().map(|text| text.lines().count());
    let size = shown.iter().map(|text| text.len());
    let gone = gone.parse::<usize>().unwrap();
    assert_eq!(lines.sum::<usize>() + gone, 70_001);
    assert!(size.sum::<usize>() <= 1 << 20);
    drop(wire);
    daemon.stop();
}

#[test]
fn a_command_that_cannot_be_written_down_does_not_run() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    fs::create_dir(&audit).unwrap();
    let run = wire.ask(begin(space, plain("tool"), "말해"));
    assert_eq!(refused(run), Refusal::Unsaved);
    thread::sleep(Duration::from_millis(200));
    assert!(desk.read("heard").is_empty());
    drop(wire);
    daemon.stop();
}

#[test]
fn a_reader_only_looks() {
    let home = Path::new("/홈");
    for provider in Provider::ALL {
        for (deed, refused) in [
            (Deed::Run, true),
            (Deed::Write, true),
            (Deed::Other, true),
            (Deed::Read, false),
            (Deed::Search, false),
            (Deed::Fetch, false),
        ] {
            let ask = Ask {
                id: 1,
                at: 1,
                deed,
                what: "a.txt".to_owned(),
                detail: String::new(),
                cut: false,
            };
            let barred = barred(&reads(provider), &ask, "/홈/일", home);
            assert_eq!(barred.is_some(), refused, "{deed:?}");
        }
    }
}

#[test]
fn a_reader_is_refused_every_change_without_a_question() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = started(&desk, &mut wire, reads(Provider::Claude), "물어");
    let agent = rests(&mut wire, id, Condition::Resting);
    assert!(agent.asks.is_empty());
    let args = desk.read("args");
    let tools = "--tools\nRead,Grep,Glob,WebFetch,WebSearch\n";
    assert!(args.contains(tools), "{args}");
    let acts = follow(&mut wire, id);
    let ruled = acts.iter().any(|act| {
        let ruled = Judge::Rule;
        matches!(act, Act::Settled { allowed: false, judge, .. } if *judge == ruled)
    });
    let told = |act: &Act| matches!(act, Act::Trouble(why) if why.contains("읽기만"));
    assert!(ruled && acts.iter().any(told), "{acts:?}");
    assert!(desk.read("heard").contains(r#""behavior":"deny""#));
    assert!(audited(&desk).contains("읽기만"));
    fs::write(Path::new(&desk.folder).join("greedy"), "").unwrap();
    let id = started(&desk, &mut wire, reads(Provider::Claude), "말해");
    rests(&mut wire, id, Condition::Failed);
    let acts = follow(&mut wire, id);
    assert!(said(&acts).is_empty(), "{acts:?}");
    drop(wire);
    daemon.stop();
}

#[test]
fn a_manner_is_changed_by_a_window_and_only_at_rest() {
    let desk = equipped();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let mut client = desk.place.join(Mode::Command);
    let id = started(&desk, &mut wire, Setup::usual(Provider::Claude), "버텨");
    let to = |manner| Call::Manner { id, manner };
    until(&mut wire, id, |agent| agent.model.is_some());
    assert_eq!(refused(wire.ask(to(Manner::Reads))), Refusal::Working);
    assert_eq!(wire.ask(to(Manner::Asks)), Ok(Reply::Done));
    assert_eq!(wire.ask(Call::Halt { id }), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Stopped);
    assert_eq!(refused(client.ask(to(Manner::Reads))), Refusal::Denied);
    assert_eq!(audited(&desk), "");
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    fs::create_dir(&audit).unwrap();
    assert_eq!(refused(wire.ask(to(Manner::Reads))), Refusal::Unsaved);
    let agent = seen(&mut wire, id).unwrap();
    assert_eq!(agent.setup.manner, Manner::Asks);
    fs::remove_dir(&audit).unwrap();
    assert_eq!(wire.ask(to(Manner::Reads)), Ok(Reply::Done));
    let adapted = "\"act\":\"adapted\",\"manner\":\"read\"";
    assert_eq!(audited(&desk).matches(adapted).count(), 1);
    assert_eq!(say(&mut wire, id, "물어"), Ok(Reply::Done));
    eventually(|| desk.read("heard").contains("deny"));
    let agent = rests(&mut wire, id, Condition::Resting);
    assert_eq!(agent.setup.manner, Manner::Reads);
    let args = desk.read("args");
    let runs: Vec<_> = args.split("--\n").collect();
    assert!(!runs[0].contains("--tools\nRead,Grep,Glob,WebFetch,WebSearch\n"));
    assert!(runs[1].contains("--tools\nRead,Grep,Glob,WebFetch,WebSearch\n"));
    assert!(runs[1].contains("--resume\ns-1\n"), "{args}");
    drop((wire, client));
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let agent = seen(&mut wire, id).unwrap();
    assert_eq!(agent.setup.manner, Manner::Reads);
    drop(wire);
    daemon.stop();
}
