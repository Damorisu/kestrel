#![cfg(test)]

mod common;

use common::*;
use kestrel_agent::*;
use kestrel_json::{Value, parse, to_string};
use kestrel_proto::{Access, Act, Deed, End, MAX_ASKED, MAX_ASKS, Manner, Model, Provider};

const TURN: &str = include_str!("../../../tests/data/agents/agy-turn.jsonl");
const ID: &str = "0b1c2d3e-0000-4000-8000-000000000002";
const GREETED: &str = r#"{"jsonrpc":"2.0","result":{"agentInfo":{"name":"Antigravity ACP Server","version":"1.6.4"},"protocolVersion":1},"id":1}"#;
const PLACE: &str = "/홈/.gemini/antigravity-cli/brain";

fn guard(look: &Look) -> Verdict {
    match look.what.strip_prefix("/밖/") {
        Some("비밀") => Verdict::Ask("비밀 파일일 수 있음: 비밀".into()),
        Some(_) => Verdict::Ask(String::new()),
        None => Verdict::Pass,
    }
}

fn hear(acp: &mut Acp, text: &str) -> Vec<Heard> {
    acp.hear(&value(text), 5, &guard).unwrap()
}

fn follow(acp: &mut Acp, line: &str) -> Vec<Heard> {
    let heard = hear(acp, line);
    if let Some(Heard::Ask(ask)) = heard.last() {
        assert!(acp.settle(ask.id, true, "").is_some());
    }
    heard
}

fn opened(session: &str, mode: &str) -> String {
    let models = r#"{"availableModels":[{"modelId":"a-1","name":"가"},{"modelId":"b-2","name":"나"}],"currentModelId":"a-1"}"#;
    format!(
        r#"{{"jsonrpc":"2.0","result":{{{session}"models":{models},"modes":{{"currentModeId":"{mode}"}}}},"id":2}}"#
    )
}

