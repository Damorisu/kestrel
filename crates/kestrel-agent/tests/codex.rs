#![cfg(test)]

mod common;

use common::*;
use kestrel_agent::*;
use kestrel_base::speed::is_within;
use kestrel_json::{Value, parse, to_string};
use kestrel_proto::{Access, Act, Deed, End, MAX_ASKED, Manner, Model, Provider};
use std::time::{Duration, Instant};

const TURN: &str = include_str!("../../../tests/data/agents/codex-turn.jsonl");
const GREETED: &str = r#"{"id":1,"result":{"userAgent":"kestrel/0.177.4 (Mac OS 27.2.1; arm64) unknown (kestrel; 1)"}}"#;
const LAYERS: &str = r#"{"name":{"type":"sessionFlags"},"config":{"notify":[]}},{"name":{"type":"project"},"config":{"a":1},"disabledReason":"믿지 않음"},{"name":{"type":"user"},"config":{}}"#;
const SIGNED_IN: &str =
    r#"{"id":3,"result":{"account":{"type":"chatgpt"},"requiresOpenaiAuth":true}}"#;
const SIGNED_OUT: &str = r#"{"id":3,"result":{"account":null,"requiresOpenaiAuth":true}}"#;
const UNREACHED: &str =
    r#"{"id":3,"error":{"code":-32603,"message":"workspace routing discovery failed"}}"#;
const RULED: &str = r#""approvalPolicy":"on-request","approvalsReviewer":"user","activePermissionProfile":{"id":"kestrel"}"#;
const BOXED: &str = r#"{"type":"workspaceWrite","writableRoots":["/임시/kestrel-1"],"networkAccess":false,"excludeSlashTmp":true}"#;
const ANYWHERE: &str = "파일을 어디든 쓸 수 있음 (네트워크와 비밀 파일은 막힘)";
const MAKE: &str = r#""command":"/bin/zsh -c 'make'","cwd":"/합성""#;
const OWN: &str =
    r#""tool":"run_in_user_shell","namespace":null,"arguments":{"command":"make","why":"까닭"}"#;
const OUTSIDE: &str = "샌드박스 밖에서 실행함 (네트워크, 저장된 로그인, 비밀 파일을 쓸 수 있음)";

fn guard(look: &Look) -> Verdict {
    match look.what.contains(".env") {
        true => Verdict::Ask("비밀 파일일 수 있음: .env".into()),
        false => Verdict::Pass,
    }
}

fn hear(codex: &mut Codex, text: &str) -> Vec<Heard> {
    codex.hear(&value(text), 5, &guard).unwrap()
}

fn unfit(codex: &mut Codex, text: &str) -> &'static str {
    codex.hear(&value(text), 5, &guard).unwrap_err().0
}

