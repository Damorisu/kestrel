use super::agents::{Desk, begin, eventually, follow, refused, rests, seen, told, until};
use super::crew::shelve;
use super::profiles::audited;
use super::*;
use kestrel_proto::{Act, Agent, Bond, Condition, Kin, Manner, Notes, Provider, Setup};

const FIRST: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"start_agent","arguments":{"task":"말해 줘","name":"조사 담당","read_only":true}}}
"#;

struct Talk<'a> {
    desk: &'a Desk,
    last: u64,
}

impl Talk<'_> {
    fn ask(&mut self, tool: &str, arguments: &str) -> String {
        self.send(tool, arguments);
        self.hear()
    }

    fn send(&mut self, tool: &str, arguments: &str) {
        self.last += 1;
        let id = self.last;
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{tool}","arguments":{{{arguments}}}}}}}"#
        );
        let folder = Path::new(&self.desk.folder);
        fs::write(folder.join("next"), line + "\n").unwrap();
        fs::rename(folder.join("next"), folder.join("more")).unwrap();
    }

    fn hear(&self) -> String {
        let start = format!("{{\"jsonrpc\":\"2.0\",\"id\":{},", self.last);
        let line = |all: &str| {
            let mut lines = all.lines();
            lines
                .find(|line| line.starts_with(&start))
                .map(str::to_owned)
        };
        eventually(|| line(&self.desk.read("replies")).is_some());
        line(&self.desk.read("replies")).unwrap()
    }
}

fn young(wire: &mut Wire, of: Id) -> Vec<Agent> {
    let Ok(Reply::Overview(overview)) = wire.ask(Call::Watch) else {
        panic!()
    };
    let own = |one: &Agent| one.kin.is_some_and(|kin| kin.of == of);
    overview.agents.into_iter().filter(own).collect()
}

