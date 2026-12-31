use super::agents::{Desk, refused, rests, seen, until};
use super::profiles::audited;
use super::*;
use kestrel_proto::{Agent, Condition};

fn describe(wire: &mut Wire, id: Id, title: &str, labels: &[&str]) -> Result<Reply, Trouble> {
    wire.ask(Call::Describe {
        id,
        title: title.to_owned(),
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
    })
}

pub(super) fn shelve(wire: &mut Wire, id: Id) {
    let archived = true;
    let shelved = wire.ask(Call::Shelve { id, archived });
    assert_eq!(shelved, Ok(Reply::Done));
}

pub(super) fn erase(wire: &mut Wire, id: Id) -> Result<Reply, Trouble> {
    let start = Instant::now();
    loop {
        let erased = wire.ask(Call::Erase { id });
        let busy = matches!(erased, Err(Trouble::Refused(Refusal::Working)));
        if !busy || start.elapsed() > Duration::from_secs(20) {
            return erased;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn folder(desk: &Desk, id: Id) -> PathBuf {
    desk.place.0.join(".kestrel/agents").join(id.to_string())
}

#[test]
fn a_name_and_labels_outlive_the_daemon_and_hold_no_key() {
    let desk = Desk::new();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Command);
    let id = desk.run(&mut wire, "말해");
    rests(&mut wire, id, Condition::Resting);
    let named = |agent: Agent| (agent.title, agent.labels);
    let expected = ("빈 칸".to_owned(), vec!["표".to_owned(), "급함".to_owned()]);
    assert_eq!(
        describe(&mut wire, id, "빈 칸", &["표", "급함"]),
        Ok(Reply::Done)
    );
    assert_eq!(named(seen(&mut wire, id).unwrap()), expected);
    for (title, label) in [
        ("API_TOKEN=abcdef0123456789", "표"),
        ("표", "api_key=abcd1234efgh"),
    ] {
        let held = describe(&mut wire, id, title, &[label]);
        assert_eq!(refused(held), Refusal::Invalid, "{title} {label}");
    }
    let nobody = describe(&mut wire, Id::new().unwrap(), "빈 칸", &[]);
    assert_eq!(refused(nobody), Refusal::Missing);
    drop(wire);
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert_eq!(named(seen(&mut wire, id).unwrap()), expected);
    drop(wire);
    daemon.stop();
}

#[test]
fn only_a_window_erases_and_only_what_is_shelved_and_over() {
    let desk = Desk::new();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let mut client = desk.place.join(Mode::Command);
    let other = desk.run(&mut wire, "말해");
    rests(&mut wire, other, Condition::Resting);
    desk.mark("stubborn");
    let id = desk.run(&mut wire, "버텨");
    until(&mut wire, id, |agent| agent.model.is_some());
    let now = |wire: &mut Wire, id| refused(wire.ask(Call::Erase { id }));
    assert_eq!(now(&mut wire, other), Refusal::Working);
    shelve(&mut wire, id);
    assert_eq!(now(&mut wire, id), Refusal::Working);
    assert!(folder(&desk, id).join("agent.json").exists());
    assert_eq!(now(&mut client, id), Refusal::Denied);
    assert_eq!(audited(&desk), "");
    assert_eq!(erase(&mut wire, id), Ok(Reply::Done));
    assert!(!folder(&desk, id).exists());
    assert_eq!(seen(&mut wire, id), None);
    assert_eq!(now(&mut wire, id), Refusal::Missing);
    let line = audited(&desk);
    assert_eq!(line.lines().count(), 1, "{line}");
    assert!(line.contains(r#""act":"erased""#) && line.contains(&id.to_string()));
    drop((wire, client));
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert_eq!(seen(&mut wire, id), None);
    assert!(seen(&mut wire, other).is_some());
    assert_eq!(now(&mut wire, other), Refusal::Working);
    drop(wire);
    daemon.stop();
}

#[test]
fn what_cannot_be_written_down_or_wiped_stays_on_the_list() {
    let desk = Desk::new();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.run(&mut wire, "말해");
    rests(&mut wire, id, Condition::Resting);
    shelve(&mut wire, id);
    let audit = desk.place.0.join(".kestrel/audit/decisions.jsonl");
    fs::create_dir(&audit).unwrap();
    assert_eq!(refused(erase(&mut wire, id)), Refusal::Unsaved);
    let files = ["agent.json", "events.jsonl", "instructions.md"];
    let folder = folder(&desk, id);
    assert!(files.iter().all(|file| folder.join(file).exists()));
    fs::remove_dir(&audit).unwrap();
    let odd = folder.join("odd");
    fs::create_dir(&odd).unwrap();
    assert_eq!(refused(erase(&mut wire, id)), Refusal::Unsaved);
    assert!(folder.join("agent.json").exists());
    drop(wire);
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert!(seen(&mut wire, id).unwrap().archived);
    fs::remove_dir(odd).unwrap();
    let outside = desk.place.0.join("밖");
    fs::write(&outside, "그대로").unwrap();
    symlink(&outside, folder.join("link")).unwrap();
    assert_eq!(erase(&mut wire, id), Ok(Reply::Done));
    assert!(!folder.exists());
    assert_eq!(fs::read_to_string(outside).unwrap(), "그대로");
    drop(wire);
    daemon.stop();
}
