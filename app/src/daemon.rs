mod door;
mod log;
mod role;
mod store;
#[cfg(test)]
mod tests;

use crate::state::{ROOT, private};
use kestrel_json::rpc::Id;
use kestrel_proto::{Call, Mode, News, Project, Refusal, Reply, Role, Status, answer, notice};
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
    mpsc::{Receiver, SyncSender, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use store::Store;

pub(crate) use log::file as log_file;

const LOCK: &str = "kestreld.lock";
const SOCKET: &str = "kestreld.sock";
const QUEUE: usize = 64;
const FAREWELL: Duration = Duration::from_secs(3);
const HANDOVER: Duration = Duration::from_secs(4);
const REST: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
const RETRY: Duration = Duration::from_millis(20);

type Failure = &'static str;
type Judge = Arc<dyn Fn(&Peer, Mode) -> Option<Role> + Send + Sync>;

struct Member {
    mode: Mode,
    role: Role,
    watching: bool,
    outbox: SyncSender<Arc<str>>,
}

enum Event {
    Joined(u64, Id, Member),
    Called(u64, Id, Result<Call, Refusal>),
    Left(u64),
    Turned(Refusal),
    Stop,
}

struct Daemon {
    store: Store,
    log: Log,
    started: u64,
    members: BTreeMap<u64, Member>,
    shown: Vec<Project>,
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
    serve(home, Arc::new(judge), tell, &events)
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
    tell: SyncSender<Event>,
    events: &Receiver<Event>,
) -> Result<(), Failure> {
    let folder = |name| private(home, name).map_err(|_| "cannot use ~/.kestrel privately");
    let (run, state) = (folder("run")?, folder("state")?);
    let _lock = succeed(home, &run)?;
    let log = Log::open(home).ok_or("cannot write its log")?;
    let _ = run.remove_file(Path::new(SOCKET));
    let path = socket(home);
    let listener = UnixListener::bind(&path).map_err(|_| "cannot open its socket")?;
    set_permissions(&path, Permissions::from_mode(0o600)).map_err(|_| "cannot open its socket")?;
    door::open(listener, judge, tell).map_err(|_| "cannot start a thread")?;
    let mut daemon = Daemon {
        store: Store::open(home, state),
        log,
        started: now(),
        members: BTreeMap::new(),
        shown: Vec::new(),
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
            let alone = self.members.is_empty();
            let rest = if alone { REST } else { Duration::MAX };
            let Ok(event) = events.recv_timeout(rest) else {
                return;
            };
            match event {
                Event::Joined(id, key, member) => {
                    let (mode, role) = (member.mode, member.role);
                    self.log.note(format_args!("joined {id} {mode:?} {role:?}"));
                    self.members.insert(id, member);
                    self.send(id, answer(Some(key), &Ok(Reply::Welcome(role))).into());
                }
                Event::Called(from, key, call) => {
                    let stop = matches!(call, Ok(Call::Stop));
                    let result = self.answer(from, call);
                    self.publish();
                    self.send(from, answer(Some(key), &result).into());
                    if stop && result.is_ok() {
                        return;
                    }
                }
                Event::Left(id) => self.leave(id),
                Event::Turned(refusal) => self.log.note(format_args!("turned away: {refusal}")),
                Event::Stop => return,
            }
        }
    }

    fn close(&mut self, events: &Receiver<Event>) {
        let until = Instant::now() + FAREWELL;
        let farewell: Arc<str> = notice(&News::Stopping).into();
        let mut waiting: Vec<u64> = self.members.keys().copied().collect();
        for id in &waiting {
            self.send(*id, farewell.clone());
        }
        self.members.clear();
        while !waiting.is_empty() {
            match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Event::Left(id)) => waiting.retain(|each| *each != id),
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
        if self.shown == self.store.projects() {
            return;
        }
        self.shown = self.store.projects().to_vec();
        let line: Arc<str> = notice(&News::Overview(self.shown.clone())).into();
        let watching = self.members.iter().filter(|(_, member)| member.watching);
        for id in watching.map(|(id, _)| *id).collect::<Vec<_>>() {
            self.send(id, line.clone());
        }
    }

    fn answer(&mut self, from: u64, call: Result<Call, Refusal>) -> Result<Reply, Refusal> {
        let (call, member) = (call?, self.members.get(&from));
        let role = member.map_or(Role::Tool, |member| member.role);
        if !call.allows(role) {
            let method = call.method();
            self.log.note(format_args!("denied {from} {method}"));
            return Err(Refusal::Denied);
        }
        Ok(match call {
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
                Reply::Done
            }
        })
    }
}
