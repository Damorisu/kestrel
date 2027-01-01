use crate::daemon;
use crate::launch::launch;
use kestrel_base::id::Id as Key;
use kestrel_json::{
    jsonl::Reader,
    rpc::{Id, Pending},
};
use kestrel_proto::{
    Access, Call, Incoming, MAX_REPLY, Mode, News, Overview, Refusal, Reply, Role, Timeline,
    read_incoming, request,
};
use kestrel_sys::{
    peer::{Peer, identity},
    process::terminate,
};
use std::collections::VecDeque;
use std::io::Write;
use std::net::Shutdown;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

const REPLY: Duration = Duration::from_secs(10);
const JOIN: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 5_000 });
const RETRY: Duration = Duration::from_millis(20);
const MAX_UNANSWERED: usize = 1_000;
const SETTLED: Duration = Duration::from_millis(if cfg!(test) { 300 } else { 10_000 });

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Trouble {
    Absent,
    Broken,
    Refused(Refusal),
}

pub(crate) struct Wire {
    stream: UnixStream,
    lines: Reader<UnixStream>,
    pending: Pending<Call>,
    heard: VecDeque<News>,
    pub(crate) role: Role,
    pub(crate) access: Access,
}

impl Wire {
    pub(crate) fn connect(home: &Path, mode: Mode) -> Result<Self, Trouble> {
        let stream = UnixStream::connect(daemon::socket(home)).map_err(|_| Trouble::Absent)?;
        let peer = identity(stream.as_fd()).ok().filter(Peer::is_same_user);
        let lines = stream.try_clone().map_err(|_| Trouble::Broken)?;
        let ready = [
            stream.set_read_timeout(Some(REPLY)),
            stream.set_write_timeout(Some(REPLY)),
        ];
        if peer.is_none() || ready.iter().any(Result::is_err) {
            return Err(Trouble::Broken);
        }
        let mut wire = Self {
            lines: Reader::new(lines, MAX_REPLY).map_err(|_| Trouble::Broken)?,
            stream,
            pending: Pending::default(),
            heard: VecDeque::new(),
            role: Role::Tool,
            access: Access::Reads,
        };
        match wire.ask(Call::Hello { mode })? {
            Reply::Welcome(role) => wire.role = role,
            Reply::Tools(access) => wire.access = access,
            _ => return Err(Trouble::Broken),
        }
        Ok(wire)
    }

    pub(crate) fn interrupt_handle(&self) -> std::io::Result<UnixStream> {
        self.stream.try_clone()
    }

    pub(crate) fn ask_patiently(&mut self, call: Call) -> Result<Reply, Trouble> {
        self.ask_within(None, call)
    }

    pub(crate) fn ask(&mut self, call: Call) -> Result<Reply, Trouble> {
        self.ask_within(Some(REPLY), call)
    }

    fn ask_within(&mut self, limit: Option<Duration>, call: Call) -> Result<Reply, Trouble> {
        let limited = self.stream.set_read_timeout(limit);
        limited.map_err(|_| Trouble::Broken)?;
        let asked = send(&self.stream, &mut self.pending, call)?;
        loop {
            let (id, result) = match hear(&mut self.lines).ok_or(Trouble::Broken)? {
                Incoming::Answer(id, value) => (id, Ok(value)),
                Incoming::Refused(Some(id), refusal) => (id, Err(refusal)),
                Incoming::Refused(None, refusal) => return Err(Trouble::Refused(refusal)),
                Incoming::News(news) => {
                    self.keep(news);
                    continue;
                }
            };
            let call = self.pending.take(&id).filter(|_| id == asked);
            if let Some(call) = call {
                let reply = result.and_then(|value| Reply::decode(&call, &value));
                return reply.map_err(Trouble::Refused);
            }
        }
    }

    fn keep(&mut self, news: News) {
        let is_overview = |news: &News| matches!(news, News::Overview(_));
        if is_overview(&news) {
            self.heard.retain(|old| !is_overview(old));
        }
        self.heard.push_back(news);
    }

