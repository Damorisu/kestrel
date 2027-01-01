#![cfg(test)]

mod common;

use common::*;
use kestrel_agent::*;
use kestrel_json::{Value, parse, to_string};
use kestrel_proto::{
    Access, Act, Deed, End, MAX_ASKED, MAX_ASKS, MAX_WRITING, Manner, Model, Provider,
};
use std::path::Path;

const TURNS: &str = include_str!("../../../tests/data/agents/claude-turns.jsonl");
const READY: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"greet","response":{"claude_code_version":"2.1.0","current_permission_mode":"default"}}}"#;

fn hear(claude: &mut Claude, text: &str) -> Vec<Heard> {
    claude.hear(&value(text), 5, &|_| Verdict::Pass).unwrap()
}

fn judged(claude: &mut Claude, text: &str, verdict: Verdict) -> String {
    let told = |_: &Look| verdict.clone();
    let heard = claude.hear(&value(text), 5, &told).unwrap();
    let [Heard::Reply(reply)] = &heard[..] else {
        panic!("{heard:?}");
    };
    to_string(reply).unwrap()
}

fn before(call: &str, tool: &str, input: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"h-{call}","request":{{"subtype":"hook_callback","callback_id":"kestrel","input":{{"cwd":"/일감","hook_event_name":"PreToolUse","tool_name":"{tool}","tool_input":{input},"tool_use_id":"{call}"}},"tool_use_id":"{call}"}}}}"#
    )
}

fn greeted(version: &str) -> [Heard; 2] {
    let version = version.to_owned();
    let models = Vec::new();
    [Heard::Known { version, models }, Heard::Ready]
}

fn ready() -> Claude {
    let mut claude = Claude::new(7, None);
    assert_eq!(hear(&mut claude, READY), greeted("2.1.0"));
    claude
}

#[test]
fn a_recorded_turn_becomes_the_common_moments() {
    let mut claude = Claude::new(7, None);
    let mut heard = Vec::new();
    let mut allowed = None;
    let mut refused = None;
    for line in TURNS.lines() {
        for event in hear(&mut claude, line) {
            if let Heard::Ask(ask) = &event {
                match ask.id {
                    8 => allowed = replied(claude.settle(8, true, "")),
                    9 => refused = replied(claude.settle(9, false, "싫다")),
                    id => assert!(claude.settle(id, true, "").is_some()),
                }
            }
            heard.push(event);
        }
    }
    let replies = sent(&heard);
    let heard = heard.into_iter();
    let heard = heard.filter(|heard| !matches!(heard, Heard::Reply(_)));
    let heard: Vec<_> = heard.collect();
    for (at, reply) in replies.iter().enumerate() {
        let id = format!("h-{}", at + 1);
        let shown = format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{id}","response":{{}}}}}}"#
        );
        assert_eq!(*reply, shown);
    }
    assert_eq!(replies.len(), 7);
    let bash = "지우기\nThis command requires approval\n{\n  \"timeout\": 5\n}";
    let [known, ready] = greeted("2.1.358");
    let expected = [
        known,
        ready,
        Heard::Session {
            id: "0b1c2d3e-0000-4000-8000-000000000001".into(),
            model: "synthetic-model-1".into(),
        },
        Heard::Act(Act::Said("파일을 만들겠습니다.".into())),
        called("toolu_1", Deed::Write, "/합성/a.txt"),
        ask(
            7,
            Deed::Write,
            "/합성/a.txt",
            "이미 있으면 덮어씀\n+하나\n+둘",
        ),
        changed("toolu_1", 2, 0, "+하나\n+둘"),
        called("toolu_2", Deed::Write, "/합성/a.txt"),
        ask(8, Deed::Write, "/합성/a.txt", "-둘\n+셋\n+넷"),
        changed("toolu_2", 2, 1, "@@ -1,2 +1,3 @@\n 하나\n-둘\n+셋\n+넷"),
        called("toolu_3", Deed::Run, "ls -l"),
        called("toolu_4", Deed::Read, "/합성/a.txt"),
        returned("toolu_3", "total 1\na.txt", false),
        returned("toolu_4", "3줄", false),
        called(
            "toolu_5",
            Deed::Other,
            r#"Task {"description":"조사","prompt":"찾아라"}"#,
        ),
        returned("toolu_5", "찾은 것", false),
        called("toolu_6", Deed::Run, "rm a.txt"),
        ask(9, Deed::Run, "rm a.txt", bash),
        returned("toolu_6", "", true),
        turned(End::Done, 330, 40, 1500),
    ];
    for (heard, expected) in heard.iter().zip(&expected) {
        assert_eq!(heard, expected);
    }
    assert_eq!(heard.len(), expected.len());
    let shown = r#"{"type":"control_response","response":{"subtype":"success","request_id":"r-2","response":{"behavior":"allow","updatedInput":{"file_path":"/합성/a.txt","old_string":"둘","new_string":"셋\n넷","replace_all":false}}}}"#;
    assert_eq!(allowed.as_deref(), Some(shown));
    let shown = r#"{"type":"control_response","response":{"subtype":"success","request_id":"r-3","response":{"behavior":"deny","message":"싫다"}}}"#;
    assert_eq!(refused.as_deref(), Some(shown));
    for ask in [6, 8, 9, 10] {
        assert_eq!(claude.settle(ask, true, ""), None);
    }
}

