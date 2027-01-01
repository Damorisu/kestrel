use super::agents::*;
use super::*;
use kestrel_proto::{Agent, Condition, Noted};

fn note(wire: &mut Wire, id: Id, done: impl Fn(&str) -> bool) -> (Agent, String) {
    let start = Instant::now();
    loop {
        let agent = seen(wire, id).unwrap();
        let text = agent.note.as_ref().map_or_else(String::new, |note| {
            let path = Path::new(&note.vault).join(&note.path);
            fs::read_to_string(path).unwrap_or_default()
        });
        if done(&text) {
            return (agent, text);
        }
        assert!(start.elapsed() < LONGEST, "{agent:?}\n{text}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn turns(count: usize) -> impl Fn(&str) -> bool {
    move |text| text.matches("\n## ").count() == count
}

#[test]
fn every_turn_is_kept_in_a_note_that_follows_its_file() {
    let desk = Desk::new();
    let vault = desk.place.folder("볼트");
    let root = Path::new(&vault);
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let first = desk.run(&mut wire, "말해 줘");
    rests(&mut wire, first, Condition::Resting);
    let journal = |vault: Option<&String>| Call::Journal {
        vault: vault.cloned(),
    };
    assert_eq!(wire.ask(journal(Some(&vault))), Ok(Reply::Done));
    let missing = format!("{vault}/없음");
    assert_eq!(
        refused(wire.ask(journal(Some(&missing)))),
        Refusal::Unusable
    );
    assert_eq!(seen(&mut wire, first).unwrap().note, None);
    say(&mut wire, first, "또 말해 줘").unwrap();
    let (agent, text) = note(&mut wire, first, turns(2));
    assert!(text.contains("> 말해 줘\n") && text.contains("> 또 말해 줘\n"));
    assert!(text.contains("\nstatus: resting\n") && text.contains("\nprovider: claude\n"));
    let Some(Noted { path, .. }) = agent.note else {
        panic!()
    };
    assert!(path.starts_with("에이전트/20") && path.ends_with(" 말해 줘.md"));
    let mine = text.replace("> 또 말해 줘\n", "> 또 말해 줘\n\n내 메모\n");
    fs::create_dir(root.join("모음")).unwrap();
    fs::remove_file(root.join(&path)).unwrap();
    fs::write(root.join("모음/옮긴 이름.md"), mine).unwrap();
    say(&mut wire, first, "셋째로 말해").unwrap();
    let (agent, text) = note(&mut wire, first, turns(3));
    assert_eq!(agent.note.unwrap().path, "모음/옮긴 이름.md");
    assert!(text.contains("\n내 메모\n") && !root.join(&path).exists());
    fs::remove_file(root.join("모음/옮긴 이름.md")).unwrap();
    say(&mut wire, first, "넷째로 말해").unwrap();
    until(&mut wire, first, |agent| {
        agent.condition == Condition::Resting && agent.note.is_none()
    });
    say(&mut wire, first, "다섯째로 말해").unwrap();
    rests(&mut wire, first, Condition::Resting);
    let second = desk.run(&mut wire, "말해 줘");
    let (agent, text) = note(&mut wire, second, turns(1));
    assert!(text.contains("> 말해 줘\n"));
    let entries = fs::read_dir(root.join("에이전트")).unwrap().count();
    assert_eq!((entries, agent.note.unwrap().vault), (1, vault.clone()));
    assert_eq!(wire.ask(journal(None)), Ok(Reply::Done));
    say(&mut wire, second, "남기지 말고 말해").unwrap();
    rests(&mut wire, second, Condition::Resting);
    drop(wire);
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert!(seen(&mut wire, second).unwrap().note.is_some());
    assert_eq!(wire.ask(journal(Some(&vault))), Ok(Reply::Done));
    say(&mut wire, second, "다시 남기며 말해").unwrap();
    let (_, text) = note(&mut wire, second, turns(3));
    assert!(text.contains("> 남기지 말고 말해\n"));
    drop(wire);
    daemon.stop();
}