    pub(crate) fn listen(&mut self) -> Result<News, Trouble> {
        if let Some(news) = self.heard.pop_front() {
            return Ok(news);
        }
        let unlimited = self.stream.set_read_timeout(None);
        unlimited.map_err(|_| Trouble::Broken)?;
        loop {
            if let Incoming::News(news) = hear(&mut self.lines).ok_or(Trouble::Broken)? {
                return Ok(news);
            }
        }
    }
}

fn send(mut stream: &UnixStream, pending: &mut Pending<Call>, call: Call) -> Result<Id, Trouble> {
    let id = pending.next_id();
    let line = request(id.clone(), &call);
    let kept = pending.insert(id.clone(), call);
    kept.map_err(|_| Trouble::Broken)?;
    let sent = stream.write_all(line.as_bytes());
    sent.map(|()| id).map_err(|_| Trouble::Broken)
}

fn hear(lines: &mut Reader<UnixStream>) -> Option<Incoming> {
    read_incoming(&lines.next_line().ok()??.bytes)
}

pub(crate) struct Caller {
    home: PathBuf,
}

impl Caller {
    pub(crate) fn new(home: PathBuf) -> Self {
        Self { home }
    }

    pub(crate) fn join(&self, mode: Mode) -> Result<Wire, Trouble> {
        let start = Instant::now();
        let mut launched = cfg!(test);
        loop {
            let joined = Wire::connect(&self.home, mode);
            let again = matches!(joined, Err(Trouble::Absent | Trouble::Broken));
            if !again || start.elapsed() >= JOIN {
                return joined;
            }
            if !std::mem::replace(&mut launched, true) && launch(&self.home).is_none() {
                return joined;
            }
            thread::sleep(RETRY);
        }
    }

    fn daemon(&self) -> Option<i32> {
        let stream = UnixStream::connect(daemon::socket(&self.home)).ok()?;
        let peer = identity(stream.as_fd()).ok().filter(Peer::is_same_user)?;
        Some(peer.pid)
    }

    fn dismiss(&self) {
        let old = self.daemon();
        if old.is_some_and(|pid| terminate(pid).is_ok()) {
            self.outlast(old);
        }
    }

    fn outlast(&self, old: Option<i32>) {
        let start = Instant::now();
        while old.is_some() && self.daemon() == old && start.elapsed() < JOIN {
            thread::sleep(RETRY);
        }
    }

