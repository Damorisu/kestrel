use super::agents::*;
use super::crew::{erase, shelve};
use super::providers::{checked, install, put};
use super::*;
use crate::daemon::{fence::fence, guard::barred};
use kestrel_proto::{
    Act, Checkup, Condition, Deed, Manner, Material, Notes, Organizing, Provider, Setup,
};

const CODEX: &str = include_str!("codex.sh");
const OPEN: &str = "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"$HOME/opened\"\n";
const OUTSIDE: &str = "샌드박스 밖에서 실행함 (네트워크, 저장된 로그인, 비밀 파일을 쓸 수 있음)";

fn desk() -> Desk {
    let desk = Desk::new();
    install(&desk, "codex", CODEX);
    install(&desk, "open", OPEN);
    desk
}

pub(super) fn signed() -> Desk {
    let desk = desk();
    put(desk.place.0.join(".kestrel/codex/auth.json"), "{}");
    for own in [".kestrel", ".kestrel/codex"] {
        let own = desk.place.0.join(own);
        fs::set_permissions(own, fs::Permissions::from_mode(0o700)).unwrap();
    }
    desk
}

fn variable(env: &str, name: &str) -> String {
    let mut lines = env.lines().filter_map(|line| line.strip_prefix(name));
    lines.next().unwrap().to_owned()
}

