use super::agents::*;
use super::*;
use crate::daemon::guard::{barred, guard};
use kestrel_proto::{Act, Ask, Checkup, Condition, Deed, Judge, Model, Provider, Setup};

const AGY: &str = include_str!("agy.sh");
const LONGEST: Duration = Duration::from_secs(20);

pub(super) fn install(desk: &Desk, name: &str, script: &str) {
    let program = desk.place.0.join(".local/bin").join(name);
    fs::write(&program, script).unwrap();
    fs::set_permissions(program, fs::Permissions::from_mode(0o700)).unwrap();
}

fn both() -> Desk {
    let desk = Desk::new();
    install(&desk, "agy", AGY);
    desk
}

pub(super) fn put(path: impl AsRef<Path>, text: &str) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub(super) fn checked(wire: &mut Wire) -> [Checkup; 3] {
    assert_eq!(wire.ask(Call::Check), Ok(Reply::Done));
    let start = Instant::now();
    loop {
        let Ok(Reply::Overview(overview)) = wire.ask(Call::Watch) else {
            panic!();
        };
        if let Ok(all) = <[Checkup; 3]>::try_from(overview.checkups) {
            return all;
        }
        assert!(start.elapsed() < LONGEST);
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn agy_works_with_the_chosen_model_and_goes_on_where_it_stopped() {
    let desk = both();
    put(Path::new(&desk.folder).join("CLAUDE.md"), "지침");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Agy, Some("b-2"), "말해");
    let agent = rests(&mut wire, id, Condition::Resting);
    assert_eq!((agent.setup.provider, agent.tokens), (Provider::Agy, 7));
    assert_eq!(agent.setup.model.as_deref(), Some("b-2"));
    assert_eq!(agent.model.as_deref(), Some("나"));
    let acts = follow(&mut wire, id);
    assert_eq!(acts[..2], [told("말해"), Act::Said("알겠습니다".into())]);
    let own = desk.place.0.join(".kestrel/agents");
    let args = format!(
        "acp\n--stdio\n--add-dir\n{}\n--\n",
        own.join("guard").display()
    );
    assert_eq!(desk.read("args"), args);
    let hooks = fs::read_to_string(own.join("guard/.agents/hooks.json")).unwrap();
    assert!(hooks.contains("read_file") && hooks.contains("force_ask"));
    assert!(!desk.read("env").contains("CLAUDE"));
    let heard = desk.read("heard");
    let new = format!(r#""session/new","params":{{"cwd":"{}""#, desk.folder);
    assert!(heard.contains(&new) && heard.contains(r#""modelId":"b-2""#));
    assert!(!own.join(id.to_string()).join("instructions.md").exists());
    thread::sleep(Duration::from_millis(1_800));
    assert_eq!(say(&mut wire, id, "또 말해"), Ok(Reply::Done));
    until(&mut wire, id, |agent| agent.tokens == 14);
    let heard = desk.read("heard");
    assert!(heard.contains(r#""session/resume","params":{"sessionId":"s-2""#));
    assert_eq!(heard.matches("session/set_model").count(), 2);
    drop(wire);
    daemon.stop();
}

#[test]
fn agy_runs_only_what_was_allowed() {
    let desk = both();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Agy, None, "물어");
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    assert_eq!(agent.asks[0].what, "API_TOKEN=abc123 make");
    assert_eq!(settle(&mut wire, &agent, true), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Resting);
    assert!(!format!("{:?}", follow(&mut wire, id)).contains("abc123"));
    assert_eq!(say(&mut wire, id, "물어"), Ok(Reply::Done));
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    assert_eq!(settle(&mut wire, &agent, false), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Stopped);
    assert_eq!(say(&mut wire, id, "물어"), Ok(Reply::Done));
    until(&mut wire, id, |agent| !agent.asks.is_empty());
    assert_eq!(wire.ask(Call::Halt { id }), Ok(Reply::Done));
    assert!(rests(&mut wire, id, Condition::Stopped).asks.is_empty());
    assert_eq!(say(&mut wire, id, "몰래"), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Failed);
    let acts = follow(&mut wire, id);
    let trouble = |act: &Act| matches!(act, Act::Trouble(why) if why.contains("허용 없이 실행해"));
    assert!(acts.last().is_some_and(trouble), "{acts:?}");
    desk.ends();
    drop(wire);
    daemon.stop();
}

#[test]
fn a_secret_file_is_asked_by_name_before_it_is_read() {
    let desk = both();
    let folder = Path::new(&desk.folder);
    put(folder.join("a.txt"), "글");
    put(folder.join("설정/.env"), "글");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let aim = |name: &str| {
        let target = folder.join(name);
        put(folder.join("target"), target.to_str().unwrap());
        target.to_str().unwrap().to_owned()
    };
    for provider in [Provider::Claude, Provider::Agy] {
        aim("a.txt");
        let id = desk.send(&mut wire, provider, None, "읽어");
        until(&mut wire, id, |agent| agent.tokens == 7);
        let acts = follow(&mut wire, id);
        assert!(!acts.iter().any(|act| matches!(act, Act::Asked(_))));
        for allowed in [true, false] {
            let target = aim("설정/.env");
            assert_eq!(say(&mut wire, id, "읽어"), Ok(Reply::Done));
            let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
            let ask = &agent.asks[0];
            assert_eq!((ask.deed, &ask.what), (Deed::Read, &target));
            assert_eq!(ask.detail, "비밀 파일일 수 있음: 설정/.env");
            assert_eq!(settle(&mut wire, &agent, allowed), Ok(Reply::Done));
            until(&mut wire, id, |agent| {
                matches!(agent.condition, Condition::Resting | Condition::Stopped)
            });
        }
    }
    let id = desk.send(&mut wire, Provider::Claude, None, "찾아");
    rests(&mut wire, id, Condition::Resting);
    let heard = desk.read("heard");
    assert!(heard.contains(r#""updatedInput":{"pattern":"x","glob":"!**/{"#));
    drop(wire);
    daemon.stop();
}

#[test]
fn agy_starts_only_with_its_guard_beside_it() {
    let desk = both();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let own = desk.place.0.join(".kestrel/agents/guard");
    fs::write(&own, "").unwrap();
    let space = desk.space(&mut wire);
    let reply = wire.ask(order(space, Provider::Agy, None, "말해"));
    assert_eq!(refused(reply), Refusal::Unsaved);
    fs::remove_file(&own).unwrap();
    put(own.join(".agents/hooks.json"), "{}");
    fs::set_permissions(&own, fs::Permissions::from_mode(0o700)).unwrap();
    let inner = own.join(".agents");
    fs::set_permissions(&inner, fs::Permissions::from_mode(0o700)).unwrap();
    let id = desk.send(&mut wire, Provider::Agy, None, "말해");
    rests(&mut wire, id, Condition::Resting);
    let hooks = fs::read_to_string(inner.join("hooks.json")).unwrap();
    assert!(hooks.contains("force_ask"));
    drop(wire);
    daemon.stop();
}

#[test]
fn nobody_writes_where_this_app_keeps_its_own() {
    let desk = both();
    let home = &desk.place.0;
    let own = home.join(".kestrel");
    let folder = own.join("worktrees/a/b");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(own.join("agents")).unwrap();
    symlink(own.join("agents"), folder.join("link")).unwrap();
    let tried = |deed, what: &Path| {
        let ask = Ask {
            id: 1,
            at: 1,
            deed,
            what: what.to_str().unwrap().to_owned(),
            detail: String::new(),
            cut: false,
        };
        let folder = folder.to_str().unwrap();
        barred(&Setup::usual(Provider::Claude), &ask, folder, home).is_some()
    };
    for what in [
        own.join("state/projects.json"),
        own.join("agents/guard/.agents/hooks.json"),
        own.join("새 폴더/a"),
        home.join(".KESTREL/agents/a"),
        own.join("worktrees/../agents/a"),
        folder.join("link/a"),
        PathBuf::from("../../../agents/a"),
        own.clone(),
    ] {
        assert!(tried(Deed::Write, &what), "{what:?}");
        assert!(!tried(Deed::Read, &what), "{what:?}");
    }
    for what in [folder.join("a.txt"), PathBuf::from("a.txt"), home.join("a")] {
        assert!(!tried(Deed::Write, &what), "{what:?}");
    }
}

#[test]
fn a_request_through_a_link_shows_where_it_leads() {
    let desk = both();
    let away = desk.place.folder("밖");
    symlink(&away, Path::new(&desk.folder).join("link")).unwrap();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Agy, None, "링크");
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    let real = fs::canonicalize(&away).unwrap().join("b");
    let detail = format!("실제 위치 {}\n+하나", real.display());
    assert_eq!(agent.asks[0].detail, detail);
    drop(wire);
    daemon.stop();
}

#[test]
fn agy_never_writes_what_it_would_run_unasked() {
    let desk = both();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Agy, None, "심기");
    let agent = rests(&mut wire, id, Condition::Stopped);
    assert!(agent.asks.is_empty());
    assert!(desk.read("heard").contains(r#""optionId":"deny""#));
    let acts = follow(&mut wire, id);
    let ruled = |act: &Act| {
        matches!(
            act,
            Act::Settled {
                allowed: false,
                judge: Judge::Rule,
                ..
            }
        )
    };
    assert!(acts.iter().any(ruled), "{acts:?}");
    let told = |act: &Act| matches!(act, Act::Trouble(why) if why.contains("거부했습니다"));
    assert!(acts.iter().any(told), "{acts:?}");
    fs::write(Path::new(&desk.folder).join("plant"), "").unwrap();
    assert_eq!(say(&mut wire, id, "물어"), Ok(Reply::Done));
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    assert_eq!(settle(&mut wire, &agent, true), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Failed);
    let acts = follow(&mut wire, id);
    let told = |act: &Act| matches!(act, Act::Trouble(why) if why.contains("생겨 멈췄습니다"));
    assert!(acts.iter().any(told), "{acts:?}");
    desk.ends();
    assert_eq!(refused(say(&mut wire, id, "말해")), Refusal::Armed);
    drop(wire);
    daemon.stop();
}

#[test]
fn every_way_to_such_a_file_is_seen() {
    let desk = both();
    let folder = PathBuf::from(&desk.folder);
    fs::create_dir_all(folder.join("안/_agent/skills")).unwrap();
    symlink(folder.join("안/_agent"), folder.join("길")).unwrap();
    symlink("고리", folder.join("고리")).unwrap();
    let away = desk.place.folder("밖/더");
    symlink(&away, folder.join("안/_agent/x")).unwrap();
    fs::create_dir(folder.join(".agent")).unwrap();
    symlink(&away, folder.join(".agent/skills")).unwrap();
    let tried = |provider, deed, what: &str| {
        let ask = Ask {
            id: 1,
            at: 1,
            deed,
            what: what.to_owned(),
            detail: String::new(),
            cut: false,
        };
        let setup = Setup::usual(provider);
        barred(&setup, &ask, &desk.folder, &desk.place.0).is_some()
    };
    for what in [
        ".agents/hooks.json",
        ".AGENTS/Hooks.json",
        ".agent\u{17f}/hooks.json",
        ".a\u{200c}gents/hooks.json",
        ".agents/plugins/a/b.md",
        "하위/_agents/agents/a.md",
        ".agents/skills/../hooks.json",
        "a/../.agents/hooks.json",
        "안/../.agents/hooks.json",
        ".gemini/config.json",
        "/홈/.gemini/antigravity-cli/settings.json",
        "길/hooks.json",
        "길/skills/../hooks.json",
        "길/x/../hooks.json",
        ".agent/skills/../hooks.json",
        "고리/a",
        "없음/../a.txt",
    ] {
        assert!(tried(Provider::Agy, Deed::Write, what), "{what}");
        assert!(!tried(Provider::Agy, Deed::Read, what), "{what}");
        assert!(!tried(Provider::Claude, Deed::Write, what), "{what}");
    }
    for what in [
        "a.txt",
        "안/../a.txt",
        "새것/b/c.txt",
        ".agents/rules/a.md",
        ".agents/skills/a/run.sh",
        ".agents/README.md",
        "길/skills/a.md",
        "agents/hooks.json",
        "gemini/config.json",
        ".agents가 아님/hooks.json",
    ] {
        assert!(!tried(Provider::Agy, Deed::Write, what), "{what}");
    }
}

#[test]
fn agy_never_starts_where_it_would_not_ask() {
    let desk = both();
    let home = &desk.place.0;
    let folder = PathBuf::from(&desk.folder);
    let sub = folder.join("안/더");
    fs::create_dir_all(&sub).unwrap();
    let tried = || guard(Provider::Agy, home, &sub);
    put(folder.join(".agents/rules/a.md"), "");
    put(folder.join(".agents/skills.json"), "");
    put(folder.join(".agents/.DS_Store"), "");
    put(folder.join("안/.agent"), "파일");
    assert_eq!(tried(), Ok(()));
    for name in [
        ".agents/hooks.json",
        ".agents/mcp_config.json",
        ".agent/Plugins/a",
        "_agents/agents/a.md",
        "안/_agent/새것",
        "안/더/.agents/hooks.json",
        ".gemini/config.json",
    ] {
        put(folder.join(name), "{}");
        assert_eq!(tried(), Err(Refusal::Armed), "{name}");
        assert_eq!(guard(Provider::Claude, home, &sub), Ok(()));
        fs::remove_file(folder.join(name)).unwrap();
        let mut left = folder.join(name).parent().unwrap().to_owned();
        while left != folder && left != sub && fs::remove_dir(&left).is_ok() {
            left.pop();
        }
        assert_eq!(tried(), Ok(()), "{name}");
    }
    let shut = |mode| fs::Permissions::from_mode(mode);
    fs::set_permissions(folder.join(".agents"), shut(0o000)).unwrap();
    assert_eq!(tried(), Err(Refusal::Armed));
    fs::set_permissions(folder.join(".agents"), shut(0o700)).unwrap();
    assert_eq!(tried(), Ok(()));
    put(home.join(".agents/hooks.json"), "{}");
    assert_eq!(tried(), Err(Refusal::Armed));
    put(folder.join("안/.git"), "gitdir: 다른 곳");
    assert_eq!(tried(), Ok(()));
    put(folder.join("안/.agents/hooks.json"), "{}");
    assert_eq!(tried(), Err(Refusal::Armed));
    assert_eq!(
        guard(Provider::Agy, home, &folder.join("없음")),
        Err(Refusal::Armed)
    );
    fs::remove_dir_all(folder.join("안/.agents")).unwrap();
    let settings = home.join(".gemini/antigravity-cli/settings.json");
    for (text, asks) in [
        (r#"{"toolPermission":"request-review"}"#, true),
        (r#"{"toolPermission":"strict","colorScheme":"x"}"#, true),
        ("{}", true),
        (r#"{"toolPermission":"always-proceed"}"#, false),
        (r#"{"toolPermission":"proceed-in-sandbox"}"#, false),
        (r#"{"toolPermission":1}"#, false),
        (r#"{"toolPermission":"strict""#, false),
        ("", false),
    ] {
        put(&settings, text);
        let expected = if asks {
            Ok(())
        } else {
            Err(Refusal::Unguarded)
        };
        assert_eq!(tried(), expected, "{text}");
        assert_eq!(guard(Provider::Claude, home, &sub), Ok(()));
    }
    fs::remove_file(home.join(".agents/hooks.json")).unwrap();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let space = desk.space(&mut wire);
    let reply = wire.ask(order(space, Provider::Agy, None, "말해"));
    assert_eq!(refused(reply), Refusal::Unguarded);
    let [_, agy, _] = checked(&mut wire);
    assert!(agy.trouble.unwrap().contains("toolPermission"));
    fs::remove_file(settings).unwrap();
    put(folder.join(".agents/hooks.json"), "{}");
    let reply = wire.ask(order(space, Provider::Agy, None, "말해"));
    assert_eq!(refused(reply), Refusal::Armed);
    assert!(!desk.read("heard").contains("말해"));
    drop(wire);
    daemon.stop();
}

#[test]
fn each_tool_tells_its_version_and_models() {
    let desk = both();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let [claude, agy, codex] = checked(&mut wire);
    assert_eq!(claude.provider, Provider::Claude);
    assert_eq!(codex.trouble.as_deref(), Some("설치되어 있지 않습니다"));
    assert_eq!(claude.version.as_deref(), Some("2.1.0"));
    let path = desk.place.0.join(".local/bin/agy").display().to_string();
    let model = |id: &str, name: &str| Model {
        id: id.into(),
        name: name.into(),
    };
    let expected = Checkup {
        provider: Provider::Agy,
        path: Some(path),
        version: Some("1.6.4".into()),
        models: vec![model("a-1", "가"), model("b-2", "나")],
        trouble: None,
        signed_out: false,
    };
    assert_eq!(agy, expected);
    drop(wire);
    daemon.stop();
    install(
        &desk,
        "claude",
        "#!/bin/sh\necho '로그인하세요' >&2\nexit 1\n",
    );
    install(&desk, "agy", &AGY.replace("1.6.4", "1.5.0"));
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let [claude, agy, _] = checked(&mut wire);
    assert_eq!(claude.trouble.as_deref(), Some("로그인하세요"));
    assert!(agy.trouble.unwrap().contains("확인하지 않은 agy 판"));
    drop(wire);
    daemon.stop();
    let half = "MIIEvQIBADANBg\\n-----END PRIVATE KEY-----\\n로그인하세요\\n";
    let script = format!("#!/bin/sh\nprintf '{half}' >&2\nexit 1\n");
    install(&desk, "claude", &script);
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let [claude, ..] = checked(&mut wire);
    assert_eq!(claude.trouble.as_deref(), Some("•••"));
    drop(wire);
    daemon.stop();
    install(&desk, "claude", "#!/bin/sh\nexec sleep 30\n");
    fs::remove_file(desk.place.0.join(".local/bin/agy")).unwrap();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let [claude, agy, _] = checked(&mut wire);
    assert_eq!(claude.trouble.as_deref(), Some("대답하지 않습니다"));
    assert_eq!(agy.trouble.as_deref(), Some("설치되어 있지 않습니다"));
    assert_eq!(agy.path, None);
    drop(wire);
    daemon.stop();
}