    pub(crate) fn stop(&self) -> Result<(), Trouble> {
        let old = self.daemon();
        match Wire::connect(&self.home, Mode::Command) {
            Err(Trouble::Absent) => return Ok(()),
            wire => drop(wire?.ask(Call::Stop)?),
        }
        self.outlast(old);
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tie {
    Joining,
    Joined,
    Apart,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Happening {
    Tie(Tie),
    Unreached,
    Unsent(Call),
    Overview(Overview),
    Moments(Key, Timeline),
    Answer(Call, Result<Reply, Refusal>),
}

#[derive(Debug)]
pub(crate) enum Step {
    Ask(Call),
    Look,
    Heard(u64, Incoming),
    Lost(u64),
}

pub(crate) struct Link {
    pub(crate) steps: Sender<Step>,
    pub(crate) happened: Receiver<Happening>,
}

struct Joined {
    stream: UnixStream,
    pending: Pending<Call>,
    since: Instant,
    parting: bool,
}

struct Worker {
    caller: Caller,
    steps: Sender<Step>,
    tell: Sender<Happening>,
    joined: Option<Joined>,
    turn: u64,
    dismissed: bool,
}

impl Link {
    pub(crate) fn start(home: PathBuf) -> std::io::Result<Self> {
        let (steps, asked) = channel();
        let (tell, happened) = channel();
        let mut worker = Worker {
            caller: Caller::new(home),
            steps: steps.clone(),
            tell,
            joined: None,
            turn: 0,
            dismissed: false,
        };
        let builder = thread::Builder::new().name("link".to_owned());
        builder.spawn(move || {
            worker.join();
            asked.into_iter().for_each(|step| worker.take(step));
        })?;
        Ok(Self { steps, happened })
    }

    pub(crate) fn tell(&self, step: Step) {
        let _ = self.steps.send(step);
    }
}

impl Worker {
    fn say(&self, happening: Happening) {
        let _ = self.tell.send(happening);
    }

    fn take(&mut self, step: Step) {
        match step {
            Step::Look if self.joined.is_some() => self.ask(Call::Look),
            Step::Look => self.join(),
            Step::Ask(call) => {
                if self.joined.is_none() {
                    self.join();
                }
                self.ask(call);
            }
            Step::Heard(turn, incoming) if turn == self.turn => self.hear(incoming),
            Step::Lost(turn) if turn == self.turn => self.lose(),
            Step::Heard(..) | Step::Lost(_) => {}
        }
    }

    fn join(&mut self) {
        self.say(Happening::Tie(Tie::Joining));
        let mut wire = self.caller.join(Mode::Window);
        let strange = matches!(wire, Err(Trouble::Refused(Refusal::Stranger)));
        if strange && !std::mem::replace(&mut self.dismissed, true) {
            self.caller.dismiss();
            wire = self.caller.join(Mode::Window);
        }
        match wire.and_then(|wire| self.settle(wire)) {
            Ok(()) => {
                self.say(Happening::Tie(Tie::Joined));
                self.ask(Call::Watch);
            }
            Err(trouble) => {
                self.say(Happening::Tie(Tie::Apart));
                self.say(match trouble {
                    Trouble::Refused(refusal) => Happening::Answer(Call::Watch, Err(refusal)),
                    Trouble::Absent | Trouble::Broken => Happening::Unreached,
                });
            }
        }
    }

    fn settle(&mut self, wire: Wire) -> Result<(), Trouble> {
        let Wire {
            stream,
            mut lines,
            pending,
            ..
        } = wire;
        let unlimited = stream.set_read_timeout(None);
        unlimited.map_err(|_| Trouble::Broken)?;
        self.turn += 1;
        let (turn, steps) = (self.turn, self.steps.clone());
        let builder = thread::Builder::new().name("hear".to_owned());
        let hearing = builder.spawn(move || {
            while let Some(incoming) = hear(&mut lines) {
                let _ = steps.send(Step::Heard(turn, incoming));
            }
            let _ = steps.send(Step::Lost(turn));
        });
        hearing.map_err(|_| Trouble::Broken)?;
        self.joined = Some(Joined {
            stream,
            pending,
            since: Instant::now(),
            parting: false,
        });
        Ok(())
    }

    fn ask(&mut self, call: Call) {
        let joined = self.joined.as_mut();
        let Some(joined) = joined.filter(|joined| joined.pending.len() < MAX_UNANSWERED) else {
            return self.say(Happening::Unsent(call));
        };
        if send(&joined.stream, &mut joined.pending, call).is_err() {
            self.lose();
        }
    }

    fn hear(&mut self, incoming: Incoming) {
        let Some(joined) = &mut self.joined else {
            return;
        };
        let (id, result) = match incoming {
            Incoming::News(News::Overview(overview)) => {
                return self.say(Happening::Overview(overview));
            }
            Incoming::News(News::Moments(id, timeline)) => {
                return self.say(Happening::Moments(id, timeline));
            }
            Incoming::News(News::Stopping) => {
                joined.parting = true;
                return;
            }
            Incoming::Answer(id, value) => (Some(id), Ok(value)),
            Incoming::Refused(id, refusal) => (id, Err(refusal)),
        };
        if let Some(call) = id.and_then(|id| joined.pending.take(&id)) {
            let result = result.and_then(|value| Reply::decode(&call, &value));
            self.say(match result {
                Ok(Reply::Overview(overview)) => Happening::Overview(overview),
                Ok(Reply::Done) if call == Call::Look => return,
                result => Happening::Answer(call, result),
            });
        }
    }

    fn lose(&mut self) {
        let Some(joined) = self.joined.take() else {
            return;
        };
        let _ = joined.stream.shutdown(Shutdown::Both);
        self.say(Happening::Tie(Tie::Apart));
        if !joined.pending.is_empty() {
            let unsent = joined.pending.into_values().map(Happening::Unsent);
            unsent.for_each(|unsent| self.say(unsent));
            self.say(Happening::Unreached);
        }
        if !joined.parting && joined.since.elapsed() >= SETTLED {
            self.join();
        }
    }
}
