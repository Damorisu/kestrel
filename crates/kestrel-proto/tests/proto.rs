#![cfg(test)]

use kestrel_base::{id::Id, speed::is_within};
use kestrel_json::{Value, parse, rpc, to_string};
use kestrel_proto::*;
use std::time::{Duration, Instant};

const ID: &str = "01KD7Y3V2M8Q4R6S0T1V2W3X4Y";
const OTHER: &str = "01KD7Y3V2M8Q4R6S0T1V2W3X4Z";
const CALLS: [&str; 65] = [
    r#""hello","params":{"mode":"window"}"#,
    r#""status""#,
    r#""stop""#,
    r#""watch""#,
    r#""look""#,
    r#""project.add","params":{"path":"/a b"}"#,
    r#""project.rename","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","name":"새 이름"}"#,
    r#""project.remove","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""project.clone","params":{"repository":"https://github.com/o/r.git","path":"/a b"}"#,
    r#""space.branches","params":{"project":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""space.make","params":{"project":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","new":"feat/새것"}"#,
    r#""space.make","params":{"project":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","branch":"main"}"#,
    r#""space.make","params":{"project":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","pull":12}"#,
    r#""space.archive","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","archived":true}"#,
    r#""terminal.open","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","command":"echo \"가\""}"#,
    r#""terminal.show","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""terminal.begin","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""terminal.finish","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","code":130}"#,
    r#""agent.check""#,
    r#""agent.run","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","provider":"claude","text":"첫 줄\n\t- \"둘째\""}"#,
    r#""agent.run","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","provider":"agy","model":"gemini-4-neon-high","text":"찾아"}"#,
    r#""agent.run","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","provider":"claude","cap":1,"text":"조금만"}"#,
    r#""agent.cap","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","cap":18446744073709551615}"#,
    r#""agent.cap","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""agent.say","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","text":"이어서"}"#,
    r#""agent.stop","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""agent.archive","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","archived":false}"#,
    r#""agent.follow","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""agent.settle","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","ask":3,"allowed":true}"#,
    r#""agent.run","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","provider":"claude","manner":"read","text":"읽어"}"#,
    r#""agent.run","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","provider":"command","command":"도구 -p \"{지시}\"","text":"해"}"#,
    r#""agent.manner","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","manner":"read"}"#,
    r#""agent.manner","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""profile.keep","params":{"name":"훑어보기","note":"고치지 않고 읽기","provider":"claude","model":"opus","manner":"read","cap":200000}"#,
    r#""profile.keep","params":{"name":"내 도구","provider":"command","command":"/합성/도구 -p"}"#,
    r#""profile.keep","params":{"name":"그대로","provider":"agy"}"#,
    r#""profile.forget","params":{"name":"훑어보기"}"#,
    r#""agent.describe","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","title":"표 고치기","labels":["표","급함"]}"#,
    r#""agent.describe","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","title":"표"}"#,
    r#""agent.delete","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""agent.sign_in","params":{"provider":"codex"}"#,
    r#""journal.set","params":{"vault":"/노트"}"#,
    r#""journal.set","params":{}"#,
    r#""organized.list","params":{"vault":"/노트"}"#,
    r#""organized.keep","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","path":"정리/표.md","digest":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}"#,
    r#""schedule.add","params":{"target":{"agent":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"},"cadence":{"every":60000},"text":"계속"}"#,
    r#""schedule.set","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","active":true}"#,
    r#""schedule.delete","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""agent.helpers","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","allowed":true}"#,
    r#""agent.recipe","params":{"of":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","bond":"advisor","provider":"codex","manner":"read","text":"물음"}"#,
    r#""agent.recipe","params":{"of":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","bond":"heir","provider":"claude","model":"opus","text":"이어서"}"#,
    r#""agent.answer","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""agent.reopen","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""session.list","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""session.adopt","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","session":"c-1"}"#,
    r#""ledger.list","params":{"vault":"/볼트"}"#,
    r#""ledger.judge","params":{"vault":"/볼트","path":"원장.md","item":"K1","digest":"0000000000000000000000000000000000000000000000000000000000000000"}"#,
    r#""ledger.dismiss","params":{"ids":["01KD7Y3V2M8Q4R6S0T1V2W3X4Y"]}"#,
    r#""script.list","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""script.trust","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","digest":"0000000000000000000000000000000000000000000000000000000000000000"}"#,
    r#""script.run","params":{"space":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","name":"웹","digest":"0000000000000000000000000000000000000000000000000000000000000000"}"#,
    r#""terminal.again","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""terminal.pulse","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y","healthy":true}"#,
    r#""terminal.end","params":{"id":"01KD7Y3V2M8Q4R6S0T1V2W3X4Y"}"#,
    r#""organized.place","params":{"vault":"/볼트","folder":"자료/모음"}"#,
];
const DIGEST: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn id(text: &str) -> Id {
    Id::parse(text).unwrap()
}

fn key(n: i64) -> rpc::Id {
    rpc::Id::Int(n)
}

fn projects() -> Vec<Project> {
    let space = |id, branch: Option<&str>, missing| Space {
        id,
        name: "기본".into(),
        path: "/작업/a \"b\"".into(),
        branch: branch.map(str::to_owned),
        missing,
        archived: false,
    };
    vec![
        Project {
            id: id(ID),
            name: "첫 프로젝트".into(),
            spaces: vec![space(id(OTHER), Some("main"), false)],
        },
        Project {
            id: Id::new().unwrap(),
            name: "x".repeat(100),
            spaces: vec![
                space(Id::new().unwrap(), None, true),
                Space {
                    archived: true,
                    ..space(Id::new().unwrap(), None, false)
                },
            ],
        },
    ]
}

fn terminal(command: Option<&str>) -> Terminal {
    Terminal {
        id: Id::new().unwrap(),
        space: id(OTHER),
        number: 1,
        command: command.map(str::to_owned),
        opened: 1_800_000_000_000,
        began: None,
        ended: None,
        agent: None,
        service: None,
        closed: false,
    }
}

fn terminals() -> Vec<Terminal> {
    let ended = |code| Some(Ending { at: 9, code });
    let mut all = [Some("make \"가\""), None, Some("a"), Some("b"), None].map(terminal);
    for (n, terminal) in (1..).zip(&mut all).skip(1) {
        (terminal.number, terminal.began) = (n, Some(n));
    }
    (all[2].ended, all[3].ended) = (ended(Some(0)), ended(None));
    all[4].closed = true;
    all.into()
}

fn ask(id: u64, deed: Deed) -> Ask {
    Ask {
        id,
        at: 1_800_000_000_000,
        deed,
        what: "rm -r \"가 나\"\n&& ls".into(),
        detail: "-앞\n+뒤\u{1b}[0m".into(),
        cut: id > 1,
    }
}

fn trail() -> Vec<Moment> {
    let acts = [
        Act::Told("가".repeat(MAX_BRIEF)),
        Act::Called {
            call: "a-1".into(),
            deed: Deed::Run,
            what: "ls \"가 나\"".into(),
        },
        Act::Returned {
            call: "a-1".into(),
            text: String::new(),
            failed: true,
        },
        Act::Asked(Ask {
            detail: String::new(),
            ..ask(1, Deed::Write)
        }),
        Act::Settled {
            ask: 1,
            allowed: false,
            judge: Judge::Time,
        },
        Act::Turned {
            end: End::Stopped,
            input: 0,
            output: 0,
            took: 7,
        },
    ];
    let moments = (1..).zip(acts).map(|(at, act)| Moment { at, act });
    moments.collect()
}

fn labels(labels: &[&str]) -> Vec<String> {
    labels.iter().map(|label| (*label).to_owned()).collect()
}

fn agents() -> Vec<Agent> {
    let agent = |condition, asks: Vec<Ask>| Agent {
        id: Id::new().unwrap(),
        space: id(OTHER),
        setup: Setup {
            model: asks.first().map(|_| "opus".into()),
            manner: asks.first().map_or(Manner::Asks, |_| Manner::Reads),
            cap: asks.first().map(|ask| ask.id),
            helpers: !asks.is_empty(),
            ..Setup::usual(Provider::Claude)
        },
        title: "첫 지시".into(),
        labels: asks
            .first()
            .map_or_else(Vec::new, |_| labels(&["표", "급함"])),
        condition,
        opened: 1,
        changed: 2,
        model: asks.first().map(|_| "synthetic-1".into()),
        tokens: 3,
        archived: asks.is_empty(),
        away: condition == Condition::Stopped,
        trail: asks.first().map_or_else(Vec::new, |_| trail()),
        past: Past {
            told: asks.len() as u64,
            ..Past::default()
        },
        note: asks.first().map(|_| Noted {
            vault: "/노트".into(),
            path: "에이전트/첫 지시.md".into(),
        }),
        pulls: asks.first().map_or_else(Vec::new, |_| {
            let pull = |number| Pull {
                at: 5,
                repository: "o-1/r.js".into(),
                number,
            };
            (1..=MAX_PULLS as u64).map(pull).collect()
        }),
        kin: asks.first().map(|_| Kin {
            of: id(ID),
            bond: Bond::Advisor,
        }),
        asks,
    };
    let deeds = [
        Deed::Run,
        Deed::Read,
        Deed::Search,
        Deed::Write,
        Deed::Fetch,
        Deed::Other,
    ];
    let asks = (1..).zip(deeds).map(|(id, deed)| ask(id, deed)).collect();
    vec![
        agent(Condition::Working, asks),
        agent(Condition::Waiting, Vec::new()),
        agent(Condition::Starting, Vec::new()),
        agent(Condition::Resting, Vec::new()),
        agent(Condition::Stopped, Vec::new()),
        agent(Condition::Failed, Vec::new()),
    ]
}

