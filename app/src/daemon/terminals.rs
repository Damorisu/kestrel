use super::ghostty::{Job, Spot, is_handle};
use super::store::{load, save};
use kestrel_base::id::Id;
use kestrel_guard::mask;
use kestrel_json::{Number, Object, Value};
use kestrel_proto::{
    Ending, MAX_TERMINALS, Part, Refusal, Service, Space, Stage, Terminal, Watch, decode_terminals,
    encode_terminals,
};
use kestrel_sys::{
    fs::Dir,
    lineage::{proc_info, program},
    process::terminate,
};
use std::collections::{HashMap, HashSet};
use std::path::Path;

const FILE: &str = "terminals.json";
const UNREAD: &str = "terminals.unread.json";
const KEPT: usize = 5;
const LATEST: u64 = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Process {
    pid: i32,
    start: (i64, i32),
}

#[derive(Default)]
pub(super) struct Task {
    pub(super) command: Option<String>,
    pub(super) agent: Option<Id>,
    pub(super) script: Option<Launch>,
}

pub(super) struct Launch {
    pub(super) service: Service,
    pub(super) program: Vec<String>,
    pub(super) watch: Watch,
    pub(super) digest: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Begun {
    pub(super) space: Id,
    pub(super) command: Option<String>,
    pub(super) program: Vec<String>,
    pub(super) watch: Option<Watch>,
}

struct Kept {
    shown: Terminal,
    command: Option<String>,
    script: Option<(Vec<String>, Watch)>,
    digest: Option<String>,
    placed: Option<u64>,
    spot: Option<Spot>,
    process: Option<Process>,
}

pub(super) struct Terminals {
    dir: Dir,
    kept: Vec<Kept>,
    pending: HashSet<Id>,
    changed: bool,
}

fn read(dir: &Dir) -> Option<(Vec<Terminal>, Vec<Value>)> {
    let Some(saved) = load(dir, FILE)? else {
        return Some(Default::default());
    };
    let terminals = decode_terminals(saved.get("terminals")?)?;
    let places = saved.get("places").and_then(Value::as_array);
    Some((terminals, places.unwrap_or_default().to_vec()))
}

fn process(pid: i32) -> Option<Process> {
    let start = proc_info(pid).ok()??.start;
    Some(Process { pid, start })
}

impl Kept {
    fn place(&self) -> Option<Value> {
        let mut place = Object::new();
        let number = |value: u64| Value::Number(Number::from_u64(value));
        place.insert("id".into(), Value::String(self.shown.id.to_string()));
        if let Some(spot) = &self.spot {
            place.insert("window".into(), Value::String(spot.window.clone()));
            place.insert("terminal".into(), Value::String(spot.terminal.clone()));
        }
        if let Some(digest) = &self.digest {
            place.insert("digest".into(), Value::String(digest.clone()));
        }
        if let Some(Process { pid, start }) = self.process {
            place.insert("pid".into(), number(u64::from(pid.unsigned_abs())));
            place.insert("seconds".into(), number(start.0.unsigned_abs()));
            place.insert("micros".into(), number(u64::from(start.1.unsigned_abs())));
        }
        (place.len() > 1).then_some(Value::Object(place))
    }

    fn put(&mut self, place: &Value) {
        let handle = |key| {
            let text = place.get(key).and_then(Value::as_str);
            text.filter(|text| is_handle(text)).map(str::to_owned)
        };
        let number = |key| match place.get(key) {
            Some(Value::Number(number)) => number.as_u64(),
            _ => None,
        };
        let spot = handle("window").zip(handle("terminal"));
        self.spot = spot.map(|(window, terminal)| Spot { window, terminal });
        let digest = place.get("digest").and_then(Value::as_str);
        self.digest = digest.map(str::to_owned);
        let pid = number("pid").and_then(|pid| i32::try_from(pid).ok());
        let seconds = number("seconds").and_then(|value| i64::try_from(value).ok());
        let micros = number("micros").and_then(|value| i32::try_from(value).ok());
        let start = seconds.zip(micros);
        self.process = pid.zip(start).map(|(pid, start)| Process { pid, start });
    }
}

impl Terminals {
    pub(super) fn open(dir: Dir) -> Self {
        let (terminals, places) = read(&dir).unwrap_or_else(|| {
            let _ = dir.rename(Path::new(FILE), &dir, Path::new(UNREAD));
            Default::default()
        });
        let kept = terminals.into_iter().map(|shown| {
            let own = shown.id.to_string();
            let mut kept = Kept {
                shown,
                command: None,
                script: None,
                digest: None,
                placed: None,
                spot: None,
                process: None,
            };
            let is_own = |place: &&Value| place.get("id").and_then(Value::as_str) == Some(&own);
            if let Some(place) = places.iter().find(is_own) {
                kept.put(place);
            }
            kept.shown.closed |= kept.process.is_none();
            kept
        });
        Self {
            kept: kept.collect(),
            dir,
            pending: HashSet::new(),
            changed: false,
        }
    }

