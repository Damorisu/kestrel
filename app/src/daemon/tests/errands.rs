use super::agents::Desk;
use super::*;
use crate::Error;
use crate::cli::agents::{Errand, Order, perform};
use kestrel_proto::News;
use std::ffi::OsString;

fn say(wire: &mut Wire, errand: Errand) -> (u8, String) {
    let mut told = Vec::new();
    let code = perform(wire, errand, &mut told).unwrap();
    (code, String::from_utf8(told).unwrap())
}

fn run(desk: &Desk, wire: &mut Wire, text: &str) -> String {
    let order = Order {
        text: text.to_owned(),
        ..Order::default()
    };
    let (code, name) = say(wire, Errand::Run(order, OsString::from(&desk.folder)));
    assert_eq!((code, name.len()), (0, 7), "{name}");
    name.trim_end().to_owned()
}

fn kinds(told: &str) -> Vec<&str> {
    let kinds = told.lines().filter_map(|line| line.split('\t').nth(1));
    kinds.filter(|kind| !kind.is_empty()).collect()
}

#[test]
fn an_agent_is_put_to_work_and_watched_from_the_command_line() {
    let desk = Desk::new();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Command);
    desk.space(&mut wire);
    let mine = || OsString::from(&desk.folder);
    assert_eq!(say(&mut wire, Errand::List(mine())), (0, String::new()));
    let name = run(&desk, &mut wire, "말해");
    let done = |told: &str| (0, format!("{told}\n"));
    assert_eq!(say(&mut wire, Errand::Wait(name.clone())), done("resting"));
    let line = format!("{name}\tresting\tclaude\t7\t기본\t말해");
    assert_eq!(say(&mut wire, Errand::List(mine())), done(&line));
    let again = Errand::Send(name.clone(), "말해 또".to_owned());
    assert_eq!(say(&mut wire, again), (0, String::new()));
    let (_, followed) = say(&mut wire, Errand::Logs(name.clone(), true));
    let turn = ["told", "said", "done"];
    assert_eq!(kinds(&followed), [turn, turn].concat(), "{followed}");
    assert!(followed.contains("\tsaid\t알겠습니다\n"), "{followed}");
    let (_, logs) = say(&mut wire, Errand::Logs(name.clone(), false));
    assert_eq!(logs, followed);
    let labels = vec!["글".to_owned(), "급함".to_owned()];
    let named = Errand::Describe(name.clone(), "새 이름".to_owned(), labels);
    assert_eq!(say(&mut wire, named), (0, String::new()));
    let (_, listed) = say(&mut wire, Errand::List(mine()));
    assert!(listed.ends_with("\t새 이름 #글 #급함\n"), "{listed}");
    let (_, told) = say(&mut wire, Errand::Inspect(name.clone()));
    assert!(told.contains("title\t새 이름\nlabels\t글 급함\n"), "{told}");
    for (archived, left) in [(true, 0), (false, 1)] {
        say(&mut wire, Errand::Shelve(name.clone(), archived));
        let (_, listed) = say(&mut wire, Errand::List(mine()));
        assert_eq!(listed.lines().count(), left);
    }
    drop(wire);
    daemon.stop();
}

#[test]
fn news_that_comes_before_an_answer_is_heard_later() {
    let place = Place::new();
    let daemon = place.start();
    let mut watching = place.join(Mode::Command);
    assert_eq!(list(&mut watching), []);
    let mut other = place.join(Mode::Command);
    for name in ["하나", "둘"] {
        add(&mut other, &place.folder(name)).unwrap();
    }
    thread::sleep(Duration::from_millis(300));
    let status = watching.ask(Call::Status);
    assert!(matches!(status, Ok(Reply::Status(_))), "{status:?}");
    drop(other);
    daemon.stop();
    match watching.listen() {
        Ok(News::Overview(seen)) => assert_eq!(seen.projects.len(), 2),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_waiting_command_ends_when_a_person_is_needed_or_the_work_is_cut() {
    let desk = Desk::new();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Command);
    desk.space(&mut wire);
    let asks = run(&desk, &mut wire, "물어");
    let waited = say(&mut wire, Errand::Wait(asks.clone()));
    assert_eq!(waited, (3, "asking\n".to_owned()));
    let (_, facts) = say(&mut wire, Errand::Inspect(asks.clone()));
    assert!(
        facts.contains("\ncondition\tasking\nasks\trun\n"),
        "{facts}"
    );
    let (_, logs) = say(&mut wire, Errand::Logs(asks.clone(), false));
    assert!(logs.contains("\tasked\trun API_TOKEN=••• make\n"), "{logs}");
    assert!(![facts, logs].concat().contains("abc123"));
    let holds = run(&desk, &mut wire, "버텨");
    let place = desk.place.0.clone();
    let ending = holds.clone();
    let following = thread::spawn(move || {
        let mut wire = Wire::connect(&place, Mode::Command).unwrap();
        let (_, told) = say(&mut wire, Errand::Logs(ending.clone(), true));
        (told, say(&mut wire, Errand::Wait(ending)))
    });
    thread::sleep(Duration::from_millis(300));
    assert!(!following.is_finished());
    assert_eq!(say(&mut wire, Errand::Halt(holds)), (0, String::new()));
    let (told, waited) = following.join().unwrap();
    assert_eq!(kinds(&told).last(), Some(&"stopped"), "{told}");
    assert_eq!(waited, (1, "stopped\n".to_owned()));
    let unknown = perform(&mut wire, Errand::Halt("0000".to_owned()), &mut Vec::new());
    assert_eq!(unknown, Err(Error::Refused(Refusal::Missing)));
    drop(wire);
    daemon.stop();
}