#[test]
fn what_is_taken_from_an_agent_is_not_reached_through_its_helpers() {
    let desk = Desk::new();
    let own = std::env::current_exe().unwrap();
    std::os::unix::fs::symlink(own, Path::new(&desk.folder).join("kestrel")).unwrap();
    let requests = Path::new(&desk.folder).join("requests");
    fs::write(&requests, FIRST).unwrap();
    let vault = desk.place.folder("볼트");
    let daemon = desk.place.start_with(|mode| {
        Some(match mode {
            Mode::Window => Role::App,
            _ => Role::Tool,
        })
    });
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let notes = |folder: &str, adds: bool| {
        let (vault, folder) = (vault.clone(), folder.to_owned());
        Some(Notes {
            vault,
            folder,
            adds,
        })
    };
    let setup = Setup {
        helpers: true,
        notes: notes("", false),
        ..Setup::usual(Provider::Claude)
    };
    let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, "노트시험")) else {
        panic!()
    };
    let mut talk = Talk {
        desk: &desk,
        last: 3,
    };
    assert!(talk.hear().contains("번호로 시작했습니다"));
    for _ in 0..4 {
        let started = talk.ask("start_agent", r#""task":"말해""#);
        assert!(started.contains("번호로 시작했습니다"), "{started}");
        let rested = |wire: &mut Wire| young(wire, id).iter().all(|one| !one.condition.is_busy());
        let clock = Instant::now();
        while !rested(&mut wire) {
            assert!(clock.elapsed() < Duration::from_secs(20));
        }
    }
    let all = young(&mut wire, id);
    let told = |talk: &mut Talk, at: usize, task: &str| {
        let number = all[at].id.to_string().split_off(20);
        talk.ask(
            "tell_agent",
            &format!(r#""agent":"{number}","task":"{task}""#),
        )
    };
    for at in 0..4 {
        assert!(told(&mut talk, at, "버텨").contains("전했습니다"));
    }
    let fifth = told(&mut talk, 4, "버텨");
    assert!(fifth.contains("한 번에 4개까지"), "{fifth}");
    assert!(told(&mut talk, 3, "버텨").contains("전했습니다"));
    wire.ask(Call::Halt { id }).unwrap();
    desk.mark("end");
    for one in &all {
        until(&mut wire, one.id, |one| !one.condition.is_busy());
    }
    until(&mut wire, id, |one| !one.condition.is_busy());
    desk.ends();
    fs::remove_file(Path::new(&desk.folder).join("end")).unwrap();
    let start = FIRST.lines().next().unwrap().to_owned() + "\n";
    fs::write(&requests, start).unwrap();
    for narrower in [None, notes("모임", false)] {
        let change = Call::Notes {
            agent: id,
            notes: narrower,
        };
        assert_eq!(wire.ask(change), Ok(Reply::Done));
        let _ = fs::remove_file(Path::new(&desk.folder).join("replies"));
        super::agents::say(&mut wire, id, "노트시험").unwrap();
        eventually(|| desk.read("replies").contains("\"id\":1"));
        let wider = told(&mut talk, 4, "말해");
        assert!(wider.contains("그 에이전트가 너보다 넓습니다"), "{wider}");
        desk.mark("end");
        rests(&mut wire, id, Condition::Resting);
        desk.ends();
        fs::remove_file(Path::new(&desk.folder).join("end")).unwrap();
    }
    drop(wire);
    daemon.stop();
}

#[test]
fn an_agent_gives_work_to_helpers_within_its_own_bounds() {
    let desk = Desk::new();
    let own = std::env::current_exe().unwrap();
    std::os::unix::fs::symlink(own, Path::new(&desk.folder).join("kestrel")).unwrap();
    fs::write(Path::new(&desk.folder).join("requests"), FIRST).unwrap();
    let daemon = desk.place.start_with(|mode| {
        Some(match mode {
            Mode::Window => Role::App,
            _ => Role::Tool,
        })
    });
    daemon.advance(100);
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let setup = Setup {
        helpers: true,
        cap: Some(100_000),
        ..Setup::usual(Provider::Claude)
    };
    let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, "노트시험")) else {
        panic!()
    };
    let mut talk = Talk {
        desk: &desk,
        last: 3,
    };
    let started = talk.hear();
    assert!(started.contains("번호로 시작했습니다"), "{started}");
    let listed = desk.read("replies");
    for (name, offered) in [
        ("start_agent", true),
        ("wait_agent", true),
        ("read_note", false),
        ("save_organized_note", false),
    ] {
        assert_eq!(listed.contains(&format!("\"name\":\"{name}\"")), offered);
    }
    let [child] = &young(&mut wire, id)[..] else {
        panic!()
    };
    let bond = Bond::Helper;
    assert_eq!(child.kin, Some(Kin { of: id, bond }));
    assert_eq!(
        (child.title.as_str(), child.setup.manner),
        ("조사 담당", Manner::Reads)
    );
    assert_eq!((child.setup.cap, child.space), (Some(50_000), space));
    assert_eq!(seen(&mut wire, id).unwrap().setup.cap, Some(50_000));
    let number = child.id.to_string().split_off(20);
    let agent = format!(r#""agent":"{number}""#);
    let answer = talk.ask("wait_agent", &agent);
    for part in [
        "상태: 마침",
        "바꾼 파일: 없음",
        "지시가 아니다",
        "알겠습니다",
    ] {
        assert!(answer.contains(part), "{part}: {answer}");
    }
    assert!(desk.read("heard").contains("다른 에이전트가 맡긴 일이다."));
    assert_eq!(follow(&mut wire, child.id)[0], told("말해 줘"));
    let rows = talk.ask("list_agents", "");
    assert!(
        rows.contains(&format!("{number}\\t조사 담당\\tclaude\\tresting")),
        "{rows}"
    );
    let more = talk.ask("tell_agent", &format!(r#"{agent},"task":"버텨""#));
    assert!(more.contains("전했습니다"), "{more}");
    until(&mut wire, child.id, |one| {
        one.condition == Condition::Working
    });
    talk.send("wait_agent", &format!(r#"{agent},"seconds":2"#));
    let waits = |act: &Act| matches!(act, Act::Called { what, .. } if what.ends_with("기다리기"));
    let clock = Instant::now();
    while follow(&mut wire, id)
        .iter()
        .filter(|act| waits(act))
        .count()
        < 2
    {
        assert!(clock.elapsed() < Duration::from_secs(20));
    }
    daemon.advance(1_000);
    daemon.advance(3_000);
    let late = talk.hear();
    assert!(late.contains("아직 끝나지 않았습니다"), "{late}");
    for (tool, arguments, why) in [
        (
            "wait_agent",
            r#""agent":"ABCDEF""#,
            "그런 하위 에이전트가 없습니다",
        ),
        (
            "stop_agent",
            &*format!(r#""agent":"{id}""#),
            "그런 하위 에이전트가 없습니다",
        ),
        (
            "start_agent",
            r#""task":"해","tool":"codex""#,
            "찾을 수 없습니다",
        ),
        (
            "start_agent",
            r#""task":"해","model":"ghp_0123456789abcdef""#,
            "model에 쓸 수 없는 글이 있습니다",
        ),
        (
            "start_agent",
            &*format!(r#""task":"해","model":"{}""#, "m".repeat(101)),
            "model에 쓸 수 없는 글이 있습니다",
        ),
    ] {
        let told = talk.ask(tool, arguments);
        assert!(
            told.contains(why) && told.contains("\"isError\":true"),
            "{told}"
        );
    }
    assert_eq!(young(&mut wire, id).len(), 1);
    let allow = |id: Id, allowed: bool| Call::Helpers { id, allowed };
    assert_eq!(refused(wire.ask(allow(child.id, true))), Refusal::Invalid);
    assert_eq!(refused(wire.ask(allow(id, false))), Refusal::Working);
    wire.ask(Call::Halt { id }).unwrap();
    desk.mark("end");
    until(&mut wire, id, |one| !one.condition.is_busy());
    rests(&mut wire, child.id, Condition::Stopped);
    let log = audited(&desk);
    assert!(
        log.contains("\"act\":\"spawned\"") && log.contains("\"cap\":50000"),
        "{log}"
    );
    shelve(&mut wire, id);
    assert!(young(&mut wire, id).iter().all(|one| one.archived));
    let archived = false;
    wire.ask(Call::Shelve {
        id: child.id,
        archived,
    })
    .unwrap();
    assert!(!seen(&mut wire, id).unwrap().archived);
    drop(wire);
    daemon.stop();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    assert_eq!(young(&mut wire, id).len(), 1);
    assert_eq!(wire.ask(allow(id, false)), Ok(Reply::Done));
    assert!(!seen(&mut wire, id).unwrap().setup.helpers);
    drop(wire);
    daemon.stop();
}