fn change(path: &Path, kind: &str, diff: &str) -> String {
    let path = path.display();
    format!(r#"{{"path":"{path}","kind":{{"type":"{kind}"}},"diff":"{diff}"}}"#)
}

#[test]
fn codex_works_inside_its_fence_and_goes_on_where_it_stopped() {
    let desk = signed();
    let (home, folder) = (&desk.place.0, Path::new(&desk.folder));
    put(home.join(".codex/AGENTS.md"), "늘 한국어로");
    put(folder.join("AGENTS.md"), "시험을 돌린다");
    put(folder.join("설정/server.pem"), "글");
    put(home.join(".cargo/bin/x"), "글");
    let before = files(&home.join(".codex"));
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Codex, Some("m-1"), "말해");
    let agent = rests(&mut wire, id, Condition::Resting);
    assert_eq!((agent.setup.provider, agent.tokens), (Provider::Codex, 7));
    assert_eq!(agent.model.as_deref(), Some("m-1"));
    let acts = follow(&mut wire, id);
    assert_eq!(acts[..2], [told("말해"), Act::Said("알겠습니다".into())]);
    let args = desk.read("args");
    assert!(args.starts_with("app-server\n--listen\nstdio://\n--strict-config\n"));
    let env = desk.read("env");
    let real = fs::canonicalize(home).unwrap();
    let own = home.join(".kestrel/codex");
    assert_eq!(variable(&env, "CODEX_HOME="), own.display().to_string());
    assert_eq!(variable(&env, "GIT_DIR="), "/var/empty");
    let scratch = variable(&env, "TMPDIR=");
    assert!(scratch.contains(&format!("/kestrel-{id}-")));
    assert!(desk.read("scratch").starts_with("drwx------"));
    let heard = desk.read("heard");
    for part in [
        r#""approvalPolicy":"on-request""#.to_owned(),
        r#""model":"m-1""#.to_owned(),
        format!(r#""{scratch}":"write""#),
        format!(r#""{}/.cargo":"read""#, real.display()),
        r#""/**/.env":"deny""#.to_owned(),
        format!(r#""{}/.kestrel/[!w]*/**":"deny""#, real.display()),
        "server.pem\":\"deny\"".to_owned(),
        "늘 한국어로".to_owned(),
        "시험을 돌린다".to_owned(),
    ] {
        assert!(heard.contains(&part), "{part}");
    }
    assert!(!heard.contains("*.pem"));
    desk.ends();
    eventually(|| !Path::new(&scratch).exists());
    assert_eq!(say(&mut wire, id, "또 말해"), Ok(Reply::Done));
    until(&mut wire, id, |agent| agent.tokens == 14);
    let heard = desk.read("heard");
    let again = heard.lines().find(|line| line.contains("thread/resume"));
    assert!(again.unwrap().contains(r#""threadId":"id-2""#));
    assert_ne!(variable(&desk.read("env"), "TMPDIR="), scratch);
    assert_eq!(files(&home.join(".codex")), before);
    drop(wire);
    daemon.stop();
}

#[test]
fn what_the_user_tells_codex_stays_out_of_organizing() {
    let desk = signed();
    put(desk.place.0.join(".codex/AGENTS.md"), "늘 한국어로");
    let vault = desk.place.folder("볼트");
    put(Path::new(&vault).join("자료.md"), "첫째 글\n");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let setup = Setup {
        notes: Some(Notes {
            vault,
            folder: String::new(),
            adds: false,
        }),
        manner: Manner::Reads,
        organizing: Some(Organizing {
            from: Material::Notes(vec!["자료.md".into()]),
            forms: Vec::new(),
        }),
        ..Setup::usual(Provider::Codex)
    };
    let space = desk.space(&mut wire);
    let Ok(Reply::Added(id)) = wire.ask(begin(space, setup, "말해")) else {
        panic!()
    };
    rests(&mut wire, id, Condition::Resting);
    let heard = desk.read("heard");
    assert!(heard.contains("첫째 글") && heard.contains("developerInstructions"));
    assert!(!heard.contains("늘 한국어로"), "{heard}");
    drop(wire);
    daemon.stop();
}

#[test]
fn deleting_an_agent_deletes_what_codex_kept_of_it() {
    let desk = signed();
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    checked(&mut wire);
    let id = desk.send(&mut wire, Provider::Codex, None, "말해");
    rests(&mut wire, id, Condition::Resting);
    shelve(&mut wire, id);
    assert_eq!(erase(&mut wire, id), Ok(Reply::Done));
    let heard = desk.place.0.join(".kestrel/agents/heard");
    let asked = r#""method":"thread/delete","params":{"threadId":"id-2"}"#;
    eventually(|| fs::read_to_string(&heard).unwrap().contains(asked));
    drop(wire);
    daemon.stop();
}

#[test]
fn codex_does_only_what_was_allowed() {
    let desk = signed();
    let folder = Path::new(&desk.folder);
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Codex, None, "물어");
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    assert_eq!(agent.asks[0].what, "API_TOKEN=abc123 make");
    assert_eq!(settle(&mut wire, &agent, true), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Resting);
    assert!(desk.read("heard").contains(r#""decision":"accept""#));
    assert!(!format!("{:?}", follow(&mut wire, id)).contains("abc123"));
    let away = desk.place.folder("밖");
    symlink(&away, folder.join("link")).unwrap();
    let (first, second) = (folder.join("a.txt"), folder.join("link/b.txt"));
    let changes = [
        change(&first, "add", "하나\\n"),
        change(&second, "add", "둘\\n"),
    ];
    put(folder.join("changes"), &format!("[{}]", changes.join(",")));
    assert_eq!(say(&mut wire, id, "고쳐"), Ok(Reply::Done));
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    let ask = &agent.asks[0];
    let both = format!("{}\n{}", first.display(), second.display());
    assert_eq!((ask.deed, &ask.what), (Deed::Write, &both));
    let real = fs::canonicalize(&away).unwrap().join("b.txt");
    let real = format!("실제 위치 {}\n", real.display());
    assert!(ask.detail.starts_with(&real), "{}", ask.detail);
    assert_eq!(settle(&mut wire, &agent, false), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Resting);
    assert!(desk.read("heard").contains(r#""decision":"decline""#));
    assert_eq!(say(&mut wire, id, "몰래"), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Failed);
    let acts = follow(&mut wire, id);
    let trouble = |act: &Act| matches!(act, Act::Trouble(why) if why.contains("허용 없이"));
    assert!(acts.last().is_some_and(trouble), "{acts:?}");
    desk.ends();
    drop(wire);
    daemon.stop();
}

#[test]
fn what_codex_had_asked_ends_when_it_is_expelled() {
    let desk = signed();
    let folder = Path::new(&desk.folder);
    let changes = change(&folder.join("a.txt"), "add", "하나\\n");
    put(folder.join("changes"), &format!("[{changes}]"));
    put(folder.join("stubborn"), "");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Codex, None, "들켜");
    let asking = until(&mut wire, id, |agent| !agent.asks.is_empty());
    put(folder.join("go"), "");
    assert!(rests(&mut wire, id, Condition::Failed).asks.is_empty());
    let late = settle(&mut wire, &asking, true);
    assert_eq!(late, Err(Trouble::Refused(Refusal::Missing)));
    assert!(!gone(&desk.read("pid")) && !folder.join("came").exists());
    fs::remove_file(folder.join("stubborn")).unwrap();
    desk.ends();
    assert!(!folder.join("came").exists());
    drop(wire);
    daemon.stop();
}

#[test]
fn one_forbidden_file_refuses_the_whole_change() {
    let desk = signed();
    let (home, folder) = (&desk.place.0, Path::new(&desk.folder));
    let ours = home.join(".kestrel/state/projects.json");
    let changes = [
        change(&folder.join("a.txt"), "add", "하나\\n"),
        change(&ours, "update", "@@ -1 +1 @@\\n-1\\n+2\\n"),
    ];
    put(folder.join("changes"), &format!("[{}]", changes.join(",")));
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Codex, None, "고쳐");
    let agent = rests(&mut wire, id, Condition::Resting);
    assert!(agent.asks.is_empty());
    let heard = desk.read("heard");
    assert!(heard.contains(r#""decision":"decline""#) && !heard.contains(r#""accept""#));
    let two = format!("{}\n{}", folder.join("a.txt").display(), ours.display());
    let asked = kestrel_proto::Ask {
        id: 1,
        at: 1,
        deed: Deed::Write,
        what: two,
        detail: String::new(),
        cut: false,
    };
    let refused = |provider| {
        let setup = Setup::usual(provider);
        barred(&setup, &asked, &desk.folder, home).is_some()
    };
    assert!(refused(Provider::Codex) && !refused(Provider::Claude));
    drop(wire);
    daemon.stop();
}

#[test]
fn an_allowed_command_runs_in_the_users_shell_and_leaves_nothing_behind() {
    let desk = signed();
    let folder = Path::new(&desk.folder);
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let errand = "pwd > here; env > outside; sleep 30 & echo $! > held; \
        (trap '' TERM; exec sleep 30) > /dev/null 2>&1 & echo $! > left; echo TOKEN=abc123; exit 3";
    put(folder.join("errand"), errand);
    let id = desk.send(&mut wire, Provider::Codex, None, "셸에서");
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    let ask = &agent.asks[0];
    assert_eq!((ask.deed, &*ask.what), (Deed::Run, errand));
    assert_eq!(ask.detail, format!("{OUTSIDE}\n필요해서"));
    assert!(!folder.join("here").exists());
    assert_eq!(settle(&mut wire, &agent, true), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Resting);
    let here = fs::canonicalize(desk.read("here").trim_end()).unwrap();
    assert_eq!(here, fs::canonicalize(folder).unwrap());
    let env = desk.read("outside");
    assert!(!env.contains("CODEX_HOME") && !env.contains("GIT_DIR"));
    let heard = desk.read("heard");
    let told = r#""text":"Exit code 3\nTOKEN=•••"}],"success":false"#;
    assert!(heard.contains(told), "{heard}");
    assert!(["held", "left"].iter().all(|name| gone(&desk.read(name))));
    let acts = follow(&mut wire, id);
    let returned = |act: &Act| {
        let Act::Returned { text, failed, .. } = act else {
            return false;
        };
        *failed && text == "TOKEN=•••"
    };
    assert!(acts.iter().any(returned), "{acts:?}");
    put(folder.join("errand"), "echo 나쁨 > bad");
    assert_eq!(say(&mut wire, id, "셸에서"), Ok(Reply::Done));
    let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
    assert_eq!(settle(&mut wire, &agent, false), Ok(Reply::Done));
    rests(&mut wire, id, Condition::Resting);
    assert!(!folder.join("bad").exists());
    assert!(
        desk.read("heard")
            .contains("The user refused this request.")
    );
    drop(wire);
    daemon.stop();
}

fn ends_before_the_agent(desk: &Desk, wire: &mut Wire, id: Id, left: &str) {
    assert_eq!(say(wire, id, "물어"), Ok(Reply::Done));
    let agent = until(wire, id, |agent| !agent.asks.is_empty());
    eventually(|| gone(left));
    assert!(!gone(&desk.read("pid")));
    let _ = settle(wire, &agent, false);
    rests(wire, id, Condition::Resting);
}

#[test]
fn a_command_outside_ends_with_the_work_it_was_for() {
    let desk = signed();
    let folder = Path::new(&desk.folder);
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let id = desk.send(&mut wire, Provider::Codex, None, "말해");
    rests(&mut wire, id, Condition::Resting);
    let tidy =
        "trap 'sleep 0.2; echo 정리 >> tidied; exit 1' TERM; echo $$ > left; sleep 30 & wait";
    let stubborn = "trap '' TERM; echo $$ > left; sleep 30";
    let mut start = |errand: &str| {
        put(folder.join("errand"), errand);
        let _ = fs::remove_file(folder.join("left"));
        assert_eq!(say(&mut wire, id, "셸에서"), Ok(Reply::Done));
        let agent = until(&mut wire, id, |agent| !agent.asks.is_empty());
        assert_eq!(settle(&mut wire, &agent, true), Ok(Reply::Done));
        eventually(|| desk.read("left").ends_with('\n'));
        desk.read("left")
    };
    let mut other = desk.place.join(Mode::Window);
    let tidied = || desk.read("tidied").lines().count();
    for errand in [tidy, stubborn] {
        let left = start(errand);
        assert!(!gone(&left));
        assert_eq!(other.ask(Call::Halt { id }), Ok(Reply::Done));
        rests(&mut other, id, Condition::Stopped);
        ends_before_the_agent(&desk, &mut other, id, &left);
    }
    assert_eq!(tidied(), 1);
    put(folder.join("fail"), "");
    let left = start(tidy);
    rests(&mut other, id, Condition::Failed);
    ends_before_the_agent(&desk, &mut other, id, &left);
    assert_eq!(tidied(), 2);
    let left = start(tidy);
    let pid = desk.read("pid");
    let mut kill = Command::new("/bin/kill");
    assert!(kill.args(["-9", pid.trim()]).status().unwrap().success());
    rests(&mut other, id, Condition::Failed);
    assert!(gone(&left));
    assert_eq!(tidied(), 3);
    drop((wire, other));
    daemon.stop();
}

#[test]
fn reading_only_refuses_the_users_shell_as_well() {
    let desk = signed();
    let folder = Path::new(&desk.folder);
    put(folder.join("errand"), "echo 나쁨 > bad");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let setup = Setup {
        manner: Manner::Reads,
        ..Setup::usual(Provider::Codex)
    };
    let call = begin(desk.space(&mut wire), setup, "셸에서");
    let Ok(Reply::Added(id)) = wire.ask(call) else {
        panic!();
    };
    let agent = rests(&mut wire, id, Condition::Resting);
    assert!(agent.asks.is_empty() && !folder.join("bad").exists());
    let heard = desk.read("heard");
    assert!(heard.contains(r#""approvalPolicy":"never""#));
    assert!(heard.contains("Refused without asking the user"));
    drop(wire);
    daemon.stop();
}

fn codex(wire: &mut Wire) -> Checkup {
    let Ok(Reply::Overview(overview)) = wire.ask(Call::Watch) else {
        panic!();
    };
    let mut all = overview.checkups.into_iter();
    let codex = all.find(|checkup| checkup.provider == Provider::Codex);
    codex.unwrap()
}

fn turns(wire: &mut Wire, done: fn(&Checkup) -> bool) -> Checkup {
    let start = Instant::now();
    loop {
        let state = codex(wire);
        if done(&state) {
            return state;
        }
        assert!(start.elapsed() < LONGEST, "{state:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_sign_in_that_lapsed_can_be_made_again() {
    let desk = signed();
    let home = &desk.place.0;
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    checked(&mut wire);
    assert!(!codex(&mut wire).signed_out);
    let again = |wire: &mut Wire| {
        assert_eq!(wire.ask(Call::Check), Ok(Reply::Done));
        thread::sleep(Duration::from_millis(300));
        codex(wire).signed_out
    };
    put(home.join("unreached"), "");
    assert!(again(&mut wire));
    let why = codex(&mut wire).trouble.unwrap();
    assert!(why.contains("네트워크를 확인하거나"), "{why}");
    fs::remove_file(home.join("unreached")).unwrap();
    assert!(!again(&mut wire));
    let id = desk.send(&mut wire, Provider::Codex, None, "풀려");
    rests(&mut wire, id, Condition::Failed);
    let lapsed = turns(&mut wire, |checkup| checkup.signed_out);
    assert_eq!((lapsed.trouble, lapsed.models.len()), (None, 1));
    assert!(again(&mut wire));
    let sign_in = Call::SignIn {
        provider: Provider::Codex,
    };
    put(home.join("entered"), "false");
    assert_eq!(wire.ask(sign_in.clone()), Ok(Reply::Done));
    turns(&mut wire, |checkup| {
        let trouble = checkup.trouble.as_deref();
        trouble.is_some_and(|why| why.contains("로그인하지 못했습니다"))
    });
    assert!(again(&mut wire));
    put(home.join("entered"), "true");
    assert_eq!(wire.ask(sign_in), Ok(Reply::Done));
    turns(&mut wire, |checkup| !checkup.signed_out);
    assert!(!again(&mut wire));
    drop(wire);
    daemon.stop();
}

#[test]
fn signing_in_happens_in_the_browser_and_in_a_folder_of_our_own() {
    let desk = desk();
    let home = &desk.place.0;
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    checked(&mut wire);
    let first = codex(&mut wire);
    assert!(first.signed_out && first.trouble.is_none() && first.models.is_empty());
    assert_eq!(first.version.as_deref(), Some("0.177.4"));
    let id = desk.send(&mut wire, Provider::Codex, None, "말해");
    rests(&mut wire, id, Condition::Failed);
    let acts = follow(&mut wire, id);
    let trouble = |act: &Act| matches!(act, Act::Trouble(why) if why.contains("로그인해야"));
    assert!(acts.iter().any(trouble), "{acts:?}");
    let sign_in = |provider| Call::SignIn { provider };
    let mut client = desk.place.join(Mode::Command);
    let reply = client.ask(sign_in(Provider::Codex));
    assert_eq!(refused(reply), Refusal::Denied);
    let reply = wire.ask(sign_in(Provider::Claude));
    assert_eq!(refused(reply), Refusal::Invalid);
    let waits = |checkup: &Checkup| {
        let trouble = checkup.trouble.as_deref();
        checkup.signed_out && trouble.is_some_and(|why| why.contains("브라우저에서"))
    };
    let opened = || fs::read_to_string(home.join("opened")).unwrap_or_default();
    let address = "-u\nhttps://auth.openai.com/oauth/authorize?state=1\n";
    assert_eq!(wire.ask(sign_in(Provider::Codex)), Ok(Reply::Done));
    assert!(waits(&codex(&mut wire)));
    eventually(|| opened() == address);
    put(home.join("entered"), "false");
    let failed = turns(&mut wire, |checkup| {
        let trouble = checkup.trouble.as_deref();
        trouble.is_some_and(|why| why.contains("로그인하지 못했습니다"))
    });
    assert!(failed.signed_out);
    fs::remove_file(home.join("entered")).unwrap();
    assert_eq!(wire.ask(sign_in(Provider::Codex)), Ok(Reply::Done));
    eventually(|| opened() == address.repeat(2));
    thread::sleep(Duration::from_secs(1));
    let again = Instant::now();
    assert_eq!(wire.ask(sign_in(Provider::Codex)), Ok(Reply::Done));
    turns(&mut wire, |checkup| {
        let trouble = checkup.trouble.as_deref();
        trouble.is_some_and(|why| !why.contains("브라우저에서"))
    });
    assert!(again.elapsed() >= Duration::from_secs(2));
    assert_eq!(wire.ask(sign_in(Provider::Codex)), Ok(Reply::Done));
    eventually(|| opened() == address.repeat(4));
    assert_eq!(wire.ask(Call::Check), Ok(Reply::Done));
    thread::sleep(Duration::from_millis(300));
    assert!(waits(&codex(&mut wire)));
    put(home.join("entered"), "true");
    let done = turns(&mut wire, |checkup| !checkup.signed_out);
    assert_eq!((done.trouble, done.models.len()), (None, 1));
    assert!(home.join(".kestrel/codex/auth.json").exists());
    assert!(!home.join(".codex").exists());
    drop((wire, client));
    daemon.stop();
}

#[test]
fn a_sign_in_that_never_ends_leaves_nothing_running() {
    let desk = desk();
    let stuck = desk.place.0.join("stuck");
    put(&stuck, "");
    let daemon = desk.place.start();
    let mut wire = desk.place.join(Mode::Window);
    let provider = Provider::Codex;
    assert_eq!(wire.ask(Call::SignIn { provider }), Ok(Reply::Done));
    let pid = || fs::read_to_string(&stuck).unwrap();
    eventually(|| pid().ends_with('\n'));
    assert!(!gone(&pid()));
    eventually(|| gone(&pid()));
    turns(&mut wire, |checkup| {
        let trouble = checkup.trouble.as_deref();
        trouble.is_some_and(|why| why.contains("대답하지 않습니다"))
    });
    drop(wire);
    daemon.stop();
}

#[test]
fn the_fence_names_what_is_read_and_what_is_closed() {
    let desk = desk();
    let home = fs::canonicalize(&desk.place.0).unwrap();
    let folder = home.join("일감");
    for name in [
        "a[1].pem",
        "깊은/곳/Server.KEY",
        "깊은/.env",
        "깊은/.env.example",
        "node_modules/x/b.pem",
        "target/CACHEDIR.TAG",
        "target/c.pem",
        "target/deep/d.pem",
        "x.key/안",
    ] {
        put(folder.join(name), "글");
    }
    put(home.join("elsewhere"), "글");
    symlink(home.join("elsewhere"), folder.join("link.pem")).unwrap();
    put(home.join(".gitconfig"), "글");
    put(home.join("쓰는[곳]/.bun/x"), "글");
    symlink(home.join("쓰는[곳]/.bun"), home.join(".bun")).unwrap();
    symlink(&home, home.join(".deno")).unwrap();
    symlink(home.parent().unwrap(), home.join(".fnm")).unwrap();
    let scratch = home.join("임시/kestrel-1");
    put(home.join("임시/xcrun_db"), "글");
    let program = home.join(".local/bin/codex");
    let made = || fence(&home, &folder, &program, &scratch).unwrap();
    let within = |name: &str| format!("{}/{name}", folder.display());
    let ours = |name: &str| format!("{}/{name}", home.display());
    let found = made();
    assert_eq!(found.scratch, scratch.display().to_string());
    let own = [".local/bin", ".local/bin/codex"];
    let tools = [".bun", ".gitconfig", "임시/xcrun_db"];
    let expected: Vec<_> = own.into_iter().chain(tools).map(ours).collect();
    assert_eq!(found.readable, expected);
    let named = |name: &str| found.closed.contains(&name.to_owned());
    for name in [
        within("a\\[1\\].pem"),
        within("깊은/곳/Server.KEY"),
        within("깊은/.env"),
        within("target/c.pem"),
        within("x.key"),
        ours("elsewhere"),
        ours(".kestrel/[!w]*"),
        ours(".kestrel/w"),
        ours(".kestrel/wo[!r]*"),
        ours(".kestrel/wo[!r]*/**"),
        ours(".kestrel/worktree[!s]*/**"),
        ours(".kestrel/worktrees?*/**"),
        "/**/.ssh".to_owned(),
        "/**/.env.local".to_owned(),
    ] {
        assert!(named(&name), "{name}: {:?}", found.closed);
    }
    let kept = ours(".kestrel/worktrees");
    assert!(!named(&kept) && !named(&format!("{kept}/**")));
    for part in ["example", "node_modules", "deep/d.pem", "안", "*.pem"] {
        let mut closed = found.closed.iter();
        assert!(!closed.any(|name| name.contains(part)), "{part}");
    }
    for at in 0..201 {
        put(folder.join(format!("많음/{at}.pem")), "글");
    }
    let many = made();
    assert!(many.closed.contains(&"/**/*.pem".to_owned()));
    assert!(!many.closed.iter().any(|name| name.contains("많음")));
}

#[test]
fn codex_can_read_itself_wherever_it_is_installed() {
    let desk = desk();
    let home = fs::canonicalize(&desk.place.0).unwrap();
    let program = home.join(".local/bin/codex");
    let readable = |real: &str| {
        put(home.join(real), CODEX);
        fs::remove_file(&program).unwrap();
        symlink(home.join(real), &program).unwrap();
        let folder = home.join("work");
        let fence = fence(&home, &folder, &program, &home.join("임시/kestrel-1"));
        let own = home.join(".local/bin").display().to_string();
        let readable = fence.unwrap().readable.into_iter();
        let mut readable = readable.filter(|path| *path != own);
        let path = readable.next().unwrap();
        assert_eq!(readable.next(), None);
        path.strip_prefix(&format!("{}/", home.display()))
            .unwrap()
            .to_owned()
    };
    put(home.join(".codex/codex-package.json"), "{}");
    put(home.join(".codex/packages/1/codex-package.json"), "{}");
    assert_eq!(readable(".codex/packages/1/bin/codex"), ".codex/packages/1");
    assert_eq!(
        readable(".codex/packages/2/bin/codex"),
        ".codex/packages/2/bin/codex"
    );
    let nested = "앞/lib/node_modules/@openai/codex/node_modules/x/codex";
    assert_eq!(readable(nested), "앞/lib/node_modules");
}

#[test]
fn a_worktree_may_read_the_repository_it_belongs_to() {
    let desk = desk();
    let home = fs::canonicalize(&desk.place.0).unwrap();
    let (main, tree) = (home.join("저장소/.git"), home.join("가지"));
    let own = main.join("worktrees/가지");
    put(tree.join(".git"), &format!("gitdir: {}\n", own.display()));
    put(own.join("gitdir"), &format!("{}/.git\n", tree.display()));
    put(own.join("commondir"), "../..\n");
    let readable = |folder: &Path| {
        let scratch = home.join("임시/kestrel-1");
        let fence = fence(&home, folder, &home.join("없음"), &scratch);
        fence.unwrap().readable
    };
    let usual = home.join(".local/bin").display().to_string();
    let with = [usual.clone(), main.display().to_string()];
    let without = [usual];
    assert_eq!(readable(&tree), with);
    put(home.join("다른/.git"), "글");
    for back in ["없음", "다른"] {
        put(
            own.join("gitdir"),
            &format!("{}/{back}/.git\n", home.display()),
        );
        assert_eq!(readable(&tree), without);
    }
    put(own.join("gitdir"), &format!("{}/.git\n", tree.display()));
    for common in ["..", "../../..", "../../../.."] {
        put(own.join("commondir"), &format!("{common}\n"));
        assert_eq!(readable(&tree), without);
    }
    let bait = home.join("미끼");
    put(bait.join(".git"), &format!("gitdir: {}\n", home.display()));
    assert_eq!(readable(&bait), without);
}

#[test]
fn a_codex_turn_waits_for_its_own_end_after_late_words_or_none() {
    for late in [true, false] {
        let desk = signed();
        let daemon = desk.place.start();
        daemon.advance(100);
        let mut wire = desk.place.join(Mode::Window);
        let id = desk.send(&mut wire, Provider::Codex, None, "말해");
        rests(&mut wire, id, Condition::Resting);
        if late {
            daemon.message(id,r#"{"method":"item/completed","params":{"threadId":"id-2","item":{"id":"late","type":"agentMessage","text":"late"}}}"#);
            assert_eq!(seen(&mut wire, id).unwrap().condition, Condition::Working);
        }
        daemon.message(
            id,
            r#"{"method":"turn/started","params":{"threadId":"id-2","turn":{"id":"next"}}}"#,
        );
        daemon.advance(5_100);
        assert_eq!(seen(&mut wire, id).unwrap().condition, Condition::Working);
        let ends = |wire: &mut Wire| {
            follow(wire, id)
                .iter()
                .filter(|act| matches!(act, Act::Turned { .. }))
                .count()
        };
        assert_eq!(ends(&mut wire), 1);
        daemon.message(id,r#"{"method":"turn/completed","params":{"threadId":"id-2","turn":{"id":"next","status":"completed"}}}"#);
        assert_eq!(seen(&mut wire, id).unwrap().condition, Condition::Resting);
        assert_eq!(ends(&mut wire), 2);
        drop(wire);
        daemon.stop();
    }
}
