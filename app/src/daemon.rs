mod door;
mod ghostty;
mod git;
mod log;
mod mask;
mod role;
mod store;
mod terminals;
#[cfg(test)]
mod tests;

use crate::state::{ROOT, private};
use ghostty::{Job, Spot};
use git::{Found, Git, Work};
use kestrel_base::id::Id as Key;
use kestrel_json::rpc::Id;
use kestrel_proto::{Call, Mode, News, Overview, Refusal, Reply, Role, Status, answer, notice};
use kestrel_sys::{
    fs::Dir,
    lock::LockFile,
    peer::{Peer, own_code},
    poll::{PollItem, poll},
    process::Signal,
    signal::SignalPipe,
};
use log::Log;
pub(crate) use log::path as log_path;
use std::collections::BTreeMap;
use std::fs::{Permissions, set_permissions};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use store::Store;
use terminals::Terminals;

pub(crate) use log::file as log_file;
pub(crate) use mask::{HIDDEN, mask};

const LOCK: &str = "kestreld.lock";
const SOCKET: &str = "kestreld.sock";
const QUEUE: usize = 64;
const ERRANDS: usize = 8;
const MAX_WORKING: usize = 4;
const FAREWELL: Duration = Duration::from_secs(3);
const HANDOVER: Duration = Duration::from_secs(4);
const REST: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
const RETRY: Duration = Duration::from_millis(20);
const PACE: Duration = Duration::from_millis(500);

type Failure = &'static str;
type Judge = Arc<dyn Fn(&Peer, Mode) -> Option<Role> + Send + Sync>;
type Hand = Box<dyn FnMut(&Job) -> Result<Option<Spot>, Refusal> + Send>;

struct Errand {
    from: u64,
    key: Id,
    terminal: Key,
    job: Job,
}

struct Member {
    pid: i32,
    mode: Mode,
    role: Role,
    watching: bool,
    outbox: SyncSender<Arc<str>>,
}

enum Event {
    Joined(u64, Id, Member),
    Called(u64, Id, Result<Call, Refusal>),
    Done(Errand, Result<Option<Spot>, Refusal>),
    Worked(u64, Id, Result<Found, Refusal>),
    Left(u64),
    Turned(Refusal),
    Stop,
}

struct Daemon {
    store: Store,
    terminals: Terminals,
    errands: SyncSender<Errand>,
    git: Git,
    tell: SyncSender<Event>,
    working: usize,
    log: Log,
    started: u64,
    looked: Instant,
    members: BTreeMap<u64, Member>,
    shown: Overview,
}

pub(crate) fn socket(home: &Path) -> PathBuf {
    home.join(ROOT).join("run").join(SOCKET)
}

pub(crate) fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |since| since.as_millis() as u64)
}

pub(crate) fn run(home: &Path) -> Result<(), Failure> {
    let own = own_code().map_err(|_| "cannot read its own signature")?;
    let pipe = SignalPipe::install(&[Signal::Term, Signal::Int, Signal::Hup]);
    let pipe = pipe.map_err(|_| "cannot wait for signals")?;
    let (tell, events) = sync_channel(QUEUE);
    let signalled = tell.clone();
    let waiting = thread::Builder::new().name("signals".to_owned());
    let waiting = waiting.spawn(move || {
        while !pipe.take(Signal::Term) && !pipe.take(Signal::Int) {
            let mut items = [PollItem::new(pipe.fd(), true, false)];
            if poll(&mut items, None).is_err() || pipe.clear_wake().is_err() {
                break;
            }
        }
        let _ = signalled.send(Event::Stop);
    });
    waiting.map_err(|_| "cannot start a thread")?;
    let judge = move |peer: &Peer, mode| role::judge(peer, mode, &own);
    let hand = Box::new(ghostty::perform);
    serve(home, Arc::new(judge), hand, tell, &events)
}

fn employ(mut hand: Hand, tell: SyncSender<Event>) -> std::io::Result<SyncSender<Errand>> {
    let (errands, asked) = sync_channel::<Errand>(ERRANDS);
    let builder = thread::Builder::new().name("ghostty".to_owned());
    builder.spawn(move || {
        for errand in asked {
            let result = hand(&errand.job);
            if tell.send(Event::Done(errand, result)).is_err() {
                break;
            }
        }
    })?;
    Ok(errands)
}

fn succeed(home: &Path, run: &Dir) -> Result<LockFile, Failure> {
    let start = Instant::now();
    loop {
        let lock = LockFile::try_exclusive(run, Path::new(LOCK)).map_err(|_| "cannot lock")?;
        if let Some(lock) = lock {
            return Ok(lock);
        }
        let taken = UnixStream::connect(socket(home)).is_ok();
        if taken || start.elapsed() >= HANDOVER {
            return Err("already running");
        }
        thread::sleep(RETRY);
    }
}

