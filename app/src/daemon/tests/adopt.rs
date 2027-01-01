use super::agents::{Desk, LONGEST, follow, order, refused, rests, seen, told};
use super::terminals::{anyone, ghostty, shell};
use super::*;
use crate::daemon::ghostty::Job;
use crate::terminal::work;
use kestrel_base::time::DateTime;
use kestrel_proto::{Act, Condition, MAX_COMMAND, Provider};
use std::io::{BufRead, BufReader};
use std::process::Stdio;

fn record(desk: &Desk, session: &str, told: &[(&str, &str, &str)]) {
    let plain = |ch: char| match ch {
        ch if ch.is_ascii_alphanumeric() => vec![ch],
        ch => vec!['-'; ch.len_utf16()],
    };
    let name: String = desk.folder.chars().flat_map(plain).collect();
    let dir = desk.place.0.join(".claude/projects").join(name);
    fs::create_dir_all(&dir).unwrap();
    let lines = told.iter().map(|(kind, at, text)| {
        let text = format!("[{{\"type\":\"text\",\"text\":\"{text}\"}}]");
        let folder = &desk.folder;
        format!(
            "{{\"type\":\"{kind}\",\"cwd\":\"{folder}\",\"timestamp\":\"{at}\",\"message\":{{\"content\":{text}}}}}\n"
        )
    });
    fs::write(
        dir.join(format!("{session}.jsonl")),
        lines.collect::<String>(),
    )
    .unwrap();
}

fn welcomed(place: &Place) -> String {
    let mut child = Command::new("/usr/bin/nc")
        .arg("-U")
        .arg(socket(&place.0))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mode = Mode::Command;
    let line = request(rpc::Id::Int(1), &Call::Hello { mode });
    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(line.as_bytes()).unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let answer = lines.next().unwrap().unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    answer
}

fn say(id: Id, text: &str) -> Call {
    Call::Say {
        id,
        text: text.to_owned(),
        attached: Vec::new(),
    }
}

#[test]
fn an_agent_goes_to_ghostty_and_comes_back_with_what_was_said() {
    let desk = Desk::new();
    let (hand, asked) = ghostty();
    let daemon = desk.place.start_by(anyone, hand);
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.run(&mut wire, "말해");
    rests(&mut wire, id, Condition::Resting);
    let reopened = wire.ask(Call::Reopen { id });
    let Ok(Reply::Added(terminal)) = reopened else {
        panic!("{reopened:?}")
    };
    let opened = Job::Open {
        id: terminal,
        folder: desk.folder.clone(),
        window: None,
    };
    assert_eq!(asked.recv_timeout(LONGEST), Ok(opened));
    assert!(seen(&mut wire, id).unwrap().away);
    assert_eq!(refused(wire.ask(say(id, "또 말해"))), Refusal::Away);
    assert_eq!(refused(wire.ask(Call::Reopen { id })), Refusal::Working);
    let soon = DateTime::now_utc().unwrap().to_rfc3339().unwrap();
    let soon = soon.replacen("20", "21", 1);
    let heard = [
        ("user", "2026-01-01T00:00:00Z", "옛말"),
        ("user", &*soon, "터미널에서 물음"),
        ("assistant", &*soon, "ghp_0123456789abcdef 답"),
    ];
    record(&desk, "s-1", &heard);
    let went = work(&desk.place.0, terminal, &shell(&desk.place));
    assert_eq!(went, Some(PathBuf::from(&desk.folder)));
    let program = desk.place.0.join(".local/bin/claude");
    let program = program.display();
    let expected = format!("-l\n-i\n-c\nexec \"$@\"\nkestrel\n{program}\n--resume\ns-1\n");
    assert_eq!(desk.read("args"), expected);
    assert!(!seen(&mut wire, id).unwrap().away);
    let acts = follow(&mut wire, id);
    let [.., asked_there, answered_there] = &acts[..] else {
        panic!("{acts:?}")
    };
    assert_eq!(*asked_there, told("터미널에서 물음"));
    assert_eq!(*answered_there, Act::Said("••• 답".into()));
    assert!(!acts.contains(&told("옛말")));
    wire.ask(say(id, "다시 말해")).unwrap();
    rests(&mut wire, id, Condition::Resting);
    assert!(desk.read("args").ends_with("--resume\ns-1\n--\n"));
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    let audit = fs::read_to_string(audit).unwrap();
    assert!(audit.contains("\"act\":\"reopened\""), "{audit}");
    drop(wire);
    daemon.stop();
}

