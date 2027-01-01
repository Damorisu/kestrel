use super::*;
use crate::daemon::ERRANDS;
use crate::daemon::ghostty::{Job, Spot};
use crate::daemon::terminals::{Launch, Task, Terminals};
use crate::terminal::work;
use kestrel_proto::{Ending, MAX_TERMINALS, Part, Restart, Service, Space, Stage, Terminal, Watch};
use kestrel_sys::fs::Dir;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, channel};

const SECOND: Duration = Duration::from_secs(1);

pub(super) fn ghostty() -> (Hand, Receiver<Job>) {
    let (tell, asked) = channel();
    let mut last = 0;
    let hand = move |job: &Job| {
        tell.send(job.clone()).unwrap();
        last += 1;
        let spot = Spot {
            window: "w1".to_owned(),
            terminal: format!("t{last}"),
        };
        Ok(matches!(job, Job::Open { .. }).then_some(spot))
    };
    (Box::new(hand), asked)
}

pub(super) fn anyone(mode: Mode) -> Option<Role> {
    Some(match mode {
        Mode::Window => Role::App,
        Mode::Tools => Role::Tool,
        Mode::Command => Role::Client,
    })
}

fn seen(wire: &mut Wire) -> Overview {
    match wire.ask(Call::Watch) {
        Ok(Reply::Overview(overview)) => overview,
        other => panic!("{other:?}"),
    }
}

fn open(wire: &mut Wire, space: Id, command: Option<&str>) -> Id {
    let command = command.map(str::to_owned);
    match wire.ask(Call::Open { space, command }) {
        Ok(Reply::Added(id)) => id,
        other => panic!("{other:?}"),
    }
}