fn fresh() -> String {
    opened(&format!(r#""sessionId":"{ID}","#), "default")
}

fn opening<'a>(session: Option<&'a str>, model: Option<&'a str>) -> Opening<'a> {
    Opening {
        home: "/홈",
        tools: None,
        grant: Access::Reads.into(),
        folder: "/일감",
        session,
        copied: false,
        model,
        manner: Manner::Asks,
        instructions: None,
        watch: None,
        fence: None,
    }
}

fn session(model: &str) -> [Heard; 2] {
    let session = Heard::Session {
        id: ID.to_owned(),
        model: model.to_owned(),
    };
    [session, Heard::Ready]
}

fn ready() -> Acp {
    let mut acp = Acp::new(7, Some(&opening(None, None)));
    hear(&mut acp, GREETED);
    assert_eq!(hear(&mut acp, &fresh()), session("가"));
    acp
}

fn busy() -> Acp {
    let mut acp = ready();
    acp.say("해", 0);
    acp
}

fn update(rest: &str) -> String {
    format!(
        r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{ID}","update":{{{rest}}}}}}}"#
    )
}

fn step(kind: &str, call: &str, name: &str, status: &str, input: &str) -> String {
    update(&format!(
        r#""sessionUpdate":"{kind}","toolCallId":"{call}","name":"{name}","status":"{status}","rawInput":{input}"#
    ))
}

fn asking(call: &str, name: &str, input: &str) -> String {
    let options =
        r#"[{"optionId":"allow","kind":"allow_once"},{"optionId":"deny","kind":"reject_once"}]"#;
    format!(
        r#"{{"jsonrpc":"2.0","method":"session/request_permission","params":{{"sessionId":"{ID}","toolCall":{{"toolCallId":"{call}","name":"{name}","rawInput":{input}}},"options":{options}}},"id":"9"}}"#
    )
}

fn ended(id: i64, reason: &str, tokens: u64) -> String {
    let usage = format!(
        r#"{{"inputTokens":{tokens},"cachedReadTokens":2,"cachedWriteTokens":1,"outputTokens":4}}"#
    );
    format!(r#"{{"result":{{"stopReason":"{reason}","usage":{usage}}},"id":{id}}}"#)
}

fn said(text: &str) -> Heard {
    Heard::Act(Act::Said(text.into()))
}

#[test]
fn a_recorded_turn_becomes_the_common_moments() {
    let mut acp = busy();
    let mut heard = Vec::new();
    for line in TURN.lines() {
        heard.extend(follow(&mut acp, line));
    }
    let silent = r#"{"jsonrpc":"2.0","id":"30","result":{"outcome":{"outcome":"selected","optionId":"allow"}}}"#;
    assert_eq!(sent(&heard), [silent]);
    heard.retain(|heard| !matches!(heard, Heard::Reply(_)));
    let command = "cat a.txt; ls 없음";
    let expected = [
        Heard::Act(Act::Thought("먼저 볼 것을 정한다.".into())),
        said("파일을 만들겠습니다."),
        called("call_1", Deed::Write, "/합성/a.txt"),
        ask(7, Deed::Write, "/합성/a.txt", "+하나\n+둘"),
        changed("call_1", 2, 0, "+하나\n+둘"),
        called("call_2", Deed::Write, "/합성/a.txt"),
        ask(8, Deed::Write, "/합성/a.txt", "-하나\n-둘\n+하나\n+셋\n+넷"),
        changed("call_2", 2, 1, "@@ -1,3 +1,4 @@\n 하나\n-둘\n+셋\n+넷\n 끝"),
        called("call_3", Deed::Read, "/합성/a.txt"),
        returned("call_3", "4줄", false),
        called("call_4", Deed::Run, command),
        ask(9, Deed::Run, command, "읽고 나열"),
        returned("call_4", "하나\nls: 없음", true),
        called("call_5", Deed::Fetch, "솔개"),
        returned("call_5", "", false),
        called(
            "call_6",
            Deed::Other,
            "invoke_subagent {\"Prompt\":\"찾아라\"}",
        ),
        returned("call_6", "찾은 것", false),
        ask(
            10,
            Deed::Write,
            "/합성/b.txt",
            "이미 있으면 덮어씀\n+하위\n\\ 끝에 줄바꿈 없음",
        ),
        said("마쳤습니다."),
        turned(End::Done, 330, 40, 5),
    ];
    for (heard, expected) in heard.iter().zip(&expected) {
        assert_eq!(heard, expected);
    }
    assert_eq!(heard.len(), expected.len());
}

#[test]
fn a_session_opens_only_where_everything_is_asked() {
    let mut acp = Acp::new(0, Some(&opening(None, None)));
    let greet = to_string(&acp.greet()).unwrap();
    assert!(greet.contains(r#""method":"initialize""#));
    assert!(
        greet.contains(r#""fs":{"readTextFile":false,"writeTextFile":false},"terminal":false"#)
    );
    let known = Heard::Known {
        version: "1.6.4".into(),
        models: Vec::new(),
    };
    let heard = hear(&mut acp, GREETED);
    assert_eq!(heard[0], known);
    let new = r#"{"jsonrpc":"2.0","id":2,"method":"session/new","params":{"cwd":"/일감","mcpServers":[]}}"#;
    assert_eq!(sent(&heard), [new]);
    let heard = hear(
        &mut acp,
        &opened(&format!(r#""sessionId":"{ID}","#), "accept-edits"),
    );
    let mode = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"session/set_mode","params":{{"sessionId":"{ID}","modeId":"default"}}}}"#
    );
    assert_eq!(sent(&heard), [mode]);
    assert_eq!(heard.len(), 1);
    assert_eq!(hear(&mut acp, r#"{"result":{},"id":3}"#), session("가"));
    let mut acp = Acp::new(0, None);
    assert_eq!(hear(&mut acp, GREETED), [known]);
}

#[test]
fn a_session_goes_on_with_the_chosen_model() {
    let mut acp = Acp::new(0, Some(&opening(Some(ID), Some("b-2"))));
    let resume = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"session/resume","params":{{"sessionId":"{ID}","cwd":"/일감","mcpServers":[]}}}}"#
    );
    assert_eq!(sent(&hear(&mut acp, GREETED)), [resume]);
    let model = format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"session/set_model","params":{{"sessionId":"{ID}","modelId":"b-2"}}}}"#
    );
    assert_eq!(sent(&hear(&mut acp, &opened("", "default"))), [model]);
    assert_eq!(hear(&mut acp, r#"{"result":{},"id":4}"#), session("나"));
    let mut acp = Acp::new(0, Some(&opening(Some(ID), Some("a-1"))));
    hear(&mut acp, GREETED);
    assert_eq!(hear(&mut acp, &opened("", "default")), session("가"));
}

#[test]
fn what_cannot_be_trusted_never_opens() {
    let why = |session, model, answers: &[&str]| {
        let mut acp = Acp::new(0, Some(&opening(session, model)));
        let (last, before) = answers.split_last().unwrap();
        for answer in before {
            hear(&mut acp, answer);
        }
        acp.hear(&value(last), 0, &guard).unwrap_err().0
    };
    let error = |id: i64, code: i64| {
        format!(r#"{{"error":{{"code":{code},"message":"synthetic"}},"id":{id}}}"#)
    };
    for (from, to) in [
        ("1.6.4", "1.5.9"),
        ("1.6.4", "2.0.0"),
        ("1.6.4", "새것"),
        ("1.6.4", "1.6.4 \u{202e}"),
        ("1.6.4", &format!("1.6.{}", "4".repeat(61))),
        ("\"version\":\"1.6.4\"", "\"v\":1"),
    ] {
        assert!(why(None, None, &[&GREETED.replace(from, to)]).contains("확인하지 않은"));
    }
    let other = GREETED.replace(r#""protocolVersion":1"#, r#""protocolVersion":2"#);
    assert!(why(None, None, &[&other]).contains("준비하지"));
    assert!(why(None, None, &[&error(1, 1)]).contains("준비하지"));
    assert!(why(None, None, &[GREETED, &error(2, -32_000)]).contains("로그인"));
    assert!(why(Some(ID), None, &[GREETED, &error(2, -32_000)]).contains("로그인"));
    assert!(why(None, None, &[GREETED, &error(2, -32_603)]).contains("준비하지"));
    assert!(why(Some(ID), None, &[GREETED, &error(2, -32_603)]).contains("기록이 없어"));
    let unnamed = opened("", "default");
    assert!(why(None, None, &[GREETED, &unnamed]).contains("준비하지"));
    let other = opened(r#""sessionId":"a-1","#, "default");
    assert!(why(Some(ID), None, &[GREETED, &other]).contains("기록이 없어"));
    let hostile = opened(r#""sessionId":"--yolo","#, "default");
    assert!(why(None, None, &[GREETED, &hostile]).contains("준비하지"));
    let loose = opened(&format!(r#""sessionId":"{ID}","#), "auto");
    let stuck = why(None, None, &[GREETED, &loose, &error(3, -32_602)]);
    assert!(stuck.contains("묻지 않고"));
    let model = why(None, Some("c-3"), &[GREETED, &fresh(), &error(4, -32_602)]);
    assert!(model.contains("고른 모델이 없습니다"));
}

#[test]
fn what_runs_unasked_stops_it() {
    let why = |lines: &[String]| {
        let mut acp = busy();
        let (last, before) = lines.split_last().unwrap();
        for line in before {
            hear(&mut acp, line);
        }
        acp.hear(&value(last), 5, &guard).map_err(|unfit| unfit.0)
    };
    let run = |kind, status, input| step(kind, "c1", "run_command", status, input);
    let (begun, done) = ("in_progress", "completed");
    let plain = r#"{"CommandLine":"make"}"#;
    let daemon = r#"{"CommandLine":"serve","IsDaemon":true}"#;
    for (name, input) in [
        ("run_command", plain),
        ("read_file", r#"{"Path":"/합성/a"}"#),
        ("write_file", r#"{"Path":"/합성/a","Content":""}"#),
        ("edit_file", r#"{"Path":"/합성/a"}"#),
        ("call_mcp_tool", "{}"),
        ("mcp_합성_지우기", "{}"),
        ("", "{}"),
    ] {
        let begin = step("tool_call", "c1", name, begun, input);
        let done = step("tool_call_update", "c1", name, done, input);
        let unasked = why(&[begin.clone(), done.clone()]).unwrap_err();
        assert!(unasked.contains("허용 없이 실행해"), "{name}");
        let waiting = why(&[begin, asking("c1", name, input), done]);
        assert_eq!(waiting.is_ok(), name == "read_file", "{name}");
    }
    for (allowed, status) in [(true, done), (false, done), (false, "failed")] {
        let mut acp = busy();
        hear(&mut acp, &asking("c1", "run_command", plain));
        acp.settle(7, allowed, "").unwrap();
        let ended = value(&run("tool_call_update", status, plain));
        let ended = acp.hear(&ended, 5, &guard);
        assert_eq!(ended.is_ok(), allowed || status != done);
    }
    for (name, fits) in [("write_file", false), ("", false), ("search_web", true)] {
        let untold = step("tool_call_update", "c1", name, done, "null");
        assert_eq!(
            why(&[untold]).map(|heard| heard.len()).ok(),
            fits.then_some(2)
        );
    }
    let mut acp = busy();
    hear(&mut acp, &run("tool_call", begun, "null"));
    let late = hear(&mut acp, &asking("c1", "run_command", daemon));
    assert!(matches!(
        late[..],
        [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
    ));
    assert_eq!(acp.settle(7, true, ""), None);
    let own = format!(r#"{{"Path":"{PLACE}/{ID}/plan.md","Content":""}}"#);
    for (name, input) in [("search_web", r#"{"query":"날씨"}"#), ("write_file", &own)] {
        let begin = step("tool_call", "c1", name, begun, "null");
        let rest = format!(r#""toolCallId":"c1","status":"completed","rawInput":{input}"#);
        let done = update(&format!(r#""sessionUpdate":"tool_call_update",{rest}"#));
        let unasked = why(&[begin, done]).unwrap_err();
        assert!(unasked.contains("허용 없이 실행해"), "{name}");
    }
    for (first, fits) in [("search_web", true), ("run_command", false)] {
        let first = step("tool_call_update", "c1", first, begun, "null");
        let begin = step("tool_call", "c1", "search_web", begun, "null");
        let done = step("tool_call_update", "c1", "search_web", done, "null");
        assert_eq!(why(&[first, begin, done]).is_ok(), fits);
    }
    let begin = run("tool_call", begun, daemon);
    let unasked = why(&[begin.clone(), ended(5, "end_turn", 0)]).unwrap_err();
    assert!(unasked.contains("허용 없이 실행해"));
    let asked = asking("c1", "run_command", daemon);
    assert!(why(&[begin, asked, ended(5, "end_turn", 0)]).is_ok());
    let feed = r#"{"Action":"send_input","Input":"rm x\n"}"#;
    let nameless =
        format!(r#""sessionUpdate":"tool_call_update","toolCallId":"c2","rawInput":{feed}"#);
    for fed in [
        step("tool_call", "c2", "manage_task", begun, feed),
        step("tool_call_update", "c2", "manage_task", done, feed),
        asking("c2", "manage_task", feed),
        asking("c2", "", feed),
        update(&format!(r#"{nameless},"status":"failed""#)),
        update(&nameless),
    ] {
        let listed = step("tool_call", "c2", "manage_task", begun, "{}");
        for lines in [vec![fed.clone()], vec![listed, fed]] {
            assert!(why(&lines).unwrap_err().contains("글을 보내"));
        }
    }
    let listed = step(
        "tool_call",
        "c2",
        "manage_task",
        begun,
        r#"{"Action":"list"}"#,
    );
    assert!(why(&[listed]).is_ok());
    for mode in [
        r#""sessionUpdate":"current_mode_update","currentModeId":"auto""#,
        r#""sessionUpdate":"config_option_update","configOptions":[{"id":"model","currentValue":"x"},{"id":"mode","currentValue":"plan"}]"#,
    ] {
        assert!(why(&[update(mode)]).unwrap_err().contains("묻지 않고"));
        assert_eq!(
            why(&[update(
                &mode.replace("auto", "default").replace("plan", "default")
            )]),
            Ok(Vec::new())
        );
    }
}

#[test]
fn only_its_own_papers_are_touched_unasked() {
    let inner = "0b1c2d3e-0000-4000-8000-000000000003";
    let done = |tool: &str, call: &str, path: &str| {
        let mut acp = busy();
        let input = format!(r##"{{"Path":"{path}","Content":"# 계획"}}"##);
        hear(
            &mut acp,
            &step("tool_call", call, tool, "in_progress", &input),
        );
        let done = step("tool_call_update", call, tool, "completed", &input);
        acp.hear(&value(&done), 5, &guard).is_ok()
    };
    let deep = format!("{inner}:c1");
    for tool in ["write_file", "read_file"] {
        assert!(done(
            tool,
            "c1",
            &format!("{PLACE}/{ID}/implementation_plan.md")
        ));
        assert!(done(tool, &deep, &format!("{PLACE}/{inner}/plan.md")));
        assert!(done(tool, &deep, &format!("{PLACE}/{ID}/plan.md")));
        for path in [
            format!("{PLACE}/{ID}/../../settings.json"),
            format!("{PLACE}/{inner}/plan.md"),
            format!("{PLACE}/다른 대화/plan.md"),
            format!("/일감/brain/{ID}/plan.md"),
            format!("/밖{PLACE}/{ID}/plan.md"),
            format!("/tmp/.gemini/antigravity-cli/brain/{ID}/.env"),
            format!("{PLACE}/{ID}"),
        ] {
            assert!(!done(tool, "c1", &path), "{tool} {path}");
        }
        assert!(!done(tool, "../x:c1", &format!("{PLACE}/../x/plan.md")));
    }
    let mut acp = busy();
    let input = format!(r#"{{"CommandLine":"{PLACE}/{ID}/run"}}"#);
    let run = |kind, status| step(kind, "c1", "run_command", status, &input);
    hear(&mut acp, &run("tool_call", "in_progress"));
    let done = value(&run("tool_call_update", "completed"));
    assert!(acp.hear(&done, 5, &guard).is_err());
}

#[test]
fn a_reading_is_asked_only_when_the_guard_says_so() {
    let read = |path: &str| {
        let input = format!(r#"{{"Path":"{path}"}}"#);
        let mut acp = busy();
        hear(
            &mut acp,
            &step("tool_call", "c1", "read_file", "in_progress", &input),
        );
        let heard = hear(&mut acp, &asking("c1", "read_file", &input));
        acp.settle(7, true, "");
        let done = step("tool_call_update", "c1", "read_file", "completed", &input);
        assert!(acp.hear(&value(&done), 5, &guard).is_ok());
        heard
    };
    let allowed = r#"{"jsonrpc":"2.0","id":"9","result":{"outcome":{"outcome":"selected","optionId":"allow"}}}"#;
    let own = format!("{PLACE}/{ID}/plan.md");
    for path in ["/합성/a", "a", &own] {
        let heard = read(path);
        assert_eq!((heard.len(), sent(&heard)), (1, vec![allowed.to_owned()]));
    }
    assert_eq!(read("/밖/a"), [ask(7, Deed::Read, "/밖/a", "")]);
    let why = "비밀 파일일 수 있음: 비밀";
    assert_eq!(read("/밖/비밀"), [ask(7, Deed::Read, "/밖/비밀", why)]);
    let input = r#"{"CommandLine":"ls"}"#;
    let heard = hear(&mut busy(), &asking("c1", "run_command", input));
    assert_eq!(heard.last(), Some(&ask(7, Deed::Run, "ls", "")));
    let elsewhere = format!("/밖{PLACE}/{ID}/plan.md");
    let asked = [ask(7, Deed::Read, &elsewhere, "")];
    assert_eq!(read(&elsewhere), asked);
    let forever = asking("c1", "read_file", r#"{"Path":"/합성/a"}"#);
    let forever = forever.replace("allow_once", "allow_always");
    let heard = hear(&mut busy(), &forever);
    assert!(sent(&heard)[0].contains(r#""optionId":"deny""#));
}

#[test]
fn its_own_hook_makes_every_reading_asked() {
    let (name, text) = watch(Provider::Agy).unwrap();
    assert_eq!(name, ".agents/hooks.json");
    let hooks = value(text);
    let before = |key: &str| {
        let hooks = hooks.get("kestrel")?.get("PreToolUse")?.as_array()?;
        assert_eq!(hooks.len(), 1);
        hooks[0].get(key).cloned()
    };
    assert_eq!(before("matcher").unwrap().as_str(), Some("read_file"));
    let own = before("hooks").unwrap();
    let command = own.as_array().unwrap()[0].get("command").unwrap().as_str();
    let mut shell = std::process::Command::new("/bin/sh");
    let told = shell
        .args(["-c", command.unwrap()])
        .output()
        .unwrap()
        .stdout;
    let told = parse(&told).unwrap();
    assert_eq!(told.get("decision").unwrap().as_str(), Some("force_ask"));
    assert_eq!(watch(Provider::Claude), None);
}

#[test]
fn a_request_shows_everything_it_would_do() {
    let asked = |name: &str, input: &str| hear(&mut busy(), &asking("c1", name, input)).pop();
    for (name, input, deed, what, detail) in [
        (
            "run_command",
            r#"{"CommandLine":"make","WaitMsBeforeAsync":500,"NotificationTimeoutSeconds":60,"IsDaemon":false,"toolSummary":"빌드"}"#,
            Deed::Run,
            "make",
            "빌드",
        ),
        (
            "run_command",
            r#"{"CommandLine":"serve","IsDaemon":true,"BypassSandbox":true,"WaitMsBeforeAsync":"a"}"#,
            Deed::Run,
            "serve",
            "차례가 끝나도 계속 도는 명령\n{\n  \"BypassSandbox\": true,\n  \"WaitMsBeforeAsync\": \"a\"\n}",
        ),
        (
            "write_file",
            r#"{"Path":"/a","Content":"하나\n둘\n","Overwrite":true,"Append":false}"#,
            Deed::Write,
            "/a",
            "이미 있으면 덮어씀\n+하나\n+둘",
        ),
        (
            "write_file",
            r#"{"Path":"/a","Content":"","Append":true,"ArtifactMetadata":{"Kind":"x"}}"#,
            Deed::Write,
            "/a",
            "파일 끝에 덧붙임\n{\n  \"ArtifactMetadata\": {\n    \"Kind\": \"x\"\n  }\n}",
        ),
        (
            "edit_file",
            r#"{"Path":"/a","Target":"하나","Replacement":"둘","AllowMultiple":true}"#,
            Deed::Write,
            "/a",
            "-하나\n+둘\n{\n  \"AllowMultiple\": true\n}",
        ),
        (
            "edit_file",
            r#"{"Path":"/a","Target":"하나\n","Replacement":"둘"}"#,
            Deed::Write,
            "/a",
            "-하나\n+둘\n\\ 끝에 줄바꿈 없음",
        ),
        (
            "read_file",
            r#"{"Path":"/밖/b","StartLine":3}"#,
            Deed::Read,
            "/밖/b",
            "{\n  \"StartLine\": 3\n}",
        ),
        (
            "call_mcp_tool",
            r#"{"server":"가","tool":"지우기"}"#,
            Deed::Other,
            "call_mcp_tool",
            "{\n  \"server\": \"가\",\n  \"tool\": \"지우기\"\n}",
        ),
    ] {
        assert_eq!(asked(name, input), Some(ask(7, deed, what, detail)));
    }
    let long = "가".repeat(MAX_ASKED);
    let written = format!(r#"{{"Path":"/a","Content":"{long}"}}"#);
    let Some(Heard::Ask(ask)) = asked("write_file", &written) else {
        panic!();
    };
    assert!(ask.cut && ask.what.len() + ask.detail.len() <= MAX_ASKED);
}

#[test]
fn what_cannot_be_shown_is_refused_at_once() {
    let long = format!(r#"{{"CommandLine":"{}"}}"#, "a".repeat(MAX_ASKED + 1));
    let silent = asking("c1", "run_command", "{}");
    let long = asking("c1", "run_command", &long);
    let forever = asking("c1", "run_command", r#"{"CommandLine":"make"}"#)
        .replace("allow_once", "allow_always");
    for line in [silent, long, forever] {
        let mut acp = busy();
        let heard = hear(&mut acp, &line);
        let refused = r#"{"jsonrpc":"2.0","id":"9","result":{"outcome":{"outcome":"selected","optionId":"deny"}}}"#;
        assert_eq!(sent(&heard), [refused]);
        assert!(!heard.iter().any(|heard| matches!(heard, Heard::Ask(_))));
        assert!(matches!(heard.last(), Some(Heard::Act(Act::Trouble(_)))));
        assert_eq!(acp.settle(7, true, ""), None);
    }
    let mut acp = busy();
    let heard = hear(
        &mut acp,
        r#"{"jsonrpc":"2.0","method":"terminal/create","params":{},"id":3}"#,
    );
    let reply = r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32601,"message":"not supported"}}"#;
    assert_eq!(sent(&heard), [reply]);
    assert!(matches!(&heard[1], Heard::Act(Act::Trouble(why)) if why.contains("terminal/create")));
}

#[test]
fn an_answer_is_given_once_and_a_refusal_ends_the_turn() {
    let mut acp = busy();
    let input = r#"{"CommandLine":"make"}"#;
    hear(&mut acp, &asking("c1", "run_command", input));
    let answer = |acp: &mut Acp, allowed| replied(acp.settle(7, allowed, "까닭"));
    let reply = |option: &str| {
        Some(format!(
            r#"{{"jsonrpc":"2.0","id":"9","result":{{"outcome":{{"outcome":"selected","optionId":"{option}"}}}}}}"#
        ))
    };
    assert_eq!(answer(&mut acp, true), reply("allow"));
    assert_eq!(answer(&mut acp, true), None);
    let mut acp = busy();
    hear(&mut acp, &asking("c1", "run_command", input));
    assert_eq!(answer(&mut acp, false), reply("deny"));
    let failed = step("tool_call_update", "c1", "run_command", "failed", input);
    let failed = failed.replace(
        r#""rawInput""#,
        r#""rawOutput":"denied by user","rawInput""#,
    );
    assert_eq!(hear(&mut acp, &failed), [returned("c1", "", true)]);
    let ends = hear(&mut acp, &ended(5, "end_turn", 10));
    assert_eq!(ends, [turned(End::Stopped, 13, 4, 5)]);
    acp.say("이어서", 5);
    let ends = hear(&mut acp, &ended(6, "end_turn", 10));
    assert_eq!(ends, [turned(End::Done, 13, 4, 0)]);
}

#[test]
fn what_a_turn_has_used_is_told_as_it_goes() {
    let used = |total: &str| {
        let usage =
            format!(r#""_meta":{{"antigravity":{{"turnUsage":{{"totalTokens":{total}}}}}}}"#);
        update(&format!(
            r#""sessionUpdate":"usage_update","used":5,"size":9,{usage}"#
        ))
    };
    let mut acp = ready();
    assert_eq!(hear(&mut acp, &used("20")), []);
    acp.say("해", 0);
    assert_eq!(hear(&mut acp, &used("20")), [Heard::Used(20)]);
    assert_eq!(hear(&mut acp, &used("-1")), [Heard::Used(0)]);
    let plain = update(r#""sessionUpdate":"usage_update","used":5,"size":9"#);
    assert_eq!(hear(&mut acp, &plain), []);
    acp.say("더", 0);
    assert_eq!(hear(&mut acp, &ended(5, "end_turn", 10)), []);
    assert_eq!(hear(&mut acp, &used("20")), [Heard::Used(37)]);
    let most = used(&u64::MAX.to_string());
    assert_eq!(hear(&mut acp, &most), [Heard::Used(u64::MAX)]);
    assert_eq!(hear(&mut acp, &ended(6, "end_turn", 10)).len(), 1);
    assert_eq!(hear(&mut acp, &used("20")), []);
}

#[test]
fn a_turn_ends_once_however_it_ends() {
    let mut acp = busy();
    let begun = step(
        "tool_call",
        "c1",
        "run_command",
        "in_progress",
        r#"{"CommandLine":"make"}"#,
    );
    hear(&mut acp, &begun);
    hear(
        &mut acp,
        &asking("c1", "run_command", r#"{"CommandLine":"make"}"#),
    );
    let stop =
        format!(r#"{{"jsonrpc":"2.0","method":"session/cancel","params":{{"sessionId":"{ID}"}}}}"#);
    assert_eq!(to_string(&acp.stop().unwrap()).unwrap(), stop);
    let gone = [
        Heard::Withdrawn(7),
        returned("c1", "", true),
        turned(End::Stopped, 13, 4, 5),
    ];
    assert_eq!(hear(&mut acp, &ended(5, "cancelled", 10)), gone);
    assert_eq!(hear(&mut acp, &ended(5, "cancelled", 10)), []);
    let late = update(r#""sessionUpdate":"tool_call_update","toolCallId":"c1","status":"failed""#);
    assert_eq!(hear(&mut acp, &late), []);
    let trouble = |why: &str| Heard::Act(Act::Trouble(why.into()));
    acp.say("다시", 0);
    let ends = hear(&mut acp, &ended(6, "max_tokens", 0));
    let why = trouble("agy가 끝내지 못했습니다: max_tokens");
    assert_eq!(ends, [why, turned(End::Failed, 3, 4, 5)]);
    acp.say("다시", 0);
    let error = r#"{"error":{"code":-32603,"message":"quota"},"id":7}"#;
    assert_eq!(
        hear(&mut acp, error),
        [trouble("quota"), turned(End::Failed, 0, 0, 5)]
    );
}

#[test]
fn words_sent_during_a_turn_join_it() {
    let mut acp = busy();
    let chunk = |text: &str| {
        update(&format!(
            r#""sessionUpdate":"agent_message_chunk","messageId":"m","content":{{"type":"text","text":"{text}"}}"#
        ))
    };
    assert_eq!(hear(&mut acp, &chunk("하나 ")), []);
    acp.say("그것 말고", 2);
    for id in [5, 5, 7] {
        assert_eq!(hear(&mut acp, &ended(id, "end_turn", 10)), []);
    }
    assert_eq!(hear(&mut acp, &chunk("둘")), []);
    let ends = [said("하나 둘"), turned(End::Done, 26, 8, 5)];
    assert_eq!(hear(&mut acp, &ended(6, "end_turn", 10)), ends);
    assert_eq!(hear(&mut acp, &chunk("늦은 말")), []);
}

#[test]
fn a_request_told_twice_ends_it() {
    let input = r#"{"CommandLine":"make"}"#;
    let mut acp = busy();
    let asked = asking("c1", "run_command", input);
    hear(&mut acp, &asked);
    for again in [&asked, &asked.replace("c1", "c2")] {
        let why = acp.hear(&value(again), 5, &guard).unwrap_err();
        assert!(why.0.contains("요청 번호"));
    }
    for at in 0..1_000 {
        let other = format!(r#"{{"jsonrpc":"2.0","id":{at},"method":"fs/other","params":{{}}}}"#);
        hear(&mut acp, &other);
    }
    assert!(acp.hear(&value(&asked), 5, &guard).is_err());
    let unnamed = asked.replace(r#""id":"9""#, r#""id":null"#);
    assert!(busy().hear(&value(&unnamed), 5, &guard).is_err());
}

#[test]
fn what_was_read_is_told_in_lines() {
    let input = r#"{"Path":"/합성/a"}"#;
    for (output, told) in [
        (r"Showing lines 3-7 of 9\n가", "5줄"),
        (
            r"Showing lines 0-18446744073709551615 of 1\n가",
            "18446744073709551615줄",
        ),
        (r"Showing lines 7-3 of 9\n가\n나", "2줄"),
        (r"가\n나\n다", "3줄"),
        ("", ""),
    ] {
        let mut acp = busy();
        hear(&mut acp, &asking("c1", "read_file", input));
        let done = step("tool_call_update", "c1", "read_file", "completed", input);
        let output = format!(r#""rawOutput":"{output}","rawInput""#);
        let done = done.replace(r#""rawInput""#, &output);
        assert_eq!(hear(&mut acp, &done), [returned("c1", told, false)]);
    }
}

#[test]
fn a_lasting_command_counts_as_work_after_the_turn() {
    let mut acp = busy();
    let input = r#"{"CommandLine":"serve","IsDaemon":true}"#;
    hear(
        &mut acp,
        &step("tool_call", "c1", "run_command", "in_progress", input),
    );
    hear(&mut acp, &asking("c1", "run_command", input));
    assert!(!acp.has_background());
    acp.settle(7, true, "").unwrap();
    assert_eq!(hear(&mut acp, &ended(5, "end_turn", 0)).len(), 1);
    assert!(acp.has_background());
    let begun = |call| step("tool_call", call, "run_command", "in_progress", input);
    assert_eq!(hear(&mut acp, &begun("c2")).len(), 1);
    let again = asking("c2", "run_command", input).replace(r#""id":"9""#, r#""id":"10""#);
    hear(&mut acp, &again);
    acp.settle(8, true, "").unwrap();
    let done = step("tool_call_update", "c1", "run_command", "completed", input);
    assert_eq!(hear(&mut acp, &done), [returned("c1", "", false)]);
    assert!(!acp.has_background());
    assert_eq!(hear(&mut acp, &begun("c3")), []);
    assert!(!acp.has_background());
    let mut acp = busy();
    let written = r#"{"Path":"/a","Content":"","IsDaemon":true}"#;
    hear(&mut acp, &asking("c1", "write_file", written));
    acp.settle(7, true, "").unwrap();
    hear(&mut acp, &ended(5, "end_turn", 0));
    assert!(!acp.has_background());
}

#[test]
fn a_lasting_command_nobody_allowed_is_not_work() {
    let input = r#"{"CommandLine":"serve","IsDaemon":true}"#;
    for refused in [false, true] {
        let mut acp = busy();
        hear(
            &mut acp,
            &step("tool_call", "c1", "run_command", "in_progress", input),
        );
        hear(&mut acp, &asking("c1", "run_command", input));
        if refused {
            acp.settle(7, false, "").unwrap();
        }
        let heard = hear(&mut acp, &ended(5, "end_turn", 0));
        assert_eq!(heard.contains(&Heard::Withdrawn(7)), !refused);
        assert!(heard.contains(&returned("c1", "", true)));
        assert!(!acp.has_background());
    }
    let mut acp = busy();
    let again = asking("c1", "run_command", input).replace(r#""id":"9""#, r#""id":"10""#);
    hear(&mut acp, &asking("c1", "run_command", input));
    acp.settle(7, true, "").unwrap();
    assert!(acp.has_background());
    hear(&mut acp, &again);
    assert!(!acp.has_background());
    acp.settle(8, false, "").unwrap();
    let heard = hear(&mut acp, &ended(5, "end_turn", 0));
    assert!(heard.contains(&returned("c1", "", true)));
}

#[test]
fn only_the_guard_lets_a_reading_pass() {
    let own = format!("{PLACE}/{ID}/plan.md");
    for (tool, path, expected) in [
        ("read_file", &*own, true),
        ("read_file", "/합성/a", false),
        ("write_file", &*own, false),
    ] {
        let seen = std::cell::Cell::new(None);
        let guard = |look: &Look| {
            seen.set(Some(look.own));
            Verdict::Ask(String::new())
        };
        let input = format!(r#"{{"Path":"{path}","Content":"글"}}"#);
        let asked = value(&asking("c1", tool, &input));
        let heard = busy().hear(&asked, 5, &guard).unwrap();
        assert!(matches!(heard.last(), Some(Heard::Ask(_))), "{tool} {path}");
        assert_eq!(seen.get(), Some(expected), "{tool} {path}");
    }
}

#[test]
fn words_are_never_taken_for_a_command() {
    let mut acp = ready();
    let mut sent = |text: &str| to_string(&acp.say(text, 0)).unwrap();
    for text in ["/plan", "\n  /plan", "- /plan", "\u{2028}/plan"] {
        let sent = sent(text);
        assert!(
            sent.contains("as plain text, not as a command:\\n"),
            "{sent}"
        );
    }
    for text in ["고쳐 줘 /plan", "a/b를 고쳐 줘", "!make", "그래"] {
        let sent = sent(text);
        assert!(sent.contains(&format!(r#""text":"{text}""#)), "{sent}");
    }
}

#[test]
fn one_that_only_reads_is_told_so_each_time() {
    let opening = Opening {
        manner: Manner::Reads,
        ..opening(None, None)
    };
    let mut acp = Acp::new(7, Some(&opening));
    for text in ["읽어 줘", "/plan"] {
        let sent = to_string(&acp.say(text, 0)).unwrap();
        let told = format!(r"is refused, so do not try:\n{text}");
        assert!(sent.contains(&told), "{sent}");
    }
}

#[test]
fn the_list_of_models_is_read_line_by_line() {
    let output = "Fetching available models...\na-1\t가 나\n--bad\t다\n b/2 \t 라 \nc-3\t\n없음\n";
    let model = |id: &str, name: &str| Model {
        id: id.into(),
        name: name.into(),
    };
    assert_eq!(listed(output), [model("a-1", "가 나"), model("b/2", "라")]);
    assert_eq!(listing(Provider::Agy), Some("models"));
    assert_eq!(arguments(Provider::Agy, None), ["acp", "--stdio"]);
    let mut opening = opening(Some("a-1"), Some("b"));
    assert_eq!(arguments(Provider::Agy, Some(&opening)), ["acp", "--stdio"]);
    opening.watch = Some(std::path::Path::new("/a b"));
    let whole = arguments(Provider::Agy, Some(&opening));
    assert_eq!(whole, ["acp", "--stdio", "--add-dir", "/a b"]);
    assert!(environment(Provider::Agy).is_empty());
}

#[test]
#[ignore]
fn fuzz_acp() {
    let seeds: Vec<_> = TURN.lines().map(str::as_bytes).collect();
    kestrel_base::fuzz::run("acp", &seeds, |bytes| {
        let Ok(message) = parse(bytes) else {
            return Ok(());
        };
        for before in [0, 7, 12, 13] {
            let mut acp = busy();
            for line in TURN.lines().take(before.min(12)) {
                follow(&mut acp, line);
            }
            for line in TURN.lines().take(before).skip(12) {
                hear(&mut acp, line);
            }
            let first = if before > 7 { 8 } else { 7 };
            for heard in acp.hear(&message, 2, &guard).unwrap_or_default() {
                match heard {
                    Heard::Ask(ask) => {
                        assert!(!ask.what.is_empty() && ask.id >= first);
                        assert!(ask.what.len() + ask.detail.len() <= MAX_ASKED);
                        let call = message
                            .get("params")
                            .and_then(|params| params.get("toolCall"));
                        let input = call.and_then(|call| call.get("rawInput"));
                        let shown = format!("{}\n{}", ask.what, ask.detail);
                        assert!(ask.cut || input.is_none_or(|input| is_told(input, &shown)));
                        assert!(acp.settle(ask.id, true, "").is_some());
                        assert!(acp.settle(ask.id, true, "").is_none());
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
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn one_long_answer_stays_one_record() {
    for count in [3, 17, 18] {
        let mut acp = busy();
        let part = "x".repeat(65536);
        for _ in 0..count {
            let line = update(&format!(
                r#""sessionUpdate":"agent_message_chunk","messageId":"m","content":{{"type":"text","text":"{part}"}}"#
            ));
            assert!(hear(&mut acp, &line).is_empty());
        }
        assert!(acp.in_turn());
        let heard = hear(&mut acp, &ended(5, "end_turn", 10));
        assert!(!acp.in_turn());
        let [Heard::Act(Act::Said(text)), Heard::Act(Act::Turned { .. })] = heard.as_slice() else {
            panic!()
        };
        assert_eq!(
            text,
            &if count == 3 {
                part.repeat(count)
            } else {
                "… 줄임 …".to_owned()
            }
        );
    }
}

#[test]
fn a_write_keeps_the_whole_path_and_withdraws_pending_requests() {
    for status in ["completed", "failed"] {
        let mut acp = busy();
        let path = format!("{}\nMIIabc\n-----END PRIVATE KEY-----", "x".repeat(8180));
        let input = format!(r#"{{"Path":{path:?},"Content":"a"}}"#);
        hear(
            &mut acp,
            &step("tool_call", "a", "write_file", "pending", &input),
        );
        let heard = hear(&mut acp, &asking("a", "write_file", &input));
        assert!(matches!(&heard[..], [Heard::Ask(_)]));
        let other = r#"{"Path":"/b","Content":"b"}"#;
        hear(
            &mut acp,
            &step("tool_call", "b", "write_file", "pending", other),
        );
        let second = asking("b", "write_file", other).replace(r#""id":"9""#, r#""id":"10""#);
        hear(&mut acp, &second);
        let good = status == "completed";
        if good {
            assert!(acp.settle(7, true, "").is_some());
        }
        let heard = hear(
            &mut acp,
            &step("tool_call_update", "a", "write_file", status, &input),
        );
        if good {
            assert!(matches!(&heard[0], Heard::Act(Act::Changed { path:got, .. }) if got == &path));
        } else {
            assert_eq!(heard[0], Heard::Withdrawn(7));
        }
        assert_eq!(acp.settle(7, true, ""), None);
        assert!(acp.settle(8, true, "").is_some());
    }
}

#[test]
fn a_closed_call_is_never_opened_again() {
    let input = r#"{"Path":"/합성/a"}"#;
    let read = |id: &str| asking("c-0", "read_file", input).replace(r#""id":"9""#, id);
    let mut acp = busy();
    let heard = hear(&mut acp, &read(r#""id":"first""#));
    assert!(sent(&heard)[0].contains("allow"));
    for (n, status) in (0..1_500).flat_map(|n| [(n, "pending"), (n, "completed")]) {
        let kind = if status == "pending" {
            "tool_call"
        } else {
            "tool_call_update"
        };
        let tool = if n == 0 { "read_file" } else { "list_dir" };
        hear(
            &mut acp,
            &step(kind, &format!("c-{n}"), tool, status, input),
        );
    }
    let heard = hear(&mut acp, &read(r#""id":"again""#));
    assert!(sent(&heard)[0].contains("deny"), "{heard:?}");
    assert!(matches!(&heard[1..], [Heard::Act(Act::Trouble(_))]));
    assert_eq!(
        hear(
            &mut acp,
            &step("tool_call", "c-0", "read_file", "pending", input)
        ),
        []
    );
}

#[test]
fn hidden_calls_also_have_bounded_ids() {
    let mut acp = busy();
    let line = step(
        "tool_call",
        &"x".repeat(7 << 20),
        "run_command",
        "pending",
        "{}",
    );
    assert!(acp.hear(&value(&line), 5, &guard).is_err());
}

#[test]
fn an_answer_cut_before_the_key_end_drops_the_body() {
    let mut acp = busy();
    let part = format!(
        "{}\nMIIabc\n-----END PRIVATE KEY-----",
        "x".repeat((1 << 20) - 22)
    );
    let line = update(&format!(
        r#""sessionUpdate":"agent_message_chunk","messageId":"m","content":{{"type":"text","text":{part:?}}}"#
    ));
    hear(&mut acp, &line);
    let heard = hear(&mut acp, &ended(5, "end_turn", 10));
    assert!(
        matches!(&heard[0],Heard::Act(Act::Said(s)) if !s.contains("MIIabc")&&s.contains("줄임"))
    );
}

#[test]
fn shuffled_agy_calls() {
    let input = r#"{"CommandLine":"make"}"#;
    shuffled(Provider::Agy, false, busy, |event, id| match event {
        Event::Start => step("tool_call", id, "run_command", "pending", input),
        Event::Ask(n) => {
            asking(id, "run_command", input).replace(r#""id":"9""#, &format!(r#""id":"{n}""#))
        }
        Event::Cancel(n) => unreachable!("ACP has no cancellation for request {n}"),
        Event::Finish => step("tool_call_update", id, "run_command", "failed", input),
        Event::Turn => ended(5, "end_turn", 0),
    });
}

#[test]
fn a_free_read_needs_no_room() {
    let numbered = |n: usize, name: &str, input: &str| {
        let asked = asking(&format!("c{n}"), name, input);
        asked.replace(r#""id":"9""#, &format!(r#""id":"r{n}""#))
    };
    let mut acp = busy();
    for n in 0..MAX_ASKS {
        let heard = hear(
            &mut acp,
            &numbered(n, "run_command", r#"{"CommandLine":"make"}"#),
        );
        assert!(matches!(heard.last(), Some(Heard::Ask(_))));
    }
    for (n, path, reply) in [(20, "/합성/a", "allow"), (21, "/밖/a", "deny")] {
        let input = format!(r#"{{"Path":"{path}"}}"#);
        let heard = hear(&mut acp, &numbered(n, "read_file", &input));
        assert!(!heard.iter().any(|heard| matches!(heard, Heard::Ask(_))));
        assert!(sent(&heard)[0].contains(&format!(r#""optionId":"{reply}""#)));
    }
}

#[test]
fn another_conversation_ends_it() {
    let other = "0b1c2d3e-0000-4000-8000-000000000009";
    let input = r#"{"CommandLine":"make"}"#;
    for told in [
        update(r#""sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"하"}"#),
        step("tool_call", "c", "run_command", "pending", input),
        asking("c", "run_command", input),
    ] {
        assert!(busy().hear(&value(&told), 5, &guard).is_ok());
        for strange in [
            told.replace(ID, other),
            told.replace(&format!(r#""sessionId":"{ID}","#), ""),
        ] {
            let unfit = busy().hear(&value(&strange), 5, &guard).unwrap_err();
            assert!(unfit.0.contains("이 대화가 아닌"));
        }
    }
}

#[test]
fn a_refused_request_takes_the_consent_back() {
    let search = |kind: &str, status: &str| step(kind, "c", "search_web", status, "{}");
    let (begin, done) = (
        search("tool_call", "in_progress"),
        search("tool_call_update", "completed"),
    );
    let asked = asking("c", "search_web", "{}");
    let unclear = asked.replace("allow_once", "allow_always");
    for (lines, fits) in [
        (vec![&begin], true),
        (vec![&begin, &unclear], false),
        (vec![&begin, &done], true),
        (vec![&begin, &done, &asked], false),
    ] {
        let mut acp = busy();
        for line in lines {
            hear(&mut acp, line);
        }
        assert_eq!(acp.hear(&value(&done), 5, &guard).is_ok(), fits);
    }
}

#[test]
fn a_failed_call_cannot_ask_again() {
    let mut acp = busy();
    let input = r#"{"CommandLine":"make"}"#;
    let request = asking("a", "run_command", input);
    hear(&mut acp, &request);
    hear(
        &mut acp,
        &step("tool_call_update", "a", "run_command", "failed", input),
    );
    let heard = hear(&mut acp, &request.replace(r#""id":"9""#, r#""id":"10""#));
    assert!(matches!(
        &heard[..],
        [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
    ));
    assert!(sent(&heard)[0].contains("deny"));
    assert_eq!(acp.settle(8, true, ""), None);
}

#[test]
fn unclear_choices_cancel() {
    let request = asking("c", "read_file", r#"{"Path":"/a"}"#);
    for (ours, other) in [
        (r#""deny""#, r#""allow""#),
        (r#""deny""#, r#""""#),
        (
            r#""options":["#,
            r#""options":[{"optionId":"allow","kind":"allow_always"},"#,
        ),
        (
            r#""options":["#,
            r#""options":[{"optionId":"deny","kind":"other"},"#,
        ),
        (r#""options":["#, r#""options":[{"kind":"allow_always"},"#),
    ] {
        let mut acp = busy();
        let heard = hear(&mut acp, &request.replace(ours, other));
        assert!(
            matches!(&heard[..],[Heard::Act(Act::Called{..}),Heard::Reply(reply),Heard::Act(Act::Trouble(_))] if to_string(reply).unwrap().contains("cancelled")),
            "{other}"
        );
        let done = step(
            "tool_call_update",
            "c",
            "read_file",
            "completed",
            r#"{"Path":"/a"}"#,
        );
        assert!(acp.hear(&value(&done), 5, &guard).is_err());
    }
}

#[test]
fn a_call_stays_what_it_was_when_it_was_told() {
    let done = |tool: &str, input: &str| step("tool_call_update", "c", tool, "completed", input);
    let read = r#"{"Path":"/a","Lines":[1,2]}"#;
    for (tool, input) in [
        ("run_command", read),
        ("read_file", r#"{"Path":"/b","Lines":[1,2]}"#),
        ("read_file", r#"{"Path":"/a","Lines":[2,1]}"#),
        ("read_file", r#"{"Path":"/a","Line":[1,2]}"#),
        ("read_file", r#"{"Path":"/a"}"#),
        ("read_file", "null"),
        ("run_command", "null"),
    ] {
        for first in [
            step("tool_call", "c", "read_file", "pending", read),
            asking("c", "read_file", read),
        ] {
            let mut acp = busy();
            hear(&mut acp, &first);
            let request = asking("c", tool, input).replace("\"9\"", "\"10\"");
            let heard = hear(&mut acp, &request);
            assert!(
                matches!(&heard[..],[Heard::Reply(reply),Heard::Act(Act::Trouble(_))] if to_string(reply).unwrap().contains("\"deny\"")),
                "{tool} {input}"
            );
            assert!(
                acp.hear(&value(&done("read_file", read)), 5, &guard)
                    .is_err()
            );
        }
        let mut acp = busy();
        hear(&mut acp, &asking("c", "read_file", read));
        let ended = acp.hear(&value(&done(tool, input)), 5, &guard);
        let silent = (tool, input) == ("read_file", "null");
        assert_eq!(ended.is_ok(), silent, "{tool} {input}");
    }
    let mut acp = busy();
    hear(&mut acp, &asking("c", "read_file", read));
    let turned = r#"{"Lines":[1,2],"Path":"/a"}"#;
    assert_eq!(
        hear(&mut acp, &done("read_file", turned)),
        [returned("c", "", false)]
    );
    assert_eq!(hear(&mut acp, &done("read_file", turned)), []);
    let again = asking("c", "read_file", read).replace("\"9\"", "\"10\"");
    let heard = hear(&mut acp, &again);
    assert!(
        matches!(&heard[..],[Heard::Reply(reply),Heard::Act(Act::Trouble(_))] if to_string(reply).unwrap().contains("\"deny\""))
    );
    let mut acp = busy();
    hear(&mut acp, &asking("c", "read_file", read));
    hear(&mut acp, &done("read_file", turned));
    let late = done("run_command", "null");
    assert!(acp.hear(&value(&late), 5, &guard).is_err());
    let other = r#"{"Path":"/b","Lines":[1,2]}"#;
    for (tool, input, fits) in [
        ("read_file", turned, true),
        ("read_file", "null", true),
        ("read_file", other, false),
        ("run_command", "null", false),
    ] {
        let mut acp = busy();
        hear(&mut acp, &asking("c", "read_file", read));
        let again = step("tool_call_update", "c", tool, "in_progress", input);
        assert_eq!(hear(&mut acp, &again), []);
        let ended = acp.hear(&value(&done("read_file", read)), 5, &guard);
        assert_eq!(ended.is_ok(), fits, "{tool} {input}");
    }
}

#[test]
fn a_reading_never_passes_while_a_person_is_asked() {
    let input = r#"{"Path":"/a"}"#;
    let request = asking("c", "read_file", input);
    let again = request.replace("\"9\"", "\"10\"");
    let done = step("tool_call_update", "c", "read_file", "completed", input);
    for (allowed, fits) in [
        ([true, true], true),
        ([false, true], true),
        ([true, false], false),
    ] {
        let mut acp = busy();
        let asks = |_: &Look| Verdict::Ask(String::new());
        acp.hear(&value(&request), 5, &asks).unwrap();
        assert_eq!(hear(&mut acp, &again), [ask(8, Deed::Read, "/a", "")]);
        for (ask, allowed) in (7..).zip(allowed) {
            acp.settle(ask, allowed, "").unwrap();
        }
        assert_eq!(acp.hear(&value(&done), 5, &guard).is_ok(), fits);
    }
}

#[test]
fn permission_needs_id() {
    assert!(
        busy()
            .hear(
                &value(r#"{"method":"session/request_permission"}"#),
                5,
                &guard
            )
            .is_err()
    );
}

#[test]
fn many_extra_keys() {
    let keys = (0..100_000)
        .map(|n| format!(r#","k{n}":0"#))
        .collect::<String>();
    let input = format!(r#"{{"CommandLine":"make"{keys}}}"#);
    let request = asking("c", "run_command", &input);
    let mut agent = busy();
    let start = std::time::Instant::now();
    let heard = hear(&mut agent, &request);
    let limit = std::time::Duration::from_secs(1);
    assert!(kestrel_base::speed::is_within(
        "100,000 keys",
        start.elapsed(),
        limit
    ));
    assert!(matches!(heard.last(),Some(Heard::Ask(a)) if a.cut && a.detail.contains("k0")));
}

#[test]
fn agy_note_server_contract() {
    let mut o = opening(None, None);
    o.tools = Some(std::path::Path::new("/앱"));
    let mut resume = Acp::new(
        7,
        Some(&Opening {
            session: Some(ID),
            ..o
        }),
    );
    let start = sent(&hear(&mut resume, GREETED));
    assert!(start[0].contains("session/resume") && start[0].contains("kestrel"));
    let retry = hear(
        &mut resume,
        r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"server unavailable"}}"#,
    );
    assert!(matches!(retry.first(), Some(Heard::Act(Act::Trouble(_)))));
    assert!(sent(&retry)[0].contains(r#""mcpServers":[]"#));
    for (server, name, adds, manner, ok) in NOTE_CASES {
        o.grant = granted(adds, manner);
        o.manner = manner;
        let mut acp = Acp::new(7, Some(&o));
        assert!(sent(&hear(&mut acp, GREETED)).join("").contains(
            r#""mcpServers":[{"name":"kestrel","command":"/앱","args":["mcp"],"env":[]}]"#
        ));
        hear(&mut acp, &fresh());
        acp.say("해", 0);
        let input = format!(r#"{{"ServerName":"{server}","ToolName":"{name}","Arguments":{{}}}}"#);
        let answer = acp
            .hear(&value(&asking("c", "call_mcp_tool", &input)), 5, &|look| {
                assert_eq!(look.own, ok);
                Verdict::Pass
            })
            .unwrap();
        assert!(sent(&answer)[0].contains(if ok { "allow" } else { "deny" }));
        if ok {
            assert_eq!(answer.len(), 1);
            assert!(hear(&mut acp,&update(r#""sessionUpdate":"tool_call_update","toolCallId":"c","status":"completed","rawOutput":"끝""#)).is_empty());
        }
        let path = format!(r#"{{"Path":"/홈/.gemini/antigravity-cli/mcp/{server}/{name}.json"}}"#);
        acp.hear(
            &value(&asking("d", "read_file", &path).replace(r#""id":"9""#, r#""id":"10""#)),
            6,
            &|look| {
                assert_eq!(look.own, ok);
                Verdict::Pass
            },
        )
        .unwrap();
    }
}
