use super::agents::{Desk, begin, eventually, refused, rests, seen, until};
use super::profiles::audited;
use super::*;
use crate::note::tools::Outcome;
use kestrel_base::{hex, sha256};
use kestrel_proto::{Condition, Notes, Organized, Provider, Setup};
use kestrel_vault::body;

const DECISION: &str =
    r"## 맥락\n\n열쇠 ghp_0123456789abcdef\n\n## 결정\n\n그것\n\n## 근거\n\n글\n\n## 대안\n\n없음";

fn save(id: u8, form: &str, body: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"save_organized_note","arguments":{{"form":"{form}","title":"무엇을 쓸까","body":"{body}"}}}}}}"#
    )
}

fn all(wire: &mut Wire, vault: &str) -> Vec<Organized> {
    let vault = vault.to_owned();
    match wire.ask(Call::Organized { vault }) {
        Ok(Reply::Organized(shelf)) => shelf.all,
        other => panic!("{other:?}"),
    }
}

fn digest(text: &str) -> String {
    hex::encode(&sha256::digest(body(text).as_bytes()))
}

#[test]
fn an_agent_saves_drafts_and_only_a_person_keeps_them() {
    let desk = Desk::new();
    let vault = desk.place.folder("볼트");
    let root = Path::new(&vault);
    fs::create_dir(root.join("노트")).unwrap();
    let own = std::env::current_exe().unwrap();
    std::os::unix::fs::symlink(own, Path::new(&desk.folder).join("kestrel")).unwrap();
    let requests = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#.to_owned(),
        save(2, "decision", "글만"),
        save(3, "decision", DECISION),
    ];
    let more = [
        save(4, "decision", DECISION),
        save(5, "summary", r"## 요점\n\n- 하나"),
    ];
    let daemon = desk.place.start_with(|mode| {
        Some(match mode {
            Mode::Window => Role::App,
            _ => Role::Tool,
        })
    });
    let mut wire = desk.place.join(Mode::Window);
    let journal = Call::Journal {
        vault: Some(vault.clone()),
    };
    assert_eq!(wire.ask(journal), Ok(Reply::Done));
    let space = desk.space(&mut wire);
    let notes = Notes {
        vault: vault.clone(),
        folder: "노트".into(),
        adds: true,
    };
    let setup = Setup {
        notes: Some(notes),
        ..Setup::usual(Provider::Claude)
    };
    let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, "말해 줘")) else {
        panic!()
    };
    let agent = until(&mut wire, id, |one| {
        one.condition == Condition::Resting && one.note.is_some()
    });
    let session = agent.note.unwrap().path.replace(".md", "");
    fs::write(
        Path::new(&desk.folder).join("requests"),
        requests.join("\n") + "\n",
    )
    .unwrap();
    super::agents::say(&mut wire, id, "노트시험").unwrap();
    let answered = |id: usize| desk.read("replies").contains(&format!("\"id\":{id}"));
    eventually(|| (1..=3).all(answered));
    let send = |id: usize, line: String| {
        let folder = Path::new(&desk.folder);
        fs::write(folder.join("next"), line + "\n").unwrap();
        fs::rename(folder.join("next"), folder.join("more")).unwrap();
        eventually(|| desk.read("replies").contains(&format!("\"id\":{id}")));
    };
    for (id, line) in (4..).zip(more) {
        send(id, line);
    }
    let replies = desk.read("replies");
    assert!(replies.contains("결정 기록에는 `## 맥락`"), "{replies}");
    assert!(replies.contains("정리/무엇을 쓸까.md 초안으로 저장했습니다"));
    let paths = [
        "정리/무엇을 쓸까.md",
        "정리/무엇을 쓸까 2.md",
        "정리/무엇을 쓸까 3.md",
    ];
    let saved = all(&mut wire, &vault);
    assert_eq!(
        saved.iter().map(|one| &*one.path).collect::<Vec<_>>(),
        paths
    );
    assert!(
        saved
            .iter()
            .all(|one| one.agent == id && one.kept.is_none())
    );
    assert!(saved.iter().all(|one| one.sources == [session.clone()]));
    let [first, second, third] = paths.map(|path| fs::read_to_string(root.join(path)).unwrap());
    let front = format!(
        "---\ntype: organized\norganized: \"{}\"\nform: decision\ntitle: 무엇을 쓸까\n\
         status: draft\nsources:\n  - \"[[{session}]]\"\nagent: \"{id}\"\nprovider: claude\n",
        saved[0].id
    );
    assert!(first.starts_with(&front), "{first}");
    assert!(
        first.contains("열쇠 •••") && !first.contains("012345"),
        "{first}"
    );
    assert!(
        second.contains("\nprevious: \"[[정리/무엇을 쓸까]]\"\n"),
        "{second}"
    );
    assert!(!first.contains("previous") && !third.contains("previous"));
    assert_eq!(all(&mut wire, "/다른 볼트"), []);

    let keep = |path: &str, digest: String| Call::Confirm {
        id: saved[0].id,
        path: path.to_owned(),
        digest,
    };
    let wrong = [
        keep(paths[0], digest("다른 글")),
        keep(paths[1], digest(&second)),
    ];
    for call in wrong {
        assert_eq!(refused(wire.ask(call)), Refusal::Invalid);
    }
    let missing = keep("정리/없음.md", digest(&first));
    assert_eq!(refused(wire.ask(missing)), Refusal::Missing);
    assert_eq!(all(&mut wire, &vault), saved);
    assert_eq!(wire.ask(keep(paths[0], digest(&first))), Ok(Reply::Done));
    let kept = fs::read_to_string(root.join(paths[0])).unwrap();
    assert!(kept.contains("\nstatus: kept\n") && kept.contains("\nconfirmed: "));
    assert_eq!(body(&kept), body(&first));
    let known = all(&mut wire, &vault);
    assert_eq!(known[0].kept, Some(digest(&kept)));
    assert_eq!(known[1..], saved[1..]);
    let place = |folder: &str| Call::Shelf {
        vault: vault.clone(),
        folder: folder.to_owned(),
    };
    for odd in ["쌍점:", " 앞", "a/b ", "1/2/3/4/5/6/7/8/9"] {
        assert_eq!(refused(wire.ask(place(odd))), Refusal::Invalid, "{odd}");
    }
    assert_eq!(wire.ask(place("자료/모음")), Ok(Reply::Done));
    assert!(audited(&desk).contains("\"folder\":\"자료/모음\""));
    send(6, save(6, "summary", r"## 요점\n\n- 둘"));
    let known = all(&mut wire, &vault);
    assert_eq!(known.len(), 4);
    assert_eq!(known[3].path, "자료/모음/무엇을 쓸까.md");
    assert!(root.join(&known[3].path).is_file());
    assert!(audited(&desk).contains(&format!("\"digest\":\"{}\"", digest(&kept))));
    desk.mark("end");
    rests(&mut wire, id, Condition::Resting);
    assert!(seen(&mut wire, id).is_some());
    drop(wire);
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert_eq!(all(&mut wire, &vault), known);
    let mut folder = |vault: &str| {
        let vault = vault.to_owned();
        match wire.ask(Call::Organized { vault }) {
            Ok(Reply::Organized(shelf)) => shelf.folder,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(folder(&vault), "자료/모음");
    assert_eq!(folder("/다른 볼트"), "정리");
    let late = Organized {
        id: Id::new().unwrap(),
        ..known[0].clone()
    };
    let saved = Outcome::Saved(Box::new(late.clone()));
    daemon.0.send(Event::Note(1, Ok(saved))).unwrap();
    assert_eq!(all(&mut wire, &vault).last(), Some(&late));
    assert_eq!(wire.ask(place("정리")), Ok(Reply::Done));
    let file = desk.place.0.join(".kestrel/state/organized.json");
    assert!(!fs::read_to_string(file).unwrap().contains("자료/모음\""));
    drop(wire);
    daemon.stop();
}
