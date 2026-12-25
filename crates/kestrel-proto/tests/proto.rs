#![cfg(test)]

use kestrel_base::id::Id;
use kestrel_json::{Value, parse, rpc, to_string};
use kestrel_proto::*;

const ID: &str = "01KD7Y3V2M8Q4R6S0T1V2W3X4Y";
const OTHER: &str = "01KD7Y3V2M8Q4R6S0T1V2W3X4Z";
const CALLS: [&str; 18] = [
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
];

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

fn overview() -> Overview {
    Overview {
        projects: projects(),
        terminals: terminals(),
    }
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
    assert_eq!(names.len(), CALLS.len() - 2);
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
    });
    let add = Call::Add { path: "/a".into() };
    let open = Call::Open {
        space: id(ID),
        command: None,
    };
    let begin = Call::Begin { id: id(ID) };
    let begun = |command: Option<&str>| Reply::Begun {
        folder: "/작업/a \"b\"".into(),
        command: command.map(str::to_owned),
    };
    let branches = Call::Branches { project: id(ID) };
    let clone = read_call(CALLS[8]).unwrap();
    let make = read_call(CALLS[12]).unwrap();
    let archive = read_call(CALLS[13]).unwrap();
    let many = (0..MAX_BRANCHES).map(|n| format!("feat/{n}")).collect();
    for (call, reply) in [
        (&branches, Reply::Branches(Vec::new())),
        (&branches, Reply::Branches(many)),
        (&clone, Reply::Added(id(OTHER))),
        (&make, Reply::Added(id(OTHER))),
        (&archive, Reply::Done),
        (&open, Reply::Added(id(OTHER))),
        (&begin, begun(None)),
        (&begin, begun(Some("echo 'a'"))),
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
    assert_eq!(told.len(), 20);
    for news in [News::Overview(overview()), News::Stopping] {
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
    let finish = |code: &str| format!(r#""terminal.finish","params":{{"id":"{ID}"{code}}}"#);
    let make = |rest: &str| format!(r#""space.make","params":{{"project":"{ID}"{rest}}}"#);
    let archive = |rest: &str| format!(r#""space.archive","params":{{"id":"{ID}"{rest}}}"#);
    let clone = |repository: &str| {
        format!(r#""project.clone","params":{{"repository":"{repository}","path":"/a"}}"#)
    };
    for rest in [
        r#""terminal.open","params":{}"#,
        r#""terminal.show","params":{"id":"a"}"#,
        &run("1"),
        &run("null"),
        &run(r#"" ""#),
        &run(r#""a\nb""#),
        &run(r#""a\u001bb""#),
        &run("\"a\u{202e}b\""),
        &run(&format!("\"{}\"", "a".repeat(MAX_COMMAND + 1))),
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
fn a_tool_may_only_say_hello_and_ask_for_the_status() {
    for call in CALLS.map(|rest| read_call(rest).unwrap()) {
        assert!(call.allows(Role::App) && call.allows(Role::Client));
        let open = matches!(call.method(), "hello" | "status");
        assert_eq!(call.allows(Role::Tool), open, "{}", call.method());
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
    let news = News::Overview(Overview {
        projects: (0..MAX_PROJECTS).map(|_| project()).collect(),
        terminals: (0..MAX_TERMINALS).map(fresh).collect(),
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
    let samples: Vec<String> = CALLS
        .iter()
        .map(|rest| format!(r#"{{"jsonrpc":"2.0","id":7,"method":{rest}}}"#))
        .chain([
            answer(Some(key(1)), &Ok(Reply::Overview(overview()))),
            answer(None, &Err(Refusal::Taken(id(ID)))),
            notice(&News::Overview(overview())),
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