fn serve(
    home: &Path,
    judge: Judge,
    hand: Hand,
    tell: SyncSender<Event>,
    events: &Receiver<Event>,
) -> Result<(), Failure> {
    let folder = |name| private(home, name).map_err(|_| "cannot use ~/.kestrel privately");
    let (run, state, own) = (folder("run")?, folder("state")?, folder("state")?);
    let _lock = succeed(home, &run)?;
    let log = Log::open(home).ok_or("cannot write its log")?;
    let _ = run.remove_file(Path::new(SOCKET));
    let path = socket(home);
    let listener = UnixListener::bind(&path).map_err(|_| "cannot open its socket")?;
    set_permissions(&path, Permissions::from_mode(0o600)).map_err(|_| "cannot open its socket")?;
    let errands = employ(hand, tell.clone()).map_err(|_| "cannot start a thread")?;
    door::open(listener, judge, tell.clone()).map_err(|_| "cannot start a thread")?;
    let mut daemon = Daemon {
        store: Store::open(home, state),
        terminals: Terminals::open(own),
        errands,
        git: Git::new(home),
        tell,
        working: 0,
        log,
        started: now(),
        looked: Instant::now(),
        members: BTreeMap::new(),
        shown: Overview::default(),
    };
    daemon.log.note(format_args!("started"));
    daemon.serve(events);
    daemon.close(events);
    let _ = run.remove_file(Path::new(SOCKET));
    daemon.log.note(format_args!("stopped"));
    Ok(())
}

impl Daemon {
    fn serve(&mut self, events: &Receiver<Event>) {
        loop {
            let busy = self.terminals.is_opening() || self.working > 0;
            let alone = self.members.is_empty() && !busy;
            let rest = match alone {
                true => REST,
                false if self.terminals.is_live() => PACE,
                false => Duration::MAX,
            };
            match events.recv_timeout(rest) {
                Ok(event) => {
                    if self.take(event) {
                        return;
                    }
                }
                Err(RecvTimeoutError::Timeout) if !alone => {}
                Err(_) => return,
            }
            if self.looked.elapsed() >= PACE {
                self.terminals.look(now());
                self.looked = Instant::now();
                self.publish();
            }
        }
    }

    fn take(&mut self, event: Event) -> bool {
        match event {
            Event::Joined(id, key, member) => {
                let (mode, role) = (member.mode, member.role);
                self.log.note(format_args!("joined {id} {mode:?} {role:?}"));
                self.members.insert(id, member);
                self.send(id, answer(Some(key), &Ok(Reply::Welcome(role))).into());
            }
            Event::Called(from, key, call) => {
                let stop = matches!(call, Ok(Call::Stop));
                let result = self.answer(from, &key, call);
                self.publish();
                if let Some(result) = result.transpose() {
                    self.send(from, answer(Some(key), &result).into());
                    return stop && result.is_ok();
                }
            }
            Event::Done(errand, result) => self.done(errand, result),
            Event::Worked(from, key, result) => self.worked(from, key, result),
            Event::Left(id) => self.leave(id),
            Event::Turned(refusal) => self.log.note(format_args!("turned away: {refusal}")),
            Event::Stop => return true,
        }
        false
    }

    fn done(&mut self, errand: Errand, result: Result<Option<Spot>, Refusal>) {
        let opens = matches!(errand.job, Job::Open { .. });
        let result = match result {
            Ok(spot) if opens => {
                self.terminals.placed(errand.terminal, spot, now());
                Ok(Reply::Added(errand.terminal))
            }
            Ok(_) => Ok(Reply::Done),
            Err(refusal) => {
                self.log.note(format_args!("ghostty: {refusal}"));
                if opens {
                    self.terminals.drop_unopened(errand.terminal);
                }
                Err(refusal)
            }
        };
        self.publish();
        self.send(errand.from, answer(Some(errand.key), &result).into());
    }

    fn errand(&mut self, from: u64, key: &Id, terminal: Key, job: Job) -> Result<(), Refusal> {
        let errand = Errand {
            from,
            key: key.clone(),
            terminal,
            job,
        };
        let sent = self.errands.try_send(errand);
        sent.map_err(|_| Refusal::Full)
    }

    fn work(&mut self, from: u64, key: &Id, work: Work) -> Result<(), Refusal> {
        if self.working >= MAX_WORKING {
            return Err(Refusal::Full);
        }
        let (git, tell, key) = (self.git.clone(), self.tell.clone(), key.clone());
        let builder = thread::Builder::new().name("git".to_owned());
        let started = builder.spawn(move || {
            let result = git.perform(work);
            let _ = tell.send(Event::Worked(from, key, result));
        });
        started.map_err(|_| Refusal::Failed)?;
        self.working += 1;
        Ok(())
    }

    fn worked(&mut self, from: u64, key: Id, result: Result<Found, Refusal>) {
        self.working -= 1;
        let result = result.and_then(|found| match found {
            Found::Branches(project, branches) => {
                let unopened = self.store.unopened(project, branches)?;
                Ok(Reply::Branches(unopened))
            }
            Found::Space {
                project,
                name,
                path,
            } => self.store.join(project, &name, &path).map(Reply::Added),
            Found::Project(path) => self.store.add(&path).map(Reply::Added),
        });
        if let Err(refusal) = &result {
            self.log.note(format_args!("git: {refusal}"));
        }
        self.publish();
        self.send(from, answer(Some(key), &result).into());
    }