#[test]
fn what_runs_below_a_reopened_agent_is_only_a_tool() {
    let desk = Desk::new();
    let (hand, _asked) = ghostty();
    let daemon = desk.place.start_by(anyone, hand);
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.run(&mut wire, "말해");
    rests(&mut wire, id, Condition::Resting);
    assert!(welcomed(&desk.place).contains("client"));
    let Ok(Reply::Added(terminal)) = wire.ask(Call::Reopen { id }) else {
        panic!()
    };
    desk.ends();
    let mut own = desk.place.join(Mode::Command);
    let start = Instant::now();
    let begun = loop {
        match own.ask(Call::Begin { id: terminal }) {
            Err(Trouble::Refused(Refusal::Working)) if start.elapsed() < LONGEST => {
                thread::sleep(Duration::from_millis(20));
            }
            begun => break begun,
        }
    };
    assert!(matches!(begun, Ok(Reply::Begun { program, .. }) if program.len() == 3));
    assert!(welcomed(&desk.place).contains("tool"));
    let project = list(&mut wire)[0].id;
    let mut leave = || wire.ask(Call::Remove { id: project });
    assert_eq!(refused(leave()), Refusal::Working);
    assert!(welcomed(&desk.place).contains("tool"));
    let code = 0;
    own.ask(Call::Finish { id: terminal, code }).unwrap();
    assert!(welcomed(&desk.place).contains("client"));
    assert_eq!(leave(), Ok(Reply::Done));
    drop((own, wire));
    daemon.stop();
}

#[test]
fn only_a_rested_session_that_ghostty_can_go_on_with_is_reopened() {
    let desk = super::codex::signed();
    let daemon = desk
        .place
        .start_by(anyone, Box::new(|_| Err(Refusal::Absent)));
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let mut reopen = |call: Call, condition: Condition| {
        let Ok(Reply::Added(id)) = wire.ask(call) else {
            panic!()
        };
        rests(&mut wire, id, condition);
        let refusal = refused(wire.ask(Call::Reopen { id }));
        assert!(!seen(&mut wire, id).unwrap().away);
        (id, refusal)
    };
    let codex = order(space, Provider::Codex, None, "말해");
    assert_eq!(reopen(codex, Condition::Resting).1, Refusal::Invalid);
    let claude = |text| order(space, Provider::Claude, None, text);
    let (id, refusal) = reopen(claude("말해"), Condition::Resting);
    assert_eq!(refusal, Refusal::Absent);
    wire.ask(say(id, "버텨")).unwrap();
    assert_eq!(refused(wire.ask(Call::Reopen { id })), Refusal::Working);
    wire.ask(Call::Halt { id }).unwrap();
    drop(wire);
    daemon.stop();
}

#[test]
fn a_session_from_the_command_line_goes_on_as_a_copy() {
    let desk = Desk::new();
    let long = "가".repeat(MAX_COMMAND);
    let words = [
        (
            "user",
            "2026-12-31T00:00:00Z",
            "API_TOKEN=abc123 표를 만들어 줘",
        ),
        ("assistant", "2026-12-31T00:00:05Z", &*long),
    ];
    record(&desk, "c-1", &words);
    record(
        &desk,
        "c-2",
        &[("assistant", "2026-12-31T00:00:00Z", "혼잣말")],
    );
    let daemon = desk
        .place
        .start_by(anyone, Box::new(|_| Err(Refusal::Absent)));
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let find = |wire: &mut Wire| match wire.ask(Call::Sessions { space }) {
        Ok(Reply::Sessions(found)) => found,
        other => panic!("{other:?}"),
    };
    let [found] = &find(&mut wire)[..] else {
        panic!()
    };
    assert_eq!((&*found.id, &*found.title), ("c-1", "API_TOKEN=•••"));
    let adopt = |session: &str| Call::Adopt {
        space,
        session: session.to_owned(),
    };
    assert_eq!(refused(wire.ask(adopt("c-2"))), Refusal::Missing);
    let Ok(Reply::Added(id)) = wire.ask(adopt("c-1")) else {
        panic!()
    };
    let agent = seen(&mut wire, id).unwrap();
    assert_eq!(agent.condition, Condition::Resting);
    let acts = follow(&mut wire, id);
    assert_eq!(acts, [told("API_TOKEN=•••"), Act::Said(long)]);
    assert_eq!(find(&mut wire), []);
    assert_eq!(refused(wire.ask(Call::Reopen { id })), Refusal::Missing);
    for session in ["c-1\n--fork-session", "s-1"] {
        wire.ask(say(id, "말해")).unwrap();
        rests(&mut wire, id, Condition::Resting);
        let args = desk.read("args");
        assert!(
            args.ends_with(&format!("--resume\n{session}\n--\n")),
            "{args}"
        );
        desk.ends();
    }
    drop(wire);
    daemon.stop();
}
