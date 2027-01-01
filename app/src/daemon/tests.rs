mod adopt;
mod agents;
mod codex;
mod commands;
mod crew;
mod errands;
mod helpers;
mod journal;
mod ledger;
mod organize;
mod organized;
mod profiles;
mod providers;
mod recipes;
mod schedules;
mod scripts;
mod secret;
mod spaces;
mod terminals;
mod tools;

use super::{Cry, Event, Hand, Herald, LOCK, QUEUE, REST, now, serve, socket, succeed};
use crate::link::{Caller, Happening, Link, Step, Tie, Trouble, Wire};
use crate::state::private;
use kestrel_base::id::Id;
use kestrel_json::{jsonl::Reader, rpc};
use kestrel_proto::{
    Call, MAX_REQUEST, Mode, Overview, Project, Refusal, Reply, Role, answer, read_request, request,
};
use kestrel_sys::lock::LockFile;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
    mpsc::{SyncSender, channel, sync_channel},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub(super) struct Place(pub(super) PathBuf);

impl Place {
    pub(super) fn new() -> Self {
        static LAST: AtomicU32 = AtomicU32::new(0);
        let name = format!("kd-{}-{}", std::process::id(), LAST.fetch_add(1, Relaxed));
        let place = std::env::temp_dir().join(name);
        fs::create_dir(&place).unwrap();
        Self(place.canonicalize().unwrap())
    }

    fn folder(&self, name: &str) -> String {
        let folder = self.0.join("work").join(name);
        fs::create_dir_all(&folder).unwrap();
        folder.to_str().unwrap().to_owned()
    }

    fn list(&self) -> PathBuf {
        self.0.join(".kestrel/state/projects.json")
    }