    fn close(&mut self, events: &Receiver<Event>) {
        self.git.halt();
        let until = Instant::now() + FAREWELL;
        let farewell: Arc<str> = notice(&News::Stopping).into();
        let mut waiting: Vec<u64> = self.members.keys().copied().collect();
        for id in &waiting {
            self.send(*id, farewell.clone());
        }
        self.members.clear();
        while !waiting.is_empty() || self.working > 0 {
            match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Event::Left(id)) => waiting.retain(|each| *each != id),
                Ok(Event::Worked(..)) => self.working -= 1,
                Ok(_) => {}
                Err(_) => return,
            }
        }
    }

    fn leave(&mut self, id: u64) {
        if self.members.remove(&id).is_some() {
            self.log.note(format_args!("left {id}"));
        }
    }

    fn send(&mut self, to: u64, line: Arc<str>) {
        let member = self.members.get(&to);
        if member.is_some_and(|member| member.outbox.try_send(line).is_err()) {
            self.leave(to);
        }
    }

    fn publish(&mut self) {
        if !self.terminals.save() {
            self.log.note(format_args!("terminals are not saved"));
        }
        let same = self.shown.projects == self.store.projects()
            && self.terminals.all().eq(&self.shown.terminals);
        if same {
            return;
        }
        self.shown = Overview {
            projects: self.store.projects().to_vec(),
            terminals: self.terminals.all().cloned().collect(),
            ..Overview::default()
        };
        let line: Arc<str> = notice(&News::Overview(self.shown.clone())).into();
        let watching = self.members.iter().filter(|(_, member)| member.watching);
        for id in watching.map(|(id, _)| *id).collect::<Vec<_>>() {
            self.send(id, line.clone());
        }
    }

    fn answer(
        &mut self,
        from: u64,
        key: &Id,
        call: Result<Call, Refusal>,
    ) -> Result<Option<Reply>, Refusal> {
        let (call, member) = (call?, self.members.get(&from));
        let (role, pid) = member.map_or((Role::Tool, 0), |member| (member.role, member.pid));
        if !call.allows(role) {
            let method = call.method();
            self.log.note(format_args!("denied {from} {method}"));
            return Err(Refusal::Denied);
        }
        Ok(Some(match call {
            Call::Hello { .. } => return Err(Refusal::Invalid),
            Call::Status => {
                let modes = self.members.values().map(|member| member.mode);
                Reply::Status(Status {
                    pid: std::process::id().cast_signed(),
                    started: self.started,
                    windows: modes.filter(|mode| *mode == Mode::Window).count() as u64,
                    projects: self.store.projects().len() as u64,
                })
            }
            Call::Stop => Reply::Done,
            Call::Watch => {
                self.store.look();
                self.publish();
                if let Some(member) = self.members.get_mut(&from) {
                    member.watching = true;
                }
                Reply::Overview(self.shown.clone())
            }
            Call::Look => {
                self.store.look();
                Reply::Done
            }
            Call::Add { path } => Reply::Added(self.store.add(&path)?),
            Call::Rename { id, name } => {
                self.store.rename(id, name)?;
                Reply::Done
            }
            Call::Remove { id } => {
                self.store.remove(id)?;
                let store = &self.store;
                self.terminals.keep(|space| store.space(space).is_some());
                Reply::Done
            }
            Call::Clone { repository, path } => {
                self.store.room(None)?;
                let work = Work::Clone { repository, path };
                return self.work(from, key, work).map(|()| None);
            }
            Call::Branches { project } => {
                let folder = self.store.folder(project)?;
                let work = Work::List { project, folder };
                return self.work(from, key, work).map(|()| None);
            }
            Call::Make { project, source } => {
                let folder = self.store.folder(project)?;
                self.store.room(Some(project))?;
                let work = Work::Make {
                    project,
                    folder,
                    source,
                };
                return self.work(from, key, work).map(|()| None);
            }
            Call::Archive { id, archived } => {
                self.store.archive(id, archived)?;
                Reply::Done
            }
            Call::Open { space, command } => {
                let (space, family) = self.store.space(space).ok_or(Refusal::Missing)?;
                Dir::open(Path::new(&space.path)).map_err(|_| Refusal::Unusable)?;
                let (id, job) = self.terminals.plan(space, family, command, now())?;
                let sent = self.errand(from, key, id, job);
                if sent.is_err() {
                    self.terminals.drop_unopened(id);
                }
                return sent.map(|()| None);
            }
            Call::Show { id } => {
                let job = self.terminals.show(id)?;
                return self.errand(from, key, id, job).map(|()| None);
            }
            Call::Begin { id } => {
                let (space, command) = self.terminals.begin(id, pid, now())?;
                let (space, _) = self.store.space(space).ok_or(Refusal::Missing)?;
                Reply::Begun {
                    folder: space.path.clone(),
                    command,
                }
            }
            Call::Finish { id, code } => {
                self.terminals.finish(id, pid, code, now())?;
                Reply::Done
            }
            _ => return Err(Refusal::Unknown),
        }))
    }
}
