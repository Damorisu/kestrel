mod adopt;
mod agent;
mod agents;
mod audit;
mod door;
mod excerpt;
mod fence;
mod ghostty;
mod git;
mod guard;
mod journal;
mod ledger;
mod log;
mod organized;
mod profiles;
mod role;
mod schedules;
mod scripts;
mod secret;
mod session;
pub(crate) use secret::is_secret;
mod store;
mod terminals;
#[cfg(test)]
mod tests;

use crate::state::{ROOT, private};
use crate::turn::Turn;
use agents::{Agents, Order, masked_ask};
use excerpt::Words;
use ghostty::{Job, Spot};
use git::{Found, Git, Work};
use kestrel_base::id::Id as Key;
use kestrel_json::rpc::Id;
use kestrel_proto::{
    Agent, Ask, Call, Checkup, Condition, Judge as Judged, Mode, News, Overview, Refusal, Reply,
    Role, Scripts, Service, Session, Status, Watch, answer, notice,
};
use kestrel_sys::{
    apple::{ask_for_notices, notify},
    fs::Dir,
    lock::LockFile,
    peer::{Peer, own_code},
    poll::{PollItem, poll},
    process::Signal,
    signal::SignalPipe,
};
use log::Log;
pub(crate) use log::path as log_path;
use profiles::{Profiles, is_sound};
use std::collections::{BTreeMap, HashSet};
use std::fs::{Permissions, set_permissions};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use store::Store;
use terminals::{Begun, Launch, Task, Terminals};

pub(crate) use agent::locate;
pub(crate) use log::file as log_file;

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
const BEAT: Duration = Duration::from_millis(30);

type Failure = &'static str;
type Judge = Arc<dyn Fn(&Peer, Mode) -> Option<Role> + Send + Sync>;
type Occupied = Arc<AtomicBool>;
type Hand = Box<dyn FnMut(&Job) -> Result<Option<Spot>, Refusal> + Send>;
type Herald = Box<dyn FnMut(Cry) -> bool + Send>;

enum Cry {
    Ready,
    Turned {
        agent: Key,
        told: &'static str,
        title: String,
    },
}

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
    following: HashSet<Key>,
    outbox: SyncSender<Arc<str>>,
}

enum Then {
    List,
    Trust(String),
    Launch(String, String),
    Again(Key),
}

enum Outcome {
    Git(Result<Found, Refusal>),
    Sessions(Key, Vec<Session>),
    Scripts(Key, Result<scripts::Found, Refusal>, Then),
}