#[test]
fn what_a_turn_has_used_is_told_as_it_goes() {
    let spoke = |id: &str, parent: &str, input: u64| {
        let usage = format!(
            r#"{{"input_tokens":{input},"cache_creation_input_tokens":2,"cache_read_input_tokens":3,"output_tokens":4}}"#
        );
        format!(
            r#"{{"type":"assistant","message":{{"id":"{id}","content":[],"usage":{usage}}},"parent_tool_use_id":{parent}}}"#
        )
    };
    let mut claude = ready();
    for (id, parent, input, used) in [
        ("m-1", "null", 1, Some(10)),
        ("m-1", "null", 1, None),
        ("n-1", r#""t-1""#, 100, Some(119)),
        ("m-1", "null", 1, None),
        ("m-2", "null", 0, Some(128)),
        ("m-1", "null", 1, None),
        ("n-1", r#""t-1""#, 100, None),
        ("", "null", 7, None),
        ("a b", "null", 7, None),
        ("n-2", r#""a b""#, 7, Some(144)),
        ("m-3", "null", u64::MAX, Some(u64::MAX)),
    ] {
        let used: Vec<_> = used.map(Heard::Used).into_iter().collect();
        assert_eq!(hear(&mut claude, &spoke(id, parent, input)), used, "{id}");
    }
    let done = r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":5,"usage":{"input_tokens":3,"output_tokens":4}}"#;
    assert_eq!(hear(&mut claude, done).len(), 1);
    assert_eq!(
        hear(&mut claude, &spoke("m-3", "null", 1)),
        [Heard::Used(10)]
    );
    for at in 0..1_000 {
        hear(&mut claude, &spoke(&format!("x-{at}"), "null", 0));
    }
    assert_eq!(hear(&mut claude, &spoke("x-1", "null", 0)), []);
    assert_eq!(
        hear(&mut claude, &spoke("m-3", "null", 1)),
        [Heard::Used(9_020)]
    );
}

#[test]
fn nothing_is_ready_until_the_version_and_the_asking_are_sure() {
    for (from, to) in [
        ("2.1.0", "2.0.99"),
        ("2.1.0", "3.1.0"),
        ("2.1.0", "1.9"),
        ("2.1.0", "2"),
        ("2.1.0", ""),
        ("2.1.0", "latest"),
        (
            r#""claude_code_version":"2.1.0""#,
            r#""claude_code_version":2.1"#,
        ),
        (r#":"default""#, r#":"bypassPermissions""#),
        (r#":"default""#, r#":"acceptEdits""#),
        (r#","current_permission_mode":"default""#, ""),
        (r#""subtype":"success""#, r#""subtype":"error""#),
    ] {
        let mut claude = Claude::new(0, None);
        assert!(READY.contains(from));
        let answer = value(&READY.replace(from, to));
        assert!(claude.hear(&answer, 0, &|_| Verdict::Pass).is_err(), "{to}");
        assert_eq!(hear(&mut claude, READY), greeted("2.1.0"));
    }
    let mut claude = Claude::new(0, None);
    let other = READY.replace("\"greet\"", "\"stop\"");
    assert_eq!(hear(&mut claude, &other), []);
    let mut claude = ready();
    assert_eq!(hear(&mut claude, READY), []);
    let begun = |mode: &str, session: &str, rest: &str| {
        let line = format!(
            r#"{{"type":"system","subtype":"init","session_id":"{session}","model":"m","permissionMode":"{mode}"{rest}}}"#
        );
        Claude::new(0, None).hear(&value(&line), 0, &|_| Verdict::Pass)
    };
    let started = |mode, session| begun(mode, session, r#","tools":["Bash","Read"]"#);
    assert!(started("default", "a-1").is_ok());
    let quiet = r#","tools":["Bash"],"memory_paths":null"#;
    assert!(begun("default", "a-1", quiet).is_ok());
    for rest in [
        "",
        r#","tools":[]"#,
        r#","tools":["Bash","Skill"]"#,
        r#","tools":["Bash","mcp__a__b"]"#,
        r#","tools":["Bash",1]"#,
        r#","tools":"Bash""#,
        r#","tools":["Bash"],"memory_paths":{"auto":"/a"}"#,
    ] {
        assert!(begun("default", "a-1", rest).is_err(), "{rest}");
    }
    for (mode, session) in [
        ("bypassPermissions", "a-1"),
        ("", "a-1"),
        ("default", ""),
        ("default", "--model"),
        ("default", "a b"),
        ("default", "../a"),
    ] {
        assert!(started(mode, session).is_err(), "{mode} {session}");
    }
}

#[test]
fn the_arguments_never_let_it_run_unasked() {
    let plain = Claude::arguments(None);
    let opening = Opening {
        home: "/홈",
        tools: None,
        grant: Access::Reads.into(),
        folder: "/일감",
        session: Some("a-1"),
        copied: false,
        model: Some("opus"),
        manner: Manner::Asks,
        instructions: Some(Path::new("/a b/c.md")),
        watch: None,
        fence: None,
    };
    let whole = Claude::arguments(Some(&opening));
    assert_eq!(whole[..plain.len()], plain);
    let more = [
        "--append-system-prompt-file",
        "/a b/c.md",
        "--model",
        "opus",
        "--resume",
        "a-1",
    ];
    assert_eq!(whole[plain.len()..], more);
    let copied = Opening {
        copied: true,
        ..opening
    };
    let copy = Claude::arguments(Some(&copied));
    assert_eq!(copy[..whole.len()], whole);
    assert_eq!(copy[whole.len()..], ["--fork-session"]);
    for (opening, session, same) in [
        (&opening, "a-1", true),
        (&opening, "a-2", false),
        (&copied, "a-1", false),
        (&copied, "a-2", true),
    ] {
        let line = format!(
            r#"{{"type":"system","subtype":"init","session_id":"{session}","tools":["Bash"],"model":"m","permissionMode":"default"}}"#
        );
        let heard = Claude::new(0, Some(opening)).hear(&value(&line), 0, &|_| Verdict::Pass);
        assert_eq!(heard.is_ok(), same, "{session}");
    }
    let flags = [
        Provider::Claude,
        Provider::Agy,
        Provider::Codex,
        Provider::Plain,
    ]
    .map(reopening);
    assert_eq!(
        flags,
        [Some("--resume"), Some("--conversation"), None, None]
    );
    let saving = Claude::arguments(Some(&Opening {
        grant: Access::Saves.into(),
        ..opening
    }));
    let at = saving.iter().position(|word| word == "--tools").unwrap();
    assert_eq!(saving[at + 1], "");
    let has = |pair: [&str; 2]| plain.windows(2).any(|two| two == pair);
    assert!(has(["--permission-mode", "manual"]));
    assert!(has(["--permission-prompt-tool", "stdio"]));
    assert!(has(["--setting-sources", ""]));
    let tools = "Bash,Read,Edit,Write,NotebookEdit,Grep,Glob,WebFetch,WebSearch,Task,TaskStop";
    assert!(has(["--tools", tools]));
    for alone in [
        "--strict-mcp-config",
        "--no-chrome",
        "--disable-slash-commands",
    ] {
        assert!(plain.contains(&alone.into()), "{alone}");
    }
    let memory = ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
    assert_eq!(Claude::ENVIRONMENT, [memory]);
    let skips = |argument: &std::ffi::OsString| {
        let argument = argument.to_string_lossy();
        let words = ["dangerously", "bypass", "--allowed", "acceptEdits"];
        words.iter().any(|word| argument.contains(word))
    };
    assert!(!whole.iter().any(skips));
}

#[test]
fn one_that_only_reads_has_no_other_tool() {
    let opening = Opening {
        home: "/홈",
        tools: None,
        grant: Access::Reads.into(),
        folder: "/일감",
        session: None,
        copied: false,
        model: None,
        manner: Manner::Reads,
        instructions: None,
        watch: None,
        fence: None,
    };
    let given = arguments(Provider::Claude, Some(&opening));
    let tools = given.iter().position(|word| word == "--tools").unwrap();
    assert_eq!(given[tools + 1], "Read,Grep,Glob,WebFetch,WebSearch");
    let begun = |tools: &str| {
        let line = format!(
            r#"{{"type":"system","subtype":"init","session_id":"a-1","model":"m","permissionMode":"default","tools":[{tools}]}}"#
        );
        let mut claude = adapter(Provider::Claude, 0, Some(&opening));
        claude.hear(&value(&line), 0, &|_| Verdict::Pass).is_ok()
    };
    assert!(begun(r#""Read","WebSearch""#));
    for more in ["Bash", "Edit", "Write", "NotebookEdit", "Task", "TaskStop"] {
        assert!(!begun(&format!(r#""Read","{more}""#)), "{more}");
    }
}

#[test]
fn it_tells_which_models_can_be_chosen() {
    let models = r#""models":[{"value":"default","displayName":"Default"},{"value":"opus","displayName":"Opus 5.6"},{"value":"a b","displayName":"x"},{"value":"bare"},{"displayName":"없음"}],"claude_code"#;
    let line = READY.replace("\"claude_code", models);
    let model = |id: &str, name: &str| Model {
        id: id.to_owned(),
        name: name.to_owned(),
    };
    let known = Heard::Known {
        version: "2.1.0".to_owned(),
        models: vec![model("opus", "Opus 5.6"), model("bare", "bare")],
    };
    let mut claude = Claude::new(0, None);
    assert_eq!(hear(&mut claude, &line), [known, Heard::Ready]);
}

#[test]
fn what_it_cannot_show_or_does_not_know_is_refused_at_once() {
    let mut claude = ready();
    let mut bash = |id: &str, command: &str| {
        let input = format!(r#"{{"command":"{command}"}}"#);
        hear(&mut claude, &before(id, "Bash", &input));
        hear(&mut claude, &permission(id, "Bash", &input))
    };
    let fits = "a".repeat(MAX_ASKED);
    assert_eq!(bash("1", &fits), [ask(7, Deed::Run, &fits, "")]);
    for (id, command) in [("2", format!("{fits}a")), ("3", String::new())] {
        let heard = bash(id, &command);
        let [Heard::Reply(reply), Heard::Act(Act::Trouble(_))] = &heard[..] else {
            panic!("{heard:?}");
        };
        let reply = to_string(reply).unwrap();
        let own = format!(r#""request_id":"r-{id}""#);
        assert!(reply.contains(&own) && reply.contains(r#""behavior":"deny""#));
    }
    assert_eq!(claude.settle(8, true, ""), None);
    let unknown = r#"{"type":"control_request","request_id":"r-9","request":{"subtype":"open_door","key":1}}"#;
    let heard = hear(&mut claude, unknown);
    let [Heard::Reply(reply), Heard::Act(Act::Trouble(trouble))] = &heard[..] else {
        panic!("{heard:?}");
    };
    assert!(trouble.ends_with("open_door"));
    let shown = r#"{"type":"control_response","response":{"subtype":"error","request_id":"r-9","error":"not supported"}}"#;
    assert_eq!(to_string(reply).unwrap(), shown);
}

fn asked(request: &str) -> Vec<Heard> {
    let told = value(&format!("{{{request}}}"));
    let tool = told.get("tool_name").unwrap().as_str().unwrap();
    let input = to_string(told.get("input").unwrap()).unwrap();
    let line = format!(
        r#"{{"type":"control_request","request_id":"r-1","request":{{"subtype":"can_use_tool","tool_use_id":"t",{request}}}}}"#
    );
    let mut claude = ready();
    hear(&mut claude, &before("t", tool, &input));
    hear(&mut claude, &line)
}

#[test]
fn a_request_shows_everything_it_would_do() {
    for (request, deed, what, detail) in [
        (
            r#""tool_name":"Bash","input":{"command":"make","description":"빌드","run_in_background":false}"#,
            Deed::Run,
            "make",
            "빌드",
        ),
        (
            r#""tool_name":"Bash","input":{"command":"make","run_in_background":true,"description":["a"]}"#,
            Deed::Run,
            "make",
            "{\n  \"run_in_background\": true,\n  \"description\": [\n    \"a\"\n  ]\n}",
        ),
        (
            r#""tool_name":"Bash","input":{"command":"cat ../b"},"blocked_path":"/합성/b""#,
            Deed::Run,
            "cat ../b",
            "경로 /합성/b",
        ),
        (
            r#""tool_name":"Write","input":{"file_path":"/합성/link/b","content":"\n"},"decision_reason":"링크는 /밖/b","blocked_path":"/밖/b""#,
            Deed::Write,
            "/합성/link/b",
            "이미 있으면 덮어씀\n+\n링크는 /밖/b",
        ),
        (
            r#""tool_name":"Edit","input":{"file_path":"/a","old_string":"\n","new_string":"b\r\n\nc","replace_all":true}"#,
            Deed::Write,
            "/a",
            "같은 곳을 모두 바꿈\n-\n+b\r\n+\n+c\n\\ 끝에 줄바꿈 없음",
        ),
        (
            r#""tool_name":"Edit","input":{"file_path":"/a","old_string":"b","new_string":"","replace_all":"yes"}"#,
            Deed::Write,
            "/a",
            "같은 곳을 모두 바꿈\n-b\n{\n  \"replace_all\": \"yes\"\n}",
        ),
        (
            r#""tool_name":"NotebookEdit","input":{"file_path":"/무해","notebook_path":"/a.ipynb","new_source":"b"}"#,
            Deed::Write,
            "/a.ipynb",
            "+b\n\\ 끝에 줄바꿈 없음\n{\n  \"file_path\": \"/무해\"\n}",
        ),
        (
            r#""tool_name":"Read","input":{"file_path":"/밖/b","offset":3}"#,
            Deed::Read,
            "/밖/b",
            "{\n  \"offset\": 3\n}",
        ),
        (
            r#""tool_name":"MultiEdit","input":{"file_path":"/a","edits":[]}"#,
            Deed::Other,
            "MultiEdit",
            "{\n  \"file_path\": \"/a\",\n  \"edits\": []\n}",
        ),
    ] {
        assert_eq!(asked(request), [ask(7, deed, what, detail)], "{request}");
    }
    let refused = |request: &str| matches!(asked(request)[..], [Heard::Reply(_), Heard::Act(_)]);
    assert!(refused(r#""tool_name":"Bash","input":{"command":["rm"]}"#));
    assert!(refused(
        r#""tool_name":"NotebookEdit","input":{"file_path":"/a"}"#
    ));
    assert!(refused(r#""tool_name":"","input":{}"#));
    let long = "b".repeat(MAX_ASKED);
    let long = format!(r#""tool_name":"Write","input":{{"file_path":"/a","content":"{long}"}}"#);
    let [Heard::Ask(ask)] = &asked(&long)[..] else {
        panic!("{long}");
    };
    assert!(ask.cut && ask.detail == "이미 있으면 덮어씀\n");
}

#[test]
fn every_tool_is_checked_before_it_runs() {
    let greet = to_string(&Claude::new(0, None).greet()).unwrap();
    let hook = r#""hooks":{"PreToolUse":[{"hookCallbackIds":["kestrel"]}]}"#;
    assert!(greet.contains(hook), "{greet}");
    for (tool, input, deed, what) in [
        ("Read", r#"{"file_path":"/가"}"#, Deed::Read, "/가"),
        ("Bash", r#"{"command":"cat 나"}"#, Deed::Run, "cat 나"),
        ("Edit", r#"{"file_path":"/다"}"#, Deed::Write, "/다"),
        (
            "Grep",
            r#"{"pattern":"라","path":"/마"}"#,
            Deed::Search,
            "/마",
        ),
        ("Grep", r#"{"pattern":"라"}"#, Deed::Search, ""),
        ("Glob", r#"{"pattern":".env"}"#, Deed::Other, ""),
        ("Task", r#"{"prompt":"바"}"#, Deed::Other, "Task"),
        ("Read", "{}", Deed::Read, ""),
    ] {
        let looked = std::cell::Cell::new(0);
        let guard = |look: &Look| {
            let place = "/일감";
            let own = false;
            let seen = Look {
                deed,
                what,
                place,
                own,
            };
            assert_eq!(*look, seen, "{tool}");
            looked.set(looked.get() + 1);
            Verdict::Pass
        };
        let heard = ready().hear(&value(&before("t", tool, input)), 5, &guard);
        assert!(matches!(heard.unwrap()[..], [Heard::Reply(_)]));
        assert_eq!(looked.get(), 1);
    }
    let told = |input: &str, verdict| {
        let answer = judged(&mut ready(), &before("t", "Grep", input), verdict);
        let start = r#"{"type":"control_response","response":{"subtype":"success","request_id":"h-t","response":"#;
        let answer = answer
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix("}}"));
        answer.unwrap().to_owned()
    };
    let out =
        |rest: &str| format!(r#"{{"hookSpecificOutput":{{"hookEventName":"PreToolUse",{rest}}}}}"#);
    assert_eq!(told("{}", Verdict::Pass), "{}");
    let asks = out(r#""permissionDecision":"ask""#);
    assert_eq!(told("{}", Verdict::Ask("까닭".into())), asks);
    for (own, glob) in [("", "!가"), (r#","glob":"*.rs""#, "*.rs !가")] {
        let updated = format!(r#""updatedInput":{{"pattern":"x","glob":"{glob}"}}"#);
        let answer = told(
            &format!(r#"{{"pattern":"x"{own}}}"#),
            Verdict::Except("!가".into()),
        );
        assert_eq!(answer, out(&updated));
    }
}

#[test]
fn a_tool_that_was_never_checked_ends_it() {
    for parent in ["null", r#""toolu_0""#] {
        let used = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t","name":"Read","input":{{"file_path":"/a"}}}}]}},"parent_tool_use_id":{parent}}}"#
        );
        let result = |bad: bool| {
            value(&format!(
                r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t","is_error":{bad},"content":"x"}}]}},"parent_tool_use_id":{parent}}}"#
            ))
        };
        let pass = |_: &Look| Verdict::Pass;
        let mut claude = ready();
        hear(&mut claude, &used);
        let unfit = claude.hear(&result(false), 5, &pass).unwrap_err();
        assert!(unfit.0.contains("데몬을 거치지 않고"));
        for checked in [false, true] {
            let mut claude = ready();
            hear(&mut claude, &used);
            if checked {
                hear(&mut claude, &before("t", "Read", "{}"));
            }
            let heard = claude.hear(&result(!checked), 5, &pass).unwrap();
            assert_eq!(heard.is_empty(), parent != "null");
        }
    }
}

fn permission(call: &str, tool: &str, input: &str) -> String {
    format!(
        r#"{{"type":"control_request","request_id":"r-{call}","request":{{"subtype":"can_use_tool","tool_name":"{tool}","tool_use_id":"{call}","input":{input},"decision_reason":"Hook PreToolUse:{tool} requires confirmation","decision_reason_type":"hook"}}}}"#
    )
}

fn told_back(call: &str) -> String {
    format!(
        r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{call}"}}]}}}}"#
    )
}

fn used(call: &str, tool: &str, input: &str) -> String {
    format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{call}","name":"{tool}","input":{input}}}]}}}}"#
    )
}

#[test]
fn a_write_keeps_the_whole_path_and_withdraws_pending_requests() {
    let mut claude = ready();
    let path = format!("{}\nMIIabc\n-----END PRIVATE KEY-----", "x".repeat(8180));
    let input = format!(r#"{{"file_path":{path:?},"content":"a"}}"#);
    hear(&mut claude, &used("a", "Write", &input));
    hear(&mut claude, &before("a", "Write", &input));
    let heard = hear(&mut claude, &permission("a", "Write", &input));
    assert!(matches!(&heard[..], [Heard::Ask(_)]));
    let other = r#"{"file_path":"/b","content":"b"}"#;
    hear(&mut claude, &used("b", "Write", other));
    hear(&mut claude, &before("b", "Write", other));
    hear(&mut claude, &permission("b", "Write", other));
    let result = |call: &str, bad: bool| {
        format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{call}","is_error":{bad},"content":"ok"}}]}}}}"#
        )
    };
    assert!(claude.settle(7, true, "").is_some());
    let heard = hear(&mut claude, &result("a", false));
    assert!(matches!(&heard[..], [Heard::Act(Act::Changed { path:got, .. })] if got == &path));
    let heard = hear(&mut claude, &result("b", true));
    assert_eq!(heard[0], Heard::Withdrawn(8));
    assert_eq!(claude.settle(8, true, ""), None);
}

#[test]
fn the_model_is_told_why_nobody_was_asked() {
    let mut claude = ready();
    let make = r#"{"command":"make"}"#;
    let unchecked = hear(&mut claude, &permission("t", "Bash", make));
    assert!(sent(&unchecked)[0].contains("not what was checked"));
    let mut why = |call: usize, input: &str| {
        let call = format!("c-{call}");
        hear(&mut claude, &before(&call, "Bash", input));
        sent(&hear(&mut claude, &permission(&call, "Bash", input))).concat()
    };
    assert!(why(0, "{}").contains("does not say"));
    assert!(why(1, &make.replace("make", &"x".repeat(MAX_ASKED + 1))).contains("too long"));
    for call in 2..2 + MAX_ASKS {
        assert_eq!(why(call, make), "");
    }
    assert!(why(99, make).contains("Too many requests"));
}

#[test]
fn nothing_succeeds_before_it_is_allowed() {
    let input = r#"{"command":"make"}"#;
    let done =
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a"}]}}"#;
    for answer in [None, Some(false), Some(true)] {
        let mut claude = ready();
        hear(&mut claude, &before("a", "Bash", input));
        hear(&mut claude, &permission("a", "Bash", input));
        if let Some(allowed) = answer {
            claude.settle(7, allowed, "").unwrap();
        }
        let again = before("a", "Bash", input).replace("h-a", "h-b");
        judged(&mut claude, &again, Verdict::Pass);
        let ended = claude.hear(&value(done), 5, &|_| Verdict::Pass);
        assert_eq!(ended.is_ok(), answer == Some(true));
    }
    let failed = done.replace(r#""tool_use_id""#, r#""is_error":true,"tool_use_id""#);
    assert_eq!(hear(&mut ready(), &failed), []);
    let mut claude = ready();
    assert!(claude.hear(&value(done), 5, &|_| Verdict::Pass).is_err());
    for (verdict, fits) in [(Verdict::Pass, true), (Verdict::Ask("까닭".into()), false)] {
        let mut claude = ready();
        judged(&mut claude, &before("a", "Bash", input), verdict);
        let again = before("a", "Bash", input).replace("h-a", "h-b");
        judged(&mut claude, &again, Verdict::Pass);
        let ended = claude.hear(&value(done), 5, &|_| Verdict::Pass);
        assert_eq!(ended.is_ok(), fits);
    }
}

#[test]
fn a_call_opened_before_it_is_told_is_still_recorded() {
    let (make, file) = (
        r#"{"command":"make"}"#,
        r#"{"file_path":"/가","content":"a"}"#,
    );
    let result = |bad: bool| {
        format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"a","is_error":{bad},"content":"글"}}]}}}}"#
        )
    };
    for bad in [false, true] {
        let mut claude = ready();
        hear(&mut claude, &before("a", "Bash", make));
        let told = hear(&mut claude, &used("a", "Bash", make));
        assert_eq!(told, [called("a", Deed::Run, "make")]);
        assert_eq!(hear(&mut claude, &used("a", "Bash", make)), []);
        let heard = hear(&mut claude, &result(bad));
        assert_eq!(heard.last(), Some(&returned("a", "글", bad)));
        assert_eq!(hear(&mut claude, &used("a", "Bash", make)), []);
    }
    let mut claude = ready();
    hear(&mut claude, &before("a", "Write", file));
    hear(&mut claude, &used("a", "Write", file));
    let heard = hear(&mut claude, &result(false));
    assert!(matches!(&heard[..], [Heard::Act(Act::Changed { path, .. })] if path == "/가"));
    let mut claude = ready();
    hear(&mut claude, &before("a", "Bash", make));
    let inner = used("a", "Bash", make).replacen('{', r#"{"parent_tool_use_id":"t","#, 1);
    assert_eq!(hear(&mut claude, &inner), []);
    assert_eq!(hear(&mut claude, &result(false)), []);
}

#[test]
fn a_path_told_after_the_call_opened_counts_towards_the_limit() {
    let mut claude = ready();
    let input = |path: &str| format!(r#"{{"file_path":"{path}","content":"a"}}"#);
    let long = input(&"x".repeat(4 << 20));
    for n in 0..16 {
        let call = format!("c-{n}");
        hear(&mut claude, &used(&call, "Write", &input("/가")));
    }
    for n in 0..15 {
        hear(&mut claude, &before(&format!("c-{n}"), "Write", &long));
    }
    let told = value(&before("c-15", "Write", &long));
    let unfit = claude.hear(&told, 5, &|_| Verdict::Pass).unwrap_err();
    assert!(unfit.0.contains("64 MiB"));
}

#[test]
fn a_path_told_again_is_counted_once() {
    let mut claude = ready();
    let path = "x".repeat(4 << 20);
    let input = format!(r#"{{"file_path":"{path}","content":"a"}}"#);
    let call = |n: usize| format!("c-{n}");
    for n in 0..15 {
        hear(&mut claude, &before(&call(n), "Write", &input));
    }
    for n in 0..15 {
        let heard = hear(&mut claude, &used(&call(n), "Write", &input));
        assert!(matches!(&heard[..], [Heard::Act(Act::Called { what, .. })] if *what == path));
    }
}

#[test]
fn a_check_keeps_the_whole_notice() {
    let mut claude = ready();
    let input = r#"{"command":"make"}"#;
    hear(&mut claude, &used("a", "Bash", input));
    let why = Verdict::Ask(format!("확인 {}", "x".repeat(kestrel_proto::MAX_DETAIL)));
    judged(&mut claude, &before("a", "Bash", input), why);
    let heard = hear(&mut claude, &permission("a", "Bash", input));
    assert_eq!(
        heard,
        [ask(
            7,
            Deed::Run,
            "make",
            &format!("확인 {}", "x".repeat(kestrel_proto::MAX_DETAIL))
        )]
    );
}

#[test]
fn a_request_after_a_check_tells_why_it_is_asked() {
    let mut claude = ready();
    let input = r#"{"command":"cat .env","description":"보기"}"#;
    hear(&mut claude, &used("a", "Bash", input));
    let why = Verdict::Ask("비밀 파일일 수 있음: .env".into());
    judged(&mut claude, &before("a", "Bash", input), why);
    let heard = hear(&mut claude, &permission("a", "Bash", input));
    let told = "비밀 파일일 수 있음: .env\n보기";
    assert_eq!(heard, [self::ask(7, Deed::Run, "cat .env", told)]);
    let own = r#"{"pattern":"x","path":"/밖"}"#;
    hear(&mut claude, &used("b", "Grep", own));
    judged(
        &mut claude,
        &before("b", "Grep", own),
        Verdict::Except("!가".into()),
    );
    let sent = r#"{"pattern":"x","path":"/밖","glob":"!가"}"#;
    let heard = hear(&mut claude, &permission("b", "Grep", sent));
    let shown = "{\n  \"pattern\": \"x\",\n  \"path\": \"/밖\"\n}";
    assert_eq!(heard, [self::ask(8, Deed::Search, "x  /밖", shown)]);
    let allowed = replied(claude.settle(8, true, "")).unwrap();
    assert!(allowed.contains(&format!(r#""updatedInput":{sent}"#)));
}

#[test]
fn it_knows_what_still_runs_behind() {
    let mut claude = ready();
    let tasks = |tasks: &str| {
        format!(r#"{{"type":"system","subtype":"background_tasks_changed","tasks":{tasks}}}"#)
    };
    for (list, runs) in [("[]", false), (r#"[{"task_id":"b"}]"#, true), ("[]", false)] {
        assert_eq!(hear(&mut claude, &tasks(list)), []);
        assert_eq!(claude.has_background(), runs, "{list}");
    }
}

#[test]
fn a_call_cut_short_is_told_without_the_words_meant_for_the_model() {
    let mut claude = ready();
    let finish = |claude: &mut Claude, call: &str, bad: bool, between: &dyn Fn(&mut Claude)| {
        let make = r#"{"command":"make"}"#;
        hear(claude, &used(call, "Bash", make));
        hear(claude, &before(call, "Bash", make));
        between(claude);
        let result = format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{call}","is_error":{bad},"content":"Exit code 1"}}]}}}}"#
        );
        hear(claude, &result)
    };
    let fail = |claude: &mut Claude, call: &str, between: &dyn Fn(&mut Claude)| {
        finish(claude, call, true, between)
    };
    let ask = |call: &str, command: &str| {
        format!(
            r#"{{"type":"control_request","request_id":"r-{call}","request":{{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"{call}","input":{{"command":"{command}"}}}}}}"#
        )
    };
    let settled = |call: &'static str, allowed: bool| {
        move |claude: &mut Claude| {
            let heard = hear(claude, &ask(call, "make"));
            let [Heard::Ask(asked)] = &heard[..] else {
                panic!("{heard:?}");
            };
            claude.settle(asked.id, allowed, "no").unwrap();
        }
    };
    let failed = |call: &str| [returned(call, "Exit code 1", true)];
    assert_eq!(fail(&mut claude, "a", &settled("a", true)), failed("a"));
    assert_eq!(
        fail(&mut claude, "e", &settled("e", false)),
        [returned("e", "", true)]
    );
    assert_eq!(fail(&mut claude, "b", &|_| ()), failed("b"));
    let unshown = |claude: &mut Claude| drop(hear(claude, &ask("c", "")));
    assert_eq!(fail(&mut claude, "c", &unshown), [returned("c", "", true)]);
    let stop = |claude: &mut Claude| drop(claude.stop());
    assert_eq!(fail(&mut claude, "d", &stop), [returned("d", "", true)]);
    let done = finish(&mut claude, "f", false, &|_| ());
    assert_eq!(done, [returned("f", "Exit code 1", false)]);
    let ended = r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#;
    hear(&mut claude, ended);
    assert_eq!(fail(&mut claude, "g", &|_| ()), failed("g"));
}

#[test]
fn a_result_is_counted_as_the_file_has_it_and_nothing_stays_nothing() {
    let read = r#""name":"Read","input":{"file_path":"/합성/a.txt"}"#;
    let run = r#""name":"Bash","input":{"command":"true"}"#;
    let numbered = r#""1\t하나\n2\t둘\n3\t""#;
    let silent = r#""(Bash completed with no output)""#;
    for (tool, content, extra, failed, told) in [
        (
            read,
            numbered,
            r#"{"type":"text","file":{"content":"하나\n둘\n"}}"#,
            false,
            "2줄",
        ),
        (read, numbered, "null", false, "3줄"),
        (
            read,
            r#"[{"type":"image"}]"#,
            r#"{"type":"image"}"#,
            false,
            "",
        ),
        (run, silent, r#"{"stdout":"","stderr":""}"#, false, ""),
        (run, silent, "null", true, "(Bash completed with no output)"),
        (run, r#""하나\n""#, "null", false, "하나"),
    ] {
        let mut claude = ready();
        let used = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t",{tool}}}]}}}}"#
        );
        hear(&mut claude, &used);
        hear(
            &mut claude,
            &before("t", if tool == read { "Read" } else { "Bash" }, "{}"),
        );
        let result = format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t","is_error":{failed},"content":{content}}}]}},"tool_use_result":{extra}}}"#
        );
        assert_eq!(hear(&mut claude, &result), [returned("t", told, failed)]);
    }
}

#[test]
fn a_request_without_a_number_of_its_own_ends_it() {
    let asks = |id: &str, tool: &str| {
        value(&format!(
            r#"{{"type":"control_request","request_id":{id},"request":{{"subtype":"{tool}","tool_name":"Bash","input":{{"command":"make"}}}}}}"#
        ))
    };
    let longest = format!(r#""{}""#, "a".repeat(100));
    for (id, fits) in [
        (r#""a""#, true),
        ("3", false),
        (&longest, true),
        (&longest.replacen('a', "aa", 1), false),
        (r#""""#, false),
        ("null", false),
        ("[1]", false),
    ] {
        for tool in ["can_use_tool", "hook_callback", "open_door"] {
            let mut claude = ready();
            let first = claude.hear(&asks(id, tool), 5, &|_| Verdict::Pass);
            assert_eq!(first.is_ok(), fits, "{id}");
            let again = claude.hear(&asks(id, "can_use_tool"), 5, &|_| Verdict::Pass);
            assert!(again.unwrap_err().0.contains("요청 번호"), "{id}");
        }
    }
}

#[test]
fn a_number_is_never_used_twice() {
    let input = r#"{"command":"make"}"#;
    let asked = permission("a", "Bash", input);
    let mut claude = ready();
    hear(&mut claude, &before("a", "Bash", input));
    hear(&mut claude, &asked);
    assert!(claude.settle(7, true, "").is_some());
    for at in 0..1_500 {
        hear(
            &mut claude,
            &before("t", "Bash", "{}").replace("h-t", &format!("h-{at}")),
        );
    }
    let again = claude.hear(&value(&asked), 5, &|_| Verdict::Pass);
    assert!(again.unwrap_err().0.contains("요청 번호"));
}

#[test]
fn a_talk_that_is_not_the_one_asked_for_never_goes_on() {
    let opening = Opening {
        home: "/홈",
        tools: None,
        grant: Access::Reads.into(),
        folder: "/일감",
        session: Some("a-1"),
        copied: false,
        model: None,
        manner: Manner::Asks,
        instructions: None,
        watch: None,
        fence: None,
    };
    for (session, fits) in [("a-1", true), ("a-2", false)] {
        let mut claude = Claude::new(7, Some(&opening));
        hear(&mut claude, READY);
        let begun = format!(
            r#"{{"type":"system","subtype":"init","session_id":"{session}","model":"m","permissionMode":"default","tools":["Bash"]}}"#
        );
        let heard = claude.hear(&value(&begun), 5, &|_| Verdict::Pass);
        let lost = heard.map_err(|unfit| unfit.0.contains("기록이 없어"));
        assert_eq!(
            lost.map(|heard| heard.len()),
            if fits { Ok(1) } else { Err(true) }
        );
    }
}

#[test]
fn a_withdrawn_request_can_no_longer_be_settled() {
    let mut claude = ready();
    let (tool, input) = ("mcp__a__b", r#"{"키":[1,{"나":"둘"}]}"#);
    let detail = "{\n  \"키\": [\n    1,\n    {\n      \"나\": \"둘\"\n    }\n  ]\n}";
    hear(&mut claude, &before("1", tool, input));
    let heard = hear(&mut claude, &permission("1", tool, input));
    assert_eq!(heard, [ask(7, Deed::Other, tool, detail)]);
    let cancel = |id: &str| format!(r#"{{"type":"control_cancel_request","request_id":"{id}"}}"#);
    assert_eq!(hear(&mut claude, &cancel("r-2")), []);
    assert_eq!(hear(&mut claude, &cancel("r-1")), [Heard::Withdrawn(7)]);
    assert_eq!(hear(&mut claude, &cancel("r-1")), []);
    assert_eq!(claude.settle(7, true, ""), None);
}

#[test]
fn an_ended_turn_says_how_and_why() {
    let result = |rest: &str| format!(r#"{{"type":"result","duration_ms":9{rest}}}"#);
    let turned = |end| turned(end, 0, 0, 9);
    let trouble = |text: &str| Heard::Act(Act::Trouble(text.into()));
    let aborted = result(r#","subtype":"error_during_execution","is_error":true"#);
    let mut claude = ready();
    let stop = to_string(&claude.stop().unwrap()).unwrap();
    assert_eq!(
        stop,
        r#"{"type":"control_request","request_id":"stop","request":{"subtype":"interrupt"}}"#
    );
    assert_eq!(hear(&mut claude, &aborted), [turned(End::Stopped)]);
    let told = "claude가 끝내지 못했습니다: error_during_execution";
    let failed = [trouble(told), turned(End::Failed)];
    assert_eq!(hear(&mut claude, &aborted), failed);
    let login = result(r#","subtype":"success","is_error":true,"result":"Please run /login""#);
    let failed = [trouble("Please run /login"), turned(End::Failed)];
    assert_eq!(hear(&mut claude, &login), failed);
    let many = result(r#","subtype":"error_max_turns","errors":["하나","둘"]"#);
    let failed = [trouble("하나\n둘"), turned(End::Failed)];
    assert_eq!(hear(&mut claude, &many), failed);
    drop(claude.stop());
    let good = result(r#","subtype":"success","is_error":false"#);
    assert_eq!(hear(&mut claude, &good), [turned(End::Done)]);
    assert_eq!(hear(&mut claude, &aborted)[1], turned(End::Failed));
}

#[test]
fn long_writing_keeps_both_ends_and_says_what_is_gone() {
    let mut claude = ready();
    let input = r#"{"command":"seq"}"#;
    hear(&mut claude, &used("t1", "Bash", input));
    hear(&mut claude, &before("t1", "Bash", input));
    let lines: Vec<_> = (1..=9_999).map(|n| format!("{n:04} 줄")).collect();
    let output = lines.join("\\n");
    let line = format!(
        r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":"{output}"}}]}}}}"#
    );
    let heard = hear(&mut claude, &line);
    let [Heard::Act(Act::Returned { text, .. })] = &heard[..] else {
        panic!("{heard:?}");
    };
    assert_eq!(text, &lines.join("\n"));
    let Heard::Act(act) = heard[0].clone() else {
        panic!()
    };
    let Act::Returned { text, .. } = bounded(act) else {
        panic!()
    };
    assert!(text.len() <= MAX_OUTPUT && text.len() > MAX_OUTPUT / 2);
    assert!(text.starts_with("0001 줄\n") && text.ends_with("\n9999 줄"));
    let gap = text.lines().position(|line| line.starts_with('…')).unwrap();
    let kept = text.lines().count() - 1;
    let gone = format!("… {}줄 줄임 …", 9_999 - kept);
    assert_eq!(text.lines().nth(gap), Some(gone.as_str()));
    assert_eq!(hear(&mut claude, &line), []);
    let said = "가".repeat(MAX_WRITING);
    let line = format!(
        r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{said}"}}]}}}}"#
    );
    let heard = hear(&mut claude, &line);
    let [Heard::Act(Act::Said(text))] = &heard[..] else {
        panic!("{}", heard.len());
    };
    assert_eq!(text, &said);
    let Act::Said(text) = bounded(Act::Said(said)) else {
        panic!()
    };
    assert!(text.len() <= MAX_WRITING && text.contains("줄 줄임"));
}

#[test]
#[ignore]
fn fuzz_claude() {
    let seeds: Vec<_> = TURNS.lines().map(str::as_bytes).collect();
    kestrel_base::fuzz::run("claude", &seeds, |bytes| {
        let Ok(message) = parse(bytes) else {
            return Ok(());
        };
        let mut claude = Claude::new(1, None);
        for call in TURNS.lines().filter(|line| line.contains("tool_use\"")) {
            let _ = claude.hear(&value(call), 1, &|_| Verdict::Pass);
        }
        let verdict = match bytes.len() % 3 {
            0 => Verdict::Pass,
            1 => Verdict::Ask("까닭".to_owned()),
            _ => Verdict::Except("!가".to_owned()),
        };
        let guard = |_: &Look| verdict.clone();
        for heard in claude.hear(&message, 2, &guard).unwrap_or_default() {
            match heard {
                Heard::Ask(ask) => {
                    assert!(!ask.what.is_empty());
                    assert!(ask.what.len() + ask.detail.len() <= MAX_ASKED);
                    let input = message.get("request").and_then(|asked| asked.get("input"));
                    let shown = format!("{}\n{}", ask.what, ask.detail);
                    assert!(ask.cut || input.is_none_or(|input| is_told(input, &shown)));
                    assert!(claude.settle(ask.id, true, "").is_some());
                    assert!(claude.settle(ask.id, true, "").is_none());
                }
                Heard::Act(act) => {
                    let moment = kestrel_proto::Moment {
                        at: 1,
                        act: bounded(act),
                    };
                    let again = kestrel_proto::Moment::decode(&Value::Object(moment.encode()));
                    assert_eq!(again, Some(moment));
                }
                Heard::Session { id, .. } => assert!(is_session(&id)),
                _ => {}
            }
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_turn_opens_on_either_a_prompt_or_init() {
    let mut claude = ready();
    assert!(!claude.in_turn());
    claude.say("go", 0);
    assert!(claude.in_turn());
    let end = r#"{"type":"result","subtype":"success"}"#;
    hear(&mut claude, end);
    assert!(!claude.in_turn());
    hear(&mut claude, TURNS.lines().nth(1).unwrap());
    assert!(claude.in_turn() && !claude.has_background());
    let usage = r#"{"type":"assistant","message":{"id":"tokens","content":[],"usage":{"input_tokens":100}}}"#;
    assert_eq!(hear(&mut claude, usage), [Heard::Used(100)]);
    assert!(claude.in_turn());
    hear(&mut claude, end);
    assert!(!claude.in_turn());
    assert_eq!(hear(&mut claude, usage), [Heard::Used(100)]);
    assert!(!claude.in_turn());
}

#[test]
fn shuffled_claude_calls() {
    let input = r#"{"command":"make"}"#;
    let checked = || {
        let mut claude = ready();
        for id in ["c-0", "c-1", "c-2"] {
            hear(&mut claude, &before(id, "Bash", r#"{"command":"make"}"#));
        }
        claude
    };
    shuffled(Provider::Claude, false, checked, |event, id| match event {
        Event::Start => used(id, "Bash", input),
        Event::Ask(n) => {
            permission(id, "Bash", input).replace(&format!("r-{id}"), &format!("r-{n}"))
        }
        Event::Cancel(n) => format!(r#"{{"type":"control_cancel_request","request_id":"r-{n}"}}"#),
        Event::Finish => format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","is_error":true}}]}}}}"#
        ),
        Event::Turn => r#"{"type":"result","subtype":"success"}"#.into(),
    });
}

#[test]
fn a_failed_call_cannot_ask_again() {
    let mut claude = ready();
    let input = r#"{"command":"make"}"#;
    hear(&mut claude, &before("a", "Bash", input));
    let request = permission("a", "Bash", input);
    hear(&mut claude, &request);
    hear(
        &mut claude,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","is_error":true}]}}"#,
    );
    let hook = before("a", "Bash", input).replace("h-a", "h-b");
    for late in [request.replace("r-a", "r-b"), hook] {
        let heard = hear(&mut claude, &late);
        assert!(matches!(
            &heard[..],
            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
        ));
        assert!(sent(&heard)[0].contains("deny"));
        assert_eq!(claude.settle(8, true, ""), None);
    }
}

#[test]
fn cut_cannot_be_allowed() {
    let mut claude = ready();
    let input = format!(
        r#"{{"file_path":"/a","content":"{}"}}"#,
        "b".repeat(MAX_ASKED)
    );
    hear(&mut claude, &before("w", "Write", &input));
    let heard = hear(&mut claude, &permission("w", "Write", &input));
    assert!(matches!(&heard[..],[Heard::Ask(a)] if a.cut));
    assert!(
        matches!(claude.settle(7,true,""),Some(Answer::Reply(r)) if to_string(&r).unwrap().contains("\"deny\""))
    );
}

#[test]
fn a_call_belongs_to_one_tool() {
    let ways: [fn(&str, &str, &str) -> String; 3] = [before, permission, used];
    for (first, second) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        let mut claude = ready();
        hear(&mut claude, &ways[first]("t", "Read", "{}"));
        let told = ways[second]("t", "Bash", "{}").replace("h-t", "h-u");
        let told = value(&told);
        let unfit = claude.hear(&told, 5, &|_| Verdict::Pass).unwrap_err();
        assert!(unfit.0.contains("서로 다른 도구"), "{first} {second}");
        let mut claude = ready();
        for told in [before("t", "Read", "{}"), used("t", "Read", "{}")] {
            hear(&mut claude, &told);
        }
        hear(&mut claude, &told_back("t"));
        let unfit = claude.hear(&told, 5, &|_| Verdict::Pass).unwrap_err();
        assert!(unfit.0.contains("서로 다른 도구"), "{second}");
    }
    let mut claude = ready();
    let except = Verdict::Except("!가".into());
    judged(&mut claude, &before("t", "Grep", "{}"), except);
    let told = value(&used("t", "Bash", "{}"));
    let unfit = claude.hear(&told, 5, &|_| Verdict::Pass).unwrap_err();
    assert!(unfit.0.contains("서로 다른 도구"));
    for (tool, fits) in [("Read", true), ("Bash", false)] {
        let mut claude = ready();
        hear(&mut claude, &before("t", "Read", "{}"));
        let bare = used("t", tool, "{}").replace(r#","input":{}"#, "");
        assert!(!bare.contains("input"), "{bare}");
        let told = claude.hear(&value(&bare), 5, &|_| Verdict::Pass);
        assert_eq!(told.is_ok(), fits, "{tool}");
    }
}

#[test]
fn a_refused_request_takes_the_consent_back() {
    let input = r#"{"command":"make"}"#;
    let hook = before("t", "Bash", input);
    let asked = permission("t", "Bash", input);
    let done = told_back("t");
    for (lines, fits) in [
        ([&hook, &done], true),
        ([&asked, &hook], false),
        ([&hook, &asked], false),
    ] {
        let mut claude = ready();
        for line in lines {
            hear(&mut claude, line);
        }
        let late = claude.hear(&value(&done), 5, &|_| Verdict::Pass);
        assert_eq!(late.is_ok(), fits);
    }
    let mut claude = ready();
    for line in [&hook, &done, &asked] {
        hear(&mut claude, line);
    }
    let late = claude.hear(&value(&done), 5, &|_| Verdict::Pass);
    assert!(late.is_err());
}

#[test]
fn a_hook_after_the_end_takes_the_consent_back() {
    let hook = before("t", "Bash", "{}");
    for again in [false, true] {
        let mut claude = ready();
        hear(&mut claude, &hook);
        hear(&mut claude, &told_back("t"));
        if again {
            hear(&mut claude, &hook.replace("h-t", "h-u"));
        }
        let late = claude.hear(&value(&told_back("t")), 5, &|_| Verdict::Pass);
        assert_eq!(late.is_ok(), !again);
    }
}

#[test]
fn only_what_was_checked_is_asked_and_run() {
    let done =
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t"}]}}"#;
    let own = r#"{"pattern":"x"}"#;
    let narrowed = r#"{"glob":"!가","pattern":"x"}"#;
    let except = Verdict::Except("!가".into());
    for (verdict, asked, fits) in [
        (Verdict::Pass, own, true),
        (Verdict::Pass, r#"{"pattern":"y"}"#, false),
        (Verdict::Pass, narrowed, false),
        (except.clone(), narrowed, true),
        (except, own, false),
    ] {
        let mut claude = ready();
        judged(&mut claude, &before("t", "Grep", own), verdict);
        let heard = hear(&mut claude, &permission("t", "Grep", asked));
        assert_eq!(matches!(heard[..], [Heard::Ask(_)]), fits, "{asked}");
        if fits {
            claude.settle(7, true, "").unwrap();
        } else {
            assert!(sent(&heard)[0].contains("not what was checked"));
        }
        let ended = claude.hear(&value(done), 5, &|_| Verdict::Pass);
        assert_eq!(ended.is_ok(), fits, "{asked}");
    }
    let mut claude = ready();
    hear(&mut claude, &before("t", "Grep", own));
    let other = before("t", "Grep", narrowed).replace("h-t", "h-u");
    assert!(sent(&hear(&mut claude, &other))[0].contains(r#""permissionDecision":"deny""#));
    for checked in [false, true] {
        let mut claude = ready();
        hear(&mut claude, &used("t", "Grep", own));
        if checked {
            hear(&mut claude, &before("t", "Grep", own));
        }
        hear(&mut claude, &permission("t", "Grep", own));
        assert_eq!(claude.settle(7, true, "").is_some(), checked);
        let ended = claude.hear(&value(done), 5, &|_| Verdict::Pass);
        assert_eq!(ended.is_ok(), checked);
    }
}

#[test]
fn the_checked_path_is_the_one_kept() {
    let input = |path: &str| format!(r#"{{"file_path":"{path}","content":"a"}}"#);
    let told = used("a", "Write", &input("a.txt"));
    let checked = before("a", "Write", &input("/일감/a.txt"));
    for lines in [[&told, &checked], [&checked, &told]] {
        let mut claude = ready();
        for line in lines {
            hear(&mut claude, line);
        }
        let done =
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a"}]}}"#;
        let heard = hear(&mut claude, done);
        assert!(
            matches!(&heard[..], [Heard::Act(Act::Changed { path, .. })] if path == "/일감/a.txt")
        );
    }
}

#[test]
fn shared_result_is_not_a_patch() {
    let mut claude = ready();
    for id in ["a", "b"] {
        let input = r#"{"file_path":"/a","content":"hi"}"#;
        hear(&mut claude, &before(id, "Write", input));
        hear(&mut claude, &used(id, "Write", input));
    }
    let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a"},{"type":"tool_result","tool_use_id":"b"}]},"tool_use_result":{"type":"create","content":"hi"}}"#;
    let heard = hear(&mut claude, result);
    assert_eq!(heard.len(), 2);
    assert!(heard.iter().all(
        |h| matches!(h,Heard::Act(Act::Changed{added:0,removed:0,patch,..}) if patch.is_empty())
    ));
}

#[test]
fn edit_shows_final_newline() {
    let request =
        r#""tool_name":"Edit","input":{"file_path":"/a","old_string":"a","new_string":"a\n"}"#;
    assert_eq!(
        asked(request),
        [ask(7, Deed::Write, "/a", "-a\n\\ 끝에 줄바꿈 없음\n+a")]
    );
}

#[test]
fn many_extra_keys() {
    let keys = (0..100_000)
        .map(|n| format!(r#","k{n}":0"#))
        .collect::<String>();
    let input = format!(r#"{{"command":"make"{keys}}}"#);
    let mut agent = ready();
    let start = std::time::Instant::now();
    hear(&mut agent, &before("c", "Bash", &input));
    let heard = hear(&mut agent, &permission("c", "Bash", &input));
    let limit = std::time::Duration::from_secs(1);
    assert!(kestrel_base::speed::is_within(
        "100,000 keys",
        start.elapsed(),
        limit
    ));
    assert!(matches!(heard.last(),Some(Heard::Ask(a)) if a.cut && a.detail.contains("k0")));
}

#[test]
fn claude_note_server_contract() {
    let base = Opening {
        home: "/홈",
        folder: "/일감",
        tools: None,
        grant: Access::Reads.into(),
        session: None,
        copied: false,
        model: None,
        manner: Manner::Asks,
        instructions: None,
        watch: None,
        fence: None,
    };
    assert_eq!(Claude::arguments(Some(&base)), Claude::arguments(None));
    let mut opening = Opening {
        tools: Some(Path::new("/앱")),
        ..base
    };
    assert_eq!(
        Claude::arguments(Some(&opening)).last().unwrap(),
        r#"{"mcpServers":{"kestrel":{"command":"/앱","args":["mcp"],"alwaysLoad":true}}}"#
    );
    let init = r#"{"type":"system","subtype":"init","permissionMode":"default","session_id":"a-1","tools":["Read","mcp__kestrel__read_note"],"mcp_servers":[{"name":"kestrel","status":"connected"}]}"#;
    for (server, tool, adds, manner, ok) in NOTE_CASES {
        opening.grant = granted(adds, manner);
        opening.manner = manner;
        let mut c = Claude::new(1, Some(&opening));
        hear(&mut c, READY);
        assert_eq!(hear(&mut c, init).len(), 1);
        let tool = format!("mcp__kestrel__{tool}");
        let input = r#"{"path":"a.md"}"#;
        if ok {
            assert!(hear(&mut c, &used("a", &tool, input)).is_empty());
            let hook = value(&before("a", &tool, input));
            let ours = |look: &Look| match look.own {
                true => Verdict::Pass,
                false => Verdict::Ask(String::new()),
            };
            assert_eq!(c.hear(&hook, 1, &ours).unwrap().len(), 1);
        }
        let ask = permission("a", &tool, input).replace(
            "\"input\":",
            &format!(r#""mcp_server":{{"name":"{server}"}},"input":"#),
        );
        let answer = c
            .hear(&value(&ask), 1, &|look| {
                assert!(look.own);
                Verdict::Pass
            })
            .unwrap();
        assert!(sent(&answer)[0].contains(if ok { "allow" } else { "deny" }));
        if ok {
            assert!(hear(&mut c, &told_back("a")).is_empty());
        }
    }
    let mut c = Claude::new(1, Some(&opening));
    assert!(matches!(
        hear(&mut c, &init.replace("connected", "failed")).last(),
        Some(Heard::Act(Act::Trouble(_)))
    ));
    assert!(
        c.hear(&value(&init.replace("read_note", "read_notE")), 1, &|_| {
            Verdict::Pass
        })
        .is_err()
    );
}