fn timeline() -> Timeline {
    let call = || "toolu_0-1".to_owned();
    let settled = |judge| Act::Settled {
        ask: 4,
        allowed: judge == Judge::Person,
        judge,
    };
    let turned = |end| Act::Turned {
        end,
        input: 1,
        output: 2,
        took: 3,
    };
    let acts = [
        Act::Told("시킬 것\n둘째 줄".into()),
        Act::Said("**답** \u{202E}\u{1b}".into()),
        Act::Thought(String::new()),
        Act::Called {
            call: call(),
            deed: Deed::Run,
            what: "make".into(),
        },
        Act::Returned {
            call: call(),
            text: "됨\n".into(),
            failed: true,
        },
        Act::Changed {
            call: call(),
            path: "/a b".into(),
            added: 4,
            removed: 5,
            patch: "@@ -1,1 +1,1 @@\n-a\n+b".into(),
        },
        Act::Asked(ask(2, Deed::Write)),
        settled(Judge::Person),
        settled(Judge::Time),
        settled(Judge::Rule),
        settled(Judge::End),
        turned(End::Done),
        turned(End::Stopped),
        turned(End::Failed),
        Act::Trouble("끊김".into()),
    ];
    Timeline {
        first: 12,
        moments: (1..)
            .zip(acts)
            .map(|(at, act)| Moment { at, act })
            .collect(),
    }
}

fn checkups() -> Vec<Checkup> {
    let model = |id: &str, name: &str| Model {
        id: id.into(),
        name: name.into(),
    };
    vec![
        Checkup {
            provider: Provider::Claude,
            path: Some("/합성/claude".into()),
            version: Some("2.1.0".into()),
            models: vec![model("opus", "가장 큰 것"), model("a/b:c[1m]", "길게")],
            trouble: None,
            signed_out: false,
        },
        Checkup {
            provider: Provider::Agy,
            path: None,
            version: None,
            models: Vec::new(),
            trouble: Some("설치되어 있지 않습니다".into()),
            signed_out: false,
        },
        Checkup {
            provider: Provider::Codex,
            path: Some("/합성/codex".into()),
            version: Some("0.177.4".into()),
            models: Vec::new(),
            trouble: None,
            signed_out: true,
        },
    ]
}

fn plain(command: &str) -> Setup {
    Setup {
        command: Some(command.into()),
        ..Setup::usual(Provider::Plain)
    }
}

fn profiles() -> Vec<Profile> {
    let profile = |name: &str, note: &str, setup: Setup| Profile {
        name: name.into(),
        note: note.into(),
        setup,
    };
    let reads = Setup {
        model: Some("opus".into()),
        manner: Manner::Reads,
        cap: Some(200_000),
        ..Setup::usual(Provider::Claude)
    };
    vec![
        profile("훑어보기", "고치지 않고 읽기", reads),
        profile("내 도구", "", plain("/합성/도구 -p")),
    ]
}

fn schedule() -> Schedule {
    let mut setup = Setup::usual(Provider::Claude);
    setup.cap = Some(1);
    Schedule {
        id: Id::new().unwrap(),
        target: Target::Space {
            space: id(ID),
            setup,
        },
        cadence: Cadence::Cron("* * * * *".into()),
        name: "확인".into(),
        text: "계속".into(),
        created: 1,
        next_at: Some(60000),
        expires_at: Some(60000),
        max_runs: Some(1),
        runs: 0,
        failures: 0,
        last_agent: None,
        last_error: None,
        last_at: None,
        state: ScheduleState::Active,
    }
}

#[test]
fn schedule_limits() {
    let pause = Call::ScheduleSet {
        id: id(ID),
        active: false,
    };
    assert!(pause.allows(Role::Client) && !pause.allows(Role::Tool));
    let all: Vec<_> = (0..=MAX_SCHEDULES).map(|_| schedule()).collect();
    assert!(decode_schedules(&encode_schedules(&all)).is_none());
    let changes: [fn(&mut Schedule); 8] = [
        |s| s.max_runs = Some(0),
        |s| s.max_runs = Some(MAX_RUNS + 1),
        |s| s.name = "가".repeat(101),
        |s| s.text = "x".repeat(MAX_INSTRUCTION + 1),
        |s| s.cadence = Cadence::Every(60000),
        |s| s.cadence = Cadence::Cron("bad".into()),
        |s| {
            s.target = Target::Space {
                space: id(ID),
                setup: plain("ls"),
            }
        },
        |s| s.last_error = Some("a".repeat(MAX_ERROR + 1)),
    ];
    for change in changes {
        let mut s = schedule();
        change(&mut s);
        assert!(decode_schedules(&encode_schedules(&[s])).is_none());
    }
    for ms in [59999, MAX_INTERVAL + 1] {
        assert!(read_call(&CALLS[45].replace("60000", &ms.to_string())).is_err());
    }
}

fn overview() -> Overview {
    Overview {
        projects: projects(),
        terminals: terminals(),
        agents: agents(),
        checkups: checkups(),
        profiles: profiles(),
        schedules: vec![schedule()],
        journal: Some("/노트".into()),
        organized: 3,
    }
}

fn organized() -> Vec<Organized> {
    let first = Organized {
        id: id(ID),
        vault: "/노트".into(),
        path: "정리/표.md".into(),
        form: "decision".into(),
        agent: id(OTHER),
        sources: vec!["세션/표 고치기".into()],
        created: 1_800_000_000_000,
        kept: Some(DIGEST.into()),
    };
    let second = Organized {
        id: id(OTHER),
        sources: Vec::new(),
        kept: None,
        ..first.clone()
    };
    vec![first, second]
}

fn read_call(rest: &str) -> Result<Call, Refusal> {
    let line = format!(r#"{{"jsonrpc":"2.0","id":7,"method":{rest}}}"#);
    let (back, call) = read_request(line.as_bytes()).unwrap();
    assert_eq!(back, key(7));
    call
}

#[test]
fn every_request_survives_the_wire() {
    let calls = CALLS.map(|rest| read_call(rest).unwrap());
    let mut names: Vec<_> = calls.iter().map(Call::method).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), CALLS.len() - 13);
    for call in calls {
        let line = request(key(3), &call);
        assert!(line.ends_with('\n') && line.lines().count() == 1);
        assert_eq!(read_request(line.as_bytes()), Some((key(3), Ok(call))));
    }
}