    fn saved(&self, text: &[u8]) {
        for folder in [".kestrel", ".kestrel/state"] {
            let folder = self.0.join(folder);
            fs::create_dir(&folder).unwrap();
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(self.list(), text).unwrap();
    }

    fn start(&self) -> Running {
        self.start_with(|mode| {
            Some(match mode {
                Mode::Window => Role::App,
                Mode::Tools => Role::Tool,
                Mode::Command => Role::Client,
            })
        })
    }

    fn start_with(&self, judge: fn(Mode) -> Option<Role>) -> Running {
        self.start_by(judge, Box::new(|_| Err(Refusal::Absent)))
    }

    fn start_by(&self, judge: fn(Mode) -> Option<Role>, hand: Hand) -> Running {
        self.start_heard(judge, (hand, Box::new(|_| true)))
    }

    fn start_heard(&self, judge: fn(Mode) -> Option<Role>, hands: (Hand, Herald)) -> Running {
        let (tell, events) = sync_channel(QUEUE);
        let (home, own) = (self.0.clone(), tell.clone());
        let judge = Arc::new(move |_: &_, mode| judge(mode));
        let daemon = thread::spawn(move || serve(&home, judge, hands, own, &events));
        let until = Instant::now() + Duration::from_secs(5);
        while UnixStream::connect(socket(&self.0)).is_err() {
            assert!(!daemon.is_finished() && Instant::now() < until);
            thread::sleep(Duration::from_millis(2));
        }
        Running(tell, Some(daemon))
    }

    fn join(&self, mode: Mode) -> Wire {
        Wire::connect(&self.0, mode).unwrap()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Running(
    SyncSender<Event>,
    Option<JoinHandle<Result<(), &'static str>>>,
);

impl Running {
    fn advance(&self, at: impl Into<Option<u64>>) {
        self.0.send(Event::Clock(at.into())).unwrap();
    }

    fn message(&self, id: Id, line: &str) {
        let message = super::agent::Told::Heard(kestrel_json::parse(line.as_bytes()).unwrap());
        self.0.send(Event::Agent(id, 1, message)).unwrap();
    }

    fn stop(mut self) {
        let _ = self.0.send(Event::Stop);
        self.1.take().unwrap().join().unwrap().unwrap();
    }
}

fn list(wire: &mut Wire) -> Vec<Project> {
    match wire.ask(Call::Watch) {
        Ok(Reply::Overview(overview)) => overview.projects,
        other => panic!("{other:?}"),
    }
}

fn add(wire: &mut Wire, path: &str) -> Result<Id, Refusal> {
    match wire.ask(Call::Add {
        path: path.to_owned(),
    }) {
        Ok(Reply::Added(id)) => Ok(id),
        Err(Trouble::Refused(refusal)) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn files(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push((path.clone(), fs::read(&path).unwrap()));
        }
    }
    found.sort();
    found
}

#[test]
fn projects_outlive_the_daemon_and_leave_their_folders_alone() {
    let place = Place::new();
    let (first, second) = (place.folder("새 매"), place.folder("둘째"));
    fs::write(Path::new(&first).join("글.md"), "그대로").unwrap();
    let before = files(&place.0.join("work"));
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let id = add(&mut wire, &format!("{first}/../새 매/")).unwrap();
    let other = add(&mut wire, &second).unwrap();
    assert_eq!(add(&mut wire, &first), Err(Refusal::Taken(id)));
    let link = place.0.join("link");
    symlink(&first, &link).unwrap();
    let linked = add(&mut wire, link.to_str().unwrap());
    assert_eq!(linked, Err(Refusal::Taken(id)));
    let name = "이름".to_owned();
    assert_eq!(wire.ask(Call::Rename { id, name }), Ok(Reply::Done));
    assert_eq!(wire.ask(Call::Remove { id: other }), Ok(Reply::Done));
    let gone = wire.ask(Call::Remove { id: other });
    assert_eq!(gone, Err(Trouble::Refused(Refusal::Missing)));
    let listed = list(&mut wire);
    let [project] = listed.as_slice() else {
        panic!("{listed:?}");
    };
    assert_eq!((project.id, project.name.as_str()), (id, "이름"));
    assert_eq!(project.spaces[0].path, first);
    let mode = fs::metadata(place.list()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    running.stop();
    assert!(!socket(&place.0).exists());
    let running = place.start();
    assert_eq!(list(&mut place.join(Mode::Window)), listed);
    running.stop();
    assert_eq!(files(&place.0.join("work")), before);
}

#[test]
fn a_project_is_named_after_its_folder() {
    let place = Place::new();
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let long = "a".repeat(120);
    for (folder, name) in [
        ("\u{1112}\u{1161}\u{11ab}", "한"),
        (" 매 ", "매"),
        (" ", "?"),
        (&*long, &long[..100]),
    ] {
        add(&mut wire, &place.folder(folder)).unwrap();
        assert_eq!(list(&mut wire).pop().unwrap().name, name);
    }
    running.stop();
}

#[test]
fn folders_that_cannot_be_projects_are_refused() {
    let place = Place::new();
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let file = Path::new(&place.folder("a")).join("file");
    fs::write(&file, "").unwrap();
    let closed = place.folder("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    let odd = place.folder("줄\n바꿈");
    let inside = |name: &str| place.0.join(name).to_str().unwrap().to_owned();
    symlink("/", place.0.join("root")).unwrap();
    for path in [
        "/",
        &inside("root"),
        &inside(".kestrel"),
        &inside(".kestrel/state"),
        &inside("absent"),
        file.to_str().unwrap(),
        &closed,
    ] {
        assert_eq!(add(&mut wire, path), Err(Refusal::Unusable), "{path}");
    }
    assert_eq!(add(&mut wire, &odd), Err(Refusal::Invalid));
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(list(&mut wire), []);
    running.stop();
}

#[test]
fn a_list_that_cannot_be_read_is_never_overwritten() {
    let id = "01KD7Y3V2M8Q4R6S0T1V2W3X4Y";
    let newer = r#"{"version": 2, "projects": []}"#;
    let broken = format!(r#"{{"version": 1, "projects": [{{"id": "{id}", "name": "a"}}]}}"#);
    let large = format!(
        r#"{{"version": 1, "projects": [], "x": "{}"}}"#,
        "x".repeat(4 << 20)
    );
    for text in ["", "{", newer, &broken, &large] {
        let place = Place::new();
        place.saved(text.as_bytes());
        let running = place.start();
        let mut wire = place.join(Mode::Command);
        assert_eq!(list(&mut wire), []);
        assert_eq!(add(&mut wire, &place.folder("a")), Err(Refusal::Unsaved));
        running.stop();
        assert_eq!(fs::read(place.list()).unwrap(), text.as_bytes());
    }
    let place = Place::new();
    place.saved(b"");
    fs::remove_file(place.list()).unwrap();
    symlink("elsewhere", place.list()).unwrap();
    let running = place.start();
    let added = add(&mut place.join(Mode::Command), &place.folder("a"));
    assert_eq!(added, Err(Refusal::Unsaved));
    running.stop();
}

#[test]
fn a_daemon_stays_only_while_someone_needs_it() {
    let place = Place::new();
    let mut running = place.start();
    let wire = place.join(Mode::Window);
    let daemon = running.1.take().unwrap();
    thread::sleep(REST + Duration::from_millis(300));
    assert!(!daemon.is_finished());
    let start = Instant::now();
    drop(wire);
    daemon.join().unwrap().unwrap();
    let took = start.elapsed();
    assert!(took >= REST && took < REST * 3, "{took:?}");
}

#[test]
fn a_daemon_waits_for_the_one_that_is_leaving() {
    let place = Place::new();
    let run = private(&place.0, "run").unwrap();
    let lock = LockFile::try_exclusive(&run, Path::new(LOCK)).unwrap();
    let rest = Duration::from_millis(150);
    let leaving = thread::spawn(move || {
        thread::sleep(rest);
        drop(lock);
    });
    let start = Instant::now();
    let running = place.start();
    assert!(start.elapsed() >= rest);
    leaving.join().unwrap();
    let start = Instant::now();
    assert!(matches!(succeed(&place.0, &run), Err("already running")));
    assert!(start.elapsed() < Duration::from_secs(1));
    running.stop();
}

#[test]
fn a_change_that_cannot_be_saved_does_not_happen() {
    let place = Place::new();
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let id = add(&mut wire, &place.folder("a")).unwrap();
    let before = list(&mut wire);
    let state = place.0.join(".kestrel/state");
    fs::set_permissions(&state, fs::Permissions::from_mode(0o500)).unwrap();
    let (path, name) = (place.folder("b"), "b".to_owned());
    for call in [
        Call::Add { path },
        Call::Rename { id, name },
        Call::Remove { id },
    ] {
        let unsaved = Err(Trouble::Refused(Refusal::Unsaved));
        assert_eq!(wire.ask(call), unsaved);
    }
    fs::set_permissions(&state, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(list(&mut wire), before);
    running.stop();
}

#[test]
fn a_full_list_takes_no_more() {
    let place = Place::new();
    let id = || Id::new().unwrap();
    let project = |n: usize| {
        format!(
            r#"{{"id":"{}","name":"{n}","spaces":[{{"id":"{}","name":"기본","path":"/none/{n}"}}]}}"#,
            id(),
            id()
        )
    };
    let projects: Vec<_> = (0..200).map(project).collect();
    let text = format!(r#"{{"version":1,"projects":[{}]}}"#, projects.join(","));
    place.saved(text.as_bytes());
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let listed = list(&mut wire);
    assert_eq!(listed.len(), 200);
    assert!(listed.iter().all(|one| one.spaces[0].missing));
    assert_eq!(add(&mut wire, &place.folder("a")), Err(Refusal::Full));
    let id = listed[0].id;
    assert_eq!(wire.ask(Call::Remove { id }), Ok(Reply::Done));
    assert!(add(&mut wire, &place.folder("a")).is_ok());
    running.stop();
}

#[test]
fn a_branch_is_read_without_running_git() {
    let place = Place::new();
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let folder = place.folder("a");
    let git = Path::new(&folder).join(".git");
    add(&mut wire, &folder).unwrap();
    let mut branch = || {
        assert_eq!(wire.ask(Call::Look), Ok(Reply::Done));
        let space = list(&mut wire).remove(0).spaces.remove(0);
        (space.branch, space.missing)
    };
    let on = |name: &str| (Some(name.to_owned()), false);
    assert_eq!(branch(), (None, false));
    fs::create_dir(&git).unwrap();
    let hash = "0123456789abcdef0123456789abcdef01234567";
    for (head, expected) in [
        ("ref: refs/heads/main\n", on("main")),
        ("ref: refs/heads/기능/새 것\n", on("기능/새 것")),
        (hash, on("0123456")),
        (&hash.repeat(2)[..64], on("0123456")),
        ("ref: refs/tags/v1\n", (None, false)),
        ("ref: refs/heads/\n", (None, false)),
        ("ref: refs/heads/a\nb\n", (None, false)),
        (&hash[1..], (None, false)),
        ("", (None, false)),
    ] {
        fs::write(git.join("HEAD"), head).unwrap();
        assert_eq!(branch(), expected, "{head:?}");
    }
    fs::write(
        git.join("HEAD"),
        format!("ref: refs/heads/{}", "a".repeat(9_000)),
    )
    .unwrap();
    assert_eq!(branch(), (None, false));
    fs::write(git.join("HEAD"), "ref: refs/heads/main").unwrap();
    let moved = place.0.join("moved");
    fs::rename(&git, &moved).unwrap();
    for link in [
        "gitdir: ../../moved\n",
        &format!("gitdir: {}\n", moved.display()),
    ] {
        fs::write(&git, link).unwrap();
        assert_eq!(branch(), on("main"));
    }
    fs::write(&git, "gitdir: /absent").unwrap();
    assert_eq!(branch(), (None, false));
    fs::remove_file(&git).unwrap();
    symlink(&moved, &git).unwrap();
    assert_eq!(branch(), (None, false));
    fs::remove_file(&git).unwrap();
    let made = Command::new("/usr/bin/mkfifo").arg(&git).status();
    assert!(made.unwrap().success());
    assert_eq!(branch(), (None, false));
    fs::remove_dir_all(&folder).unwrap();
    assert_eq!(branch(), (None, true));
    running.stop();
}

#[test]
fn a_tool_is_denied_everything_but_the_status() {
    let place = Place::new();
    let running = place.start_with(|_| Some(Role::Tool));
    let mut wire = place.join(Mode::Window);
    assert_eq!(wire.role, Role::Tool);
    let id = Id::new().unwrap();
    let path = place.folder("a");
    for call in [
        Call::Watch,
        Call::Look,
        Call::Stop,
        Call::Add { path },
        Call::Remove { id },
        Call::Rename {
            id,
            name: "a".to_owned(),
        },
    ] {
        let denied = Err(Trouble::Refused(Refusal::Denied));
        assert_eq!(wire.ask(call), denied);
    }
    let Ok(Reply::Status(status)) = wire.ask(Call::Status) else {
        panic!();
    };
    assert_eq!((status.windows, status.projects), (1, 0));
    assert_eq!(status.pid, std::process::id().cast_signed());
    let again = wire.ask(Call::Hello { mode: Mode::Window });
    assert_eq!(again, Err(Trouble::Refused(Refusal::Invalid)));
    running.stop();
}

#[test]
fn another_program_is_turned_away() {
    let place = Place::new();
    let running = place.start_with(|_| None);
    let refused = Wire::connect(&place.0, Mode::Window).err();
    assert_eq!(refused, Some(Trouble::Refused(Refusal::Stranger)));
    running.stop();
    let log = fs::read_to_string(place.0.join(".kestrel/logs/daemon.log")).unwrap();
    assert!(log.contains("turned away: a different build"), "{log}");
}

#[test]
fn a_connection_must_say_hello_first_and_soon() {
    let place = Place::new();
    let running = place.start();
    let connect = || UnixStream::connect(socket(&place.0)).unwrap();
    let ends = |mut stream: UnixStream| {
        let (start, mut told) = (Instant::now(), String::new());
        let _ = stream.read_to_string(&mut told);
        (told, start.elapsed())
    };
    for call in [Call::Status, Call::Stop, Call::Watch] {
        let mut stream = connect();
        let line = request(rpc::Id::Int(1), &call);
        stream.write_all(line.as_bytes()).unwrap();
        assert!(ends(stream).0.contains("-32602"));
    }
    let mut long = connect();
    long.write_all(&[b'a'; 1_024]).unwrap();
    let (told, waited) = ends(long);
    assert!(told.is_empty() && waited < Duration::from_millis(250));
    let slow = connect();
    let mut drip = slow.try_clone().unwrap();
    let dripping = thread::spawn(move || {
        while drip.write_all(b"a").is_ok() {
            thread::sleep(Duration::from_millis(50));
        }
    });
    let (told, waited) = ends(slow);
    assert!(told.is_empty() && waited < Duration::from_millis(900));
    dripping.join().unwrap();
    running.stop();
}

#[test]
fn silent_connections_give_their_seats_back() {
    let place = Place::new();
    let running = place.start();
    let mut wire = place.join(Mode::Command);
    let silent: Vec<_> = (0..40)
        .map(|_| UnixStream::connect(socket(&place.0)).unwrap())
        .collect();
    assert!(matches!(wire.ask(Call::Status), Ok(Reply::Status(_))));
    assert!(Wire::connect(&place.0, Mode::Command).is_err());
    let until = Instant::now() + Duration::from_secs(5);
    while Wire::connect(&place.0, Mode::Command).is_err() {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(20));
    }
    drop(silent);
    running.stop();
}

#[test]
fn news_reaches_whoever_watches_and_a_deaf_one_is_cut_alone() {
    let place = Place::new();
    let project = |n: usize| {
        let (id, space) = (Id::new().unwrap(), Id::new().unwrap());
        let path = "p".repeat(900);
        format!(
            r#"{{"id":"{id}","name":"{n}","spaces":[{{"id":"{space}","name":"기본","path":"/{path}"}}]}}"#
        )
    };
    let projects: Vec<_> = (0..50).map(project).collect();
    let text = format!(r#"{{"version":1,"projects":[{}]}}"#, projects.join(","));
    place.saved(text.as_bytes());
    let running = place.start();
    let (mut deaf, mut busy) = (place.join(Mode::Window), place.join(Mode::Command));
    assert_eq!(list(&mut deaf).len(), 50);
    let id = list(&mut busy)[0].id;
    let windows = |wire: &mut Wire| match wire.ask(Call::Status) {
        Ok(Reply::Status(status)) => status.windows,
        other => panic!("{other:?}"),
    };
    assert_eq!(windows(&mut busy), 1);
    for n in 0..100 {
        let (name, asked) = (format!("이름 {n}"), Instant::now());
        assert_eq!(busy.ask(Call::Rename { id, name }), Ok(Reply::Done));
        assert!(asked.elapsed() < Duration::from_secs(1));
    }
    assert_eq!(windows(&mut busy), 0);
    assert_eq!(list(&mut busy)[0].name, "이름 99");
    running.stop();
}

#[test]
fn a_client_stops_the_daemon_and_everyone_hears_it() {
    let place = Place::new();
    let mut running = place.start();
    let mut window = place.join(Mode::Window);
    let caller = Caller::new(place.0.clone());
    assert_eq!(caller.stop(), Ok(()));
    let absent = Wire::connect(&place.0, Mode::Window).err();
    assert_eq!(absent, Some(Trouble::Absent));
    assert_eq!(window.ask(Call::Status), Err(Trouble::Broken));
    running.1.take().unwrap().join().unwrap().unwrap();
    assert_eq!(caller.stop(), Ok(()));
}

#[test]
fn a_long_log_is_turned_over() {
    let place = Place::new();
    place.start().stop();
    let log = place.0.join(".kestrel/logs/daemon.log");
    let long = "x".repeat(1 << 20);
    fs::write(&log, &long).unwrap();
    place.start().stop();
    assert_eq!(
        fs::read_to_string(log.with_extension("old.log")).unwrap(),
        long
    );
    assert!(fs::read_to_string(&log).unwrap().lines().count() == 2);
}

fn next(link: &Link) -> Happening {
    let waited = Duration::from_secs(5);
    link.happened.recv_timeout(waited).unwrap()
}

#[test]
fn a_window_follows_the_daemon_as_it_stops_and_starts() {
    let place = Place::new();
    let running = place.start();
    let link = Link::start(place.0.clone()).unwrap();
    let joined = [Happening::Tie(Tie::Joining), Happening::Tie(Tie::Joined)];
    assert_eq!([next(&link), next(&link)], joined);
    assert_eq!(next(&link), Happening::Overview(Overview::default()));
    let call = Call::Add {
        path: place.folder("a"),
    };
    link.tell(Step::Ask(call.clone()));
    let Happening::Overview(listed) = next(&link) else {
        panic!();
    };
    let id = listed.projects[0].id;
    let added = Happening::Answer(call, Ok(Reply::Added(id)));
    assert_eq!(next(&link), added);
    link.tell(Step::Look);
    thread::sleep(Duration::from_millis(400));
    running.stop();
    assert_eq!(next(&link), Happening::Tie(Tie::Apart));
    let quiet = link.happened.recv_timeout(Duration::from_millis(300));
    assert!(quiet.is_err(), "{quiet:?}");
    link.tell(Step::Look);
    assert_eq!(next(&link), Happening::Tie(Tie::Joining));
    assert_eq!(next(&link), Happening::Tie(Tie::Apart));
    assert_eq!(next(&link), Happening::Unreached);
    let call = Call::Remove { id };
    link.tell(Step::Ask(call.clone()));
    assert_eq!(next(&link), Happening::Tie(Tie::Joining));
    assert_eq!(next(&link), Happening::Tie(Tie::Apart));
    assert_eq!(next(&link), Happening::Unreached);
    assert_eq!(next(&link), Happening::Unsent(call.clone()));
    let running = place.start();
    link.tell(Step::Ask(call.clone()));
    assert_eq!([next(&link), next(&link)], joined);
    assert_eq!(next(&link), Happening::Overview(listed));
    assert_eq!(next(&link), Happening::Overview(Overview::default()));
    assert_eq!(next(&link), Happening::Answer(call, Ok(Reply::Done)));
    running.stop();
}

#[test]
fn a_silent_daemon_is_not_asked_without_end() {
    let place = Place::new();
    fs::create_dir_all(place.0.join(".kestrel/run")).unwrap();
    let listener = UnixListener::bind(socket(&place.0)).unwrap();
    let link = Link::start(place.0.clone()).unwrap();
    let (mut stream, _) = listener.accept().unwrap();
    let mut lines = Reader::new(stream.try_clone().unwrap(), MAX_REQUEST).unwrap();
    let empty = Reply::Overview(Overview::default());
    for reply in [Reply::Welcome(Role::App), empty] {
        let asked = lines.next_line().unwrap().unwrap();
        let (key, _) = read_request(&asked.bytes).unwrap();
        let line = answer(Some(key), &Ok(reply));
        stream.write_all(line.as_bytes()).unwrap();
    }
    assert_eq!(next(&link), Happening::Tie(Tie::Joining));
    assert_eq!(next(&link), Happening::Tie(Tie::Joined));
    assert_eq!(next(&link), Happening::Overview(Overview::default()));
    let call = Call::Remove {
        id: Id::new().unwrap(),
    };
    for _ in 0..1_000 {
        link.tell(Step::Ask(call.clone()));
        lines.next_line().unwrap().unwrap();
    }
    link.tell(Step::Ask(Call::Watch));
    assert_eq!(next(&link), Happening::Unsent(Call::Watch));
    drop((stream, lines));
    assert_eq!(next(&link), Happening::Tie(Tie::Apart));
    for _ in 0..1_000 {
        assert_eq!(next(&link), Happening::Unsent(call.clone()));
    }
    assert_eq!(next(&link), Happening::Unreached);
}

#[test]
fn a_connection_that_breaks_is_made_again_only_after_it_had_settled() {
    let place = Place::new();
    fs::create_dir_all(place.0.join(".kestrel/run")).unwrap();
    let listener = UnixListener::bind(socket(&place.0)).unwrap();
    let serve = |replies: &[Reply], rest: u64| {
        let (mut stream, _) = listener.accept().unwrap();
        let lines = stream.try_clone().unwrap();
        let mut lines = Reader::new(lines, MAX_REQUEST).unwrap();
        let mut asked = || lines.next_line().unwrap().unwrap();
        for reply in replies {
            let (key, _) = read_request(&asked().bytes).unwrap();
            let line = answer(Some(key), &Ok(reply.clone()));
            stream.write_all(line.as_bytes()).unwrap();
        }
        if replies.len() < 2 {
            asked();
        }
        thread::sleep(Duration::from_millis(rest));
    };
    let link = Link::start(place.0.clone()).unwrap();
    let welcome = Reply::Welcome(Role::App);
    serve(
        &[welcome.clone(), Reply::Overview(Overview::default())],
        400,
    );
    serve(&[welcome], 0);
    let joined = [Happening::Tie(Tie::Joining), Happening::Tie(Tie::Joined)];
    let apart = || Happening::Tie(Tie::Apart);
    assert_eq!([next(&link), next(&link)], joined);
    assert_eq!(next(&link), Happening::Overview(Overview::default()));
    assert_eq!(next(&link), apart());
    assert_eq!([next(&link), next(&link)], joined);
    assert_eq!(next(&link), apart());
    assert_eq!(next(&link), Happening::Unsent(Call::Watch));
    assert_eq!(next(&link), Happening::Unreached);
    let quiet = link.happened.recv_timeout(Duration::from_millis(600));
    assert!(quiet.is_err(), "{quiet:?}");
}