fn until(wire: &mut Wire, done: impl Fn(&[Terminal]) -> bool) -> Vec<Terminal> {
    let start = Instant::now();
    loop {
        let terminals = seen(wire).terminals;
        if done(&terminals) {
            return terminals;
        }
        assert!(start.elapsed() < SECOND * 2, "{terminals:?}");
        thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn shell(place: &Place) -> PathBuf {
    let path = place.0.join("shell");
    let script = "#!/bin/sh\nprintf '%s\\n' \"$@\" > args\nprintf '%s' \"${KESTREL_TERMINAL-}${KESTREL_BIN-}\" > env\nexit 3\n";
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    path
}

struct Other(Child);

impl Other {
    fn begin(place: &Place, id: Id) -> Self {
        let mut child = Command::new("/usr/bin/nc")
            .arg("-U")
            .arg(socket(&place.0))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mode = Mode::Command;
        for (key, call) in [(1, Call::Hello { mode }), (2, Call::Begin { id })] {
            let line = request(rpc::Id::Int(key), &call);
            let stdin = child.stdin.as_mut().unwrap();
            stdin.write_all(line.as_bytes()).unwrap();
            let answer = lines.next().unwrap().unwrap();
            assert!(answer.contains("result"), "{answer}");
        }
        Self(child)
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_command_runs_in_its_folder_and_tells_how_it_ended() {
    let place = Place::new();
    let (hand, asked) = ghostty();
    let running = place.start_by(anyone, hand);
    let mut wire = place.join(Mode::Window);
    let folder = place.folder("새 매's \"$(id)\"");
    add(&mut wire, &folder).unwrap();
    let space = seen(&mut wire).projects[0].spaces[0].id;
    let command = "GH_TOKEN=abc make  'a b' $(id)";
    let id = open(&mut wire, space, Some(command));
    let job = Job::Open {
        id,
        folder: folder.clone(),
        window: None,
    };
    assert_eq!(asked.recv_timeout(SECOND), Ok(job));
    let terminals = seen(&mut wire).terminals;
    let shown = "GH_TOKEN=•••";
    assert_eq!(terminals[0].command.as_deref(), Some(shown));
    assert_eq!(terminals[0].stage(), Stage::Opening);
    let home = &place.0;
    let went = work(home, id, &shell(&place));
    assert_eq!(went, Some(PathBuf::from(&folder)));
    let args = fs::read_to_string(Path::new(&folder).join("args")).unwrap();
    assert_eq!(args, format!("-l\n-i\n-c\n{command}\n"));
    let env = fs::read_to_string(Path::new(&folder).join("env")).unwrap();
    assert!(env.is_empty());
    let [ended] = seen(&mut wire).terminals.try_into().unwrap();
    assert_eq!(ended.stage(), Stage::Open);
    assert_eq!(ended.ended.unwrap().code, Some(3));
    assert!(ended.opened <= ended.began.unwrap());
    let again = work(home, id, &shell(&place));
    assert_eq!(again, None);
    let twice = wire.ask(Call::Finish { id, code: 0 });
    assert_eq!(twice, Err(Trouble::Refused(Refusal::Missing)));
    for file in [".kestrel/state/terminals.json", ".kestrel/logs/daemon.log"] {
        let saved = fs::read_to_string(home.join(file)).unwrap();
        assert!(!saved.contains("abc"), "{saved}");
    }
    running.stop();
}

#[test]
fn a_terminal_is_followed_until_its_program_is_gone() {
    let place = Place::new();
    let (hand, asked) = ghostty();
    let running = place.start_by(anyone, hand);
    let mut wire = place.join(Mode::Window);
    add(&mut wire, &place.folder("a")).unwrap();
    let space = seen(&mut wire).projects[0].spaces[0].id;
    let first = open(&mut wire, space, None);
    let shell = Other::begin(&place, first);
    assert_eq!(seen(&mut wire).terminals[0].stage(), Stage::Open);
    let second = open(&mut wire, space, Some("make"));
    let make = Other::begin(&place, second);
    let ended = until(&mut wire, |all| all[1].ended.is_some());
    assert_eq!(ended[1].ended.unwrap().code, None);
    assert_eq!((ended[0].number, ended[1].number), (1, 2));
    assert_eq!(wire.ask(Call::Show { id: second }), Ok(Reply::Done));
    let jobs: Vec<Job> = asked.try_iter().collect();
    let [_, Job::Open { window, .. }, Job::Show(spot)] = jobs.as_slice() else {
        panic!("{jobs:?}");
    };
    assert_eq!((window.as_deref(), &*spot.terminal), (Some("w1"), "t2"));
    drop(make);
    let closed = until(&mut wire, |all| all[1].closed);
    assert_eq!(closed[0].stage(), Stage::Open);
    let refused = Err(Trouble::Refused(Refusal::Missing));
    assert_eq!(wire.ask(Call::Show { id: second }), refused);
    running.stop();
    let (hand, asked) = ghostty();
    let running = place.start_by(anyone, hand);
    let mut wire = place.join(Mode::Window);
    assert_eq!(seen(&mut wire).terminals, closed);
    assert_eq!(wire.ask(Call::Show { id: first }), Ok(Reply::Done));
    let Ok(Job::Show(spot)) = asked.recv_timeout(SECOND) else {
        panic!();
    };
    assert_eq!(spot.terminal, "t1");
    drop(shell);
    until(&mut wire, |all| all[0].closed);
    let id = seen(&mut wire).projects[0].id;
    wire.ask(Call::Remove { id }).unwrap();
    assert_eq!(seen(&mut wire).terminals, []);
    running.stop();
}

#[test]
fn what_ghostty_refuses_leaves_no_terminal_behind() {
    let place = Place::new();
    let running = place.start_by(anyone, Box::new(|_| Err(Refusal::Barred)));
    let mut wire = place.join(Mode::Window);
    let folder = place.folder("a");
    add(&mut wire, &folder).unwrap();
    let space = seen(&mut wire).projects[0].spaces[0].id;
    let mut ask = |space| {
        let command = None;
        let asked = wire.ask(Call::Open { space, command });
        (asked.unwrap_err(), seen(&mut wire).terminals.len())
    };
    assert_eq!(ask(space), (Trouble::Refused(Refusal::Barred), 0));
    let strange = Id::new().unwrap();
    assert_eq!(ask(strange), (Trouble::Refused(Refusal::Missing), 0));
    fs::remove_dir(folder).unwrap();
    assert_eq!(ask(space), (Trouble::Refused(Refusal::Unusable), 0));
    running.stop();
}

#[test]
fn a_daemon_stays_while_it_opens_and_takes_only_so_many() {
    let place = Place::new();
    let (tell, asked) = channel();
    let (allow, allowed) = channel::<()>();
    let hand = move |_: &Job| {
        let _ = (tell.send(()), allowed.recv());
        Err(Refusal::Absent)
    };
    let mut running = place.start_by(anyone, Box::new(hand));
    let daemon = running.1.take().unwrap();
    let mut wire = place.join(Mode::Window);
    add(&mut wire, &place.folder("a")).unwrap();
    let space = seen(&mut wire).projects[0].spaces[0].id;
    let raw = UnixStream::connect(socket(&place.0)).unwrap();
    let ask = |key: i64, call: Call| {
        let line = request(rpc::Id::Int(key), &call);
        (&raw).write_all(line.as_bytes()).unwrap();
    };
    let open = || Call::Open {
        space,
        command: None,
    };
    let mode = Mode::Command;
    ask(0, Call::Hello { mode });
    ask(1, open());
    asked.recv().unwrap();
    let most = 1 + ERRANDS;
    let over = i64::try_from(most).unwrap() + 1;
    (2..=over).for_each(|key| ask(key, open()));
    let told = BufReader::new(&raw).lines().nth(1).unwrap().unwrap();
    let full = answer(Some(rpc::Id::Int(over)), &Err(Refusal::Full));
    assert_eq!(told, full.trim_end());
    assert_eq!(seen(&mut wire).terminals.len(), most);
    drop((wire, raw));
    thread::sleep(REST + Duration::from_millis(300));
    assert!(!daemon.is_finished());
    drop(allow);
    daemon.join().unwrap().unwrap();
}

#[test]
fn another_process_cannot_stand_in_for_the_helper() {
    let place = Place::new();
    let dir = || Dir::open(&place.0).unwrap();
    let mut list = Terminals::open(dir());
    let (space, own) = (space(), std::process::id().cast_signed());
    let (id, _) = list.plan(&space, &[], make(), 0).unwrap();
    list.begin(id, own, 1).unwrap();
    let other = std::os::unix::process::parent_id().cast_signed();
    assert_eq!(list.finish(id, other, 0, 2), Err(Refusal::Missing));
    assert!(list.save());
    let path = place.0.join("terminals.json");
    let saved = fs::read_to_string(&path).unwrap();
    let reused = saved.replace("\"seconds\": ", "\"seconds\": 1");
    assert_ne!(reused, saved);
    for (text, stays) in [(saved, true), (reused, false)] {
        fs::write(&path, text).unwrap();
        let mut list = Terminals::open(dir());
        assert!(list.is_live());
        list.look(3);
        assert_eq!(list.is_live(), stays);
    }
}

fn make() -> Task {
    Task {
        command: Some("make".to_owned()),
        ..Task::default()
    }
}

fn space() -> Space {
    Space {
        id: Id::new().unwrap(),
        name: "기본".to_owned(),
        path: "/tmp".to_owned(),
        branch: None,
        missing: false,
        archived: false,
    }
}

fn plan(terminals: &mut Terminals, space: &Space, now: u64) -> Result<Id, Refusal> {
    let planned = terminals.plan(space, std::slice::from_ref(space), Task::default(), now);
    planned.map(|(id, _)| id)
}

#[test]
fn a_server_comes_back_only_as_what_it_was_started_as() {
    let place = Place::new();
    let dir = || Dir::open(&place.0).unwrap();
    let mut list = Terminals::open(dir());
    let launch = Launch {
        service: Service {
            part: Part::Server,
            name: "웹".into(),
            port: None,
            restarts: 0,
            healthy: None,
        },
        program: vec!["./serve.sh".into()],
        watch: Watch {
            variable: None,
            port: None,
            health: None,
            restart: Restart::Always,
        },
        digest: "처음".into(),
    };
    let task = Task {
        script: Some(launch),
        ..Task::default()
    };
    let (id, _) = list.plan(&space(), &[], task, 0).unwrap();
    list.begin(id, std::process::id().cast_signed(), 1).unwrap();
    assert_eq!(list.again(id, "나중"), Err(Refusal::Untrusted));
    assert_eq!(list.again(id, "처음"), Ok(()));
    assert!(list.save());
    let mut list = Terminals::open(dir());
    assert_eq!(list.again(id, "나중"), Err(Refusal::Untrusted));
    assert_eq!(list.again(id, "처음"), Ok(()));
    let plain = plan(&mut list, &space(), 0).unwrap();
    assert_eq!(list.again(plain, "처음"), Err(Refusal::Missing));
}

#[test]
fn a_terminal_that_never_begins_is_closed() {
    let place = Place::new();
    let space = space();
    let mut terminals = Terminals::open(Dir::open(&place.0).unwrap());
    let id = plan(&mut terminals, &space, 0).unwrap();
    terminals.look(1_000_000);
    assert!(terminals.is_live());
    terminals.placed(id, None, 1_000_000);
    terminals.look(1_019_999);
    assert!(terminals.is_live());
    terminals.look(1_020_000);
    assert!(!terminals.is_live());
    let own = std::process::id().cast_signed();
    assert_eq!(terminals.begin(id, own, 0), Err(Refusal::Missing));
}

#[test]
fn only_a_few_closed_terminals_are_kept() {
    let place = Place::new();
    let (first, second) = (space(), space());
    let dir = || Dir::open(&place.0).unwrap();
    let mut terminals = Terminals::open(dir());
    let own = std::process::id().cast_signed();
    let ids = [
        &first, &second, &first, &first, &first, &first, &first, &first,
    ]
    .map(|space| {
        let id = plan(&mut terminals, space, 0).unwrap();
        terminals.placed(id, None, 0);
        id
    });
    terminals.begin(ids[2], own, 1).unwrap();
    assert!(terminals.save());
    terminals.look(20_000);
    let kept: Vec<Id> = terminals.all().map(|one| one.id).collect();
    assert_eq!(kept, ids[1..]);
    assert_eq!(terminals.all().filter(|one| !one.closed).count(), 1);
    let mut again = Terminals::open(dir());
    let live: Vec<_> = again.all().filter(|one| !one.closed).collect();
    assert_eq!((again.all().count(), live[0].id), (8, ids[2]));
    again.look(20_000);
    assert!(again.save());
    assert_eq!(Terminals::open(dir()).all().count(), 7);
}

#[test]
fn a_list_that_cannot_be_read_is_set_aside() {
    let newer = r#"{"version": 2, "terminals": []}"#;
    let broken = r#"{"version": 1, "terminals": [{"id": "a"}]}"#;
    let place = Place::new();
    let path = |name: &str| place.0.join(name);
    for text in ["", "{", newer, broken] {
        fs::write(path("terminals.json"), text).unwrap();
        let mut list = Terminals::open(Dir::open(&place.0).unwrap());
        assert_eq!(list.all().count(), 0);
        plan(&mut list, &space(), 0).unwrap();
        assert!(list.save());
        let aside = fs::read_to_string(path("terminals.unread.json"));
        assert_eq!(aside.unwrap(), text);
    }
}

#[test]
fn a_full_list_gives_way_only_to_closed_terminals() {
    let place = Place::new();
    let mut terminals = Terminals::open(Dir::open(&place.0).unwrap());
    let space = space();
    let ids: Vec<Id> = (0..MAX_TERMINALS)
        .map(|_| plan(&mut terminals, &space, 0).unwrap())
        .collect();
    assert_eq!(plan(&mut terminals, &space, 0), Err(Refusal::Full));
    terminals.placed(ids[7], None, 0);
    terminals.look(20_000);
    plan(&mut terminals, &space, 0).unwrap();
    assert_eq!(terminals.all().count(), MAX_TERMINALS);
    assert!(terminals.all().all(|one| one.id != ids[7]));
    let numbers: Vec<u64> = terminals.all().map(|one| one.number).collect();
    assert_eq!(numbers.last(), Some(&(MAX_TERMINALS as u64 + 1)));
}

#[test]
fn a_failed_save_is_retried() {
    let place = Place::new();
    let mut list = Terminals::open(Dir::open(&place.0).unwrap());
    plan(&mut list, &space(), 0).unwrap();
    let path = place.0.join("terminals.json");
    fs::create_dir(&path).unwrap();
    assert!(!list.save());
    fs::remove_dir(&path).unwrap();
    assert!(list.save());
    assert!(path.is_file());
}

#[test]
fn an_early_begin_waits_for_the_open_reply() {
    let place = Place::new();
    let mut list = Terminals::open(Dir::open(&place.0).unwrap());
    let id = plan(&mut list, &space(), 0).unwrap();
    list.begin(id, std::process::id().cast_signed(), 1).unwrap();
    assert!(list.is_opening());
    list.drop_unopened(id);
    assert!(!list.is_opening());
    assert!(list.is_live());
}

#[test]
fn a_lost_helper_leaves_an_unknown_result() {
    let place = Place::new();
    let dir = || Dir::open(&place.0).unwrap();
    let mut list = Terminals::open(dir());
    let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
    let space = space();
    let (id, _) = list.plan(&space, &[], make(), 0).unwrap();
    list.begin(id, child.id().cast_signed(), 1).unwrap();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(list.save());
    let mut list = Terminals::open(dir());
    list.look(2);
    let one = list.all().next().unwrap();
    assert!(one.closed);
    assert_eq!(one.ended, Some(Ending { at: 2, code: None }));
}