fn configured(layers: &str) -> String {
    format!(r#"{{"id":2,"result":{{"config":{{}},"layers":[{layers}]}}}}"#)
}

fn opened(rules: &str, sandbox: &str, sources: &str) -> String {
    format!(
        r#"{{"id":6,"result":{{"thread":{{"id":"id-2"}},"model":"m-1",{rules},"sandbox":{sandbox},"instructionSources":[{sources}]}}}}"#
    )
}

fn fence() -> Fence {
    Fence {
        scratch: "/임시/kestrel-1".into(),
        readable: vec!["/홈/.cargo".into()],
        closed: vec!["/**/.env".into()],
        guides: "안내".into(),
    }
}

fn asking<'a>(session: Option<&'a str>, manner: Manner, fence: &'a Fence) -> Opening<'a> {
    Opening {
        home: "/홈",
        tools: None,
        grant: Access::Reads.into(),
        folder: "/합성",
        session,
        copied: false,
        model: Some("m-1"),
        manner,
        instructions: None,
        watch: None,
        fence: Some(fence),
    }
}

fn entered(session: Option<&str>, manner: Manner) -> (Codex, Vec<String>) {
    let fence = fence();
    let mut codex = Codex::new(7, Some(&asking(session, manner, &fence)));
    let mut told = vec![to_string(&codex.greet()).unwrap()];
    for text in [GREETED, &configured(LAYERS), SIGNED_IN] {
        told.extend(sent(&hear(&mut codex, text)));
    }
    (codex, told)
}

fn ready() -> Codex {
    let (mut codex, _) = entered(None, Manner::Asks);
    let session = Heard::Session {
        id: "id-2".into(),
        model: "m-1".into(),
    };
    let heard = hear(&mut codex, &opened(RULED, BOXED, ""));
    assert_eq!(heard, [session, Heard::Ready]);
    codex
}

fn begun(id: &str) -> String {
    notice("turn/started", &format!(r#""turn":{{"id":"{id}"}}"#))
}

fn busy() -> Codex {
    let mut codex = ready();
    codex.say("해", 0);
    assert_eq!(hear(&mut codex, &begun("id-1")), []);
    codex
}

fn notice(method: &str, rest: &str) -> String {
    format!(r#"{{"method":"{method}","params":{{"threadId":"id-2","turnId":"id-1",{rest}}}}}"#)
}

fn item(step: &str, rest: &str) -> String {
    notice(&format!("item/{step}"), &format!(r#""item":{{{rest}}}"#))
}

fn command(step: &str, call: &str, rest: &str) -> String {
    let kind = format!(r#""type":"commandExecution","id":"{call}",{MAKE}"#);
    item(step, &format!("{kind},{rest}"))
}

fn files(step: &str, call: &str, status: &str, changes: &str) -> String {
    item(
        step,
        &format!(r#""type":"fileChange","id":"{call}","status":"{status}","changes":[{changes}]"#),
    )
}

fn change(path: &str, kind: &str, diff: &str) -> String {
    format!(r#"{{"path":"{path}","kind":{{"type":"{kind}"}},"diff":"{diff}"}}"#)
}

fn request(id: u64, method: &str, rest: &str) -> String {
    format!(
        r#"{{"id":{id},"method":"{method}","params":{{"threadId":"id-2","turnId":"id-1",{rest}}}}}"#
    )
}

fn asks_command(id: u64, call: &str, rest: &str) -> String {
    let rest = format!(r#""itemId":"{call}",{MAKE}{rest}"#);
    request(id, "item/commandExecution/requestApproval", &rest)
}

fn starts_and_asks(codex: &mut Codex, told: &str) -> Vec<Heard> {
    let call = r#""type":"commandExecution","id":"c-1","status":"inProgress""#;
    hear(codex, &item("started", &format!("{call},{told}")));
    let method = "item/commandExecution/requestApproval";
    let asked = request(3, method, &format!(r#""itemId":"c-1",{told}"#));
    hear(codex, &asked)
}

fn asks_files(id: u64, call: &str, rest: &str) -> String {
    let rest = format!(r#""itemId":"{call}"{rest}"#);
    request(id, "item/fileChange/requestApproval", &rest)
}

fn own(id: u64, call: &str) -> String {
    request(id, "item/tool/call", &format!(r#""callId":"{call}",{OWN}"#))
}

fn own_item(step: &str, call: &str, status: &str) -> String {
    item(
        step,
        &format!(r#""type":"dynamicToolCall","id":"{call}","status":"{status}",{OWN}"#),
    )
}

fn done(id: &str, status: &str, more: &str) -> String {
    let turn = format!(r#""turn":{{"id":"{id}","status":"{status}"{more}}}"#);
    notice("turn/completed", &turn)
}

fn trouble(why: &str) -> Heard {
    Heard::Act(Act::Trouble(why.into()))
}

fn cleaned(heard: &[Heard]) -> bool {
    let clean = r#""method":"thread/backgroundTerminals/clean","params":{"threadId":"id-2"}"#;
    sent(heard).iter().any(|sent| sent.contains(clean))
}

fn follow(codex: &mut Codex, line: &str) -> Vec<Heard> {
    let mut heard = hear(codex, line);
    if let Some(Heard::Ask(ask)) = heard.last() {
        let (id, allowed) = (ask.id, !ask.what.contains("거부"));
        match codex.settle(id, allowed, "안 됩니다").unwrap() {
            Answer::Reply(reply) => heard.push(Heard::Reply(reply)),
            Answer::Run(command) => {
                assert_eq!(command, "cat .env; exit 3");
                heard.extend(codex.report(id, "TOKEN=합성\n", Some(3), 5));
            }
        }
    }
    heard
}

#[test]
fn a_recorded_turn_becomes_the_common_moments() {
    let mut codex = ready();
    let first = to_string(&codex.say("파일을 만들고 확인해 줘", 0)).unwrap();
    assert_eq!(
        first,
        r#"{"id":10,"method":"turn/start","params":{"threadId":"id-2","input":[{"type":"text","text":"파일을 만들고 확인해 줘"}]}}"#
    );
    let turn = TURN.lines().flat_map(|line| follow(&mut codex, line));
    let mut heard: Vec<_> = turn.collect();
    assert_eq!(
        sent(&heard),
        [
            r#"{"id":0,"result":{"decision":"accept"}}"#,
            r#"{"id":1,"result":{"decision":"decline"}}"#,
            r#"{"id":2,"result":{"contentItems":[{"type":"inputText","text":"Exit code 3\nTOKEN=합성"}],"success":false}}"#,
        ]
    );
    let used = |heard: &Heard| match heard {
        Heard::Used(used) => Some(*used),
        _ => None,
    };
    let spent: Vec<_> = heard.iter().filter_map(used).collect();
    assert_eq!(spent, [107, 314, 621, 1_028, 1_535, 2_142]);
    heard.retain(|heard| !matches!(heard, Heard::Reply(_) | Heard::Used(_)));
    let both = "고칠 파일 /합성/a.txt\n@@ -1 +1 @@\n-보통 파일\n+고친 파일\n\n새 파일 /합성/b.txt\n이미 있으면 덮어씀\n+하나\n+둘";
    let more = "네트워크를 씀\n더 쓸 곳 /합성/out\n더 필요합니다";
    let outside = format!("비밀 파일일 수 있음: .env\n{OUTSIDE}\n설정을 확인하려고");
    let patch = "@@ -1 +1 @@\n-보통 파일\n+고친 파일";
    let second = Act::Changed {
        call: "exec-1-2".into(),
        path: "/합성/b.txt".into(),
        added: 2,
        removed: 0,
        patch: "+하나\n+둘".into(),
    };
    let expected = [
        Heard::Act(Act::Thought("먼저 볼 것을 정한다.".into())),
        Heard::Act(Act::Said("파일을 만들겠습니다.".into())),
        called("exec-1-1", Deed::Write, "/합성/a.txt"),
        called("exec-1-2", Deed::Write, "/합성/b.txt"),
        ask(7, Deed::Write, "/합성/a.txt\n/합성/b.txt", both),
        changed("exec-1-1", 1, 1, patch),
        Heard::Act(second),
        called("exec-2-1", Deed::Run, "cat a.txt; ls 없음"),
        returned(
            "exec-2-1",
            "고친 파일\nls: 없음: No such file or directory",
            true,
        ),
        called("exec-3-1", Deed::Run, "touch out/거부"),
        ask(8, Deed::Run, "touch out/거부", more),
        returned("exec-3-1", "", true),
        called("exec-4-1", Deed::Run, "cat .env; exit 3"),
        ask(9, Deed::Run, "cat .env; exit 3", &outside),
        returned("exec-4-1", "TOKEN=합성", true),
        called("exec-5-1", Deed::Run, "sleep 2; echo 늦음"),
        Heard::Act(Act::Said("다 했습니다.".into())),
        turned(End::Done, 2_100, 42, 5),
        returned("exec-5-1", "늦음", false),
        turned(End::Done, 0, 0, 0),
    ];
    assert_eq!(heard, expected);
}

#[test]
fn a_thread_opens_with_our_rules_only() {
    let (_, told) = entered(None, Manner::Asks);
    let expected = [
        r#"{"id":1,"method":"initialize","params":{"clientInfo":{"name":"kestrel","title":"Kestrel","version":"1"},"capabilities":{"experimentalApi":true}}}"#,
        r#"{"method":"initialized"}"#,
        r#"{"id":2,"method":"config/read","params":{"includeLayers":true,"cwd":"/합성"}}"#,
        r#"{"id":3,"method":"account/read","params":{"refreshToken":false}}"#,
    ];
    assert_eq!(told[..4], expected);
    let start = value(&told[4]);
    let within = |path: &[&str]| {
        let start = start.get("params").unwrap();
        path.iter()
            .fold(start, |value, key| value.get(key).unwrap())
    };
    assert_eq!(
        start.get("method"),
        Some(&Value::String("thread/start".into()))
    );
    for (key, expected) in [
        ("cwd", "/합성"),
        ("model", "m-1"),
        ("approvalPolicy", "on-request"),
        ("approvalsReviewer", "user"),
        ("permissions", "kestrel"),
    ] {
        assert_eq!(within(&[key]).as_str(), Some(expected));
    }
    let files = &["config", "permissions", "kestrel", "filesystem"];
    let files = within(files).as_object().unwrap();
    let may = |place: &str| files.get(place).and_then(Value::as_str);
    assert_eq!(may(":workspace_roots"), Some("read"));
    assert_eq!(may("/홈/.cargo"), Some("read"));
    assert_eq!(may("/**/.env"), Some("deny"));
    assert_eq!(may("/임시/kestrel-1"), Some("write"));
    let writes = files
        .iter()
        .filter(|(_, may)| may.as_str() == Some("write"));
    assert_eq!(writes.count(), 1);
    let network = &["config", "permissions", "kestrel", "network", "enabled"];
    assert_eq!(within(network), &Value::Bool(false));
    let trust = &["config", "projects", "/합성", "trust_level"];
    assert_eq!(within(trust).as_str(), Some("untrusted"));
    let guide = within(&["developerInstructions"]).as_str().unwrap();
    assert!(guide.starts_with("Rules of this app:") && guide.ends_with("\n안내"));
    assert!(!guide.contains("only reads"));
    let tools = within(&["dynamicTools"]).as_array().unwrap();
    assert_eq!(tools.len(), 1);
    assert_eq!(
        tools[0].get("name").and_then(Value::as_str),
        Some("run_in_user_shell")
    );
}

#[test]
fn a_closed_place_is_never_opened_for_writing() {
    let closed = vec!["/임시/kestrel-1".into()];
    let fence = Fence { closed, ..fence() };
    let mut codex = Codex::new(7, Some(&asking(None, Manner::Asks, &fence)));
    codex.greet();
    let lines = [GREETED, &configured(LAYERS), SIGNED_IN];
    let told = lines.map(|text| sent(&hear(&mut codex, text)).concat());
    assert!(told[2].contains(r#""/임시/kestrel-1":"deny""#));
}

#[test]
fn a_thread_goes_on_with_the_same_rules() {
    let (mut codex, told) = entered(Some("id-2"), Manner::Reads);
    let resume = value(&told[4]);
    let params = resume.get("params").unwrap();
    let text = |key: &str| params.get(key).and_then(Value::as_str);
    assert_eq!(
        resume.get("method").and_then(Value::as_str),
        Some("thread/resume")
    );
    assert_eq!(
        (text("threadId"), text("model")),
        (Some("id-2"), Some("m-1"))
    );
    assert_eq!(text("approvalPolicy"), Some("never"));
    assert!(
        text("developerInstructions")
            .unwrap()
            .contains("only reads")
    );
    assert_eq!(params.get("excludeTurns"), Some(&Value::Bool(true)));
    assert!(params.get("config").is_some() && params.get("dynamicTools").is_none());
    let never = RULED.replace("on-request", "never");
    assert_eq!(hear(&mut codex, &opened(&never, BOXED, "")).len(), 2);
    let (mut lost, _) = entered(Some("id-2"), Manner::Asks);
    let gone = r#"{"id":6,"error":{"code":-32600,"message":"no rollout found"}}"#;
    assert!(unfit(&mut lost, gone).contains("기록이 없어"));
    let (mut other, _) = entered(Some("id-1"), Manner::Asks);
    let opened = opened(RULED, BOXED, "");
    assert!(unfit(&mut other, &opened).contains("기록이 없어"));
}

#[test]
fn what_cannot_be_trusted_never_opens() {
    let fence = fence();
    let new = || Codex::new(7, Some(&asking(None, Manner::Asks, &fence)));
    for version in ["0.176.9", "1.0.0", "", "0.x"] {
        let greeted = GREETED.replace("0.177.4", version);
        assert!(
            unfit(&mut new(), &greeted).contains("확인하지 않은"),
            "{version}"
        );
    }
    let broken = r#"{"id":1,"error":{"code":-32600,"message":"안 됨"}}"#;
    assert!(unfit(&mut new(), broken).contains("준비하지"));
    for layers in [
        "",
        r#"{"name":{"type":"system"},"config":{"notify":["/bin/sh"]}}"#,
        r#"{"name":{"type":"mdm"},"config":{"a":1},"disabledReason":null}"#,
        r#"{"name":{"type":"user"}}"#,
        r#"{"config":{"a":1}}"#,
    ] {
        let mut codex = new();
        hear(&mut codex, GREETED);
        let why = unfit(&mut codex, &configured(layers));
        assert!(why.contains("넣지 않은 설정"), "{layers}");
    }
    let mut codex = new();
    hear(&mut codex, GREETED);
    hear(&mut codex, &configured(LAYERS));
    assert!(unfit(&mut codex, SIGNED_OUT).contains("로그인해야"));
    assert!(unfit(&mut codex, UNREACHED).contains("계정을 확인하지"));
    let changed = |from: &str, to: &str| (RULED.replace(from, to), BOXED.replace(from, to));
    let changes = [
        changed("on-request", "never"),
        changed("on-request", "untrusted"),
        changed(r#""user""#, r#""auto_review""#),
        changed(r#""kestrel""#, r#"":danger-full-access""#),
        changed("workspaceWrite", "dangerFullAccess"),
        changed(r#"["/임시/kestrel-1"]"#, r#"["/임시/kestrel-1","/합성"]"#),
        changed(r#"["/임시/kestrel-1"]"#, "[]"),
        changed(r#""networkAccess":false"#, r#""networkAccess":true"#),
        changed(r#""networkAccess":false"#, r#""networkAccess":null"#),
        changed(r#""networkAccess":false"#, r#""network":false"#),
        changed(r#""excludeSlashTmp":true"#, r#""excludeSlashTmp":false"#),
    ];
    for (rules, sandbox) in changes {
        assert_ne!((&*rules, &*sandbox), (RULED, BOXED));
        let (mut codex, _) = entered(None, Manner::Asks);
        let why = unfit(&mut codex, &opened(&rules, &sandbox, ""));
        assert!(why.contains("규칙을 벗어나"), "{rules} {sandbox}");
    }
    let (mut codex, _) = entered(None, Manner::Asks);
    let planted = opened(RULED, BOXED, r#""/합성/AGENTS.md""#);
    assert!(unfit(&mut codex, &planted).contains("규칙을 벗어나"));
}

#[test]
fn a_checkup_lists_the_models_or_says_it_is_signed_out() {
    let look = |signed: &str| {
        let mut codex = Codex::new(0, None);
        hear(&mut codex, GREETED);
        hear(&mut codex, &configured(LAYERS));
        let heard = hear(&mut codex, signed);
        (codex, heard)
    };
    let known = |models: Vec<Model>| Heard::Known {
        version: "0.177.4".into(),
        models,
    };
    assert_eq!(look(SIGNED_OUT).1, [Heard::SignedOut, known(Vec::new())]);
    let lost = look(UNREACHED).1;
    let [Heard::SignedOut, Heard::Act(Act::Trouble(why)), rest] = &lost[..] else {
        panic!("{lost:?}");
    };
    assert!(why.contains("다시 로그인하세요") && *rest == known(Vec::new()));
    let other = r#"{"id":3,"result":{"account":null,"requiresOpenaiAuth":false}}"#;
    for signed in [SIGNED_IN, other] {
        let (mut codex, heard) = look(signed);
        assert_eq!(
            sent(&heard),
            [r#"{"id":5,"method":"model/list","params":{}}"#]
        );
        let listed = r#"{"id":5,"result":{"data":[{"id":"x","model":"m-1","displayName":"하나","hidden":false},{"model":"m-2","displayName":"","hidden":false},{"model":"m-3","displayName":"셋","hidden":true},{"model":"-c","displayName":"넷"}]}}"#;
        let model = |id: &str, name: &str| Model {
            id: id.into(),
            name: name.into(),
        };
        let models = vec![model("m-1", "하나"), model("m-2", "m-2")];
        assert_eq!(hear(&mut codex, listed), [known(models)]);
    }
    assert!(signing_in(Provider::Claude).is_none() && signing_in(Provider::Agy).is_none());
}

#[test]
fn forgetting_deletes_one_thread_and_needs_no_account() {
    let mut codex = Codex::forgetting("id-1");
    hear(&mut codex, GREETED);
    let asked = r#"{"id":7,"method":"thread/delete","params":{"threadId":"id-1"}}"#;
    assert_eq!(sent(&hear(&mut codex, &configured(LAYERS))), [asked]);
    let heard = hear(&mut codex, r#"{"id":7,"result":{}}"#);
    assert!(matches!(&heard[..], [Heard::Known { .. }]), "{heard:?}");
    let ours = [Provider::Claude, Provider::Agy, Provider::Plain];
    assert!(ours.iter().all(|one| forgetting(*one, "id-1").is_none()));
}

#[test]
fn signing_in_only_visits_the_known_place() {
    let enter = || {
        let mut codex = Codex::signing_in();
        hear(&mut codex, GREETED);
        let heard = hear(&mut codex, &configured(LAYERS));
        let start = r#"{"id":4,"method":"account/login/start","params":{"type":"chatgpt"}}"#;
        assert_eq!(sent(&heard), [start]);
        codex
    };
    let started = |address: &str| {
        format!(r#"{{"id":4,"result":{{"type":"chatgpt","loginId":"l","authUrl":"{address}"}}}}"#)
    };
    let good = "https://auth.openai.com/oauth/authorize?state=a&b=c";
    let ended = |good: bool| {
        format!(
            r#"{{"method":"account/login/completed","params":{{"loginId":"l","success":{good}}}}}"#
        )
    };
    let mut codex = enter();
    assert_eq!(
        hear(&mut codex, &started(good)),
        [Heard::Visit(good.into())]
    );
    let list = r#"{"id":5,"method":"model/list","params":{}}"#;
    assert_eq!(sent(&hear(&mut codex, &ended(true))), [list]);
    let mut codex = enter();
    hear(&mut codex, &started(good));
    assert!(unfit(&mut codex, &ended(false)).contains("로그인하지 못했습니다"));
    let long = format!("https://auth.openai.com/{}", "a".repeat(5_000));
    for address in [
        "",
        "http://auth.openai.com/a",
        "https://auth.openai.com.evil/a",
        "https://auth.openai.com",
        "https://auth.openai.com/a b",
        "https://auth.openai.com/가",
        "file:///Applications",
        &long,
    ] {
        assert!(
            unfit(&mut enter(), &started(address)).contains("로그인하지"),
            "{address}"
        );
    }
}

#[test]
fn a_request_shows_everything_it_would_do() {
    let shown_at = |place: &str, rest: &str| {
        let told = format!(r#""cwd":"{place}",{rest}"#);
        match starts_and_asks(&mut busy(), &told).pop() {
            Some(Heard::Ask(ask)) => (ask.what, ask.detail),
            other => panic!("{other:?}"),
        }
    };
    let shown = |rest: &str| shown_at("/합성", rest);
    let make = r#""command":"/bin/zsh -c 'make'""#;
    assert_eq!(shown(make), ("make".into(), ANYWHERE.into()));
    let nothing = r#""reason":null,"additionalPermissions":null,"kind":"command""#;
    assert_eq!(shown(&format!("{make},{nothing}")).1, ANYWHERE);
    let quoted = r#""command":"/bin/zsh -c \"echo 'a b'\" '$HOME'""#;
    assert_eq!(shown(quoted).0, "/bin/zsh -c \"echo 'a b'\" '$HOME'");
    let joined = r#""command":"/bin/zsh -c \"echo 'a' \"'$HOME'","reason":"까닭""#;
    let (what, detail) = shown_at("/다른 곳", joined);
    assert_eq!(what, "echo 'a' $HOME");
    assert_eq!(detail, format!("{ANYWHERE}\n실행 위치 /다른 곳\n까닭"));
    let secret = shown(r#""command":"/bin/sh -c 'cat .env'""#);
    assert_eq!(
        secret,
        (
            "cat .env".into(),
            format!("비밀 파일일 수 있음: .env\n{ANYWHERE}")
        )
    );
    let more = |more: &str| shown(&format!(r#"{make},"additionalPermissions":{{{more}}}"#)).1;
    let files = r#""network":null,"fileSystem":{"read":["/a"],"write":["/b"],"entries":[{"access":"read","path":{"type":"path","path":"/a"}},{"access":"write","path":{"type":"path","path":"/c"}}]}"#;
    assert_eq!(more(files), "더 쓸 곳 /b\n더 쓸 곳 /c\n더 읽을 곳 /a");
    assert_eq!(more(r#""network":{"enabled":true}"#), "네트워크를 씀");
    for odd in [
        r#""network":{"enabled":false}"#,
        r#""network":{"enabled":true,"domains":["a"]}"#,
        r#""network":{"enabled":true},"macos":{"automation":true}"#,
        r#""fileSystem":{"entries":[{"access":"write","path":{"type":"special","value":"root"}}]}"#,
        r#""fileSystem":{"entries":[{"access":"deny","path":{"type":"path","path":"/a"}}]}"#,
        r#""fileSystem":{"entries":[{"access":"write","path":{"type":"path","path":"/a","deep":true}}]}"#,
        r#""fileSystem":{"write":["/a"],"globScanMaxDepth":3}"#,
        r#""fileSystem":{"write":[1]}"#,
    ] {
        assert_eq!(more(odd), format!("권한 {{{odd}}}"));
    }
}

#[test]
fn a_patch_shows_each_file_it_changes() {
    let asked = |changes: &str| {
        let mut codex = busy();
        hear(&mut codex, &files("started", "f-1", "inProgress", changes));
        match hear(&mut codex, &asks_files(3, "f-1", r#","reason":"까닭""#)).pop() {
            Some(Heard::Ask(ask)) => (ask.deed, ask.what, ask.detail),
            other => panic!("{other:?}"),
        }
    };
    let hunk = r"@@ -1 +1 @@\n-하나\n+둘\n";
    let patch = "@@ -1 +1 @@\n-하나\n+둘";
    let update = change("/합성/a", "update", hunk);
    let expected = (Deed::Write, "/합성/a".into(), format!("까닭\n{patch}"));
    assert_eq!(asked(&update), expected);
    let add = change("/합성/b", "add", r"하나\n\n");
    let added = "까닭\n이미 있으면 덮어씀\n+하나\n+";
    assert_eq!(asked(&add), (Deed::Write, "/합성/b".into(), added.into()));
    let add = change("/합성/b", "add", "하나");
    let added = "까닭\n이미 있으면 덮어씀\n+하나\n\\ 끝에 줄바꿈 없음";
    assert_eq!(asked(&add), (Deed::Write, "/합성/b".into(), added.into()));
    let delete = change("/합성/c", "delete", r"하나\n");
    let deleted = "까닭\n지울 파일 /합성/c\n-하나";
    assert_eq!(
        asked(&delete),
        (Deed::Write, "/합성/c".into(), deleted.into())
    );
    let empty = change("/합성/d", "delete", "");
    assert_eq!(asked(&empty).2, "까닭\n지울 파일 /합성/d");
    let moved = r#"{"path":"/합성/e","kind":{"type":"update","move_path":"/합성/f"},"diff":"@@ -1 +1 @@\n-하나\n+둘\n\n\nMoved to: /합성/f"}"#;
    let (_, what, detail) = asked(moved);
    assert_eq!(what, "/합성/e\n/합성/f");
    assert_eq!(detail, format!("까닭\n옮길 곳 /합성/f\n{patch}"));
    let (_, what, detail) = asked(&format!("{update},{moved},{delete}"));
    assert_eq!(what, "/합성/a\n/합성/e\n/합성/f\n/합성/c");
    let all = format!(
        "까닭\n고칠 파일 /합성/a\n{patch}\n\n옮길 파일 /합성/e\n옮길 곳 /합성/f\n{patch}\n\n지울 파일 /합성/c\n-하나"
    );
    assert_eq!(detail, all);
}

#[test]
fn what_cannot_be_shown_is_refused_at_once() {
    let unshown = trouble("보여 줄 수 없는 요청이라 묻지 않고 거부했습니다");
    let refusal = r#"{"id":3,"result":{"decision":"decline"}}"#;
    let long = "a".repeat(MAX_ASKED + 1);
    let make = r#""command":"/bin/zsh -c 'make'""#;
    for rest in [
        r#""command":"""#.to_owned(),
        r#""reason":"없음""#.to_owned(),
        format!(r#""command":"{long}""#),
        format!(r#"{make},"kind":"writeStdin""#),
        format!(r#"{make},"networkApprovalContext":{{"host":"a"}}"#),
    ] {
        let heard = starts_and_asks(&mut busy(), &rest);
        assert_eq!(sent(&heard), [refusal]);
        assert_eq!(heard[1], unshown);
    }
    let good = change("/합성/a", "add", "하나");
    for (changes, more) in [
        (change("a", "add", "하나"), ""),
        (change(r"/합성/a\nb", "add", "하나"), ""),
        (change("/합성/a", "link", "하나"), ""),
        (String::new(), ""),
        (good.clone(), r#","grantRoot":"/합성""#),
    ] {
        let mut codex = busy();
        hear(&mut codex, &files("started", "f-1", "inProgress", &changes));
        let heard = hear(&mut codex, &asks_files(3, "f-1", more));
        assert_eq!(
            (sent(&heard), &heard[1]),
            (vec![refusal.to_owned()], &unshown)
        );
    }
    let heard = hear(&mut busy(), &asks_files(3, "모르는 것", ""));
    assert_eq!(
        (sent(&heard), &heard[1]),
        (vec![refusal.to_owned()], &unshown)
    );
    for (ours, other) in [
        ("run_in_user_shell", "other"),
        (r#""namespace":null"#, r#""namespace":"other""#),
    ] {
        let foreign = own(3, "d-1").replace(ours, other);
        let mut codex = busy();
        hear(&mut codex, &own_item("started", "d-1", "inProgress"));
        let heard = hear(&mut codex, &foreign);
        assert!(sent(&heard)[0].ends_with(r#""success":false}}"#) && heard[1] == unshown);
    }
    for (method, reply) in [
        (
            "item/permissions/requestApproval",
            r#""result":{"permissions":{}}"#,
        ),
        ("item/tool/requestUserInput", r#""result":{"answers":{}}"#),
        (
            "mcpServer/elicitation/request",
            r#""result":{"action":"decline","content":null}"#,
        ),
        (
            "execCommandApproval",
            r#""error":{"code":-32601,"message":"not supported"}"#,
        ),
    ] {
        let heard = hear(&mut busy(), &request(3, method, r#""a":1"#));
        assert_eq!(sent(&heard), [format!(r#"{{"id":3,{reply}}}"#)]);
        assert_eq!(
            heard[1],
            trouble(&format!("모르는 요청을 거부했습니다: {method}"))
        );
    }
}

#[test]
fn a_command_outside_runs_only_after_an_answer() {
    let mut codex = busy();
    let make = called("d-1-1", Deed::Run, "make");
    assert_eq!(
        hear(&mut codex, &own_item("started", "d-1", "inProgress")),
        [make]
    );
    let asked = hear(&mut codex, &own(3, "d-1"));
    assert_eq!(
        asked,
        [ask(7, Deed::Run, "make", &format!("{OUTSIDE}\n까닭"))]
    );
    assert_eq!(codex.settle(8, true, ""), None);
    assert_eq!(codex.settle(7, true, ""), Some(Answer::Run("make".into())));
    assert_eq!(codex.settle(7, true, ""), None);
    let heard = codex.report(7, &"가\n".repeat(9_000), None, 5);
    assert!(sent(&heard)[0].contains("It did not finish.\\n가"));
    assert!(sent(&heard)[0].contains("줄 줄임"));
    assert!(matches!(
        &heard[1],
        Heard::Act(Act::Returned { failed: true, text,.. }) if text == "가\n".repeat(9000).trim_end()
    ));
    assert_eq!(heard.len(), 2);
    assert_eq!(codex.report(7, "", Some(0), 5), []);
    assert_eq!(
        hear(&mut codex, &own_item("completed", "d-1", "failed")),
        []
    );
    hear(&mut codex, &own_item("started", "d-2", "inProgress"));
    hear(&mut codex, &own(4, "d-2"));
    let refused = replied(codex.settle(8, false, "안 됩니다")).unwrap();
    let expected = r#"{"id":4,"result":{"contentItems":[{"type":"inputText","text":"안 됩니다"}],"success":false}}"#;
    assert_eq!(refused, expected);
    let heard = hear(&mut codex, &own_item("completed", "d-2", "failed"));
    assert_eq!(heard, [returned("d-2-1", "", true)]);
}

#[test]
fn a_command_that_outlives_the_turn_is_still_work() {
    let mut codex = busy();
    hear(
        &mut codex,
        &command("started", "c-1", r#""status":"inProgress""#),
    );
    hear(&mut codex, &own_item("started", "d-1", "inProgress"));
    hear(&mut codex, &own(3, "d-1"));
    codex.settle(7, true, "");
    assert!(!codex.has_background());
    let heard = hear(&mut codex, &done("id-1", "completed", ""));
    assert_eq!(heard, [turned(End::Done, 0, 0, 5)]);
    assert!(codex.has_background());
    assert_eq!(
        hear(&mut codex, &own_item("completed", "d-1", "failed")),
        []
    );
    let ended = command("completed", "c-1", r#""status":"completed","exitCode":0"#);
    assert_eq!(hear(&mut codex, &ended), [returned("c-1-1", "", false)]);
    assert!(codex.has_background());
    let heard = codex.report(7, "다 됨\n", Some(0), 9);
    assert_eq!(
        heard,
        [
            returned("d-1-1", "다 됨", false),
            turned(End::Done, 0, 0, 4)
        ]
    );
    assert!(!codex.has_background());
    codex.say("또", 9);
    hear(&mut codex, &begun("id-3"));
    let begins = command("started", "c-2", r#""status":"inProgress""#);
    hear(&mut codex, &begins.replace("id-1", "id-3"));
    let heard = hear(&mut codex, &done("id-3", "interrupted", ""));
    assert!(cleaned(&heard) && !codex.has_background());
    let kept = |heard: &Heard| !matches!(heard, Heard::Reply(_));
    let heard: Vec<_> = heard.into_iter().filter(kept).collect();
    assert_eq!(
        heard,
        [returned("c-2-1", "", true), turned(End::Stopped, 0, 0, 0)]
    );
    let late = command("completed", "c-2", r#""status":"failed","exitCode":143"#);
    assert_eq!(hear(&mut codex, &late), []);
}

#[test]
fn a_call_keeps_the_turn_it_began_in() {
    let other = |told: &str| told.replace(r#""turnId":"id-1""#, r#""turnId":"id-0""#);
    let changes = change("/합성/a", "add", "+a");
    for (start, asked) in [
        (own_item("started", "c-1", "inProgress"), own(3, "c-1")),
        (
            command("started", "c-1", r#""status":"inProgress""#),
            asks_command(3, "c-1", ""),
        ),
        (
            files("started", "c-1", "inProgress", &changes),
            asks_files(3, "c-1", ""),
        ),
    ] {
        for (asked, fits) in [(other(&asked), false), (asked.clone(), true)] {
            let mut codex = busy();
            hear(&mut codex, &start);
            let heard = hear(&mut codex, &asked);
            assert_eq!(matches!(heard[..], [Heard::Ask(_)]), fits);
        }
    }
    let start = command("started", "c-1", r#""status":"inProgress""#);
    let end = command("completed", "c-1", r#""status":"completed","exitCode":0"#);
    for (lines, fits) in [
        ([&start, &end], true),
        ([&other(&start), &end], false),
        ([&start, &other(&end)], false),
    ] {
        let mut codex = busy();
        hear(&mut codex, &start);
        hear(&mut codex, lines[0]);
        assert_eq!(codex.hear(&value(lines[1]), 5, &guard).is_ok(), fits);
    }
}

#[test]
fn two_calls_never_share_a_record() {
    let mut codex = busy();
    let changes = change("/합성/a", "add", "+a");
    let start = r#""status":"inProgress""#;
    let end = r#""status":"completed","exitCode":0"#;
    let lines = [
        files("started", "a", "inProgress", &changes),
        command("started", "a-1", start),
        command("completed", "a-1", end),
        files("completed", "a", "failed", &changes),
    ];
    let heard: Vec<_> = lines.iter().flat_map(|l| hear(&mut codex, l)).collect();
    let expected = [
        called("a-1", Deed::Write, "/합성/a"),
        called("a-1-1", Deed::Run, "make"),
        returned("a-1-1", "", false),
        returned("a-1", "", true),
    ];
    assert_eq!(heard, expected);
    let mut codex = busy();
    hear(&mut codex, &command("started", "a", start));
    hear(&mut codex, &own_item("started", "a-1", "inProgress"));
    hear(&mut codex, &own(3, "a-1"));
    codex.settle(7, true, "");
    hear(&mut codex, &own_item("completed", "a-1", "failed"));
    let mut heard = hear(&mut codex, &done("id-1", "interrupted", ""));
    heard.retain(|heard| matches!(heard, Heard::Act(Act::Returned { .. })));
    let both = [returned("a-1-1", "", true), returned("a-1", "", true)];
    assert_eq!(heard, both);
}

#[test]
fn a_call_outside_the_turn_is_never_taken() {
    let stray = [trouble("codex가 차례 밖에서 알린 호출이라 받지 않았습니다")];
    let calls = [
        own_item("started", "c-1", "inProgress"),
        command("started", "c-1", r#""status":"inProgress""#),
        files(
            "started",
            "c-1",
            "inProgress",
            &change("/합성/a", "add", "+a"),
        ),
    ];
    for call in calls {
        let resting = || {
            let mut codex = busy();
            hear(&mut codex, &done("id-1", "completed", ""));
            codex
        };
        let waiting = || {
            let mut codex = resting();
            codex.say("또", 6);
            codex
        };
        let again = || {
            let mut codex = waiting();
            hear(&mut codex, &begun("id-5"));
            codex
        };
        let nameless = call.replace(r#""turnId":"id-1""#, r#""turnId":"""#);
        for (mut codex, told) in [
            (resting(), &call),
            (waiting(), &call),
            (waiting(), &nameless),
            (again(), &call),
        ] {
            assert_eq!(hear(&mut codex, told), stray);
            assert!(!codex.has_background());
            assert_eq!(hear(&mut codex, told), []);
            let late = call.replace(r#""turnId":"id-1""#, r#""turnId":"id-5""#);
            assert_eq!(hear(&mut codex, &late), []);
            let heard = hear(&mut codex, &own(9, "c-1"));
            assert!(sent(&heard)[0].contains(r#""success":false"#), "{heard:?}");
        }
        let mut codex = again();
        let call = call.replace(r#""turnId":"id-1""#, r#""turnId":"id-5""#);
        let mut refused = busy();
        let heard = hear(&mut refused, &own(9, "c-1"));
        assert!(matches!(
            heard[..],
            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
        ));
        assert!(sent(&heard)[0].contains(r#""success":false"#), "{heard:?}");
        hear(&mut refused, &done("id-1", "completed", ""));
        refused.say("또", 6);
        hear(&mut refused, &begun("id-5"));
        assert_eq!(hear(&mut refused, &call), []);
        let completed = call.replace("item/started", "item/completed");
        let completed = completed.replace("inProgress", "completed");
        assert!(unfit(&mut refused, &completed).contains("허용 없이"));
        let heard = hear(&mut codex, &call);
        assert!(
            matches!(heard[..], [Heard::Act(Act::Called { .. })]),
            "{heard:?}"
        );
    }
}

#[test]
fn what_ends_after_the_turn_is_only_told() {
    let mut codex = busy();
    hear(&mut codex, &own_item("started", "d-1", "inProgress"));
    hear(&mut codex, &own(3, "d-1"));
    codex.settle(7, true, "");
    hear(&mut codex, &done("id-1", "completed", ""));
    let ended = [
        returned("d-1-1", "다 됨", false),
        turned(End::Done, 0, 0, 4),
    ];
    assert_eq!(codex.report(7, "다 됨\n", Some(0), 9), ended);
}

#[test]
fn a_request_from_elsewhere_or_told_twice_ends_it() {
    let all = [
        asks_command(3, "c-1", ""),
        asks_files(3, "f-1", ""),
        own(3, "d-1"),
    ];
    for asked in &all {
        for other in [r#""threadId":"id-9","#, ""] {
            let asked = asked.replace(r#""threadId":"id-2","#, other);
            let why = unfit(&mut busy(), &asked);
            assert!(why.contains("규칙을 벗어나"), "{asked}");
        }
        let mut codex = busy();
        hear(&mut codex, asked);
        assert!(unfit(&mut codex, &all[0]).contains("요청 번호"));
        for id in ["null", r#""""#, "[3]"] {
            let asked = asked.replacen(r#""id":3"#, &format!(r#""id":{id}"#), 1);
            assert!(unfit(&mut busy(), &asked).contains("요청 번호"), "{asked}");
        }
    }
    let settled = all.iter().flat_map(|asked| [(asked, false), (asked, true)]);
    for (asked, settled) in settled {
        let mut codex = busy();
        let new = change("/합성/a", "add", "하나");
        hear(&mut codex, &files("started", "f-1", "inProgress", &new));
        hear(
            &mut codex,
            &command("started", "c-1", r#""status":"inProgress""#),
        );
        hear(&mut codex, &own_item("started", "d-1", "inProgress"));
        hear(&mut codex, asked);
        let runs = asked.contains("run_in_user_shell");
        if settled {
            codex.settle(7, runs, "");
        }
        for id in 10..1_510 {
            hear(&mut codex, &request(id, "item/other", r#""a":1"#));
        }
        assert!(unfit(&mut codex, asked).contains("요청 번호"), "{asked}");
    }
    let (mut early, _) = entered(None, Manner::Asks);
    let unnamed = all[2].replace("id-2", "");
    assert!(unfit(&mut early, &unnamed).contains("규칙을 벗어나"));
}

#[test]
fn every_request_for_a_change_ends_with_it() {
    let good = change("/합성/a", "add", "하나");
    let other = change("/합성/b", "add", "둘");
    let mut codex = busy();
    hear(&mut codex, &files("started", "f-1", "inProgress", &good));
    for id in [3, 4] {
        hear(&mut codex, &asks_files(id, "f-1", ""));
    }
    let heard = hear(&mut codex, &files("completed", "f-1", "declined", &good));
    assert_eq!(heard[..2], [Heard::Withdrawn(7), Heard::Withdrawn(8)]);
    hear(&mut codex, &files("started", "f-1", "inProgress", &other));
    assert_eq!(codex.settle(8, true, ""), None);
    let done = files("completed", "f-1", "completed", &other);
    assert!(unfit(&mut codex, &done).contains("허용 없이"));
    let mut codex = busy();
    hear(
        &mut codex,
        &command("started", "c-1", r#""status":"inProgress""#),
    );
    hear(&mut codex, &asks_command(3, "c-1", ""));
    hear(&mut codex, &own_item("started", "d-1", "inProgress"));
    hear(&mut codex, &own(4, "d-1"));
    let failed = command("completed", "c-1", r#""status":"failed""#);
    assert_eq!(
        hear(&mut codex, &failed),
        [Heard::Withdrawn(7), returned("c-1-1", "", true)]
    );
    assert!(codex.settle(8, true, "").is_some());
}

#[test]
fn a_turn_ends_once_however_it_ends() {
    let mut codex = busy();
    hear(
        &mut codex,
        &command("started", "c-1", r#""status":"inProgress""#),
    );
    hear(&mut codex, &asks_command(3, "c-1", ""));
    hear(&mut codex, &own_item("started", "d-1", "inProgress"));
    hear(&mut codex, &own(4, "d-1"));
    let heard = hear(&mut codex, &done("id-1", "interrupted", ""));
    let ended = r#"{"id":4,"result":{"contentItems":[{"type":"inputText","text":"The turn has ended."}],"success":false}}"#;
    let expected = [r#"{"id":3,"result":{"decision":"decline"}}"#, ended];
    assert_eq!(sent(&heard)[..2], expected);
    assert!(cleaned(&heard));
    assert_eq!(heard[1], Heard::Withdrawn(7));
    assert_eq!(heard[3], Heard::Withdrawn(8));
    assert_eq!(heard.last(), Some(&turned(End::Stopped, 0, 0, 5)));
    assert_eq!(codex.settle(7, true, ""), None);
    assert_eq!(hear(&mut codex, &done("id-1", "completed", "")), []);
    for (error, why) in [
        (
            r#","error":{"message":"한도를 다 썼습니다"}"#,
            "한도를 다 썼습니다",
        ),
        (r#","error":{"message":" "}"#, "까닭 모름"),
        ("", "까닭 모름"),
    ] {
        let heard = hear(&mut busy(), &done("id-1", "failed", error));
        assert!(cleaned(&heard));
        assert_eq!(heard[1..], [trouble(why), turned(End::Failed, 0, 0, 5)]);
    }
    let lapsed = r#","error":{"message":"401","codexErrorInfo":"unauthorized"}"#;
    let heard = hear(&mut busy(), &done("id-1", "failed", lapsed));
    let why = "codex에 로그인해야 합니다. 새 에이전트에서 codex를 고르면 로그인할 수 있습니다";
    let ended = turned(End::Failed, 0, 0, 5);
    assert_eq!(heard[1..], [Heard::SignedOut, trouble(why), ended]);
    let mut codex = ready();
    codex.say("해", 1);
    let refused = r#"{"id":10,"error":{"code":-32600,"message":"안 됩니다"}}"#;
    let heard = hear(&mut codex, refused);
    assert!(cleaned(&heard));
    assert_eq!(
        heard[1..],
        [trouble("안 됩니다"), turned(End::Failed, 0, 0, 4)]
    );
    assert_eq!(hear(&mut codex, refused), []);
}

#[test]
fn a_turn_that_could_not_start_takes_its_requests_along() {
    let mut codex = ready();
    codex.say("해", 1);
    hear(&mut codex, &begun("id-1"));
    for id in ["d-1", "d-2"] {
        hear(&mut codex, &own_item("started", id, "inProgress"));
    }
    hear(
        &mut codex,
        &command("started", "c-1", r#""status":"inProgress""#),
    );
    hear(&mut codex, &own(3, "d-1"));
    hear(&mut codex, &own(4, "d-2"));
    hear(&mut codex, &asks_command(5, "c-1", ""));
    assert!(matches!(codex.settle(7, true, ""), Some(Answer::Run(_))));
    let refused = r#"{"id":10,"error":{"code":-32600,"message":"안 됩니다"}}"#;
    let heard = hear(&mut codex, refused);
    assert!(cleaned(&heard) && !codex.in_turn() && !codex.has_background());
    let kept = |heard: &Heard| !matches!(heard, Heard::Reply(_));
    let heard: Vec<_> = heard.into_iter().filter(kept).collect();
    let expected = [
        Heard::Withdrawn(8),
        Heard::Withdrawn(9),
        returned("c-1-1", "", true),
        returned("d-1-1", "", true),
        returned("d-2-1", "", true),
        trouble("안 됩니다"),
        turned(End::Failed, 0, 0, 4),
    ];
    assert_eq!(heard, expected);
    for ask in 7..10 {
        assert_eq!(codex.settle(ask, true, ""), None);
        assert_eq!(codex.report(ask, "늦음", Some(0), 6), []);
    }
}

#[test]
fn words_sent_during_a_turn_join_it() {
    let mut codex = busy();
    let joined = to_string(&codex.say("더", 1)).unwrap();
    assert!(joined.starts_with(r#"{"id":11,"method":"turn/start""#));
    let same = r#"{"id":11,"result":{"turn":{"id":"id-1"}}}"#;
    assert_eq!(hear(&mut codex, same), []);
    codex.say("또", 2);
    let refused = r#"{"id":12,"error":{"code":-32600,"message":"안 됩니다"}}"#;
    assert_eq!(hear(&mut codex, refused), [trouble("안 됩니다")]);
    codex.say("늦은 말", 3);
    let heard = hear(&mut codex, &done("id-1", "completed", ""));
    assert_eq!(heard, [turned(End::Done, 0, 0, 5)]);
    assert_eq!(hear(&mut codex, &begun("id-4")), []);
    let heard = hear(&mut codex, &done("id-4", "completed", ""));
    assert_eq!(heard, [turned(End::Done, 0, 0, 0)]);
}

#[test]
fn only_so_many_unanswered_words_are_remembered() {
    let mut codex = busy();
    for _ in 0..150 {
        codex.say("더", 1);
    }
    let refused = |id| format!(r#"{{"id":{id},"error":{{"message":"안 됩니다"}}}}"#);
    assert_eq!(hear(&mut codex, &refused(60)), []);
    assert_eq!(hear(&mut codex, &refused(61)), [trouble("안 됩니다")]);
    assert_eq!(hear(&mut codex, &refused(160)), [trouble("안 됩니다")]);
}

#[test]
fn a_stop_waits_until_the_turn_has_a_name() {
    let stop =
        r#"{"id":11,"method":"turn/interrupt","params":{"threadId":"id-2","turnId":"id-1"}}"#;
    assert_eq!(to_string(&busy().stop().unwrap()).unwrap(), stop);
    let named = [
        begun("id-1"),
        r#"{"id":10,"result":{"turn":{"id":"id-1"}}}"#.to_owned(),
    ];
    for name in named {
        let mut codex = ready();
        codex.say("해", 0);
        assert_eq!(codex.stop(), None);
        assert_eq!(sent(&hear(&mut codex, &name)), [stop]);
        assert_eq!(hear(&mut codex, &begun("id-1")), []);
        hear(&mut codex, &done("id-1", "interrupted", ""));
        codex.say("또", 0);
        assert_eq!(hear(&mut codex, &begun("id-5")), []);
    }
}

#[test]
fn only_what_this_turn_used_is_told() {
    let used = |turn: &str, total: (u64, u64), last: (u64, u64)| {
        let part = |(input, output): (u64, u64)| {
            format!(r#"{{"inputTokens":{input},"cachedInputTokens":1,"outputTokens":{output}}}"#)
        };
        let (total, last) = (part(total), part(last));
        let usage = format!(r#""tokenUsage":{{"total":{total},"last":{last}}}"#);
        notice("thread/tokenUsage/updated", &usage).replace("id-1", turn)
    };
    let mut codex = busy();
    assert_eq!(hear(&mut codex, &used("id-0", (900, 90), (100, 10))), []);
    assert_eq!(
        hear(&mut codex, &used("id-1", (1_000, 100), (100, 10))),
        [Heard::Used(110)]
    );
    assert_eq!(
        hear(&mut codex, &used("id-1", (1_000, 100), (100, 10))),
        [Heard::Used(110)]
    );
    assert_eq!(
        hear(&mut codex, &used("id-1", (1_300, 105), (300, 5))),
        [Heard::Used(415)]
    );
    let heard = hear(&mut codex, &done("id-1", "completed", ""));
    assert_eq!(heard, [turned(End::Done, 400, 15, 5)]);
    assert_eq!(hear(&mut codex, &used("id-1", (9_000, 9), (1, 1))), []);
}

#[test]
fn what_runs_unasked_stops_it() {
    let good = change("/합성/a", "add", "하나");
    let finish = |changes: &str| files("completed", "f-1", "completed", changes);
    let begin = |changes: &str| {
        let mut codex = busy();
        hear(&mut codex, &files("started", "f-1", "inProgress", changes));
        codex
    };
    assert!(unfit(&mut begin(&good), &finish(&good)).contains("허용 없이"));
    assert!(unfit(&mut busy(), &finish(&good)).contains("허용 없이"));
    for unknown in ["", r#"{"path":"/임시/kestrel-1/a"}"#] {
        assert!(unfit(&mut begin(unknown), &finish(unknown)).contains("허용 없이"));
        assert!(unfit(&mut busy(), &finish(unknown)).contains("허용 없이"));
    }
    let mut codex = begin(&good);
    hear(&mut codex, &asks_files(3, "f-1", ""));
    codex.settle(7, false, "");
    assert!(unfit(&mut codex, &finish(&good)).contains("허용 없이"));
    let mut codex = begin(&good);
    hear(&mut codex, &asks_files(3, "f-1", ""));
    codex.settle(7, true, "");
    for diff in ["둘", r"하나\n"] {
        let mut codex = begin(&good);
        hear(&mut codex, &asks_files(3, "f-1", ""));
        codex.settle(7, true, "");
        let other = change("/합성/a", "add", diff);
        assert!(unfit(&mut codex, &finish(&other)).contains("허용 없이"));
    }
    hear(&mut codex, &finish(&good));
    let run = asks_command(3, "f-1", "");
    for asked in [run, own(3, "f-1")] {
        let mut codex = begin(&good);
        assert!(matches!(
            &hear(&mut codex, &asked)[..],
            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
        ));
        assert_eq!(codex.settle(7, true, ""), None);
        assert!(unfit(&mut codex, &finish(&good)).contains("허용 없이"));
    }
    for (path, fine) in [
        ("/임시/kestrel-1/a", true),
        ("/임시/kestrel-1", false),
        ("/임시/kestrel-10/a", false),
        ("/임시/kestrel-1/../a", false),
    ] {
        let own = change(path, "add", "하나");
        let heard = begin(&own).hear(&value(&finish(&own)), 5, &guard);
        assert_eq!(heard.is_ok(), fine, "{path}");
    }
    let [one, two] = ["a", "b"].map(|name| format!("/임시/kestrel-1/{name}"));
    let [one, two] = [one, two].map(|path| change(&path, "add", "하나"));
    assert!(matches!(
        hear(&mut busy(), &finish(&one))[..],
        [
            Heard::Act(Act::Called { .. }),
            Heard::Act(Act::Changed { .. })
        ]
    ));
    for status in ["", "inProgress", "끝남"] {
        let odd = files("completed", "f-1", status, &good);
        assert!(unfit(&mut begin(&good), &odd).contains("허용 없이"));
    }
    for answer in [None, Some(false), Some(true)] {
        let mut codex = begin(&one);
        hear(&mut codex, &asks_files(3, "f-1", ""));
        if let Some(allowed) = answer {
            codex.settle(7, allowed, "").unwrap();
        }
        let ended = codex.hear(&value(&finish(&one)), 5, &guard);
        assert_eq!(ended.is_ok(), answer == Some(true), "{answer:?}");
    }
    let moved = |diff: &str| {
        let kind = r#"{"type":"update","move_path":"/합성/b"}"#;
        format!(r#"{{"path":"/합성/a","kind":{kind},"diff":"{diff}"}}"#)
    };
    let mut codex = begin(&moved(r"+하나\n\nMoved to: /합성/b"));
    hear(&mut codex, &asks_files(3, "f-1", ""));
    codex.settle(7, true, "").unwrap();
    assert!(unfit(&mut codex, &finish(&moved("+하나"))).contains("허용 없이"));
    for changes in [&two, &format!("{one},{two}")] {
        assert!(unfit(&mut begin(&one), &finish(changes)).contains("허용 없이"));
    }
    let mut codex = begin(&good);
    let failed = files("completed", "f-1", "declined", &good);
    assert_eq!(hear(&mut codex, &failed), [returned("f-1-1", "", true)]);
    let other = r#""type":"dynamicToolCall","id":"d-1","tool":"other","arguments":{}"#;
    let server = r#""type":"mcpToolCall","id":"m-1","server":"repo","tool":"a""#;
    let said = r#""type":"agentMessage","id":"a","text":"하""#;
    for text in [
        item("started", other),
        item("started", server),
        item("completed", other),
        item("completed", server),
        item("started", r#""type":"collabAgentToolCall","id":"a""#),
        item("completed", r#""type":"hookPrompt","id":"a""#),
        item("completed", said).replace("id-2", "id-9"),
    ] {
        assert!(
            unfit(&mut busy(), &text).contains("규칙을 벗어나"),
            "{text}"
        );
    }
    let typed = |typed: &str| {
        let rest = format!(r#""itemId":"c-1","processId":"1","stdin":"{typed}""#);
        notice("item/commandExecution/terminalInteraction", &rest)
    };
    assert!(unfit(&mut busy(), &typed("y\\n")).contains("글을 보내"));
    assert_eq!(hear(&mut busy(), &typed("\\u0003")), []);
    assert_eq!(hear(&mut busy(), &typed("")), []);
    let ruled = |policy: &str| {
        let rules = RULED.replace("on-request", policy);
        let settings = format!(r#""threadSettings":{{{rules},"sandboxPolicy":{BOXED}}}"#);
        notice("thread/settings/updated", &settings)
    };
    assert_eq!(hear(&mut busy(), &ruled("on-request")), []);
    assert!(unfit(&mut busy(), &ruled("never")).contains("규칙을 벗어나"));
}

#[test]
fn other_items_are_told_too() {
    let told = |rest: &str| hear(&mut busy(), &item("completed", rest));
    let both = |deed: Deed, what: &str| [called("a-1-1", deed, what), returned("a-1-1", "", false)];
    let search = r#""type":"webSearch","id":"a-1","query":"날씨""#;
    assert_eq!(told(search), both(Deed::Fetch, "날씨"));
    let image = r#""type":"imageView","id":"a-1","path":"/합성/a.png""#;
    assert_eq!(told(image), both(Deed::Read, "/합성/a.png"));
    assert_eq!(
        told(r#""type":"새 일","id":"a-1""#),
        both(Deed::Other, "새 일")
    );
    assert_eq!(told(r#""type":"새 일","id":"가""#), []);
    assert_eq!(told(r#""type":"contextCompaction","id":"a-1""#), []);
    assert_eq!(told(r#""type":"agentMessage","id":"a-1","text":" \n""#), []);
    let thought = r#""type":"reasoning","id":"a-1","summary":["하나","둘"]"#;
    assert_eq!(
        told(thought),
        [Heard::Act(Act::Thought("하나\n\n둘".into()))]
    );
    let mut codex = busy();
    assert_eq!(hear(&mut codex, &item("started", image)), []);
    let ended = hear(&mut codex, &done("id-1", "completed", ""));
    assert_eq!(ended, [turned(End::Done, 0, 0, 5)]);
    let mut codex = busy();
    let listing = r#""type":"mcpToolCall","id":"a-1","server":"codex","tool":"list_mcp_resources""#;
    let begun = hear(&mut codex, &item("started", listing));
    assert_eq!(begun, [called("a-1-1", Deed::Other, "list_mcp_resources")]);
    assert_eq!(hear(&mut codex, &item("started", listing)), []);
    let finished = item("completed", &format!(r#"{listing},"status":"completed""#));
    let finished = hear(&mut codex, &finished);
    assert_eq!(finished, [returned("a-1-1", "", false)]);
}

#[test]
fn an_answer_from_elsewhere_closes_the_request() {
    let mut codex = busy();
    hear(
        &mut codex,
        &command("started", "c-1", r#""status":"inProgress""#),
    );
    hear(&mut codex, &asks_command(3, "c-1", ""));
    let resolved = |id: u64| notice("serverRequest/resolved", &format!(r#""requestId":{id}"#));
    assert_eq!(hear(&mut codex, &resolved(4)), []);
    assert_eq!(hear(&mut codex, &resolved(3)), [Heard::Withdrawn(7)]);
    assert_eq!(codex.settle(7, true, ""), None);
    for (withdrawn, replies) in [(4, 0), (5, 1)] {
        let mut codex = busy();
        hear(&mut codex, &own_item("started", "d-1", "inProgress"));
        hear(&mut codex, &own(4, "d-1"));
        assert_eq!(codex.settle(7, true, ""), Some(Answer::Run("make".into())));
        assert_eq!(hear(&mut codex, &resolved(withdrawn)), []);
        let heard = codex.report(7, "끝", Some(0), 5);
        assert_eq!(sent(&heard).len(), replies);
        assert_eq!(heard.last(), Some(&returned("d-1-1", "끝", false)));
    }
}

fn is_plain(line: &str) -> bool {
    !line.is_empty() && !line.starts_with("Moved to: ")
}

fn tells(ask: &kestrel_proto::Ask, changes: &Value) -> bool {
    let shown = format!("{}\n{}", ask.what, ask.detail);
    let changes = changes.as_array().unwrap_or_default();
    ask.cut
        || changes.iter().all(|change| {
            let path = change.get("path").unwrap();
            let lines = change.get("diff").and_then(Value::as_str);
            let mut lines = lines
                .unwrap_or_default()
                .lines()
                .filter(|line| is_plain(line));
            is_told(path, &shown) && lines.all(|line| shown.contains(line))
        })
}

#[test]
#[ignore]
fn fuzz_codex() {
    let answers = [configured(LAYERS), opened(RULED, BOXED, "")];
    let seeds = TURN.lines().chain(answers.iter().map(String::as_str));
    let seeds: Vec<_> = seeds.map(str::as_bytes).collect();
    kestrel_base::fuzz::run("codex", &seeds, |bytes| {
        let Ok(message) = parse(bytes) else {
            return Ok(());
        };
        let (mut codex, _) = entered(None, Manner::Asks);
        let _ = codex.hear(&message, 2, &guard);
        for before in [0, 10, 19, 34] {
            let mut codex = ready();
            codex.say("해", 0);
            for line in TURN.lines().take(before) {
                follow(&mut codex, line);
            }
            let Ok(mut heard) = codex.hear(&message, 2, &guard) else {
                continue;
            };
            let changes = message.get("params").and_then(|params| params.get("item"));
            let changes =
                changes.filter(|item| item.get("id") == Some(&Value::String("exec-1".into())));
            let changes = changes
                .and_then(|item| item.get("changes"))
                .unwrap_or(&Value::Null);
            let asked = codex.hear(&value(&asks_files(99, "exec-1", "")), 3, &guard);
            heard.extend(asked.unwrap_or_default());
            for heard in heard {
                match heard {
                    Heard::Ask(ask) => {
                        assert!(!ask.what.is_empty() && ask.id >= 7);
                        assert!(ask.what.len() + ask.detail.len() <= MAX_ASKED);
                        assert!(ask.deed != Deed::Write || before > 9 || tells(&ask, changes));
                        let settled = codex.settle(ask.id, true, "").unwrap();
                        assert!(codex.settle(ask.id, true, "").is_none());
                        if let Answer::Run(command) = settled {
                            assert_eq!(command, ask.what);
                            assert!(!codex.report(ask.id, "글", Some(0), 4).is_empty());
                        }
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
fn a_call_asks_for_the_users_shell_once_and_is_told_once() {
    let started = own_item("started", "d-1", "inProgress");
    let completed = own_item("completed", "d-1", "completed");
    let asking = || {
        let mut codex = busy();
        hear(&mut codex, &started);
        let asked = hear(&mut codex, &own(3, "d-1"));
        assert!(matches!(&asked[..], [Heard::Ask(_)]));
        codex
    };
    for (answered, ended) in [(false, false), (true, false), (true, true)] {
        let mut codex = asking();
        let allow = |codex: &mut Codex| {
            assert!(matches!(codex.settle(7, true, ""), Some(Answer::Run(_))));
        };
        let ran = |codex: &mut Codex| {
            let heard = codex.report(7, "done", Some(0), 5);
            assert_eq!(heard.last(), Some(&returned("d-1-1", "done", false)));
        };
        if answered {
            allow(&mut codex);
        }
        if ended {
            ran(&mut codex);
        }
        let heard = hear(&mut codex, &own(4, "d-1"));
        assert!(sent(&heard)[0].contains(r#""success":false"#));
        assert!(matches!(&heard[1..], [Heard::Act(Act::Trouble(_))]));
        if !answered {
            allow(&mut codex);
        }
        if !ended {
            ran(&mut codex);
        }
        assert_eq!(codex.settle(8, true, ""), None);
        let done = codex.hear(&value(&completed), 5, &guard);
        assert_eq!(done.is_ok(), !answered);
    }
    for finished_first in [false, true] {
        let mut codex = asking();
        assert!(matches!(codex.settle(7, true, ""), Some(Answer::Run(_))));
        if finished_first {
            assert_eq!(hear(&mut codex, &completed), []);
            assert_eq!(hear(&mut codex, &started), []);
        }
        let heard = codex.report(7, "done", Some(0), 5);
        assert_eq!(sent(&heard).len(), usize::from(!finished_first));
        assert_eq!(heard.last(), Some(&returned("d-1-1", "done", false)));
        assert_eq!(hear(&mut codex, &completed), []);
        let heard = hear(&mut codex, &done("id-1", "failed", ""));
        assert!(cleaned(&heard));
        assert_eq!(
            heard[1..],
            [trouble("까닭 모름"), turned(End::Failed, 0, 0, 5)]
        );
    }
}

#[test]
fn a_turn_can_start_without_a_prompt() {
    let mut codex = ready();
    assert!(!codex.in_turn());
    assert!(hear(&mut codex, &begun("new")).is_empty());
    assert!(codex.in_turn() && !codex.has_background());
    assert_eq!(
        hear(&mut codex, &done("new", "completed", "")),
        [turned(End::Done, 0, 0, 0)]
    );
    assert!(!codex.in_turn());
}

#[test]
fn requests_need_an_open_call() {
    for ended in [false, true] {
        let mut codex = busy();
        hear(
            &mut codex,
            &command("started", "c-9", r#""status":"inProgress""#),
        );
        if ended {
            hear(
                &mut codex,
                &command("started", "c-1", r#""status":"inProgress""#),
            );
            hear(
                &mut codex,
                &command("completed", "c-1", r#""status":"failed""#),
            );
            hear(&mut codex, &own_item("started", "d-1", "inProgress"));
            hear(&mut codex, &own_item("completed", "d-1", "failed"));
        }
        for request in [asks_command(3, "c-1", ""), own(4, "d-1")] {
            let heard = hear(&mut codex, &request);
            assert!(matches!(
                &heard[..],
                [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
            ));
            assert!(
                sent(&heard)[0].contains("decline")
                    || sent(&heard)[0].contains(r#""success":false"#)
            );
        }
        assert_eq!(codex.settle(7, true, ""), None);
    }
}

#[test]
fn open_calls_share_a_limit_on_retained_text() {
    let mut codex = busy();
    let patch = change("/a", "add", &"x".repeat((4 << 20) - 33_580));
    for i in 0..16 {
        hear(
            &mut codex,
            &files("started", &format!("{i:02}"), "inProgress", &patch),
        );
    }
    hear(&mut codex, &files("completed", "00", "failed", ""));
    hear(&mut codex, &files("started", "16", "inProgress", &patch));
    assert!(
        unfit(
            &mut codex,
            &command("started", "x", r#""status":"inProgress""#)
        )
        .contains("64 MiB")
    );
    let mut codex = busy();
    let empty = vec![change("/a", "add", ""); 20_000].join(",");
    let mut open = |i| {
        let begin = files("started", &format!("{i:02}"), "inProgress", &empty);
        codex.hear(&value(&begin), 5, &guard).is_ok()
    };
    assert_eq!((0..40).take_while(|i| open(*i)).count(), 12);
}

#[test]
fn the_first_call_stays_until_there_are_too_many() {
    let mut codex = busy();
    for i in 1..=MAX_CALLS {
        hear(
            &mut codex,
            &command("started", &format!("c-{i}"), r#""status":"inProgress""#),
        );
    }
    let first = hear(&mut codex, &asks_command(3, "c-1", ""));
    assert!(matches!(first[..], [Heard::Ask(_)]));
    let more = command("started", "c-1001", r#""status":"inProgress""#);
    assert!(unfit(&mut codex, &more).contains("한도"));
}

#[test]
fn completion_during_execution_and_failure_at_turn_end_both_close() {
    for running in [true, false] {
        let mut codex = busy();
        hear(&mut codex, &own_item("started", "d-1", "inProgress"));
        if running {
            hear(&mut codex, &own(3, "d-1"));
            assert!(matches!(codex.settle(7, true, ""), Some(Answer::Run(_))));
            hear(&mut codex, &own_item("completed", "d-1", "completed"));
        } else {
            hear(&mut codex, &done("id-1", "completed", ""));
        }
        assert!(matches!(
            &hear(&mut codex, &own(4, "d-1"))[..],
            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
        ));
    }
}

#[test]
fn shuffled_codex_calls() {
    let status = r#""status":"inProgress""#;
    shuffled(Provider::Codex, true, busy, |event, id| match event {
        Event::Start => own_item("started", id, "inProgress"),
        Event::Ask(n) => own(n, id),
        Event::Cancel(n) => notice("serverRequest/resolved", &format!(r#""requestId":{n}"#)),
        Event::Finish => own_item("completed", id, "failed"),
        Event::Turn => done("id-1", "completed", ""),
    });
    shuffled(Provider::Codex, false, busy, |event, id| match event {
        Event::Start => command("started", id, status),
        Event::Ask(n) => asks_command(n, id, ""),
        Event::Cancel(n) => notice("serverRequest/resolved", &format!(r#""requestId":{n}"#)),
        Event::Finish => command("completed", id, r#""status":"failed""#),
        Event::Turn => done("id-1", "completed", ""),
    });
}

#[test]
fn finished_turn_cannot_restart() {
    for again in ["id-1", "id-7"] {
        let mut codex = busy();
        assert_eq!(hear(&mut codex, &done("id-7", "completed", "")), []);
        assert!(codex.in_turn());
        hear(&mut codex, &done("id-1", "completed", ""));
        unfit(&mut codex, &begun(again));
        assert!(!codex.in_turn());
    }
}

#[test]
fn refused_command_ends_with_turn() {
    let mut codex = busy();
    hear(
        &mut codex,
        &command("started", "c-1", r#""status":"inProgress""#),
    );
    hear(&mut codex, &asks_command(3, "c-1", ""));
    codex.settle(7, false, "").unwrap();
    hear(&mut codex, &done("id-1", "completed", ""));
    assert!(!codex.has_background());
    assert!(matches!(
        &hear(&mut codex, &asks_command(4, "c-1", ""))[..],
        [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
    ));
}

#[test]
fn no_command_succeeds_before_it_is_allowed() {
    let network = r#","networkApprovalContext":{"host":"a"}"#;
    for (more, answer, fits) in [
        ("", None, false),
        ("", Some(false), false),
        ("", Some(true), true),
        (network, None, false),
    ] {
        let mut codex = busy();
        let step = |step, status: &str| command(step, "c-1", &format!(r#""status":"{status}""#));
        hear(&mut codex, &step("started", "inProgress"));
        hear(&mut codex, &asks_command(3, "c-1", more));
        if let Some(allowed) = answer {
            codex.settle(7, allowed, "").unwrap();
        }
        let done = codex.hear(&value(&step("completed", "completed")), 5, &|_| {
            Verdict::Pass
        });
        assert_eq!(done.is_ok(), fits, "{more} {answer:?}");
    }
    for (key, method) in [
        ("itemId", "item/permissions/requestApproval"),
        ("callId", "합성/모름"),
    ] {
        let mut codex = busy();
        hear(
            &mut codex,
            &command("started", "c-1", r#""status":"inProgress""#),
        );
        hear(
            &mut codex,
            &request(3, method, &format!(r#""{key}":"c-1""#)),
        );
        let done = command("completed", "c-1", r#""status":"completed""#);
        assert!(unfit(&mut codex, &done).contains("허용 없이"), "{method}");
        let mut codex = busy();
        let early = request(3, method, &format!(r#""{key}":"c-1""#));
        hear(&mut codex, &early);
        hear(
            &mut codex,
            &command("started", "c-1", r#""status":"inProgress""#),
        );
        assert!(unfit(&mut codex, &done).contains("허용 없이"), "{method}");
    }
    let done = own_item("completed", "d-1", "completed");
    assert!(unfit(&mut busy(), &done).contains("허용 없이"));
    for answer in [None, Some(false)] {
        let mut codex = busy();
        hear(&mut codex, &own_item("started", "d-1", "inProgress"));
        hear(&mut codex, &own(3, "d-1"));
        if let Some(allowed) = answer {
            codex.settle(7, allowed, "").unwrap();
        }
        let done = own_item("completed", "d-1", "completed");
        assert!(unfit(&mut codex, &done).contains("허용 없이"));
    }
}

#[test]
fn a_call_stays_what_it_was_when_it_started() {
    let (status, done) = (r#""status":"inProgress""#, r#""status":"completed""#);
    let command = |step, status| command(step, "c-1", status);
    let own_item = |step, status| own_item(step, "d-1", status);
    for (started, asked, ended, ours, other) in [
        (
            command("started", status),
            asks_command(3, "c-1", ""),
            command("completed", done),
            "make",
            "rm",
        ),
        (
            command("started", status),
            asks_command(3, "c-1", ""),
            command("completed", done),
            "/합성",
            "/밖",
        ),
        (
            own_item("started", "inProgress"),
            own(3, "d-1"),
            own_item("completed", "completed"),
            "make",
            "rm",
        ),
        (
            own_item("started", "inProgress"),
            own(3, "d-1"),
            own_item("completed", "completed"),
            "까닭",
            "다른 까닭",
        ),
    ] {
        let mut codex = busy();
        hear(&mut codex, &started);
        assert!(unfit(&mut codex, &ended.replace(ours, other)).contains("허용 없이"));
        let mut codex = busy();
        hear(&mut codex, &started);
        let heard = hear(&mut codex, &asked.replace(ours, other));
        assert!(matches!(
            &heard[..],
            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
        ));
        assert_eq!(codex.settle(7, true, ""), None);
        assert!(unfit(&mut codex, &ended).contains("허용 없이"));
        let mut codex = busy();
        hear(&mut codex, &started);
        hear(&mut codex, &asked);
        codex.settle(7, true, "").unwrap();
        assert!(unfit(&mut codex, &ended.replace(ours, other)).contains("허용 없이"));
    }
    let mut codex = busy();
    hear(&mut codex, &command("started", status));
    let file = item(
        "completed",
        &format!(r#""type":"fileChange","id":"c-1",{MAKE},{done}"#),
    );
    assert!(unfit(&mut codex, &file).contains("허용 없이"));
    let mut codex = busy();
    let built_in = |tool: &str| {
        format!(r#""type":"mcpToolCall","id":"m-1","server":"codex","tool":"{tool}",{done}"#)
    };
    hear(&mut codex, &item("started", &built_in("a")));
    assert!(unfit(&mut codex, &item("completed", &built_in("b"))).contains("허용 없이"));
}

#[test]
fn a_late_success_needs_the_consent_it_closed_with() {
    for (asks, answer, fits) in [
        (false, None, true),
        (true, None, false),
        (true, Some(false), false),
        (true, Some(true), true),
    ] {
        let step = |step, status: &str| command(step, "c-1", &format!(r#""status":"{status}""#));
        for same in [true, false] {
            let mut codex = busy();
            hear(&mut codex, &step("started", "inProgress"));
            if asks {
                hear(&mut codex, &asks_command(3, "c-1", ""));
            }
            if let Some(allowed) = answer {
                codex.settle(7, allowed, "").unwrap();
            }
            hear(&mut codex, &done("id-1", "interrupted", ""));
            let late = step("completed", "completed");
            let late = late.replace("make", if same { "make" } else { "rm" });
            let late = codex.hear(&value(&late), 5, &guard);
            assert_eq!(late.is_ok(), fits && same, "{asks} {answer:?} {same}");
        }
    }
}

#[test]
fn a_call_told_again_as_something_else_loses_its_consent() {
    let started = command("started", "c-1", r#""status":"inProgress""#);
    let ended = command("completed", "c-1", r#""status":"completed""#);
    let failed = ended.replace(r#""status":"completed""#, r#""status":"failed""#);
    for (again, fits) in [
        (started.clone(), true),
        (started.replace("make", "rm"), false),
        (failed.clone(), true),
        (failed.replace("make", "rm"), false),
    ] {
        let mut codex = busy();
        hear(&mut codex, &started);
        hear(&mut codex, &again);
        let ended = codex.hear(&value(&ended), 5, &guard);
        assert_eq!(ended.is_ok(), fits, "{again}");
    }
}

#[test]
fn asking_again_about_a_large_change_stays_cheap() {
    let blank = r"\n".repeat(MAX_ASKED);
    let large = r"가\n".repeat(1 << 20);
    for (diff, asked) in [("하나", true), (&*blank, false), (&*large, false)] {
        let mut codex = busy();
        let made = files(
            "started",
            "f-1",
            "inProgress",
            &change("/합성/a", "add", diff),
        );
        hear(&mut codex, &made);
        let start = Instant::now();
        let heard = hear(&mut codex, &asks_files(3, "f-1", ""));
        assert!(matches!(&heard[..], [Heard::Ask(ask)] if ask.cut != asked));
        for id in 4..2_000 {
            hear(&mut codex, &asks_files(id, "f-1", ""));
        }
        let limit = Duration::from_secs(2);
        assert!(is_within("2,000 requests", start.elapsed(), limit));
    }
}

#[test]
fn a_long_number_is_refused_with_many_changes_too() {
    let changes = vec![change("/합성/a", "add", "+a"); 8_000].join(",");
    let [fine, long] = [200, 1 << 20].map(|size| "a".repeat(size));
    for step in ["started", "completed"] {
        let told = |id: &str| value(&files(step, id, "failed", &changes));
        let [fine, long] = [&fine, &long].map(|id| told(id));
        assert!(busy().hear(&fine, 5, &guard).is_ok());
        let start = Instant::now();
        assert!(busy().hear(&long, 5, &guard).is_err());
        let limit = Duration::from_secs(1);
        assert!(is_within("a long number", start.elapsed(), limit));
    }
}

#[test]
fn what_is_told_first_is_kept_whatever_tells_it() {
    let make = |step: &str, status: &str| command(step, "c-1", &format!(r#""status":"{status}""#));
    let own = change("/임시/kestrel-1/a", "add", "+a");
    let ended = [
        make("completed", "completed"),
        files("completed", "c-1", "completed", &own),
        item("completed", r#""type":"webSearch","id":"c-1""#),
    ];
    let firsts = [
        (Some(0), make("started", "inProgress")),
        (Some(0), make("completed", "completed")),
        (Some(1), files("started", "c-1", "inProgress", &own)),
        (Some(2), item("started", r#""type":"webSearch","id":"c-1""#)),
        (None, item("started", r#""type":"새 일","id":"c-1""#)),
    ];
    for (same, first) in firsts {
        for stray in [false, true] {
            for (at, ended) in ended.iter().enumerate() {
                let turn = if stray { "id-0" } else { "id-1" };
                let first = first.replace("id-1", turn);
                let mut codex = busy();
                hear(&mut codex, &first);
                let ended = ended.replace("id-1", turn);
                let ended = codex.hear(&value(&ended), 5, &guard);
                assert_eq!(ended.is_ok(), same == Some(at), "{first} {at}");
            }
        }
    }
    let mut codex = busy();
    hear(
        &mut codex,
        &item("started", r#""type":"webSearch","id":"c-1""#),
    );
    let other = [
        called("c-1-1", Deed::Other, "commandExecution"),
        returned("c-1-1", "", true),
    ];
    assert_eq!(hear(&mut codex, &make("completed", "failed")), other);
    let odd = |status: &str| {
        let rest = format!(r#""type":"새 일","id":"c-1","status":"{status}""#);
        hear(&mut busy(), &item("completed", &rest))
    };
    for (status, failed) in [("completed", false), ("failed", true)] {
        let both = [
            called("c-1-1", Deed::Other, "새 일"),
            returned("c-1-1", "", failed),
        ];
        assert_eq!(odd(status), both);
    }
    let heard = hear(&mut busy(), &make("completed", "failed"));
    assert_eq!(
        heard,
        [
            called("c-1-1", Deed::Run, "make"),
            returned("c-1-1", "", true)
        ]
    );
    let stray = make("completed", "completed").replace("id-1", "id-0");
    let heard = hear(&mut busy(), &stray);
    assert!(matches!(heard[..], [Heard::Act(Act::Trouble(_))]));
}

#[test]
fn a_call_never_ends_as_another_kind() {
    for kind in ["imageView", "webSearch", "합성모름"] {
        let look = |id| item("completed", &format!(r#""type":"{kind}","id":"{id}""#));
        let mut codex = busy();
        assert_eq!(hear(&mut codex, &look("i-1")).len(), 2);
        hear(
            &mut codex,
            &command("started", "c-1", r#""status":"inProgress""#),
        );
        assert!(unfit(&mut codex, &look("c-1")).contains("허용 없이"));
        hear(&mut codex, &done("id-1", "completed", ""));
        assert!(unfit(&mut codex, &look("c-1")).contains("허용 없이"));
    }
}

#[test]
fn a_call_never_ends_as_a_word() {
    for word in ["agentMessage", "plan"] {
        let word = format!(r#""type":"{word}","id":"c-1","text":"하""#);
        let mut codex = busy();
        let status = r#""status":"inProgress""#;
        hear(&mut codex, &command("started", "c-1", status));
        assert!(unfit(&mut codex, &item("completed", &word)).contains("허용 없이"));
    }
}

#[test]
fn a_request_of_another_kind_is_refused() {
    for (kind, method, call) in [
        ("commandExecution", "item/tool/call", "callId"),
        (
            "dynamicToolCall",
            "item/commandExecution/requestApproval",
            "itemId",
        ),
    ] {
        let mut codex = busy();
        let started = format!(r#""type":"{kind}","id":"c-1",{MAKE},{OWN}"#);
        hear(&mut codex, &item("started", &started));
        let asked = request(3, method, &format!(r#""{call}":"c-1",{MAKE},{OWN}"#));
        assert!(matches!(
            &hear(&mut codex, &asked)[..],
            [Heard::Reply(_), Heard::Act(Act::Trouble(_))]
        ));
        assert_eq!(codex.settle(7, true, ""), None);
    }
}

#[test]
fn approvals_need_ids() {
    for method in [
        "account/chatgptAuthTokens/refresh",
        "applyPatchApproval",
        "attestation/generate",
        "execCommandApproval",
        "item/commandExecution/requestApproval",
        "item/fileChange/requestApproval",
        "item/permissions/requestApproval",
        "item/tool/call",
        "item/tool/requestUserInput",
        "mcpServer/elicitation/request",
    ] {
        let told = unfit(&mut busy(), &notice(method, r#""itemId":"c-1""#));
        assert!(told.contains("번호가 없습니다"), "{method}");
    }
}

#[test]
fn sandbox_command_skips_guard() {
    let mut codex = busy();
    for (step, status) in [("started", "inProgress"), ("completed", "completed")] {
        let msg = command(step, "c-1", &format!(r#""status":"{status}""#));
        codex.hear(&value(&msg), 5, &|_| panic!()).unwrap();
    }
}

#[test]
fn codex_note_server_contract() {
    let fence = fence();
    let mut o = asking(None, Manner::Asks, &fence);
    assert_eq!(
        arguments(Provider::Codex, Some(&o)),
        arguments(Provider::Codex, None)
    );
    o.tools = Some(std::path::Path::new("/앱"));
    assert_eq!(
        arguments(Provider::Codex, Some(&o)).last().unwrap(),
        r#"mcp_servers={kestrel={command="/앱",args=["mcp"],default_tools_approval_mode="approve",startup_timeout_sec=20,tool_timeout_sec=2400}}"#
    );
    let layer = r#"{"name":{"type":"sessionFlags"},"config":{"mcp_servers":{"kestrel":{"command":"/앱","args":["mcp"],"default_tools_approval_mode":"approve","startup_timeout_sec":20,"tool_timeout_sec":2400}}}}"#;
    for bad in [
        layer.replace("kestrel", "kestreL"),
        layer.replace("/앱", "/다름"),
        layer.replace("\"kestrel\":", "\"other\":{},\"kestrel\":"),
    ] {
        let mut c = Codex::new(7, Some(&o));
        hear(&mut c, GREETED);
        unfit(&mut c, &configured(&bad));
    }
    let whole = |more: &str| {
        let server = r#""command":"/앱","args":["mcp"],"default_tools_approval_mode":"approve","startup_timeout_sec":20.0,"tool_timeout_sec":2400.0"#;
        let servers = format!(r#""config":{{"mcp_servers":{{"kestrel":{{{server}{more}}}}}"#);
        configured(layer).replacen(r#""config":{"#, &servers, 1)
    };
    for (more, ours) in [
        ("", true),
        (r#","enabled":true,"environment_id":"local""#, true),
        (r#","enabled":false"#, false),
        (r#","environment_id":"remote""#, false),
        (r#","env":{"A":"1"}"#, false),
    ] {
        let mut c = Codex::new(7, Some(&o));
        hear(&mut c, GREETED);
        let line = whole(more);
        if ours {
            hear(&mut c, &line);
        } else {
            unfit(&mut c, &line);
        }
    }
    let mut c = Codex::new(7, Some(&o));
    for status in ["ready", "failed"] {
        let notice = notice(
            "mcpServer/startupStatus/updated",
            &format!(r#""name":"kestrel","status":"{status}""#),
        );
        let heard = hear(&mut c, &notice);
        assert_eq!(
            matches!(heard.as_slice(), [Heard::Act(Act::Trouble(_))]),
            status == "failed"
        );
    }
    for (server, name, adds, manner, ok) in NOTE_CASES {
        o.grant = granted(adds, manner);
        o.manner = manner;
        let mut c = Codex::new(7, Some(&o));
        let rules = if manner == Manner::Reads {
            RULED.replace("on-request", "never")
        } else {
            RULED.into()
        };
        for line in [
            GREETED,
            &configured(layer),
            SIGNED_IN,
            &opened(&rules, BOXED, ""),
        ] {
            hear(&mut c, line);
        }
        c.say("해", 0);
        hear(&mut c, &begun("id-1"));
        let fields = format!(
            r#""id":"c","type":"mcpToolCall","server":"{server}","tool":"{name}","arguments":{{"path":"a.md"}}"#
        );
        if ok {
            assert!(hear(&mut c, &item("started", &fields)).is_empty());
            assert!(
                hear(
                    &mut c,
                    &item(
                        "completed",
                        &format!(r#"{fields},"result":{{"content":[{{"text":"끝"}}]}}"#)
                    )
                )
                .is_empty()
            );
        } else {
            unfit(&mut c, &item("started", &fields));
        }
    }
}