#[test]
fn every_result_survives_the_wire() {
    let hello = Call::Hello {
        mode: Mode::Command,
    };
    let status = Reply::Status(Status {
        pid: 41,
        started: 1_800_000_000_000,
        windows: 1,
        projects: 2,
        schedules: 1,
    });
    let add = Call::Add { path: "/a".into() };
    let open = Call::Open {
        space: id(ID),
        command: None,
    };
    let begin = Call::Begin { id: id(ID) };
    let watch = Watch {
        variable: Some("PORT".into()),
        port: Some(5_173),
        health: Some("/health".into()),
        restart: Restart::OnFailure,
    };
    let script = Script {
        part: Part::Server,
        name: "웹".into(),
        program: "/a b/npm".into(),
        command: vec!["npm".into(), "a\nb".into()],
        watch: watch.clone(),
    };
    let scripts = Scripts {
        space: id(ID),
        digest: "0".repeat(64),
        trusted: true,
        all: vec![script; MAX_SERVERS + 2],
    };
    let [listed, trust, launch, again, pulse, end] =
        [58, 59, 60, 61, 62, 63].map(|n| read_call(CALLS[n]).unwrap());
    let begun = |command: Option<&str>, program: &[&str]| Reply::Begun {
        folder: "/작업/a \"b\"".into(),
        command: command.map(str::to_owned),
        program: program.iter().map(|word| (*word).to_owned()).collect(),
        watch: program.get(1).map(|_| watch.clone()),
    };
    let reopen = Call::Reopen { id: id(ID) };
    let sessions = Call::Sessions { space: id(ID) };
    let adopt = read_call(CALLS[54]).unwrap();
    let [list, judge, dismiss] = [55, 56, 57].map(|n| read_call(CALLS[n]).unwrap());
    let Call::Judge(judged) = judge.clone() else {
        panic!()
    };
    let proposal = Proposal {
        id: id(ID),
        vault: "/볼트".into(),
        path: "모임/원장.md".into(),
        item: "K 1".into(),
        verdict: Verdict::Blocked,
        evidence: "a | b".into(),
        agent: id(OTHER),
        title: "검토".into(),
        at: 7,
    };
    let ledger = Ledger {
        proposals: vec![proposal; MAX_PROPOSALS],
        judged: vec![judged],
    };
    let past = Session {
        id: "c-1".into(),
        title: "표 만들기".into(),
        changed: 7,
    };
    let branches = Call::Branches { project: id(ID) };
    let clone = read_call(CALLS[8]).unwrap();
    let make = read_call(CALLS[12]).unwrap();
    let archive = read_call(CALLS[13]).unwrap();
    let agents = [19, 22, 24, 26, 27, 28, 31, 33, 36].map(|n| read_call(CALLS[n]).unwrap());
    let [run, cap, say, shelve, follow, settle, manner, keep, forget] = agents;
    let [describe, erase, enter] = [37, 39, 40].map(|n| read_call(CALLS[n]).unwrap());
    let [schedule, set, delete] = [45, 46, 47].map(|n| read_call(CALLS[n]).unwrap());
    let [gather, confirm, place] = [43, 44, 64].map(|n| read_call(CALLS[n]).unwrap());
    let shelf = |folder: &str, all| {
        let folder = folder.to_owned();
        Reply::Organized(Shelf { folder, all })
    };
    let many = (0..MAX_BRANCHES).map(|n| format!("feat/{n}")).collect();
    for (call, reply) in [
        (&schedule, Reply::Added(id(OTHER))),
        (&set, Reply::Done),
        (&delete, Reply::Done),
        (&branches, Reply::Branches(Vec::new())),
        (&branches, Reply::Branches(many)),
        (&clone, Reply::Added(id(OTHER))),
        (&make, Reply::Added(id(OTHER))),
        (&archive, Reply::Done),
        (&open, Reply::Added(id(OTHER))),
        (&begin, begun(None, &[])),
        (&begin, begun(Some("echo 'a'"), &[])),
        (&begin, begun(None, &["/a b/claude", "--resume", "c-1"])),
        (&reopen, Reply::Added(id(OTHER))),
        (&sessions, Reply::Sessions(vec![past.clone(); MAX_SESSIONS])),
        (&adopt, Reply::Added(id(OTHER))),
        (&list, Reply::Ledger(ledger)),
        (&list, Reply::Ledger(Ledger::default())),
        (&judge, Reply::Done),
        (&dismiss, Reply::Done),
        (&listed, Reply::Scripts(Some(scripts))),
        (&listed, Reply::Scripts(None)),
        (&trust, Reply::Done),
        (&launch, Reply::Added(id(OTHER))),
        (&again, Reply::Done),
        (&pulse, Reply::Done),
        (&end, Reply::Done),
        (&Call::Show { id: id(ID) }, Reply::Done),
        (&hello, Reply::Welcome(Role::App)),
        (&hello, Reply::Welcome(Role::Client)),
        (&hello, Reply::Welcome(Role::Tool)),
        (&Call::Status, status),
        (&Call::Watch, Reply::Overview(overview())),
        (&Call::Watch, Reply::Overview(Overview::default())),
        (&add, Reply::Added(id(ID))),
        (&Call::Stop, Reply::Done),
        (&Call::Look, Reply::Done),
        (&Call::Check, Reply::Done),
        (&enter, Reply::Done),
        (&run, Reply::Added(id(OTHER))),
        (&say, Reply::Done),
        (&Call::Halt { id: id(ID) }, Reply::Done),
        (&cap, Reply::Done),
        (&shelve, Reply::Done),
        (&settle, Reply::Done),
        (&manner, Reply::Done),
        (&keep, Reply::Done),
        (&forget, Reply::Done),
        (&describe, Reply::Done),
        (&erase, Reply::Done),
        (&follow, Reply::Timeline(timeline())),
        (&follow, Reply::Timeline(Timeline::default())),
        (&gather, shelf("정리", organized())),
        (&gather, shelf("자료/모음", Vec::new())),
        (&place, Reply::Done),
        (&confirm, Reply::Done),
        (
            &Call::Answer { id: id(ID) },
            Reply::Answer("답\n둘째".into()),
        ),
    ] {
        let line = answer(Some(key(9)), &Ok(reply.clone()));
        let Some(Incoming::Answer(back, value)) = read_incoming(line.as_bytes()) else {
            panic!("{line}");
        };
        assert_eq!(back, key(9));
        assert_eq!(Reply::decode(call, &value), Ok(reply));
    }
}