enum Event {
    #[cfg(test)]
    Clock(Option<u64>),
    Joined(u64, Id, Member),
    Called(u64, Id, Result<Call, Refusal>),
    Done(Errand, Result<Option<Spot>, Refusal>),
    Worked(u64, Id, Outcome),
    Agent(Key, u64, agent::Told),
    Outside((Key, u64, u64), agent::Told),
    Checked(Checkup),
    Entered(u64, (Checkup, bool)),
    Left(u64),
    Turned(Refusal, i32),
    Note(u64, Result<crate::note::tools::Outcome, &'static str>),
    Journaled(Key, Option<journal::Entry>),
    Stop,
}

struct Daemon {
    store: Store,
    profiles: Profiles,
    schedules: schedules::Schedules,
    terminals: Terminals,
    trusts: scripts::Trusts,
    agents: Agents,
    occupied: Occupied,
    errands: SyncSender<Errand>,
    herald: Herald,
    git: Git,
    tell: SyncSender<Event>,
    working: usize,
    found: Option<(Key, Vec<Session>)>,
    log: Log,
    started: u64,
    looked: Instant,
    told: Instant,
    members: BTreeMap<u64, Member>,
    shown: Overview,
}

pub(crate) fn socket(home: &Path) -> PathBuf {
    home.join(ROOT).join("run").join(SOCKET)
}

#[cfg(test)]
thread_local! {
    static CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn now() -> u64 {
    #[cfg(test)]
    if let Some(at) = CLOCK.get() {
        return at;
    }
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
    let (hand, herald) = (Box::new(ghostty::perform), Box::new(cry_out));
    serve(home, Arc::new(judge), (hand, herald), tell, &events)
}

fn cry_out(cry: Cry) -> bool {
    let sent = match cry {
        Cry::Ready => ask_for_notices(),
        Cry::Turned { agent, told, title } => notify(&agent.to_string(), told, &title),
    };
    sent.is_ok()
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
    (hand, herald): (Hand, Herald),
    tell: SyncSender<Event>,
    events: &Receiver<Event>,
) -> Result<(), Failure> {
    let folder = |name| private(home, name).map_err(|_| "cannot use ~/.kestrel privately");
    let (run, state, own) = (folder("run")?, folder("state")?, folder("state")?);
    let (agents, audit) = (folder(agents::FOLDER)?, folder(audit::FOLDER)?);
    let states = [folder("state")?, folder("state")?, folder("state")?];
    let root = Dir::open(&home.join(ROOT)).map_err(|_| "cannot use ~/.kestrel privately")?;
    let _lock = succeed(home, &run)?;
    let log = Log::open(home).ok_or("cannot write its log")?;
    let _ = run.remove_file(Path::new(SOCKET));
    let path = socket(home);
    let listener = UnixListener::bind(&path).map_err(|_| "cannot open its socket")?;
    set_permissions(&path, Permissions::from_mode(0o600)).map_err(|_| "cannot open its socket")?;
    let errands = employ(hand, tell.clone()).map_err(|_| "cannot start a thread")?;
    let occupied = Occupied::default();
    let seen = occupied.clone();
    door::open(listener, judge, seen, tell.clone()).map_err(|_| "cannot start a thread")?;
    let store = Store::open(home, state);
    let is_known = |space| store.space(space).is_some();
    let git = Git::new(home);
    let folders = (agents, audit, states);
    let agents = Agents::open(home, folders, git.clone(), tell.clone(), is_known);
    let mut daemon = Daemon {
        store,
        schedules: schedules::Schedules::open(folder("state")?, now()),
        profiles: Profiles::open(home, root),
        terminals: Terminals::open(own),
        trusts: scripts::Trusts::open(folder("state")?),
        agents,
        occupied,
        errands,
        herald,
        git,
        tell,
        working: 0,
        found: None,
        log,
        started: now(),
        looked: Instant::now(),
        told: Instant::now(),
        members: BTreeMap::new(),
        shown: Overview::default(),
    };
    daemon.log.note(format_args!("started"));
    daemon.publish();
    daemon.serve(events);
    daemon.close(events);
    let _ = run.remove_file(Path::new(SOCKET));
    daemon.log.note(format_args!("stopped"));
    Ok(())
}

impl Daemon {
    fn serve(&mut self, events: &Receiver<Event>) {
        loop {
            #[cfg(test)]
            let automatic = CLOCK.get().is_none();
            #[cfg(not(test))]
            let automatic = true;
            let busy = self.schedules.active() > 0
                || self.terminals.is_opening()
                || self.working > 0
                || self.agents.is_live()
                || self.agents.tools.is_gathering()
                || self.agents.is_noting();
            let alone = self.members.is_empty() && !busy;
            let rest = match alone {
                true => REST,
                false if self.agents.has_fresh() => BEAT,
                false if self.terminals.is_live() || self.agents.is_live() => PACE,
                false if self.is_stale() => PACE,
                false => Duration::MAX,
            };
            let rest = if automatic {
                rest.min(self.schedules.rest(now()))
            } else {
                rest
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
            self.agents.sweep(now());
            self.agents.tend_notes(now());
            self.agents.journal(&self.store);
            for (from, key, reply) in std::mem::take(&mut self.agents.tools.finished) {
                if let Ok(Reply::Added(_)) = reply {
                    self.cry(Cry::Ready);
                }
                if from == schedules::TIMER {
                    self.gathered(&key, reply, now());
                    self.publish();
                } else {
                    self.send(from, answer(Some(key), &reply).into());
                }
            }
            if automatic && self.schedules.rest(now()).is_zero() {
                self.tick_schedules(now());
                self.publish();
            }
            if automatic && self.looked.elapsed() >= PACE {
                self.terminals.look(now());
                self.agents.look(now());
                self.looked = Instant::now();
                self.publish();
            } else if self.agents.has_fresh() && self.told.elapsed() >= BEAT {
                if self.is_pressing() {
                    self.publish();
                } else {
                    self.pass_on();
                }
            }
        }
    }

    fn take(&mut self, event: Event) -> bool {
        match event {
            #[cfg(test)]
            Event::Clock(at) => {
                CLOCK.set(at);
                self.agents.look(now());
                self.tick_schedules(now());
                self.publish();
            }
            Event::Joined(id, key, mut member) => {
                if member.mode == Mode::Tools {
                    let Some((_, grant)) = self.agents.owner(member.pid) else {
                        self.agents.refused(member.pid);
                        let _ = member
                            .outbox
                            .try_send(answer(Some(key), &Err(Refusal::Denied)).into());
                        return false;
                    };
                    member.role = Role::Tool;
                    self.members.insert(id, member);
                    self.send(id, answer(Some(key), &Ok(Reply::Tools(grant))).into());
                    return false;
                }
                if role::is_below(member.pid, &self.terminals.helpers()) {
                    member.role = Role::Tool;
                }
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
            Event::Agent(id, run, told) => self.agents.hear(id, run, told, now()),
            Event::Outside(whose, told) => self.agents.overhear(whose, told, now()),
            Event::Checked(checkup) => {
                self.agents.checked(checkup);
                self.publish();
            }
            Event::Entered(run, found) => {
                self.agents.entered(run, found);
                self.publish();
            }
            Event::Left(id) => self.leave(id),
            Event::Turned(refusal, pid) => {
                self.agents.refused(pid);
                self.log.note(format_args!("turned away: {refusal}"))
            }
            Event::Note(ticket, result) => {
                self.agents.completed(ticket, result, now());
                self.publish();
            }
            Event::Journaled(agent, entry) => {
                if entry.is_none() {
                    self.log
                        .note(format_args!("a session note was not written"));
                }
                self.agents.journaled(agent, entry);
                self.publish();
            }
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
        let git = self.git.clone();
        self.aside(from, key, move || Outcome::Git(git.perform(work)))
    }

    fn aside(
        &mut self,
        from: u64,
        key: &Id,
        job: impl FnOnce() -> Outcome + Send + 'static,
    ) -> Result<(), Refusal> {
        if self.working >= MAX_WORKING {
            return Err(Refusal::Full);
        }
        let (tell, key) = (self.tell.clone(), key.clone());
        let builder = thread::Builder::new().name("work".to_owned());
        let started = builder.spawn(move || {
            let _ = tell.send(Event::Worked(from, key, job()));
        });
        started.map_err(|_| Refusal::Failed)?;
        self.working += 1;
        Ok(())
    }

    fn worked(&mut self, from: u64, key: Id, result: Outcome) {
        self.working -= 1;
        let result = match result {
            Outcome::Scripts(space, found, then) => found
                .inspect_err(|why| self.log.note(format_args!("scripts: {why}")))
                .and_then(|found| self.scripted((from, &key), space, found, then))
                .transpose(),
            Outcome::Sessions(space, found) => {
                let found = self.agents.strangers(found);
                self.found = Some((space, found.clone()));
                Some(Ok(Reply::Sessions(found)))
            }
            Outcome::Git(found) => Some(
                found
                    .and_then(|found| match found {
                        Found::Branches(project, branches) => {
                            self.store.unopened(project, branches).map(Reply::Branches)
                        }
                        Found::Space {
                            project,
                            name,
                            path,
                        } => self.store.join(project, &name, &path).map(Reply::Added),
                        Found::Project(path) => self.store.add(&path).map(Reply::Added),
                    })
                    .inspect_err(|why| self.log.note(format_args!("git: {why}"))),
            ),
        };
        self.publish();
        if let Some(result) = result {
            self.send(from, answer(Some(key), &result).into());
        }
    }

    fn script(
        &mut self,
        from: u64,
        key: &Id,
        space: Key,
        then: Then,
    ) -> Result<Option<Reply>, Refusal> {
        let (home, folder) = (self.agents.home.clone(), self.place(space)?);
        let read = move || Outcome::Scripts(space, scripts::read(&home, Path::new(&folder)), then);
        self.aside(from, key, read).map(|()| None)
    }

    fn scripted(
        &mut self,
        (from, key): (u64, &Id),
        space: Key,
        found: scripts::Found,
        then: Then,
    ) -> Result<Option<Reply>, Refusal> {
        let project = self.store.project_of(space).ok_or(Refusal::Missing)?;
        let Some((all, digest)) = found else {
            return match then {
                Then::List => Ok(Some(Reply::Scripts(None))),
                _ => Err(Refusal::Missing),
            };
        };
        let trusted = self.trusts.has(project, &digest);
        let (name, seen) = match then {
            Then::List => {
                return Ok(Some(Reply::Scripts(Some(Scripts {
                    space,
                    digest,
                    trusted,
                    all,
                }))));
            }
            Then::Trust(seen) => {
                (seen == digest).then_some(()).ok_or(Refusal::Untrusted)?;
                let written = audit::trusted(&self.agents.audit, project, &digest, now());
                written.ok_or(Refusal::Unsaved)?;
                self.trusts.add(project, &digest)?;
                return Ok(Some(Reply::Done));
            }
            Then::Again(id) => {
                trusted.then_some(()).ok_or(Refusal::Untrusted)?;
                self.terminals.again(id, &digest)?;
                return Ok(Some(Reply::Done));
            }
            Then::Launch(name, seen) => (name, seen),
        };
        let trusted = trusted && seen == digest;
        trusted.then_some(()).ok_or(Refusal::Untrusted)?;
        if let Some(id) = self.terminals.serving(space, &name) {
            return Err(Refusal::Taken(id));
        }
        let script = all.into_iter().find(|one| one.name == name);
        let script = script.ok_or(Refusal::Missing)?;
        let taken = self.terminals.ports();
        let wants = script.watch.variable.is_some();
        let port = wants.then(|| scripts::free_port(&taken).ok_or(Refusal::Unopened));
        let port = port.transpose()?;
        let service = Service {
            part: script.part,
            name,
            port,
            healthy: None,
            restarts: 0,
        };
        let words = script.command.into_iter().skip(1);
        let program = [script.program].into_iter().chain(words).collect();
        let watch = Watch {
            port,
            ..script.watch
        };
        let task = Task {
            script: Some(Launch {
                service,
                program,
                watch,
                digest,
            }),
            ..Task::default()
        };
        let (space, family) = self.store.space(space).ok_or(Refusal::Missing)?;
        let (id, job) = self.terminals.plan(space, family, task, now())?;
        let sent = self.errand(from, key, id, job);
        if sent.is_err() {
            self.terminals.drop_unopened(id);
        }
        sent.map(|()| None)
    }

    fn close(&mut self, events: &Receiver<Event>) {
        self.git.halt();
        self.agents.close(now());
        let until = Instant::now() + FAREWELL;
        let farewell: Arc<str> = notice(&News::Stopping).into();
        let mut waiting: Vec<u64> = self.members.keys().copied().collect();
        for id in &waiting {
            self.send(*id, farewell.clone());
        }
        self.members.clear();
        loop {
            self.agents.journal(&self.store);
            let left = !waiting.is_empty() || self.working > 0;
            if !(left || self.agents.is_live() || self.agents.is_noting()) {
                break;
            }
            match events.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(Event::Left(id)) => waiting.retain(|each| *each != id),
                Ok(Event::Worked(..)) => self.working -= 1,
                Ok(Event::Agent(id, run, told)) => self.agents.hear(id, run, told, now()),
                Ok(Event::Outside(whose, told)) => self.agents.overhear(whose, told, now()),
                Ok(Event::Journaled(agent, entry)) => self.agents.journaled(agent, entry),
                Ok(_) => {}
                Err(_) => break,
            }
        }
        self.agents.kill();
        self.agents.save();
    }

    fn leave(&mut self, id: u64) {
        if self.members.remove(&id).is_some() {
            self.agents
                .cancel_tools(|c| c.from == id, "취소했습니다", now());
            self.log.note(format_args!("left {id}"));
        }
    }

    fn send(&mut self, to: u64, line: Arc<str>) {
        let member = self.members.get(&to);
        if member.is_some_and(|member| member.outbox.try_send(line).is_err()) {
            self.leave(to);
        }
    }

    fn cry(&mut self, cry: Cry) {
        if !(self.herald)(cry) {
            self.log.note(format_args!("a notice was not sent"));
        }
    }

    fn cry_turns(&mut self) {
        let agents = self.agents.all().filter_map(|agent| {
            let before = self.shown.agents.iter().find(|old| old.id == agent.id)?;
            let told = Turn::of(before, agent)?.told();
            let (agent, title) = (agent.id, agent.title.clone());
            Some(Cry::Turned { agent, told, title })
        });
        for cry in agents.collect::<Vec<_>>() {
            self.cry(cry);
        }
    }

    fn is_pressing(&self) -> bool {
        fn state(agent: &Agent) -> (Key, Condition, &[Ask]) {
            (agent.id, agent.condition, &agent.asks)
        }
        let shown = self.shown.agents.iter();
        !self.agents.all().map(state).eq(shown.map(state))
    }

    fn is_stale(&self) -> bool {
        self.shown.projects != self.store.projects()
            || !self.terminals.all().eq(&self.shown.terminals)
            || !self.agents.all().eq(&self.shown.agents)
            || self.agents.checkups() != self.shown.checkups
            || self.schedules.all != self.shown.schedules
            || self.profiles.all() != self.shown.profiles
            || self.agents.journal_vault() != self.shown.journal.as_ref()
            || self.agents.recorded() != self.shown.organized
    }

    fn publish(&mut self) {
        self.agents
            .part(&self.terminals.agents(), &self.store, now());
        self.clean_schedules();
        if !self.schedules.save() {
            self.log.note(format_args!("schedules are not saved"));
        }
        if !self.terminals.save() {
            self.log.note(format_args!("terminals are not saved"));
        }
        if !self.agents.save() {
            self.log.note(format_args!("agents are not saved"));
        }
        let working = self.agents.is_working();
        self.occupied.store(working, Ordering::Relaxed);
        if self.is_stale() {
            self.cry_turns();
            self.shown = Overview {
                projects: self.store.projects().to_vec(),
                terminals: self.terminals.all().cloned().collect(),
                agents: self.agents.all().cloned().collect(),
                checkups: self.agents.checkups().to_vec(),
                schedules: self.schedules.all.clone(),
                profiles: self.profiles.all().to_vec(),
                journal: self.agents.journal_vault().cloned(),
                organized: self.agents.recorded(),
            };
            for is_app in [true, false] {
                let wants = |member: &Member| {
                    let app = member.role == Role::App;
                    member.watching && app == is_app
                };
                if self.members.values().any(wants) {
                    let news = News::Overview(self.shown_to(is_app));
                    self.spread(&news, wants);
                }
            }
        }
        self.pass_on();
    }

    fn shown_to(&self, is_app: bool) -> Overview {
        let mut shown = self.shown.clone();
        let agents = shown.agents.iter_mut().filter(|_| !is_app);
        for ask in agents.flat_map(|agent| &mut agent.asks) {
            *ask = masked_ask(ask.clone());
        }
        shown
    }

    fn pass_on(&mut self) {
        self.told = Instant::now();
        for fresh in self.agents.fresh() {
            let id = fresh.id;
            let news = News::Moments(id, fresh.timeline);
            self.spread(&news, |member| member.following.contains(&id));
        }
    }

    fn spread(&mut self, news: &News, wants: impl Fn(&Member) -> bool) {
        let wanting = self.members.iter().filter(|(_, member)| wants(member));
        let wanting: Vec<_> = wanting.map(|(id, _)| *id).collect();
        if !wanting.is_empty() {
            let line: Arc<str> = notice(news).into();
            wanting
                .into_iter()
                .for_each(|id| self.send(id, line.clone()));
        }
    }

    fn place(&self, space: Key) -> Result<String, Refusal> {
        let (space, _) = self.store.space(space).ok_or(Refusal::Missing)?;
        Ok(space.path.clone())
    }

    fn answer(
        &mut self,
        from: u64,
        key: &Id,
        call: Result<Call, Refusal>,
    ) -> Result<Option<Reply>, Refusal> {
        let (call, member) = (call?, self.members.get(&from));
        let (role, pid) = member.map_or((Role::Tool, 0), |member| (member.role, member.pid));
        let tools = member.is_some_and(|m| m.mode == Mode::Tools);
        if tools != matches!(call, Call::Tool { .. }) || !call.allows(role) {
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
                    schedules: self.schedules.active(),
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
                Reply::Overview(self.shown_to(role == Role::App))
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
                let holds = |space| self.store.project_of(space) == Some(id);
                if self.terminals.is_away(holds) {
                    return Err(Refusal::Working);
                }
                self.store.remove(id)?;
                let store = &self.store;
                self.terminals.keep(|space| store.space(space).is_some());
                self.agents
                    .keep(|space| store.space(space).is_some(), now());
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
                if archived {
                    self.agents.shelve_within(id, now());
                }
                Reply::Done
            }
            Call::Open { space, command } => {
                let (space, family) = self.store.space(space).ok_or(Refusal::Missing)?;
                Dir::open(Path::new(&space.path)).map_err(|_| Refusal::Unusable)?;
                let task = Task {
                    command,
                    ..Task::default()
                };
                let (id, job) = self.terminals.plan(space, family, task, now())?;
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
                let handed = match self.terminals.agent(id)? {
                    None => None,
                    Some(agent) => {
                        let folder = self.place(self.agents.agent(agent)?.space)?;
                        Some(self.agents.handed(agent, &folder)?)
                    }
                };
                let Begun {
                    space,
                    command,
                    program,
                    watch,
                } = self.terminals.begin(id, pid, now())?;
                Reply::Begun {
                    folder: self.place(space)?,
                    command,
                    program: handed.unwrap_or(program),
                    watch,
                }
            }
            Call::Finish { id, code } => {
                let cleaned = self.terminals.cleaned(id).filter(|_| code == 0);
                self.terminals.finish(id, pid, code, now())?;
                if let Some(space) = cleaned {
                    self.store.archive(space, true)?;
                    self.agents.shelve_within(space, now());
                }
                Reply::Done
            }
            Call::Scripts { space } => return self.script(from, key, space, Then::List),
            Call::Trust { space, digest } => {
                return self.script(from, key, space, Then::Trust(digest));
            }
            Call::Launch {
                space,
                name,
                digest,
            } => return self.script(from, key, space, Then::Launch(name, digest)),
            Call::Again { id } => {
                let space = self.terminals.served(id, pid)?;
                return self.script(from, key, space, Then::Again(id));
            }
            Call::Pulse { id, healthy } => {
                self.terminals.pulse(id, pid, healthy)?;
                Reply::Done
            }
            Call::End { id } => {
                self.terminals.end(id)?;
                Reply::Done
            }
            Call::Check => {
                self.agents.check();
                Reply::Done
            }
            Call::SignIn { provider } => {
                self.agents.sign_in(provider)?;
                Reply::Done
            }
            Call::Run {
                space,
                setup,
                text,
                attached,
            } => {
                if !is_sound(&setup) {
                    return Err(Refusal::Invalid);
                }
                let folder = self.place(space)?;
                let order = Order {
                    space,
                    setup,
                    text,
                    attached,
                    kin: None,
                };
                if order.setup.organizing.is_some() {
                    let asker = (from, key.clone());
                    return self.agents.gather(asker, order, &folder, now());
                }
                let id = self.agents.run(order, &folder, now())?;
                self.cry(Cry::Ready);
                Reply::Added(id)
            }
            Call::Cap { id, cap } => {
                self.agents.cap(id, cap, now())?;
                Reply::Done
            }
            Call::Notes { agent, notes } => {
                self.agents
                    .adapt(agent, audit::Decision::Notes(notes), now())?;
                Reply::Done
            }
            Call::Tool { name, arguments } => {
                let Some((owner, grant)) = self.agents.owner(pid) else {
                    self.agents.refused(pid);
                    return Err(Refusal::Denied);
                };
                let client = agents::tools::Client {
                    owner,
                    pid,
                    from,
                    key: key.clone(),
                };
                return self
                    .agents
                    .tool(client, &self.store, name, arguments, grant);
            }
            Call::Manner { id, manner } => {
                self.agents
                    .adapt(id, audit::Decision::Adapted(manner), now())?;
                Reply::Done
            }
            Call::Say { id, text, attached } => {
                let agent = self.agents.agent(id)?;
                if agent.setup.is_plain() && role != Role::App {
                    return Err(Refusal::Denied);
                }
                let folder = self.agents.seat(id, &self.store)?;
                let words = Words::new(text, &attached)?;
                self.agents.say(id, &folder, words, now())?;
                Reply::Done
            }
            Call::Halt { id } => {
                self.agents.halt(id, now())?;
                Reply::Done
            }
            Call::Shelve { id, archived } => {
                self.agents.shelve(id, archived, now())?;
                Reply::Done
            }
            Call::Describe { id, title, labels } => {
                self.agents.describe(id, title, labels)?;
                Reply::Done
            }
            Call::Erase { id } => {
                self.agents.erase(id, now())?;
                Reply::Done
            }
            Call::Follow { id } => {
                let timeline = self.agents.follow(id)?;
                if let Some(member) = self.members.get_mut(&from) {
                    member.following.insert(id);
                }
                Reply::Timeline(timeline)
            }
            Call::Settle { id, ask, allowed } => {
                let now = now();
                self.agents.refuse_late(now);
                self.agents
                    .settle(id, ask, allowed, Judged::Person, "", now)?;
                Reply::Done
            }
            call @ (Call::ScheduleAdd { .. }
            | Call::ScheduleSet { .. }
            | Call::ScheduleDelete { .. }) => self.change_schedule(call, now())?,
            Call::Keep { profile } => {
                self.profiles.keep(profile)?;
                Reply::Done
            }
            Call::Forget { name } => {
                self.profiles.forget(&name)?;
                Reply::Done
            }
            Call::Journal { vault } => {
                self.agents.keep_journal(vault)?;
                Reply::Done
            }
            Call::Recipe {
                of,
                bond,
                setup,
                text,
            } => {
                if !is_sound(&setup) {
                    return Err(Refusal::Invalid);
                }
                let folder = self.place(self.agents.agent(of)?.space)?;
                let kin = kestrel_proto::Kin { of, bond };
                let id = self.agents.recipe(kin, (setup, text), &folder, now())?;
                self.cry(Cry::Ready);
                Reply::Added(id)
            }
            Call::Answer { id } => Reply::Answer(self.agents.said(id)?),
            Call::Reopen { id } => {
                let space = self.agents.agent(id)?.space;
                let (space, family) = self.store.space(space).ok_or(Refusal::Missing)?;
                self.agents.reopen(id, &space.path, now())?;
                let task = Task {
                    agent: Some(id),
                    ..Task::default()
                };
                let (terminal, job) = self.terminals.plan(space, family, task, now())?;
                let sent = self.errand(from, key, terminal, job);
                if sent.is_err() {
                    self.terminals.drop_unopened(terminal);
                }
                return sent.map(|()| None);
            }
            Call::Sessions { space } => {
                let (home, folder) = (self.agents.home.clone(), self.place(space)?);
                let known = self.agents.sessions();
                let find = move || Outcome::Sessions(space, adopt::find(&home, &folder, &known));
                return self.aside(from, key, find).map(|()| None);
            }
            Call::Adopt { space, session } => {
                let folder = self.place(space)?;
                let found = self.found.as_ref().filter(|(place, _)| *place == space);
                let mut found = found.into_iter().flat_map(|(_, found)| found);
                let found = found.find(|one| one.id == session);
                let found = found.cloned().ok_or(Refusal::Missing)?;
                Reply::Added(self.agents.adopt(space, found, &folder, now())?)
            }
            Call::Helpers { id, allowed } => {
                let change = audit::Decision::Helpers(allowed);
                self.agents.adapt(id, change, now())?;
                Reply::Done
            }
            Call::Organized { vault } => Reply::Organized(self.agents.organized().of(&vault)),
            Call::Shelf { vault, folder } => {
                self.agents.place_organized(&vault, &folder, now())?;
                Reply::Done
            }
            Call::Confirm { id, path, digest } => {
                self.agents.confirm(id, &path, &digest, now())?;
                Reply::Done
            }
            Call::Ledger { vault } => Reply::Ledger(self.agents.ledger(&vault)),
            Call::Judge(judged) => {
                self.agents.judge(judged, now())?;
                Reply::Done
            }
            Call::Dismiss { ids } => {
                self.agents.turn_down(&ids)?;
                Reply::Done
            }
        }))
    }
}