    pub(super) fn save(&mut self) -> bool {
        if !self.changed {
            return true;
        }
        let terminals = encode_terminals(self.all());
        let places = self.kept.iter().filter_map(Kept::place).collect();
        let places = ("places", Value::Array(places));
        self.changed = save(&self.dir, FILE, [("terminals", terminals), places]).is_none();
        !self.changed
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Terminal> {
        self.kept.iter().map(|kept| &kept.shown)
    }

    pub(super) fn is_opening(&self) -> bool {
        let mut all = self.all();
        !self.pending.is_empty() || all.any(|terminal| terminal.stage() == Stage::Opening)
    }

    fn away(&self) -> impl Iterator<Item = (Id, &Kept)> {
        let all = self.kept.iter();
        let all = all.filter(|one| matches!(one.shown.stage(), Stage::Opening | Stage::Running));
        all.filter_map(|one| Some((one.shown.agent?, one)))
    }

    pub(super) fn is_away(&self, holds: impl Fn(Id) -> bool) -> bool {
        self.away().any(|(_, one)| holds(one.shown.space))
    }

    pub(super) fn agents(&self) -> HashSet<Id> {
        self.away().map(|(agent, _)| agent).collect()
    }

    pub(super) fn helpers(&self) -> Vec<(i32, (i64, i32))> {
        let processes = self.away().filter_map(|(_, one)| one.process);
        processes.map(|one| (one.pid, one.start)).collect()
    }

    pub(super) fn agent(&mut self, id: Id) -> Result<Option<Id>, Refusal> {
        Ok(self.find(id)?.shown.agent)
    }

    pub(super) fn is_live(&self) -> bool {
        self.all().any(|terminal| !terminal.closed)
    }

    fn find(&mut self, id: Id) -> Result<&mut Kept, Refusal> {
        let mut kept = self.kept.iter_mut();
        let found = kept.find(|kept| kept.shown.id == id && !kept.shown.closed);
        found.ok_or(Refusal::Missing)
    }

    pub(super) fn plan(
        &mut self,
        space: &Space,
        family: &[Space],
        task: Task,
        now: u64,
    ) -> Result<(Id, Job), Refusal> {
        let Task {
            command,
            agent,
            script,
        } = task;
        let (mut service, mut digest) = (None, None);
        let script = script.map(|launch| {
            (service, digest) = (Some(launch.service), Some(launch.digest));
            (launch.program, launch.watch)
        });
        if self.kept.len() >= MAX_TERMINALS {
            let oldest = self.kept.iter().position(|kept| kept.shown.closed);
            self.kept.remove(oldest.ok_or(Refusal::Full)?);
        }
        let id = Id::new().map_err(|_| Refusal::Unopened)?;
        let related = |one: &&Terminal| family.iter().any(|space| space.id == one.space);
        let numbers = self.all().filter(related).map(|one| one.number);
        let mut beside = self.kept.iter().rev();
        let beside = beside.find(|kept| kept.shown.space == space.id && kept.spot.is_some());
        let job = Job::Open {
            id,
            folder: space.path.clone(),
            window: beside.and_then(|kept| Some(kept.spot.as_ref()?.window.clone())),
        };
        let shown = Terminal {
            id,
            space: space.id,
            number: numbers.max().unwrap_or(0).saturating_add(1),
            command: command.as_deref().map(mask),
            agent,
            service,
            opened: now,
            began: None,
            ended: None,
            closed: false,
        };
        self.pending.insert(id);
        self.kept.push(Kept {
            shown,
            command,
            script,
            digest,
            placed: None,
            spot: None,
            process: None,
        });
        self.changed = true;
        Ok((id, job))
    }

    pub(super) fn placed(&mut self, id: Id, spot: Option<Spot>, now: u64) {
        self.pending.remove(&id);
        if let Ok(kept) = self.find(id) {
            (kept.spot, kept.placed) = (spot, Some(now));
            self.changed = true;
        }
    }

    pub(super) fn drop_unopened(&mut self, id: Id) {
        self.pending.remove(&id);
        let stays = |kept: &Kept| kept.shown.id != id || kept.shown.began.is_some();
        self.kept.retain(stays);
        self.changed = true;
    }

    pub(super) fn show(&mut self, id: Id) -> Result<Job, Refusal> {
        let spot = self.find(id)?.spot.clone();
        spot.map(Job::Show).ok_or(Refusal::Missing)
    }

    pub(super) fn begin(&mut self, id: Id, pid: i32, now: u64) -> Result<Begun, Refusal> {
        let kept = self.find(id)?;
        let process = process(pid).filter(|_| kept.shown.began.is_none());
        kept.process = Some(process.ok_or(Refusal::Missing)?);
        kept.shown.began = Some(now);
        let (program, watch) = kept.script.take().unzip();
        let begun = Begun {
            space: kept.shown.space,
            command: kept.command.take(),
            program: program.unwrap_or_default(),
            watch,
        };
        self.changed = true;
        Ok(begun)
    }

    fn running(&mut self, id: Id, pid: i32) -> Result<&mut Kept, Refusal> {
        let kept = self.find(id)?;
        let own = kept.process.is_some() && kept.process == process(pid);
        let runs = own && kept.shown.stage() == Stage::Running;
        runs.then_some(kept).ok_or(Refusal::Missing)
    }

    pub(super) fn served(&mut self, id: Id, pid: i32) -> Result<Id, Refusal> {
        let kept = self.running(id, pid)?;
        let service = kept.shown.service.as_ref();
        service.map(|_| kept.shown.space).ok_or(Refusal::Missing)
    }

    pub(super) fn again(&mut self, id: Id, digest: &str) -> Result<(), Refusal> {
        let kept = self.find(id)?;
        let same = kept.digest.as_deref() == Some(digest);
        let service = kept.shown.service.as_mut().ok_or(Refusal::Missing)?;
        same.then_some(()).ok_or(Refusal::Untrusted)?;
        (service.restarts, service.healthy) = (service.restarts + 1, None);
        self.changed = true;
        Ok(())
    }

    pub(super) fn pulse(&mut self, id: Id, pid: i32, healthy: bool) -> Result<(), Refusal> {
        let service = self.running(id, pid)?.shown.service.as_mut();
        service.ok_or(Refusal::Missing)?.healthy = Some(healthy);
        self.changed = true;
        Ok(())
    }

    pub(super) fn cleaned(&self, id: Id) -> Option<Id> {
        let mut all = self.all().filter(|one| one.id == id);
        let cleans = |one: &Service| one.part == Part::Archive;
        let one = all.find(|one| one.service.as_ref().is_some_and(cleans))?;
        Some(one.space)
    }

    pub(super) fn end(&mut self, id: Id) -> Result<(), Refusal> {
        let kept = self.find(id)?;
        let known = kept
            .process
            .filter(|known| process(known.pid) == Some(*known));
        let runs = kept.shown.service.is_some() && kept.shown.stage() == Stage::Running;
        let known = known.filter(|_| runs).ok_or(Refusal::Missing)?;
        terminate(known.pid).map_err(|_| Refusal::Missing)
    }

    pub(super) fn ports(&self) -> Vec<u16> {
        let live = self.all().filter(|one| !one.closed);
        live.filter_map(|one| one.service.as_ref()?.port).collect()
    }

    pub(super) fn serving(&self, space: Id, name: &str) -> Option<Id> {
        let mut all = self.all().filter(|one| one.space == space);
        let same = |one: &&Terminal| {
            let live = matches!(one.stage(), Stage::Opening | Stage::Running);
            live && one.service.as_ref().is_some_and(|one| one.name == name)
        };
        all.find(same).map(|one| one.id)
    }

    pub(super) fn finish(&mut self, id: Id, pid: i32, code: u8, now: u64) -> Result<(), Refusal> {
        let kept = self.running(id, pid)?;
        kept.shown.ended = Some(Ending {
            at: now,
            code: Some(code),
        });
        self.changed = true;
        Ok(())
    }

    pub(super) fn keep(&mut self, stays: impl Fn(Id) -> bool) {
        let before = self.kept.len();
        self.kept.retain(|kept| stays(kept.shown.space));
        self.changed |= self.kept.len() != before;
    }

    pub(super) fn look(&mut self, now: u64) {
        let own = program(std::process::id().cast_signed()).ok();
        for kept in self.kept.iter_mut().filter(|kept| !kept.shown.closed) {
            let late = |placed: u64| now.saturating_sub(placed) >= LATEST;
            let gone = match kept.process {
                Some(known) => process(known.pid) != Some(known),
                None => kept.placed.is_some_and(late),
            };
            let helper = kept.process.and_then(|known| program(known.pid).ok());
            let left = helper.is_some() && helper != own;
            let interrupted = (gone || left) && kept.shown.stage() == Stage::Running;
            if interrupted {
                kept.shown.ended = Some(Ending {
                    at: now,
                    code: None,
                });
            }
            if gone {
                kept.shown.closed = true;
                kept.command = None;
            }
            self.changed |= gone || interrupted;
        }
        let before = self.kept.len();
        let mut closed: HashMap<Id, usize> = HashMap::new();
        self.kept.reverse();
        self.kept.retain(|kept| {
            let seen = closed.entry(kept.shown.space).or_default();
            *seen += usize::from(kept.shown.closed);
            !kept.shown.closed || *seen <= KEPT
        });
        self.kept.reverse();
        self.changed |= before != self.kept.len();
    }
}