#[test]
fn a_session_that_could_be_an_option_is_refused() {
    let call = Call::Sessions { space: id(ID) };
    let read = |session: &str, title: &str, times: usize| {
        let one = format!(r#"{{"session":"{session}","title":"{title}","changed":1}}"#);
        let all = vec![one; times].join(",");
        let value = parse(format!(r#"{{"sessions":[{all}]}}"#).as_bytes()).unwrap();
        Reply::decode(&call, &value)
    };
    assert!(read("g-1", "글", MAX_SESSIONS).is_ok());
    assert_eq!(read("g-1", "글", MAX_SESSIONS + 1), Err(Refusal::Invalid));
    for (session, title) in [
        ("-g", "글"),
        ("", "글"),
        ("../g", "글"),
        ("g", ""),
        ("g", "a\\u0000"),
    ] {
        assert_eq!(read(session, title, 1), Err(Refusal::Invalid), "{session}");
    }
}

#[test]
fn every_refusal_and_notice_survives_the_wire() {
    let mut told = Vec::new();
    for refusal in [
        Refusal::Denied,
        Refusal::Missing,
        Refusal::Taken(id(ID)),
        Refusal::Unusable,
        Refusal::Full,
        Refusal::Unsaved,
        Refusal::Stranger,
        Refusal::Absent,
        Refusal::Barred,
        Refusal::Disabled,
        Refusal::Unopened,
        Refusal::Exists,
        Refusal::Unversioned,
        Refusal::Unsafe,
        Refusal::Offline,
        Refusal::Unseen,
        Refusal::Gitless,
        Refusal::Failed,
        Refusal::Uninstalled,
        Refusal::Busy,
        Refusal::Unstarted,
        Refusal::Armed,
        Refusal::Unguarded,
        Refusal::Spent,
        Refusal::Away,
        Refusal::Untrusted,
        Refusal::Unknown,
        Refusal::Invalid,
    ] {
        for to in [Some(key(1)), None] {
            let line = answer(to.clone(), &Err(refusal));
            let read = read_incoming(line.as_bytes());
            assert_eq!(read, Some(Incoming::Refused(to, refusal)));
        }
        told.push(refusal.to_string());
    }
    assert!(told.iter().all(|text| !text.is_empty()));
    told.sort_unstable();
    told.dedup();
    assert_eq!(told.len(), 28);
    for news in [
        News::Overview(overview()),
        News::Moments(id(ID), timeline()),
        News::Stopping,
    ] {
        let read = read_incoming(notice(&news).as_bytes());
        assert_eq!(read, Some(Incoming::News(news)));
    }
    let strange = br#"{"jsonrpc":"2.0","id":1,"error":{"code":3,"message":"?"}}"#;
    let read = read_incoming(strange);
    assert_eq!(
        read,
        Some(Incoming::Refused(Some(key(1)), Refusal::Invalid))
    );
}

#[test]
fn wrong_members_are_refused_and_extra_ones_ignored() {
    let long = format!(
        r#""project.add","params":{{"path":"/{}"}}"#,
        "a".repeat(1_024)
    );
    let name = |name: &str| format!(r#""project.rename","params":{{"id":"{ID}","name":"{name}"}}"#);
    let run = |command: &str| {
        format!(r#""terminal.open","params":{{"space":"{ID}","command":{command}}}"#)
    };
    let cap = |cap: &str| format!(r#""agent.cap","params":{{"id":"{ID}","cap":{cap}}}"#);
    let finish = |code: &str| format!(r#""terminal.finish","params":{{"id":"{ID}"{code}}}"#);
    let make = |rest: &str| format!(r#""space.make","params":{{"project":"{ID}"{rest}}}"#);
    let archive = |rest: &str| format!(r#""space.archive","params":{{"id":"{ID}"{rest}}}"#);
    let clone = |repository: &str| {
        format!(r#""project.clone","params":{{"repository":"{repository}","path":"/a"}}"#)
    };
    for rest in [
        r#""agent.sign_in","params":{}"#,
        r#""agent.sign_in","params":{"provider":"다른 것"}"#,
        r#""terminal.open","params":{}"#,
        r#""terminal.show","params":{"id":"a"}"#,
        &run("1"),
        &run("null"),
        &run(r#"" ""#),
        &run(r#""a\nb""#),
        &run(r#""a\u001bb""#),
        &run("\"a\u{202e}b\""),
        &run(&format!("\"{}\"", "a".repeat(MAX_COMMAND + 1))),
        &cap("0"),
        &cap("-1"),
        &cap("1.5"),
        &cap("null"),
        &cap("\"1\""),
        &cap("18446744073709551616"),
        &finish(""),
        &finish(r#","code":256"#),
        &finish(r#","code":-1"#),
        &finish(r#","code":"0""#),
        &make(""),
        &make(r#","new":"a","branch":"b""#),
        &make(r#","new":"a","pull":1"#),
        &make(r#","new":1"#),
        &make(r#","new":"-b""#),
        &make(r#","new":" a""#),
        &make(r#","branch":"--force""#),
        &make(r#","branch":"a b""#),
        &make(r#","pull":0"#),
        &make(r#","pull":4294967296"#),
        &make(r#","pull":"1""#),
        &clone("https://github.com/o/r"),
        &clone("https://example.com/o/r.git"),
        &clone("ext::sh -c id"),
        &clone("--upload-pack=id"),
        &archive(""),
        &archive(r#","archived":1"#),
        r#""hello""#,
        r#""hello","params":{"mode":1}"#,
        r#""hello","params":{"mode":"Window"}"#,
        r#""project.add","params":{"path":"a"}"#,
        r#""project.add","params":{"path":""}"#,
        r#""project.add","params":{"path":"/a\u0000b"}"#,
        r#""project.add","params":{"path":"/a\nb"}"#,
        r#""project.add","params":{"path":"/a\u202eb"}"#,
        r#""project.add","params":{"path":"/a\u2029b"}"#,
        r#""project.add","params":[]"#,
        r#""project.remove","params":{"id":"1"}"#,
        &long,
        &name(""),
        &name("  "),
        &name(r"a\tb"),
        &name("\u{2066}a"),
        &name("a\u{200f}"),
        &name(&"가".repeat(101)),
    ] {
        assert_eq!(read_call(rest), Err(Refusal::Invalid), "{rest}");
    }
    let unknown = read_call(r#""project.delete","params":{}"#);
    assert_eq!(unknown, Err(Refusal::Unknown));
    let extra = read_call(r#""project.add","params":{"path":"/a","new":[1]}"#);
    assert_eq!(extra, Ok(Call::Add { path: "/a".into() }));
    let renamed = read_call(&name(&format!(" {} ", "가".repeat(100)))).unwrap();
    assert!(matches!(renamed, Call::Rename { name, .. } if name == "가".repeat(100)));
    for line in [
        "",
        "1",
        "[]",
        r#"{"jsonrpc":"2.0","method":"status"}"#,
        r#"{"id":1,"method":"status"}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
    ] {
        assert_eq!(read_request(line.as_bytes()), None);
    }
    let deep = format!("{}{}", "[".repeat(20), "]".repeat(20));
    let nested = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"status","params":{deep}}}"#);
    assert_eq!(read_request(nested.as_bytes()), None);
}

#[test]
fn only_the_window_settles_and_a_tool_only_looks() {
    for call in CALLS.map(|rest| read_call(rest).unwrap()) {
        assert!(call.allows(Role::App));
        let decides = matches!(
            call.method(),
            "agent.settle"
                | "agent.cap"
                | "agent.manner"
                | "agent.delete"
                | "agent.sign_in"
                | "profile.keep"
                | "profile.forget"
                | "journal.set"
                | "organized.list"
                | "agent.helpers"
                | "agent.recipe"
                | "agent.reopen"
                | "session.list"
                | "session.adopt"
                | "ledger.list"
                | "ledger.judge"
                | "ledger.dismiss"
                | "script.list"
                | "script.trust"
                | "script.run"
                | "organized.keep"
                | "organized.place"
                | "schedule.add"
                | "schedule.set"
                | "schedule.delete"
        );
        let unasked = matches!(&call, Call::Run { setup, .. } if setup.is_plain());
        let window = decides || unasked;
        assert_eq!(call.allows(Role::Client), !window, "{}", call.method());
        let open = matches!(call.method(), "hello" | "status");
        assert_eq!(call.allows(Role::Tool), open, "{}", call.method());
    }
}

#[test]
fn a_pull_request_is_read_only_from_its_whole_address() {
    for (line, expected) in [
        (
            "https://github.com/o-1/r.js/pull/12",
            Some(("o-1/r.js", 12)),
        ),
        ("만듦: https://github.com/o/r/pull/7.", Some(("o/r", 7))),
        ("https://github.com/o/r/pull/7?a=b", Some(("o/r", 7))),
        ("https://github.com/o/r/pull/7/files", None),
        ("https://github.com/o/r/pull/7a", None),
        ("https://github.com/o/r/pull/7가", None),
        ("https://github.com/o/r/pull/0", None),
        ("https://github.com/o/r/pull/99999999999999999999", None),
        ("https://github.com/o/r/pull/", None),
        ("https://github.com/o/r/issues/7", None),
        ("https://github.com/o/r.git/pull/7", None),
        ("https://github.com/-o/r/pull/7", None),
        ("https://github.com/o/../pull/7", None),
        ("https://example.com/o/r/pull/7", None),
        ("http://github.com/o/r/pull/7", None),
        ("", None),
    ] {
        let pull = Pull::found(3, line);
        let found = pull.as_ref().map(|one| (&*one.repository, one.number));
        assert_eq!(found, expected, "{line}");
        let again = pull.as_ref().map(|one| Pull::found(3, &one.address()));
        assert_eq!(again, pull.map(Some), "{line}");
    }
}

#[test]
fn organized_notes_are_gathered_only_in_a_plain_folder() {
    for (folder, usable) in [
        ("정리", true),
        ("자료/모음", true),
        ("", false),
        ("/정리", false),
        ("정리/", false),
        ("a//b", false),
        ("../밖", false),
        (".trash", false),
        ("자료/.숨김", false),
        ("a\\u0000b", false),
    ] {
        let params = format!(r#"{{"vault":"/볼트","folder":"{folder}"}}"#);
        let call = read_call(&format!(r#""organized.place","params":{params}"#));
        assert_eq!(call.is_ok(), usable, "{folder}");
    }
}

#[test]
fn a_list_that_breaks_a_limit_is_refused() {
    let whole = projects();
    assert_eq!(decode_projects(&encode_projects(&whole)), Some(whole));
    let broken = |change: fn(&mut Vec<Project>)| {
        let mut list = projects();
        change(&mut list);
        decode_projects(&encode_projects(&list))
    };
    for change in [
        |list: &mut Vec<Project>| list[0].id = list[1].id,
        |list: &mut Vec<Project>| list[0].spaces[0].id = list[1].id,
        |list: &mut Vec<Project>| list[0].spaces.clear(),
        |list: &mut Vec<Project>| list[0].spaces[0].path = "a".into(),
        |list: &mut Vec<Project>| list[0].spaces[0].branch = Some(String::new()),
        |list: &mut Vec<Project>| list[0].spaces[0].branch = Some("b".repeat(256)),
        |list: &mut Vec<Project>| list[0].spaces[0].branch = Some("a\u{61c}".into()),
        |list: &mut Vec<Project>| list[0].name = "\n".into(),
    ] {
        assert_eq!(broken(change), None);
    }
    let grown = |projects: usize, spaces: usize| -> Option<usize> {
        let list: Vec<_> = (0..projects)
            .map(|_| {
                let mut project = self::projects().remove(0);
                project.id = Id::new().unwrap();
                let space = project.spaces.remove(0);
                let fresh = |_| Space {
                    id: Id::new().unwrap(),
                    ..space.clone()
                };
                project.spaces = (0..spaces).map(fresh).collect();
                project
            })
            .collect();
        decode_projects(&encode_projects(&list)).map(|list| list.len())
    };
    assert_eq!(grown(MAX_PROJECTS, 5), Some(MAX_PROJECTS));
    assert_eq!(grown(MAX_PROJECTS + 1, 1), None);
    assert_eq!(grown(MAX_SPACES / MAX_FAMILY, MAX_FAMILY), Some(5));
    assert_eq!(grown(MAX_SPACES / MAX_FAMILY + 1, MAX_FAMILY), None);
    assert_eq!(grown(1, MAX_FAMILY + 1), None);
}

#[test]
fn a_record_of_organized_notes_that_breaks_a_limit_is_refused() {
    let whole = organized();
    assert_eq!(decode_organized(&encode_organized(&whole)), Some(whole));
    for change in [
        |one: &mut Organized| one.vault = "노트".into(),
        |one: &mut Organized| one.path = String::new(),
        |one: &mut Organized| one.path = "정리/../../밖.md".into(),
        |one: &mut Organized| one.form = String::new(),
        |one: &mut Organized| one.form = "Decision".into(),
        |one: &mut Organized| one.form = "d".repeat(21),
        |one: &mut Organized| one.sources = vec!["가\n나".into()],
        |one: &mut Organized| one.sources = vec!["가".into(); 201],
        |one: &mut Organized| one.kept = Some(DIGEST.to_uppercase()),
        |one: &mut Organized| one.kept = Some("ab".into()),
    ] {
        let mut all = organized();
        change(&mut all[0]);
        assert_eq!(decode_organized(&encode_organized(&all)), None, "{all:?}");
    }
    let many = vec![organized().remove(1); 5_001];
    assert_eq!(decode_organized(&encode_organized(&many)), None);
    let keep = CALLS[44];
    for (from, to) in [
        (DIGEST, "ba78"),
        ("정리/표.md", "../표.md"),
        ("정리/표.md", ""),
        (ID, "01"),
    ] {
        let broken = read_call(&keep.replace(from, to));
        assert_eq!(broken, Err(Refusal::Invalid), "{to}");
    }
}

#[test]
fn a_branch_name_is_one_that_git_takes() {
    let long = "a".repeat(255);
    for name in ["a", "feat/새것", "v1.2", "a@b", "#1", "a-b_c", &long] {
        assert_eq!(clean_branch(&format!(" {name}\t")), Some(name));
    }
    let long = "a".repeat(256);
    for name in [
        "",
        " ",
        "@",
        "HEAD",
        "-a",
        "--force",
        "a b",
        "a..b",
        "a~1",
        "a^",
        "a:b",
        "a?",
        "a*",
        "a[b",
        "a\\b",
        "a@{1",
        "/a",
        "a/",
        "a//b",
        ".a",
        "a/.b",
        "a.",
        "a.lock",
        "a.lock/b",
        "a\nb",
        "a\u{202e}b",
        &long,
    ] {
        assert_eq!(clean_branch(name), None, "{name:?}");
    }
}

#[test]
fn only_github_repositories_are_taken() {
    for (address, clean) in [
        ("o/r", "https://github.com/o/r.git"),
        (" o-1/r_2.x.git ", "https://github.com/o-1/r_2.x.git"),
        ("https://github.com/o/r/", "https://github.com/o/r.git"),
        ("https://github.com/o/r.git", "https://github.com/o/r.git"),
        ("git@github.com:o/r", "git@github.com:o/r.git"),
    ] {
        assert_eq!(clean_repository(address).as_deref(), Some(clean));
        assert_eq!(clean_repository(clean).as_deref(), Some(clean));
    }
    assert_eq!(repository_name("https://github.com/o/r_2.x.git"), "r_2.x");
    assert_eq!(repository_name("git@github.com:o/r.git"), "r");
    for address in [
        "",
        "o",
        "o/",
        "/r",
        "o/r/x",
        "o/..",
        "o/.",
        "o/.git",
        "-o/r",
        "o/-r",
        "o/r s",
        "o/가",
        "http://github.com/o/r",
        "https://example.com/o/r",
        "https://github.com.evil/o/r",
        "https://git@github.com/o/r",
        "git@example.com:o/r",
        "ssh://git@github.com/o/r",
        "file:///o/r",
        "ext::sh -c id",
        "../r",
        "o/r#main",
        "o/r?x",
    ] {
        assert_eq!(clean_repository(address), None, "{address:?}");
    }
}

#[test]
fn a_terminal_tells_how_far_it_has_come() {
    use Stage::*;
    let stages: Vec<_> = terminals().iter().map(Terminal::stage).collect();
    assert_eq!(stages, [Opening, Open, Open, Open, Closed]);
    let mut running = terminal(Some("make"));
    running.began = Some(1);
    assert_eq!(running.stage(), Running);
}

#[test]
fn terminals_that_break_a_limit_are_refused() {
    let whole = terminals();
    assert_eq!(decode_terminals(&encode_terminals(&whole)), Some(whole));
    let twice = vec![terminal(None); 2];
    assert_eq!(decode_terminals(&encode_terminals(&twice)), None);
    let many = |count| -> Vec<_> { (0..count).map(|_| terminal(None)).collect() };
    let read = |count| decode_terminals(&encode_terminals(&many(count))).map(|all| all.len());
    assert_eq!(read(MAX_TERMINALS), Some(MAX_TERMINALS));
    assert_eq!(read(MAX_TERMINALS + 1), None);
    let good = format!(r#"{{"id":"{ID}","space":"{OTHER}","number":1,"opened":2}}"#);
    let read = |text: &str| decode_terminals(&parse(format!("[{text}]").as_bytes()).unwrap());
    assert!(read(&good).is_some());
    for (from, to) in [
        ("\"number\":1", "\"number\":-1"),
        ("\"opened\":2", "\"opened\":2,\"closed\":1"),
        ("\"opened\":2", "\"opened\":2,\"ended\":3,\"code\":999"),
        ("\"opened\":2", "\"opened\":2,\"command\":\"a\\nb\""),
        ("\"opened\":2", "\"began\":3"),
    ] {
        assert_eq!(read(&good.replace(from, to)), None, "{to}");
    }
}

#[test]
fn an_instruction_is_plain_text_of_a_bounded_length() {
    let longest = "가".repeat(MAX_INSTRUCTION / 3);
    for (text, clean) in [
        ("  시켜라\n\n\t- 하나 ", Some("시켜라\n\n\t- 하나")),
        (&longest, Some(longest.as_str())),
        (&format!("{longest}가"), None),
        (" \n ", None),
        ("a\u{1b}[2J", None),
        ("a\r\nb", None),
        ("a \u{202E} b", None),
    ] {
        assert_eq!(clean_instruction(text), clean, "{text:?}");
    }
    let say = |text: &str| Call::Say {
        id: id(ID),
        text: text.to_owned(),
        attached: Vec::new(),
    };
    let quotes = say(&"\"".repeat(MAX_INSTRUCTION));
    let line = request(key(i64::MIN), &quotes);
    assert!(line.len() <= MAX_REQUEST);
    assert_eq!(
        read_request(line.as_bytes()),
        Some((key(i64::MIN), Ok(quotes)))
    );
    for text in ["", " a", "a\u{7}", &format!("{longest}가")] {
        let line = request(key(1), &say(text));
        let read = read_request(line.as_bytes());
        assert_eq!(read, Some((key(1), Err(Refusal::Invalid))), "{text:?}");
    }
}

#[test]
fn attached_notes_are_bounded_and_come_from_the_window() {
    let note = |name: &str, size: usize| Excerpt::new(name, &"\"".repeat(size));
    let say = |attached: Vec<Excerpt>| Call::Say {
        id: id(ID),
        text: "읽어 줘".to_owned(),
        attached,
    };
    let clean = Excerpt::new("가\n나", " 첫\r\n\u{202E}둘\t셋\u{0} ");
    assert_eq!((&*clean.name, &*clean.text), ("가 나", "첫\n둘\t셋"));
    let full = say(vec![note(&"가".repeat(341), MAX_EXCERPT); 2]);
    let many = say(vec![note("가", 1); MAX_EXCERPTS]);
    for call in [&full, &many] {
        let line = request(key(1), call);
        assert!(line.len() <= MAX_LONG_REQUEST);
        assert_eq!(
            read_request(line.as_bytes()),
            Some((key(1), Ok(call.clone())))
        );
        for role in [Role::Client, Role::App, Role::Tool] {
            assert_eq!(call.allows(role), role == Role::App);
        }
    }
    assert!(say(Vec::new()).allows(Role::Client));
    let raw = |name: &str, text: &str| Excerpt {
        name: name.to_owned(),
        text: text.to_owned(),
    };
    for attached in [
        vec![note("가", 1); MAX_EXCERPTS + 1],
        vec![note("가", MAX_EXCERPT + 1)],
        vec![
            note("가", MAX_EXCERPT),
            note("나", MAX_EXCERPT),
            note("다", 1),
        ],
        vec![note(&"가".repeat(342), 1)],
        vec![raw("", "글")],
        vec![raw("가\n나", "글")],
        vec![raw("가", " \n")],
        vec![raw("가", "글\u{1b}[2J")],
    ] {
        let line = request(key(1), &say(attached.clone()));
        let read = read_request(line.as_bytes());
        assert_eq!(read, Some((key(1), Err(Refusal::Invalid))), "{attached:?}");
    }
    let none =
        request(key(1), &say(Vec::new())).replace("\"읽어 줘\"", "\"읽어 줘\",\"attached\":[]");
    assert_eq!(
        read_request(none.as_bytes()),
        Some((key(1), Err(Refusal::Invalid)))
    );
}

fn change(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1)
}

#[test]
fn agents_and_moments_that_break_a_limit_are_refused() {
    let one = &agents()[0];
    let saved = to_string(&one.encode()).unwrap();
    let read = |text: &str| Agent::decode(&parse(text.as_bytes()).unwrap());
    assert_eq!(read(&saved).as_ref(), Some(one));
    let long = "a".repeat(101);
    for (from, to) in [
        ("\"claude\"", "\"gpt\""),
        ("\"working\"", "\"busy\""),
        ("\"첫 지시\"", "\"\""),
        ("\"첫 지시\"", "\"a\\nb\""),
        ("\"첫 지시\"", &format!("\"{long}\"")),
        ("\"synthetic-1\"", "\"a\\u202eb\""),
        ("\"tokens\":3", "\"tokens\":-3"),
        ("\"deed\":\"run\"", "\"deed\":\"\""),
        ("\"asks\":[", "\"asks\":[1,"),
        ("[\"표\",\"급함\"]", "\"표\""),
        ("[\"표\",\"급함\"]", "[\"표\",3]"),
        ("[\"표\",\"급함\"]", "[\"표\",\"표\"]"),
        ("[\"표\",\"급함\"]", "[\"\"]"),
        ("[\"표\",\"급함\"]", "[\"#표\"]"),
        ("[\"표\",\"급함\"]", "[\"표 급함\"]"),
        ("[\"표\",\"급함\"]", "[\"표\\u202e\"]"),
        ("[\"표\",\"급함\"]", "[\"123456789012345678901\"]"),
        ("[\"표\",\"급함\"]", "[\"1\",\"2\",\"3\",\"4\",\"5\",\"6\"]"),
    ] {
        assert_eq!(read(&change(&saved, from, to)), None, "{to}");
    }
    for (what, detail, fits) in [
        (MAX_ASKED, 0, true),
        (0, MAX_ASKED, true),
        (1, MAX_ASKED - 1, true),
        (1, MAX_ASKED, false),
        (MAX_ASKED + 1, 0, false),
    ] {
        let asks = vec![Ask {
            what: "a".repeat(what),
            detail: "b".repeat(detail),
            ..ask(1, Deed::Run)
        }];
        let agent = Agent {
            asks,
            ..one.clone()
        };
        let saved = to_string(&agent.encode()).unwrap();
        assert_eq!(read(&saved).is_some(), fits, "{what} {detail}");
    }
    let sent = |agents: Vec<Agent>| {
        let news = News::Overview(Overview {
            agents,
            ..Overview::default()
        });
        read_incoming(notice(&news).as_bytes()) == Some(Incoming::News(news))
    };
    let with = |count: u64| Agent {
        id: Id::new().unwrap(),
        asks: (0..count).map(|id| ask(id, Deed::Run)).collect(),
        ..one.clone()
    };
    assert!(sent(vec![with(6), with(6)]));
    assert!(!sent(vec![with(6), with(7)]));
    assert!(!sent(vec![one.clone(), one.clone()]));
    let two = |id| Agent {
        asks: vec![ask(id, Deed::Run), ask(1, Deed::Read)],
        ..one.clone()
    };
    assert!(sent(vec![two(2)]) && !sent(vec![two(1)]));
    assert!(sent((0..MAX_AGENTS).map(|_| with(0)).collect()));
    assert!(!sent((0..=MAX_AGENTS).map(|_| with(0)).collect()));
    let read = |text: &str| Moment::decode(&parse(text.as_bytes()).unwrap());
    let said = |bytes: usize| format!(r#"{{"at":1,"act":"said","text":"{}"}}"#, "a".repeat(bytes));
    assert!(read(&said(MAX_WRITING)).is_some());
    let call = "b".repeat(101);
    for text in [
        &said(MAX_WRITING + 1),
        r#"{"at":1,"act":"sung","text":"a"}"#,
        r#"{"act":"said","text":"a"}"#,
        r#"{"at":1,"act":"called","call":"a b","deed":"run","what":""}"#,
        r#"{"at":1,"act":"called","call":"","deed":"run","what":""}"#,
        &format!(r#"{{"at":1,"act":"called","call":"{call}","deed":"run","what":""}}"#),
        r#"{"at":1,"act":"returned","call":"a","text":""}"#,
        r#"{"at":1,"act":"settled","ask":1,"judge":"person"}"#,
        r#"{"at":1,"act":"settled","ask":1,"allowed":1,"judge":"person"}"#,
        r#"{"at":1,"act":"settled","ask":1,"allowed":true,"judge":"agent"}"#,
        r#"{"at":1,"act":"turned","end":"done","input":1,"output":2}"#,
    ] {
        assert_eq!(read(text), None, "{text}");
    }
    let many = |count: usize| {
        let moments = vec![timeline().moments[0].clone(); count];
        let news = News::Moments(id(ID), Timeline { first: 0, moments });
        read_incoming(notice(&news).as_bytes()).is_some()
    };
    assert!(many(MAX_MOMENTS) && !many(MAX_MOMENTS + 1));
}

#[test]
fn a_setup_carries_a_command_only_when_it_is_a_plain_one() {
    let run = |rest: &str| {
        let head = format!(r#""agent.run","params":{{"space":"{ID}","text":"해""#);
        read_call(&format!("{head}{rest}}}"))
    };
    let long = format!(r#","provider":"command","command":"{}""#, "a".repeat(1_001));
    for wrong in [
        "",
        r#","provider":"gemini""#,
        r#","provider":"claude","command":"ls""#,
        r#","provider":"command""#,
        r#","provider":"command","command":" ""#,
        r#","provider":"command","command":"a\nb""#,
        r#","provider":"command","command":"ls","model":"opus""#,
        r#","provider":"command","command":"ls","manner":"read""#,
        r#","provider":"command","command":"ls","cap":9"#,
        r#","provider":"claude","manner":"write""#,
        r#","provider":"claude","manner":1"#,
        &long,
    ] {
        assert_eq!(run(wrong), Err(Refusal::Invalid), "{wrong}");
    }
    let read = run(r#","provider":"command","command":" ls -a ""#);
    let Ok(Call::Run { setup, .. }) = read else {
        panic!("{read:?}");
    };
    assert_eq!(setup, plain("ls -a"));
}

#[test]
fn an_organizer_only_reads_a_whole_vault_and_names_its_sources_and_forms() {
    let run = |notes: &str, rest: &str| {
        let head = format!(r#""agent.run","params":{{"space":"{ID}","text":"해","provider":"#);
        read_call(&format!(r#"{head}{rest},"notes":{notes}}}"#))
    };
    let vault = r#"{"vault":"/노트","folder":"","adds":false}"#;
    let claude = |from: &str| format!(r#""claude","manner":"read","organizing":{{{from}}}"#);
    let many = vec![r#""가.md""#; 17].join(",");
    for (from, wanted) in [
        (
            r#""notes":["가/나.md","다#둘째"],"forms":["summary","mindmap"]"#,
            Material::Notes(vec!["가/나.md".into(), "다#둘째".into()]),
        ),
        (
            r#""folder":"회의/주간","forms":[]"#,
            Material::Folder("회의/주간".into()),
        ),
        (r#""days":366,"forms":[]"#, Material::Days(366)),
        (
            &format!(r#""agent":"{OTHER}","forms":[]"#),
            Material::Agent(id(OTHER)),
        ),
    ] {
        let call = run(vault, &claude(from)).unwrap();
        let Call::Run { setup, .. } = &call else {
            panic!("{call:?}")
        };
        assert_eq!(setup.grant(), Access::Saves.into());
        assert_eq!(setup.organizing.as_ref().unwrap().from, wanted);
        assert!(call.allows(Role::App) && !call.allows(Role::Client));
        let line = request(key(3), &call);
        assert_eq!(read_request(line.as_bytes()), Some((key(3), Ok(call))));
    }
    let good = claude(r#""days":7,"forms":[]"#);
    for (notes, rest) in [
        (
            r#"{"vault":"/노트","folder":"회의","adds":false}"#,
            good.clone(),
        ),
        (r#"{"vault":"/노트","folder":"","adds":true}"#, good.clone()),
        (vault, good.replace(r#""manner":"read","#, "")),
        (vault, good.replace("claude", "agy")),
        (vault, claude(r#""forms":[]"#)),
        (vault, claude(r#""days":7"#)),
        (vault, claude(r#""days":7,"folder":"가","forms":[]"#)),
        (vault, claude(r#""days":0,"forms":[]"#)),
        (vault, claude(r#""days":367,"forms":[]"#)),
        (vault, claude(r#""notes":[],"forms":[]"#)),
        (vault, claude(r#""notes":["../밖.md"],"forms":[]"#)),
        (vault, claude(r#""notes":["/가.md"],"forms":[]"#)),
        (vault, claude(r#""notes":[".숨김/가.md"],"forms":[]"#)),
        (vault, claude(&format!(r#""notes":[{many}],"forms":[]"#))),
        (vault, claude(r#""folder":"","forms":[]"#)),
        (vault, claude(r#""days":7,"forms":["summary","summary"]"#)),
        (vault, claude(r#""days":7,"forms":["Summary"]"#)),
    ] {
        assert_eq!(run(notes, &rest), Err(Refusal::Invalid), "{notes} {rest}");
    }
    let profile =
        format!(r#""profile.keep","params":{{"name":"정리","provider":{good},"notes":{vault}}}"#);
    assert_eq!(read_call(&profile), Err(Refusal::Invalid));
}

#[test]
fn a_profile_has_a_name_of_its_own_and_a_short_note() {
    let whole = profiles();
    assert_eq!(decode_profiles(&encode_profiles(&whole)), Some(whole));
    let one = profiles()[0].clone();
    let named = |count: usize| {
        let all = (0..count).map(|n| Profile {
            name: format!("프로필 {n}"),
            ..one.clone()
        });
        decode_profiles(&encode_profiles(&all.collect::<Vec<_>>())).is_some()
    };
    assert!(named(MAX_PROFILES) && !named(MAX_PROFILES + 1));
    assert_eq!(
        decode_profiles(&encode_profiles(&[one.clone(), one.clone()])),
        None
    );
    let noted = |note: String| {
        let profile = Profile {
            note,
            ..one.clone()
        };
        decode_profiles(&encode_profiles(&[profile])).is_some()
    };
    assert!(noted(String::new()) && noted("가".repeat(MAX_NOTE)));
    assert!(!noted("가".repeat(MAX_NOTE + 1)));
    assert!(!noted("한 줄\n두 줄".into()));
    for (note, clean) in [(" 메모 ", Some("메모")), ("  ", Some("")), ("a\tb", None)] {
        assert_eq!(clean_note(note), clean);
    }
    let saved = to_string(&encode_profiles(&[one])).unwrap();
    let read = |text: &str| decode_profiles(&parse(text.as_bytes()).unwrap());
    assert!(read(&saved).is_some());
    for (from, to) in [
        (r#""name":"훑어보기""#, r#""name":" ""#),
        (r#""note":"고치지 않고 읽기""#, r#""note":1"#),
        (r#""provider":"claude""#, r#""provider":"command""#),
        (r#""cap":200000"#, r#""cap":0"#),
    ] {
        assert_eq!(read(&change(&saved, from, to)), None, "{to}");
    }
}

#[test]
fn an_agent_carries_what_was_exchanged_last_and_counts_the_rest() {
    let mut agent = agents()[1].clone();
    (agent.trail, agent.past) = (Vec::new(), Past::default());
    let half = MAX_TRAIL / 2;
    let told = |at: usize| Moment {
        at: at as u64,
        act: Act::Told(format!("지시 {at}")),
    };
    let ran = |at: usize| Moment {
        at: at as u64,
        act: Act::Called {
            call: format!("c{at}"),
            deed: Deed::Run,
            what: "ls".into(),
        },
    };
    agent.trace(told(0));
    for at in 1..=half + 5 {
        agent.trace(ran(at));
    }
    assert_eq!(agent.trail.first(), Some(&told(0)));
    assert_eq!(agent.trail.get(1), Some(&ran(6)));
    assert_eq!((agent.trail.len(), agent.past.called), (half + 1, 5));
    for at in 1..=half {
        agent.trace(told(at));
    }
    assert_eq!((agent.trail.len(), agent.past.told), (MAX_TRAIL, 1));
    let read = |agent: &Agent| Agent::decode(&agent.encode());
    assert_eq!(read(&agent), Some(agent.clone()));
    let kept = agent.clone();
    agent.fold();
    let past = Past {
        told: half as u64 + 1,
        called: half as u64 + 5,
        ..Past::default()
    };
    assert_eq!((agent.trail.len(), agent.past), (0, past));
    assert_eq!(read(&agent), Some(agent));
    let with = |act: Act| Agent {
        trail: vec![Moment { at: 1, act }],
        ..kept.clone()
    };
    let long = "가".repeat(MAX_BRIEF + 1);
    let too_many = Agent {
        trail: vec![told(0); MAX_TRAIL + 1],
        ..kept.clone()
    };
    for refused in [
        too_many,
        Agent {
            trail: vec![ran(0); half + 1],
            ..kept.clone()
        },
        Agent {
            trail: vec![told(0); half + 1],
            ..kept.clone()
        },
        with(Act::Told(long.clone())),
        with(Act::Asked(ask(1, Deed::Run))),
        with(Act::Asked(Ask {
            what: long.clone(),
            detail: String::new(),
            ..ask(1, Deed::Run)
        })),
        with(Act::Returned {
            call: "a".into(),
            text: long,
            failed: false,
        }),
        with(Act::Said("말".into())),
    ] {
        assert_eq!(read(&refused), None, "{:?}", refused.trail.first());
    }
    let saved = to_string(&kept.encode()).unwrap();
    for (whole, spoiled) in [
        (r#""told":1"#, r#""told":"1""#),
        (r#""told":1"#, r#""tald":1"#),
        (r#""past":{"#, r#""past":1,"passed":{"#),
    ] {
        let spoiled = saved.replace(whole, spoiled);
        assert_ne!(spoiled, saved);
        let value = parse(spoiled.as_bytes()).unwrap();
        assert_eq!(Agent::decode(&value), None, "{spoiled}");
    }
}

#[test]
fn the_longest_list_fits_in_one_line() {
    let space = || Space {
        id: Id::new().unwrap(),
        name: "\u{1f600}".repeat(100),
        path: format!("/{}", "\"".repeat(1_023)),
        branch: Some("\\".repeat(255)),
        missing: true,
        archived: true,
    };
    let project = || Project {
        id: Id::new().unwrap(),
        name: "\"".repeat(100),
        spaces: (0..MAX_SPACES / MAX_PROJECTS).map(|_| space()).collect(),
    };
    let mut last = terminal(Some(&"\"".repeat(MAX_COMMAND)));
    (last.began, last.closed) = (Some(u64::MAX), true);
    (last.number, last.opened) = (u64::MAX, u64::MAX);
    last.ended = Some(Ending {
        at: u64::MAX,
        code: Some(255),
    });
    let fresh = |_| Terminal {
        id: Id::new().unwrap(),
        ..last.clone()
    };
    let half = "\u{1}".repeat(MAX_ASKED / 2);
    let asks = (0..MAX_ASKS as u64).map(|id| Ask {
        what: half.clone(),
        detail: half.clone(),
        ..ask(id, Deed::Search)
    });
    let mut asks = Some(asks.collect());
    let longest = plain(&"\"".repeat(MAX_COMMAND));
    let agent = |_| Agent {
        id: Id::new().unwrap(),
        title: "\u{1f600}".repeat(100),
        setup: longest.clone(),
        model: Some("\"".repeat(100)),
        tokens: u64::MAX,
        asks: asks.take().unwrap_or_default(),
        trail: (0..MAX_TRAIL)
            .map(|i| Moment {
                at: u64::MAX,
                act: if i < MAX_TRAIL / 2 {
                    Act::Returned {
                        call: "a".repeat(100),
                        text: "\u{1}".repeat(MAX_BRIEF),
                        failed: true,
                    }
                } else {
                    Act::Asked(Ask {
                        what: "\u{1}".repeat(MAX_BRIEF),
                        detail: String::new(),
                        ..ask(u64::MAX, Deed::Search)
                    })
                },
            })
            .collect(),
        past: Past {
            told: u64::MAX,
            turned: u64::MAX,
            asked: u64::MAX,
            settled: u64::MAX,
            called: u64::MAX,
            returned: u64::MAX,
        },
        note: Some(Noted {
            vault: format!("/{}", "\"".repeat(1_023)),
            path: "\"".repeat(1_023),
        }),
        ..agents()[1].clone()
    };
    let checkup = |provider| Checkup {
        provider,
        path: Some(format!("/{}", "\"".repeat(1_023))),
        version: Some("\"".repeat(100)),
        models: (0..MAX_MODELS)
            .map(|n| Model {
                id: format!("{n:/>100}"),
                name: "\"".repeat(100),
            })
            .collect(),
        trouble: Some("\"".repeat(100)),
        signed_out: true,
    };
    let news = News::Overview(Overview {
        projects: (0..MAX_PROJECTS).map(|_| project()).collect(),
        terminals: (0..MAX_TERMINALS).map(fresh).collect(),
        agents: (0..MAX_AGENTS).map(agent).collect(),
        checkups: Provider::ALL.map(checkup).to_vec(),
        profiles: (0..MAX_PROFILES)
            .map(|n| Profile {
                name: format!("{n:\">100}"),
                note: "\"".repeat(MAX_NOTE),
                setup: longest.clone(),
            })
            .collect(),
        schedules: (0..MAX_SCHEDULES)
            .map(|_| Schedule {
                name: "😀".repeat(100),
                text: "\"".repeat(MAX_INSTRUCTION),
                last_error: Some("\"".repeat(MAX_ERROR)),
                ..schedule()
            })
            .collect(),
        journal: Some(format!("/{}", "\"".repeat(1_023))),
        organized: u64::MAX,
    });
    let line = notice(&news);
    assert!(line.len() <= MAX_REPLY, "{}", line.len());
    assert_eq!(read_incoming(line.as_bytes()), Some(Incoming::News(news)));
    let call = Call::Add {
        path: format!("/{}", "\"".repeat(1_023)),
    };
    assert!(request(key(i64::MIN), &call).len() <= MAX_REQUEST);
}

#[test]
#[ignore]
fn fuzz_messages() {
    let crew = Overview {
        agents: agents(),
        ..Overview::default()
    };
    let rest = Overview {
        agents: Vec::new(),
        ..overview()
    };
    let samples: Vec<String> = CALLS
        .iter()
        .map(|rest| format!(r#"{{"jsonrpc":"2.0","id":7,"method":{rest}}}"#))
        .chain([
            answer(Some(key(1)), &Ok(Reply::Overview(crew.clone()))),
            answer(None, &Err(Refusal::Taken(id(ID)))),
            notice(&News::Overview(crew)),
            notice(&News::Overview(rest)),
            answer(Some(key(1)), &Ok(Reply::Timeline(timeline()))),
            notice(&News::Moments(id(ID), timeline())),
        ])
        .collect();
    let seeds: Vec<_> = samples.iter().map(|line| line.trim().as_bytes()).collect();
    kestrel_base::fuzz::run("proto", &seeds, |bytes| {
        if let Some((id, Ok(call))) = read_request(bytes) {
            let line = request(id.clone(), &call);
            assert_eq!(read_request(line.as_bytes()), Some((id, Ok(call))));
        }
        match read_incoming(bytes) {
            Some(Incoming::News(news)) => {
                let read = read_incoming(notice(&news).as_bytes());
                assert_eq!(read, Some(Incoming::News(news)));
            }
            Some(Incoming::Refused(id, refusal)) => {
                let read = read_incoming(answer(id.clone(), &Err(refusal)).as_bytes());
                assert_eq!(read, Some(Incoming::Refused(id, refusal)));
            }
            Some(Incoming::Answer(id, value)) => {
                for call in CALLS.map(|rest| read_call(rest).unwrap()) {
                    let Ok(reply) = Reply::decode(&call, &value) else {
                        continue;
                    };
                    let line = answer(Some(id.clone()), &Ok(reply.clone()));
                    let Some(Incoming::Answer(_, value)) = read_incoming(line.as_bytes()) else {
                        return Err("answer".into());
                    };
                    assert_eq!(Reply::decode(&call, &value), Ok(reply));
                }
            }
            None => {}
        }
        if let Ok(value) = parse(bytes)
            && let Some(list) = decode_projects(&value)
        {
            assert_eq!(decode_projects(&encode_projects(&list)), Some(list));
        }
        if let Ok(value) = parse(bytes)
            && let Some(list) = decode_terminals(&value)
        {
            assert_eq!(decode_terminals(&encode_terminals(&list)), Some(list));
        }
        if let Ok(value) = parse(bytes)
            && let Some(list) = decode_profiles(&value)
        {
            assert_eq!(decode_profiles(&encode_profiles(&list)), Some(list));
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_saved_list_carries_only_what_was_set() {
    let mut list = projects();
    list.truncate(1);
    list[0].spaces[0].branch = None;
    let Value::Array(saved) = encode_projects(&list) else {
        panic!();
    };
    let expected = format!(
        r#"{{"id":"{ID}","name":"첫 프로젝트","spaces":[{{"id":"{OTHER}","name":"기본","path":"/작업/a \"b\""}}]}}"#
    );
    assert_eq!(to_string(&saved[0]).unwrap(), expected);
}

#[test]
fn a_title_and_its_labels_are_written_on_one_line() {
    for (written, title, tags) in [
        ("표 고치기", "표 고치기", &[][..]),
        ("  표 고치기 #급함  #표 ", "표 고치기", &["급함", "표"]),
        ("표 #1 고치기", "표 #1 고치기", &[]),
        ("표 #", "표 #", &[]),
        ("표 # #급함", "표 #", &["급함"]),
        ("#급함", "#급함", &[]),
        ("#급함 #표", "#급함", &["표"]),
        ("표 #급함 #표 #급함", "표", &["표", "급함"]),
        ("표 #12345678901234567890", "표", &["12345678901234567890"]),
        ("표 #1 #2 #3 #4 #5", "표", &["1", "2", "3", "4", "5"]),
    ] {
        let split = split_title(written).unwrap();
        assert_eq!(split, (title.to_owned(), labels(tags)), "{written}");
        let joined = join_title(&split.0, &split.1);
        assert_eq!(split_title(&joined), Some(split), "{joined}");
    }
    let long = "가".repeat(101);
    for written in [
        "",
        "  ",
        &long,
        "표\n고치기",
        "표 #급\u{202e}함",
        "표 #a#b",
        "표 #123456789012345678901",
        "표 #1 #2 #3 #4 #5 #6",
    ] {
        assert_eq!(split_title(written), None, "{written}");
    }
    let many: String = (0..200_000).map(|n| format!(" #{n}")).collect();
    let start = Instant::now();
    assert_eq!(split_title(&format!("표{many}")), None);
    let limit = Duration::from_secs(1);
    assert!(is_within("200,000 labels", start.elapsed(), limit));
}

#[test]
fn a_new_name_is_taken_only_as_it_will_be_shown() {
    let describe = CALLS[37];
    for (from, to) in [
        ("\"표 고치기\"", "\"\""),
        ("\"표 고치기\"", "\" 표\""),
        ("\"표 고치기\"", "\"표\\n\""),
        ("\"표 고치기\"", "3"),
        ("\"title\":\"표 고치기\",", ""),
        ("\"급함\"", "\"급 함\""),
        ("\"급함\"", "null"),
        ("[\"표\",\"급함\"]", "null"),
    ] {
        let changed = change(describe, from, to);
        assert_eq!(read_call(&changed), Err(Refusal::Invalid), "{changed}");
    }
}

#[test]
fn notes_are_optional_and_tools_have_no_agent_argument() {
    let saved = parse(br#"[{"name":"old","provider":"claude"}]"#).unwrap();
    let mut profiles = decode_profiles(&saved).unwrap();
    assert_eq!(profiles[0].setup.notes, None);
    let notes = Notes {
        vault: "/노트".into(),
        folder: "기록".into(),
        adds: true,
    };
    profiles[0].setup.notes = Some(notes.clone());
    assert_eq!(
        decode_profiles(&encode_profiles(&profiles)),
        Some(profiles.clone())
    );
    let run = Call::Run {
        space: id(ID),
        setup: profiles[0].setup.clone(),
        text: "해".into(),
        attached: Vec::new(),
    };
    let tool = Call::Tool {
        name: "list_agents".into(),
        arguments: parse(b"{}").unwrap(),
    };
    for role in [Role::Client, Role::App, Role::Tool] {
        assert_eq!(run.allows(role), role == Role::App);
        assert_eq!(tool.allows(role), role == Role::Tool);
    }
    for call in [run, tool, Call::Status] {
        let line = request(key(1), &call);
        let line = format!("{}{line}", " ".repeat(MAX_REQUEST + 1 - line.len()));
        assert_eq!(
            read_request(line.as_bytes()),
            matches!(call, Call::Tool { .. }).then_some((key(1), Ok(call)))
        );
    }
    let change = Call::Notes {
        agent: id(ID),
        notes: Some(notes),
    };
    assert!(change.allows(Role::App));
    assert!(!change.allows(Role::Client));
    for (call, reply) in [
        (change, Reply::Done),
        (
            Call::Hello { mode: Mode::Tools },
            Reply::Tools(Access::Adds.into()),
        ),
        (
            Call::Tool {
                name: "list_agents".into(),
                arguments: parse(b"{}").unwrap(),
            },
            Reply::Tool {
                text: "끝".into(),
                failed: false,
            },
        ),
    ] {
        let line = request(key(1), &call);
        assert_eq!(
            read_request(line.as_bytes()),
            Some((key(1), Ok(call.clone())))
        );
        let Some(Incoming::Answer(_, v)) =
            read_incoming(answer(Some(key(1)), &Ok(reply.clone())).as_bytes())
        else {
            panic!()
        };
        assert_eq!(Reply::decode(&call, &v), Ok(reply));
    }
    for folder in [".", "..", "a/b", "숨\n김"] {
        profiles[0].setup.notes.as_mut().unwrap().folder = folder.into();
        assert!(decode_profiles(&encode_profiles(&profiles)).is_none());
    }
    assert!(
        read_call(r#""tool.call","params":{"agent":"a","name":"list_agents","arguments":{}}"#)
            .is_err()
    );
}

#[test]
fn moments_must_fit_one_reply() {
    let moment = Moment {
        at: 1,
        act: Act::Said("a".repeat(MAX_WRITING)),
    };
    for n in [MAX_REPLY / MAX_WRITING - 1, MAX_REPLY / MAX_WRITING] {
        let news = News::Moments(
            id(ID),
            Timeline {
                first: 0,
                moments: vec![moment.clone(); n],
            },
        );
        let line = notice(&news);
        assert_eq!(
            read_incoming(line.as_bytes()).is_some(),
            n < MAX_REPLY / MAX_WRITING
        );
    }
}
