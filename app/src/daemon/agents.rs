mod helpers;
pub(super) mod tools;
use super::Event;
use super::adopt::recall;
use super::agent::{Runner, Task, Told, check, forget, instruct, locate, sign_in, stand_by};
use super::audit::{Decision, confirmed, placed, record, settled};
use super::excerpt::Words;
use super::fence::{Scratch, fence};
use super::git::Git;
use super::guard::{barred, guard, located};
use super::journal::{Entry, Job, Journal};
use super::ledger::{Book, is_there};
use super::now;
use super::organized::{Origin, Registry, brief as brief_of, keep};
use super::secret::judge;
use super::session;
use super::store::{Store, append, load, save};
use crate::note::tools::Claim;
use crate::reason::reason;
use crate::state::ROOT;
use kestrel_agent::{
    Adapter, Answer, Heard, Look, MAX_CALLS, Opening, Verdict, adapter, arguments, bounded, errand,
    forgetting, is_session, reopening, signing_in, watch,
};
use kestrel_base::id::Id;
use kestrel_guard::{mask_command, mask_next, mask_text};
use kestrel_json::{Limits, Number, Value, parse_with, to_string};
use kestrel_proto::{
    Act, Agent, Ask, Checkup, Condition, Deed, End, Excerpt, Judge, Judged, Kin, Ledger,
    MAX_AGENTS, MAX_ASKED, MAX_ASKS, MAX_EXCERPT, MAX_MOMENTS, MAX_PULLS, Moment, Noted, Past,
    Proposal, Provider, Pull, Refusal, Session, Setup, Timeline, join_title,
};
use kestrel_sys::{
    fs::Dir,
    memory::{self, Pressure},
    process::{ExitStatus, Signal},
};
use kestrel_vault::stem;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::fs::{DirBuilder, read_dir};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::SyncSender;
use std::thread;

pub(super) const FOLDER: &str = "agents";
const DESK: &str = "desk";
const FILE: &str = "agent.json";
const EVENTS: [&str; 2] = ["events.jsonl", "events.old.jsonl"];
const MAX_LIVE: usize = 8;
const MAX_TIGHT: usize = 3;
const MAX_TOLD: usize = 16;
const MAX_OUTSIDE: usize = 8;
const MAX_TAIL: u64 = 2 << 20;
const MAX_NEWS: usize = 1 << 20;
const MAX_TITLE: usize = 60;
const CUT: &str = "(앞을 줄임)\n\n";
const GREETING: u64 = if cfg!(test) { 1_500 } else { 30_000 };
const LINGER: u64 = if cfg!(test) { 1_000 } else { 60_000 };
const LEAVING: u64 = if cfg!(test) { 500 } else { 5_000 };
const PATIENCE: u64 = if cfg!(test) { 2_000 } else { 30 * 60_000 };
const SETTLING: u64 = if cfg!(test) { 500 } else { 5_000 };

struct Kept {
    named: bool,
    shown: Agent,
    session: Option<String>,
    copied: bool,
    left: Option<u64>,
    count: Option<u64>,
    running: HashMap<String, bool>,
    unended: Unended,
    changed: bool,
    noted: u64,
    unnoted: bool,
    ended: bool,
    noting: bool,
    sources: Vec<String>,
}

#[derive(Default)]
struct Unended {
    said: bool,
    thought: bool,
}

const ARMED: &str =
    "작업 폴더에 agy가 묻지 않고 실행하는 파일이 생겨 멈췄습니다 (.agents나 .gemini)";
const DEAF: &str = "에이전트에게 답을 전하지 못해 멈췄습니다";
const SPENT: &str = "토큰 상한을 넘어 멈췄습니다. 상한을 올리면 이어서 시킬 수 있습니다";
const REACHED: &str = "토큰 상한에 닿았습니다. 상한을 올리면 이어서 시킬 수 있습니다";
const ENTERING: &str = "브라우저에서 로그인하면 이어집니다";
const SHELL: &str = "/bin/sh";
const SCRIPT: &str = "exec 2>/dev/null; trap : TERM; /bin/zsh -c \"$1\" 2>&1; code=$?; trap '' TERM; kill 0; exit $code";

pub(super) struct Order {
    pub(super) space: Id,
    pub(super) setup: Setup,
    pub(super) text: String,
    pub(super) attached: Vec<Excerpt>,
    pub(super) kin: Option<Kin>,
}

struct Queued {
    id: Id,
    folder: String,
    texts: Vec<String>,
}

struct Outside {
    runner: Runner,
    printed: String,
    leaving: Option<u64>,
}

struct Lasting {
    since: u64,
    heard: u64,
}

struct Live {
    calls: usize,
    adapter: Box<dyn Adapter>,
    runner: Runner,
    outside: BTreeMap<u64, Outside>,
    over: Option<(Option<ExitStatus>, String)>,
    run: u64,
    folder: String,
    ready: bool,
    waiting: Vec<String>,
    told: usize,
    used: u64,
    since: u64,
    lasting: Option<Lasting>,
    rested: Option<u64>,
    stopping: Option<u64>,
    gone: Option<u64>,
}

pub(super) struct Agents {
    pub(super) tools: tools::Tools,
    pub(super) home: PathBuf,
    dir: Dir,
    pub(super) audit: Dir,
    git: Git,
    kept: Vec<Kept>,
    live: BTreeMap<Id, Live>,
    queue: VecDeque<Queued>,
    runs: u64,
    tell: SyncSender<Event>,
    fresh: Vec<Fresh>,
    checkups: Vec<Checkup>,
    checking: usize,
    entering: Option<(Provider, u64)>,
    lapsed: Option<Provider>,
    journal: Journal,
    organized: Registry,
    ledger: Book,
}

pub(super) struct Fresh {
    pub(super) id: Id,
    pub(super) timeline: Timeline,
    size: usize,
}

struct Line {
    number: u64,
    moment: Moment,
    size: usize,
}

fn limited(mut text: String, longest: usize) -> String {
    text.truncate(text.floor_char_boundary(longest));
    text
}

fn submits(command: &str) -> bool {
    let apart = |c: char| c.is_whitespace() || ";&|()".contains(c);
    let words: Vec<_> = command
        .split(apart)
        .filter(|word| !word.is_empty())
        .collect();
    words
        .windows(3)
        .any(|words| words == ["gh", "pr", "create"])
}

fn brief<'a>(mut lines: impl Iterator<Item = &'a str>) -> String {
    let line = lines.find(|line| !line.trim().is_empty());
    let line = line.unwrap_or_default().trim().replace('\t', " ");
    let mut chars = line.chars();
    let mut brief: String = chars.by_ref().take(MAX_TITLE).collect();
    if chars.next().is_some() {
        brief.push('…');
    }
    brief
}

fn title(text: &str) -> String {
    let title = brief(mask_text(text).lines());
    if title.is_empty() {
        "지시".to_owned()
    } else {
        title
    }
}

fn deed(deed: Deed, what: &str) -> String {
    match deed {
        Deed::Run => mask_command(what),
        _ => mask_text(what),
    }
}

pub(super) fn masked_ask(ask: Ask) -> Ask {
    let what = limited(deed(ask.deed, &ask.what), MAX_ASKED);
    Ask {
        detail: limited(mask_text(&ask.detail), MAX_ASKED - what.len()),
        what,
        ..ask
    }
}

fn judged(
    audit: &Dir,
    agent: &Agent,
    asked: &Ask,
    (allowed, judge, rule): (bool, Judge, &str),
    now: u64,
) -> Option<()> {
    let shown = Ask {
        detail: String::new(),
        ..masked_ask(asked.clone())
    };
    let decision = Decision::Settled(&shown, allowed, judge, rule);
    record(audit, agent, &decision, now)
}

fn masked(mut act: Act, unended: &mut Unended) -> Act {
    match &mut act {
        Act::Said(text) => *text = mask_next(text, &mut unended.said),
        Act::Thought(text) => *text = mask_next(text, &mut unended.thought),
        Act::Told(text) | Act::Trouble(text) | Act::Returned { text, .. } => {
            *text = mask_text(text);
        }
        Act::Called {
            deed: kind, what, ..
        } => *what = deed(*kind, what),
        Act::Changed { path, patch, .. } => {
            *path = mask_text(path);
            *patch = mask_text(patch);
        }
        Act::Asked(ask) => return Act::Asked(masked_ask(ask.clone())),
        Act::Settled { .. } | Act::Turned { .. } => {}
    }
    bounded(act)
}

fn tail(dir: &Dir, name: &str) -> Option<(Vec<Line>, bool)> {
    let mut file = dir.open_file(Path::new(name)).ok()?;
    let length = file.metadata().ok()?.len();
    let from = length.saturating_sub(MAX_TAIL);
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_TAIL).read_to_end(&mut bytes).ok()?;
    let mut lines = bytes.split(|byte| *byte == b'\n');
    if from > 0 {
        lines.next();
    }
    let moments = lines.filter_map(|line| {
        let value = parse_with(line, &Limits::default()).ok()?;
        let Some(Value::Number(number)) = value.get("n") else {
            return None;
        };
        Some(Line {
            number: number.as_u64()?,
            moment: Moment::decode(&value)?,
            size: line.len(),
        })
    });
    Some((moments.collect(), from > 0))
}

fn recorded(dir: &Dir) -> Vec<Line> {
    let [new, old] = EVENTS;
    let (new, cut) = tail(dir, new).unwrap_or_default();
    if cut || new.len() >= MAX_MOMENTS {
        return new;
    }
    let (mut all, _) = tail(dir, old).unwrap_or_default();
    all.extend(new);
    all
}

fn cause(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Unusable => {
            "작업 공간의 폴더를 열 수 없습니다. 폴더가 그 자리에 있는지 확인한 뒤 다시 보내세요"
        }
        Refusal::Unsaved => {
            "기록할 폴더에 쓰지 못했습니다. 디스크에 남은 자리를 확인한 뒤 다시 보내세요"
        }
        Refusal::Unstarted => "프로그램을 실행하지 못했습니다. 다시 보내 보세요",
        Refusal::Invalid => "명령에 넣을 수 없는 지시입니다. 지시를 고쳐 다시 보내세요",
        _ => reason(refusal),
    }
}

fn fate(status: Option<ExitStatus>, words: &str) -> String {
    let how = match status {
        Some(ExitStatus::Exited(code)) => format!("종료 {code}"),
        Some(ExitStatus::Signaled(signal)) => format!("신호 {signal}"),
        None => "까닭 모름".to_owned(),
    };
    let words = words.trim();
    let gap = if words.is_empty() { "" } else { "\n" };
    format!("({how}){gap}{words}")
}

fn seats(home: &Path) -> usize {
    match pressure(home) {
        Pressure::Normal => MAX_LIVE,
        Pressure::Warning => MAX_TIGHT,
        Pressure::Critical => 1,
    }
}

fn pressure(home: &Path) -> Pressure {
    if !cfg!(test) {
        return memory::pressure().unwrap_or(Pressure::Normal);
    }
    [
        ("critical", Pressure::Critical),
        ("warning", Pressure::Warning),
    ]
    .into_iter()
    .find(|(name, _)| home.join(name).exists())
    .map_or(Pressure::Normal, |(_, pressure)| pressure)
}

impl Kept {
    fn new(shown: Agent) -> Self {
        Self {
            named: false,
            shown,
            session: None,
            copied: false,
            left: None,
            count: Some(0),
            running: HashMap::new(),
            unended: Unended::default(),
            changed: true,
            noted: 0,
            unnoted: false,
            ended: false,
            noting: false,
            sources: Vec::new(),
        }
    }

    fn load(dir: &Dir, id: Id) -> Option<Self> {
        let dir = dir.open_dir(Path::new(&id.to_string())).ok()?;
        let saved = load(&dir, FILE)??;
        let mut shown = Agent::decode(saved.get("agent")?)?;
        let session = saved.get("session").and_then(Value::as_str);
        let session = session.filter(|session| is_session(session));
        shown.asks.clear();
        let number = |key: &str| match saved.get(key) {
            Some(Value::Number(number)) => number.as_u64(),
            _ => None,
        };
        let is_on = |key: &str| saved.get(key).and_then(Value::as_bool) == Some(true);
        let sources = saved.get("sources").and_then(Value::as_array);
        let sources = sources.into_iter().flatten();
        let sources = sources.filter_map(|one| one.as_str().map(str::to_owned));
        let mut kept = Self {
            named: is_on("named"),
            session: session.map(str::to_owned),
            copied: is_on("copied"),
            left: number("left"),
            count: None,
            changed: false,
            noted: number("noted").unwrap_or_default(),
            unnoted: is_on("unnoted"),
            sources: sources.collect(),
            ..Self::new(shown)
        };
        if kept.is_busy() {
            kept.turn(Condition::Stopped, kept.shown.changed);
        }
        (kept.shown.id == id).then_some(kept)
    }

    fn save(&self, dir: &Dir) -> Option<()> {
        let agent = Agent {
            asks: Vec::new(),
            ..self.shown.clone()
        };
        let session = self.session.clone().map_or(Value::Null, Value::String);
        let left = self.left.map(Number::from_u64);
        let sources = self.sources.iter().cloned().map(Value::String);
        let members = [
            ("agent", agent.encode()),
            ("session", session),
            ("copied", Value::Bool(self.copied)),
            ("left", left.map_or(Value::Null, Value::Number)),
            ("named", Value::Bool(self.named)),
            ("noted", Value::Number(Number::from_u64(self.noted))),
            ("unnoted", Value::Bool(self.unnoted)),
            ("sources", Value::Array(sources.collect())),
        ];
        let dir = dir.open_dir(Path::new(&self.shown.id.to_string())).ok()?;
        save(&dir, FILE, members)
    }

    fn trace(&mut self, act: &Act, now: u64) {
        let act = match act {
            Act::Told(text) => Act::Told(brief(text.lines())),
            Act::Asked(ask) => Act::Asked(Ask {
                what: brief(ask.what.lines()),
                detail: String::new(),
                cut: false,
                ..*ask
            }),
            Act::Settled { .. } => act.clone(),
            Act::Called { call, deed, what } if *deed == Deed::Run || call.starts_with("note-") => {
                if self.running.len() >= MAX_CALLS {
                    self.running.clear();
                }
                let submits = *deed == Deed::Run && submits(what);
                self.running.insert(call.clone(), submits);
                Act::Called {
                    call: call.clone(),
                    deed: *deed,
                    what: brief(what.lines()),
                }
            }
            Act::Returned { call, text, failed } => {
                let Some(submits) = self.running.remove(call) else {
                    return;
                };
                if submits && !failed {
                    self.submit(text, now);
                }
                Act::Returned {
                    call: call.clone(),
                    text: brief(text.lines().rev()),
                    failed: *failed,
                }
            }
            _ => return,
        };
        self.changed |= !act.is_command();
        self.shown.trace(Moment { at: now, act });
    }

    fn submit(&mut self, output: &str, now: u64) {
        let mut lines = output.lines().rev();
        let Some(pull) = lines.find_map(|line| Pull::found(now, line)) else {
            return;
        };
        let pulls = &mut self.shown.pulls;
        if !pulls.iter().any(|one| one.is_same(&pull)) {
            if pulls.len() >= MAX_PULLS {
                pulls.remove(0);
            }
            pulls.push(pull);
            self.changed = true;
        }
    }

    fn turn(&mut self, condition: Condition, now: u64) {
        if self.shown.condition == condition {
            return;
        }
        let end = match condition {
            Condition::Resting => Some(End::Done),
            Condition::Stopped => Some(End::Stopped),
            Condition::Failed => Some(End::Failed),
            _ => None,
        };
        if let Some(end) = end {
            let old = self.shown.trail.iter().rev();
            let old = old.take_while(|old| !matches!(old.act, Act::Turned { .. }));
            let told = old.filter(|old| matches!(old.act, Act::Told(_))).last();
            let act = Act::Turned {
                end,
                input: 0,
                output: 0,
                took: told.map_or(0, |told| now.saturating_sub(told.at)),
            };
            self.shown.trace(Moment { at: now, act });
            self.running.retain(|call, _| call.starts_with("note-"));
        }
        self.shown.condition = condition;
        self.shown.changed = now;
        self.changed = true;
        self.ended |= !condition.is_busy();
    }

    const fn is_busy(&self) -> bool {
        self.shown.condition.is_busy()
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        self.runner.signal(Signal::Kill);
    }
}

impl Live {
    fn is_leaving(&self) -> bool {
        self.runner.is_closed() && self.stopping.is_some()
    }

    fn takes_answers(&self) -> bool {
        let stays = self.over.is_none() && self.stopping.is_none();
        let listens = !self.runner.is_closed() && !self.runner.is_gone();
        stays && listens && (self.adapter.in_turn() || self.adapter.has_background())
    }

    fn call_back(&mut self, now: u64) {
        let outside = self.outside.values_mut();
        for one in outside.filter(|one| one.leaving.is_none()) {
            one.runner.signal(Signal::Term);
            one.leaving = Some(now);
        }
    }

    fn leave(&mut self, now: u64) {
        self.runner.signal(Signal::Term);
        self.runner.close();
        self.stopping = Some(now);
        self.call_back(now);
    }
}

impl Agents {
    pub(super) fn open(
        home: &Path,
        (dir, audit, [state, organized, ledger]): (Dir, Dir, [Dir; 3]),
        git: Git,
        tell: SyncSender<Event>,
        is_known: impl Fn(Id) -> bool,
    ) -> Self {
        let names = dir.entries().unwrap_or_default().into_iter();
        let ids = names.filter_map(|entry| Id::parse(entry.name.to_str()?).ok());
        let kept = ids.filter_map(|id| Kept::load(&dir, id));
        let mut kept: Vec<_> = kept.filter(|one| is_known(one.shown.space)).collect();
        kept.sort_by_key(|one| (one.shown.archived, std::cmp::Reverse(one.shown.changed)));
        kept.truncate(MAX_AGENTS);
        kept.sort_by_key(|one| one.shown.id);
        Self {
            tools: tools::Tools::default(),
            home: home.to_owned(),
            dir,
            audit,
            git,
            kept,
            live: BTreeMap::new(),
            queue: VecDeque::new(),
            runs: 0,
            journal: Journal::open(state, tell.clone()),
            organized: Registry::open(organized),
            ledger: Book::open(ledger),
            tell,
            fresh: Vec::new(),
            checkups: Vec::new(),
            checking: 0,
            entering: None,
            lapsed: None,
        }
    }

    pub(super) fn checkups(&self) -> &[Checkup] {
        &self.checkups
    }

    pub(super) fn check(&mut self) {
        if self.checking > 0 {
            return;
        }
        for provider in Provider::ALL {
            let (home, tell) = (self.home.clone(), self.tell.clone());
            let builder = thread::Builder::new().name("check".to_owned());
            let started = builder.spawn(move || {
                let _ = tell.send(Event::Checked(check(&home, provider)));
            });
            self.checking += usize::from(started.is_ok());
        }
    }

    pub(super) fn sign_in(&mut self, provider: Provider) -> Result<(), Refusal> {
        let adapter = signing_in(provider).ok_or(Refusal::Invalid)?;
        self.runs += 1;
        let (home, tell, run) = (self.home.clone(), self.tell.clone(), self.runs);
        let builder = thread::Builder::new().name("sign in".to_owned());
        let started = builder.spawn(move || {
            let _ = tell.send(Event::Entered(run, sign_in(&home, provider, adapter)));
        });
        started.map_err(|_| Refusal::Unstarted)?;
        self.entering = Some((provider, run));
        let mut checkups = self.checkups.iter_mut();
        if let Some(checkup) = checkups.find(|checkup| checkup.provider == provider) {
            checkup.trouble = Some(ENTERING.to_owned());
        }
        Ok(())
    }

    pub(super) fn entered(&mut self, run: u64, (checkup, entered): (Checkup, bool)) {
        if self.entering == Some((checkup.provider, run)) {
            self.entering = None;
            self.lapsed = self.lapsed.filter(|_| !entered);
            self.put(checkup);
        }
    }

    pub(super) fn checked(&mut self, mut checkup: Checkup) {
        self.checking = self.checking.saturating_sub(1);
        let provider = Some(checkup.provider);
        checkup.signed_out |= checkup.trouble.is_none() && self.lapsed == provider;
        let entering = self.entering.map(|(provider, _)| provider);
        if checkup.signed_out && entering == provider {
            checkup.trouble = Some(ENTERING.to_owned());
        }
        self.put(checkup);
    }

    fn lapse(&mut self, id: Id) {
        self.lapsed = self.agent(id).ok().map(|agent| agent.setup.provider);
        let mut checkups = self.checkups.iter_mut();
        let checkup = checkups.find(|checkup| Some(checkup.provider) == self.lapsed);
        if let Some(checkup) = checkup {
            checkup.signed_out = true;
        }
    }

    fn put(&mut self, checkup: Checkup) {
        self.checkups.retain(|old| old.provider != checkup.provider);
        self.checkups.push(checkup);
        let place = |checkup: &Checkup| {
            let mut all = Provider::ALL.iter();
            all.position(|provider| *provider == checkup.provider)
        };
        self.checkups.sort_by_key(place);
    }

    pub(super) fn all(&self) -> impl Iterator<Item = &Agent> {
        self.kept.iter().map(|kept| &kept.shown)
    }

    pub(super) fn is_working(&self) -> bool {
        self.kept.iter().any(Kept::is_busy)
    }

    pub(super) fn is_live(&self) -> bool {
        !(self.live.is_empty() && self.queue.is_empty())
    }

    pub(super) fn save(&mut self) -> bool {
        let mut saved = true;
        for kept in self.kept.iter_mut().filter(|kept| kept.changed) {
            kept.changed = kept.save(&self.dir).is_none();
            saved &= !kept.changed;
        }
        saved
    }

    pub(super) fn has_fresh(&self) -> bool {
        !self.fresh.is_empty()
    }

    pub(super) fn fresh(&mut self) -> Vec<Fresh> {
        std::mem::take(&mut self.fresh)
    }

    fn kept(&mut self, id: Id) -> Result<&mut Kept, Refusal> {
        let mut kept = self.kept.iter_mut();
        kept.find(|kept| kept.shown.id == id)
            .ok_or(Refusal::Missing)
    }

    pub(super) fn agent(&self, id: Id) -> Result<&Agent, Refusal> {
        let mut all = self.all();
        all.find(|agent| agent.id == id).ok_or(Refusal::Missing)
    }

    fn folder(&self, id: Id) -> Option<Dir> {
        self.dir.open_dir(Path::new(&id.to_string())).ok()
    }

    pub(super) fn is_noting(&self) -> bool {
        let on = self.journal.vault().is_some();
        self.kept
            .iter()
            .any(|kept| kept.noting || on && kept.ended && !kept.is_busy())
    }

    pub(super) fn journal(&mut self, store: &Store) {
        let Some(vault) = self.journal.vault().cloned() else {
            self.kept.iter_mut().for_each(|kept| kept.ended = false);
            return;
        };
        for kept in &mut self.kept {
            if !kept.ended || kept.noting || kept.is_busy() {
                continue;
            }
            kept.ended = false;
            let agent = &kept.shown;
            let note = agent.note.as_ref().filter(|note| note.vault == vault);
            let found = store.whereabouts(agent.space);
            let dir = self.dir.open_dir(Path::new(&agent.id.to_string())).ok();
            let (Some((project, space)), Some(dir)) = (found, dir) else {
                continue;
            };
            if kept.unnoted {
                continue;
            }
            let lines = recorded(&dir).into_iter();
            let lines: Vec<Line> = lines.filter(|line| line.number >= kept.noted).collect();
            let upto = lines.last().map_or(kept.noted, |last| last.number + 1);
            let moments: Vec<Moment> = lines.into_iter().map(|line| line.moment).collect();
            let job = Job {
                agent: agent.id,
                path: note.map(|note| note.path.clone()),
                title: format!("{} {}", session::day(agent.opened), agent.title),
                fields: session::fields(agent, project, space),
                sections: session::sections(&moments, agent, &space.path),
                vault: vault.clone(),
                upto,
            };
            kept.noting = self.journal.send(job);
        }
    }

    pub(super) fn journaled(&mut self, id: Id, entry: Option<Entry>) {
        let Ok(kept) = self.kept(id) else {
            return;
        };
        kept.noting = false;
        let Some(Entry { vault, path, upto }) = entry else {
            return;
        };
        kept.noted = upto;
        kept.unnoted = path.is_none();
        kept.shown.note = path.map(|path| Noted { vault, path });
        kept.changed = true;
    }

    pub(super) fn keep_journal(&mut self, vault: Option<String>) -> Result<(), Refusal> {
        if vault.as_ref() != self.journal.vault() {
            self.journal.keep_in(vault)?;
            for kept in &mut self.kept {
                kept.unnoted = false;
            }
        }
        Ok(())
    }

    fn origin(&self, agent: &Agent, store: &Store, form: &str) -> Result<Origin, Refusal> {
        let (project, space) = store.whereabouts(agent.space).ok_or(Refusal::Missing)?;
        let vault = agent.setup.notes.as_ref().map(|notes| notes.vault.clone());
        let vault = vault.ok_or(Refusal::Denied)?;
        let session = agent.note.as_ref().filter(|note| note.vault == vault);
        let session = session.map(|note| stem(&note.path).to_owned());
        let kept = self.kept.iter().find(|kept| kept.shown.id == agent.id);
        let organizing = agent.setup.organizing.as_ref();
        let sources = match organizing.and(kept) {
            Some(kept) => kept.sources.clone(),
            None => session.into_iter().collect(),
        };
        let folder = self.organized.folder(&vault).to_owned();
        Ok(Origin {
            agent: agent.id,
            fields: session::origin(agent, project, space),
            previous: self.organized.previous(&vault, form, &sources),
            vault,
            sources,
            forms: organizing.map_or_else(Vec::new, |one| one.forms.clone()),
            folder,
            at: now(),
        })
    }

    pub(super) const fn organized(&self) -> &Registry {
        &self.organized
    }

    pub(super) fn place_organized(
        &mut self,
        vault: &str,
        folder: &str,
        now: u64,
    ) -> Result<(), Refusal> {
        self.organized.can_place(folder)?;
        placed(&self.audit, vault, folder, now).ok_or(Refusal::Unsaved)?;
        self.organized.place(vault, folder)
    }

    pub(super) fn confirm(
        &mut self,
        id: Id,
        path: &str,
        digest: &str,
        now: u64,
    ) -> Result<(), Refusal> {
        let entry = self.organized.get(id).ok_or(Refusal::Missing)?;
        confirmed(&self.audit, entry, digest, now).ok_or(Refusal::Unsaved)?;
        keep(entry, path, digest, now)?;
        self.organized.kept(id, digest)
    }

    pub(super) const fn recorded(&self) -> u64 {
        self.organized.serial + self.ledger.serial
    }

    pub(super) fn ledger(&self, vault: &str) -> Ledger {
        self.ledger.of(vault)
    }

    pub(super) fn judge(&mut self, new: Judged, now: u64) -> Result<(), Refusal> {
        is_there(&new)?;
        settled(&self.audit, &new, now).ok_or(Refusal::Unsaved)?;
        self.ledger.judge(new)
    }

    pub(super) fn turn_down(&mut self, ids: &[Id]) -> Result<(), Refusal> {
        self.ledger.dismiss(ids)
    }

    fn claim(&mut self, id: Id, claim: Claim, at: u64) -> Result<String, &'static str> {
        let Claim {
            path,
            item,
            verdict,
            evidence,
        } = claim;
        let unkept = "제안을 기록하지 못했습니다";
        let agent = self.agent(id).map_err(|_| unkept)?;
        let (title, notes) = (agent.title.clone(), agent.setup.notes.as_ref());
        let proposal = Proposal {
            id: Id::new().map_err(|_| unkept)?,
            vault: notes.ok_or(unkept)?.vault.clone(),
            path,
            item,
            verdict,
            evidence,
            agent: id,
            title,
            at,
        };
        let told = format!("{}에 {}를 제안했습니다", proposal.item, verdict.name());
        let others = self.ledger.propose(proposal).map_err(|_| unkept)?;
        let others: Vec<_> = others.iter().map(|one| one.verdict.name()).collect();
        Ok(match others.as_slice() {
            [] => format!("{told}. 사용자가 보고 확정합니다"),
            others => format!(
                "{told}. 다른 에이전트의 제안은 {}입니다. 사용자가 보고 확정합니다",
                others.join(", ")
            ),
        })
    }

    pub(super) fn journal_vault(&self) -> Option<&String> {
        self.journal.vault()
    }

    pub(super) fn follow(&mut self, id: Id) -> Result<Timeline, Refusal> {
        self.kept(id)?;
        let dir = self.folder(id).ok_or(Refusal::Missing)?;
        let mut timeline = Timeline::default();
        let (mut size, mut after) = (0, None);
        for line in recorded(&dir).into_iter().rev() {
            size += line.size as u64;
            let apart = after.is_some_and(|after| line.number.saturating_add(1) != after);
            if apart || size > MAX_TAIL || timeline.moments.len() >= MAX_MOMENTS {
                break;
            }
            after = Some(line.number);
            timeline.first = line.number;
            timeline.moments.push(line.moment);
        }
        timeline.moments.reverse();
        Ok(timeline)
    }

    fn note(&mut self, id: Id, act: Act, now: u64) {
        let Some(dir) = self.folder(id) else {
            return;
        };
        let Ok(kept) = self.kept(id) else {
            return;
        };
        let last = || recorded(&dir).last().map(|last| last.number);
        let next = || last().map_or(0, |last| last.saturating_add(1));
        let number = kept.count.unwrap_or_else(next);
        kept.count = Some(number.saturating_add(1));
        let act = masked(act, &mut kept.unended);
        kept.trace(&act, now);
        let moment = Moment { at: now, act };
        let mut line = moment.encode();
        let n = Value::Number(Number::from_u64(number));
        line.insert("n".to_owned(), n);
        let line = to_string(&Value::Object(line)).unwrap_or_default();
        let _ = append(&dir, EVENTS, format!("{line}\n").as_bytes());
        let size = line.len();
        let fits = |last: &&mut Fresh| {
            let many = last.timeline.moments.len() >= MAX_MOMENTS;
            last.id == id && !many && last.size + size <= MAX_NEWS
        };
        if let Some(last) = self.fresh.last_mut().filter(fits) {
            last.timeline.moments.push(moment);
            last.size += size;
            return;
        }
        let timeline = Timeline {
            first: number,
            moments: vec![moment],
        };
        self.fresh.push(Fresh { id, timeline, size });
    }

    fn oldest(&self) -> Result<Option<Id>, Refusal> {
        if self.kept.len() < MAX_AGENTS {
            return Ok(None);
        }
        let old = self.kept.iter().filter(|kept| kept.shown.archived);
        let old = old.min_by_key(|kept| kept.shown.changed);
        old.map(|kept| Some(kept.shown.id)).ok_or(Refusal::Full)
    }

    fn admit(
        &mut self,
        space: Id,
        setup: Setup,
        title: String,
        kin: Option<Kin>,
        now: u64,
    ) -> Result<Id, Refusal> {
        let id = Id::new().map_err(|_| Refusal::Unstarted)?;
        let made = self.dir.create_dir(Path::new(&id.to_string()));
        made.map_err(|_| Refusal::Unsaved)?;
        self.kept.push(Kept::new(Agent {
            id,
            space,
            setup,
            title,
            labels: Vec::new(),
            condition: Condition::Starting,
            opened: now,
            changed: now,
            model: None,
            tokens: 0,
            asks: Vec::new(),
            trail: Vec::new(),
            past: Past::default(),
            archived: false,
            away: false,
            note: None,
            pulls: Vec::new(),
            kin,
        }));
        Ok(id)
    }

    pub(super) fn run(&mut self, order: Order, folder: &str, now: u64) -> Result<Id, Refusal> {
        self.program(&order.setup, folder)?;
        let title = title(&order.text);
        let mut words = Words::new(order.text, &order.attached)?;
        if let Some(organizing) = &order.setup.organizing {
            words.sent = format!("{}\n{}", brief_of(&organizing.forms), words.sent);
        }
        helpers::first_words(order.kin, &mut words);
        let old = self.oldest()?;
        let id = self.admit(order.space, order.setup, title, order.kin, now)?;
        let entered = self.enter(id, folder, vec![words.sent], now);
        if let Err(refusal) = entered {
            self.kept.pop();
            let _ = self.dir.remove_dir(Path::new(&id.to_string()));
            return Err(refusal);
        }
        self.kept.retain(|kept| Some(kept.shown.id) != old);
        self.note(id, Act::Told(words.told), now);
        Ok(id)
    }

    pub(super) fn sessions(&self) -> HashSet<String> {
        let sessions = self.kept.iter().filter_map(|kept| kept.session.clone());
        sessions.collect()
    }

    pub(super) fn strangers(&self, found: Vec<Session>) -> Vec<Session> {
        let own = |one: &Session| {
            let mut kept = self.kept.iter();
            kept.any(|kept| kept.session.as_ref() == Some(&one.id))
        };
        let found = found.into_iter().filter(|one| !own(one));
        let found = found.map(|one| Session {
            title: title(&one.title),
            ..one
        });
        found.collect()
    }

    pub(super) fn adopt(
        &mut self,
        space: Id,
        session: Session,
        folder: &str,
        now: u64,
    ) -> Result<Id, Refusal> {
        let setup = Setup::usual(Provider::Claude);
        self.program(&setup, folder)?;
        let old = self.oldest()?;
        let id = self.admit(space, setup, session.title, None, now)?;
        self.kept.retain(|kept| Some(kept.shown.id) != old);
        let kept = self.kept(id)?;
        kept.shown.condition = Condition::Resting;
        kept.session = Some(session.id);
        kept.copied = true;
        self.catch_up(id, folder, 0);
        Ok(id)
    }

    fn catch_up(&mut self, id: Id, folder: &str, since: u64) {
        let Ok(kept) = self.kept(id) else {
            return;
        };
        let (session, provider) = (kept.session.clone(), kept.shown.setup.provider);
        let session = session.filter(|_| provider == Provider::Claude);
        let moments = session.map(|session| recall(&self.home, folder, &session, since));
        for Moment { at, act } in moments.into_iter().flatten() {
            self.note(id, act, at);
        }
    }

    pub(super) fn reopen(&mut self, id: Id, folder: &str, now: u64) -> Result<(), Refusal> {
        let agent = self.agent(id)?;
        if agent.condition.is_busy() || agent.away {
            return Err(Refusal::Working);
        }
        if let Some(live) = self.live.get_mut(&id) {
            live.leave(now);
        }
        let kept = self.kept.iter().find(|kept| kept.shown.id == id);
        let kept = kept.ok_or(Refusal::Missing)?;
        self.opening(kept, folder)?;
        record(&self.audit, &kept.shown, &Decision::Reopened, now).ok_or(Refusal::Unsaved)
    }

    fn opening(&self, kept: &Kept, folder: &str) -> Result<Vec<String>, Refusal> {
        let setup = &kept.shown.setup;
        let flag = reopening(setup.provider).filter(|_| setup.organizing.is_none());
        let flag = flag.ok_or(Refusal::Invalid)?;
        let session = kept.session.as_ref().filter(|_| !kept.copied);
        let session = session.ok_or(Refusal::Missing)?;
        let program = self.program(setup, folder)?;
        let program = program.to_str().ok_or(Refusal::Unusable)?;
        Ok([program, flag, session].map(str::to_owned).to_vec())
    }

    pub(super) fn handed(&self, id: Id, folder: &str) -> Result<Vec<String>, Refusal> {
        if self.live.contains_key(&id) {
            return Err(Refusal::Working);
        }
        let kept = self.kept.iter().find(|kept| kept.shown.id == id);
        self.opening(kept.ok_or(Refusal::Missing)?, folder)
    }

    pub(super) fn part(&mut self, away: &HashSet<Id>, store: &Store, now: u64) {
        let mut back = Vec::new();
        for kept in &mut self.kept {
            let id = kept.shown.id;
            let was = kept.left;
            kept.shown.away = away.contains(&id);
            kept.left = kept.shown.away.then(|| was.unwrap_or(now));
            kept.changed |= kept.left != was;
            let space = store
                .space(kept.shown.space)
                .filter(|_| kept.left.is_none());
            let folder = space.map(|(space, _)| space.path.clone());
            back.extend(was.zip(folder).map(|(since, folder)| (id, folder, since)));
        }
        for (id, folder, since) in back {
            self.catch_up(id, &folder, since);
        }
    }

    pub(super) fn seat(&self, id: Id, store: &Store) -> Result<String, Refusal> {
        let agent = self.agent(id)?;
        if agent.setup.organizing.is_some() {
            return self.desk();
        }
        let (space, _) = store.space(agent.space).ok_or(Refusal::Missing)?;
        Ok(space.path.clone())
    }

    fn desk(&self) -> Result<String, Refusal> {
        let desk = self.home.join(ROOT).join(DESK);
        let made = DirBuilder::new().mode(0o700).create(&desk);
        let there = made.is_ok() || desk.is_dir();
        let mut inside = read_dir(&desk).map_err(|_| Refusal::Unsaved)?;
        let empty = there && inside.next().is_none();
        let desk = desk.to_str().filter(|_| empty);
        desk.map(str::to_owned).ok_or(Refusal::Unsaved)
    }

    fn talked(
        &mut self,
        id: Id,
        vault: &str,
        folder: &str,
    ) -> Result<(Excerpt, Option<String>), Refusal> {
        let agent = self.agent(id)?.clone();
        let timeline = self.follow(id)?;
        let mut text = String::new();
        for section in session::sections(&timeline.moments, &agent, folder)
            .iter()
            .rev()
        {
            let section = section.trim_start();
            if text.is_empty() && section.len() > MAX_EXCERPT {
                let start = section.ceil_char_boundary(section.len() - MAX_EXCERPT / 2);
                text = format!("{CUT}{}", section.get(start..).unwrap_or_default());
            }
            if text.len() + section.len() > MAX_EXCERPT {
                break;
            }
            text = format!("{section}\n{text}");
        }
        let note = agent.note.as_ref().filter(|note| note.vault == vault);
        let source = note.map(|note| stem(&note.path).to_owned());
        let name = source.as_ref().unwrap_or(&agent.title);
        let excerpt = Excerpt::new(name, &text);
        let told = !excerpt.text.is_empty();
        told.then_some((excerpt, source)).ok_or(Refusal::Missing)
    }

    fn organize(
        &mut self,
        order: Order,
        attached: Vec<Excerpt>,
        sources: Vec<String>,
        now: u64,
    ) -> Result<Id, Refusal> {
        let desk = self.desk()?;
        let id = self.run(Order { attached, ..order }, &desk, now)?;
        if let Ok(kept) = self.kept(id) {
            kept.sources = sources;
            kept.changed = true;
        }
        Ok(id)
    }

    fn has_room(&self) -> bool {
        self.live.len() < seats(&self.home)
    }

    fn enter(&mut self, id: Id, folder: &str, texts: Vec<String>, now: u64) -> Result<(), Refusal> {
        if self.queue.is_empty() && self.has_room() {
            return self.start(id, folder, texts, now);
        }
        let setup = self.kept(id)?.shown.setup.clone();
        self.program(&setup, folder)?;
        self.queue.push_back(Queued {
            id,
            folder: folder.to_owned(),
            texts,
        });
        self.kept(id)?.turn(Condition::Waiting, now);
        Ok(())
    }

    fn unqueue(&mut self, id: Id, now: u64) {
        let before = self.queue.len();
        self.queue.retain(|queued| queued.id != id);
        if self.queue.len() < before
            && let Ok(kept) = self.kept(id)
        {
            kept.turn(Condition::Stopped, now);
        }
    }

    fn call_in(&mut self, now: u64) {
        let ready = self.live.values().all(|live| live.ready);
        if self.queue.is_empty() || !ready || !self.has_room() {
            return;
        }
        let Some(Queued { id, folder, texts }) = self.queue.pop_front() else {
            return;
        };
        if let Err(refusal) = self.start(id, &folder, texts, now) {
            let name = self.name(id);
            let trouble = format!("{name} 시작하지 못했습니다. {}", cause(refusal));
            self.fail(id, &trouble, now);
        }
    }

    fn name(&mut self, id: Id) -> &'static str {
        let provider = self.kept(id).map(|kept| kept.shown.setup.provider);
        match provider {
            Ok(Provider::Claude) => "claude를",
            Ok(Provider::Agy) => "agy를",
            Ok(Provider::Codex) => "codex를",
            Ok(Provider::Plain) | Err(_) => "명령을",
        }
    }

    fn program(&self, setup: &Setup, folder: &str) -> Result<PathBuf, Refusal> {
        let folder = Path::new(folder);
        Dir::open(folder).map_err(|_| Refusal::Unusable)?;
        let program = locate(&self.home, setup)?;
        guard(setup.provider, &self.home, folder)?;
        Ok(program)
    }

    fn start(
        &mut self,
        id: Id,
        folder: &str,
        mut texts: Vec<String>,
        now: u64,
    ) -> Result<(), Refusal> {
        let kept = self.kept(id)?;
        let (session, shown) = (kept.session.clone(), kept.shown.clone());
        let copied = kept.copied;
        let setup = &shown.setup;
        let provider = setup.provider;
        let program = self.program(setup, folder)?;
        let dir = self.folder(id).ok_or(Refusal::Unsaved)?;
        let place = Path::new(folder);
        let instructions = match provider {
            Provider::Claude if setup.organizing.is_none() => {
                instruct(&self.home, place, &dir, &id.to_string())
            }
            _ => None,
        };
        let guarding = stand_by(&self.home, &self.dir, provider);
        if guarding.is_none() && watch(provider).is_some() {
            return Err(Refusal::Unsaved);
        }
        self.runs += 1;
        let run = self.runs;
        let scratch = (provider == Provider::Codex).then(|| Scratch::new(id, run));
        let scratch = scratch.map(|scratch| scratch.ok_or(Refusal::Unsaved));
        let scratch = scratch.transpose()?;
        let fence = scratch.as_ref().map(|scratch| {
            let fence = fence(&self.home, place, &program, scratch.path());
            fence.ok_or(Refusal::Unsaved)
        });
        let mut fence = fence.transpose()?;
        if let Some(fence) = fence.as_mut().filter(|_| setup.organizing.is_some()) {
            fence.guides.clear();
        }
        let granted = !setup.grant().is_empty();
        let program_path = granted
            .then(|| std::env::current_exe().ok())
            .flatten()
            .filter(|p| p.to_str().is_some());
        if granted && program_path.is_none() {
            self.note(
                id,
                Act::Trouble("노트 도구를 붙이지 못했습니다. 실행 파일을 찾지 못했습니다".into()),
                now,
            );
        }
        let opening = Opening {
            tools: program_path.as_deref(),
            grant: setup.grant(),
            home: self.home.to_str().ok_or(Refusal::Unusable)?,
            folder,
            session: session.as_deref(),
            copied,
            model: setup.model.as_deref(),
            manner: setup.manner,
            instructions: instructions.as_deref(),
            watch: guarding.as_deref(),
            fence: fence.as_ref(),
        };
        let errand = match &setup.command {
            Some(command) if !texts.is_empty() => {
                let errand = errand(command, &texts.remove(0)).ok_or(Refusal::Invalid)?;
                let decision = Decision::Launched(command);
                record(&self.audit, &shown, &decision, now).ok_or(Refusal::Unsaved)?;
                Some(errand)
            }
            _ => None,
        };
        let tell = self.tell.clone();
        let told = move |told| tell.send(Event::Agent(id, run, told)).is_ok();
        let (arguments, input) = match errand {
            Some(errand) => (errand.arguments, errand.input),
            None => (arguments(provider, Some(&opening)), None),
        };
        let task = Task {
            provider,
            program: &program,
            folder: place,
            arguments: &arguments,
            scratch,
        };
        let runner = Runner::start(&self.home, task, told);
        let mut runner = runner.ok_or(Refusal::Unstarted)?;
        let adapter = adapter(provider, now, Some(&opening));
        let condition = if setup.is_plain() {
            runner.hand(input);
            Condition::Working
        } else {
            runner.write(&adapter.greet());
            Condition::Starting
        };
        self.live.insert(
            id,
            Live {
                calls: 0,
                adapter,
                runner,
                outside: BTreeMap::new(),
                over: None,
                run,
                folder: folder.to_owned(),
                ready: setup.is_plain(),
                waiting: texts,
                told: 0,
                used: 0,
                since: now,
                lasting: None,
                rested: None,
                stopping: None,
                gone: None,
            },
        );
        self.kept(id)?.turn(condition, now);
        Ok(())
    }

    pub(super) fn adapt(&mut self, id: Id, change: Decision, now: u64) -> Result<(), Refusal> {
        let kept = self.kept.iter_mut().find(|kept| kept.shown.id == id);
        let kept = kept.ok_or(Refusal::Missing)?;
        if kept.shown.setup.is_plain() || kept.shown.setup.organizing.is_some() {
            return Err(Refusal::Invalid);
        }
        let mut setup = kept.shown.setup.clone();
        match &change {
            Decision::Adapted(manner) => setup.manner = *manner,
            Decision::Notes(notes) => setup.notes.clone_from(notes),
            Decision::Helpers(allowed) if kept.shown.takes_helpers() => setup.helpers = *allowed,
            _ => return Err(Refusal::Invalid),
        }
        if kept.shown.setup == setup {
            return Ok(());
        }
        if kept.is_busy() {
            return Err(Refusal::Working);
        }
        record(&self.audit, &kept.shown, &change, now).ok_or(Refusal::Unsaved)?;
        kept.shown.setup = setup;
        kept.changed = true;
        if let Some(live) = self.live.get_mut(&id) {
            live.leave(now);
        }
        Ok(())
    }

    pub(super) fn cap(&mut self, id: Id, cap: Option<u64>, now: u64) -> Result<(), Refusal> {
        let kept = self.kept.iter_mut().find(|kept| kept.shown.id == id);
        let kept = kept.ok_or(Refusal::Missing)?;
        if kept.shown.setup.is_plain() {
            return Err(Refusal::Invalid);
        }
        if kept.shown.setup.cap != cap {
            let decision = Decision::Capped(cap);
            record(&self.audit, &kept.shown, &decision, now).ok_or(Refusal::Unsaved)?;
            kept.shown.setup.cap = cap;
            kept.changed = true;
        }
        self.stop_spent(id, now);
        Ok(())
    }

    fn stop_spent(&mut self, id: Id, now: u64) {
        let kept = self.kept.iter().find(|kept| kept.shown.id == id);
        let over = kept.is_some_and(|kept| kept.is_busy() && kept.shown.is_spent());
        let live = self.live.get(&id);
        if over && live.is_none_or(|live| live.stopping.is_none()) {
            self.note(id, Act::Trouble(SPENT.to_owned()), now);
            let _ = self.halt(id, now);
        }
    }

    pub(super) fn say(
        &mut self,
        id: Id,
        folder: &str,
        words: Words,
        now: u64,
    ) -> Result<(), Refusal> {
        let Words { told, sent } = words;
        let shown = &self.kept(id)?.shown;
        let provider = shown.setup.provider;
        if shown.is_spent() {
            return Err(Refusal::Spent);
        }
        if shown.away {
            return Err(Refusal::Away);
        }
        let mut queue = self.queue.iter_mut();
        if let Some(queued) = queue.find(|queued| queued.id == id) {
            let room = queued.texts.len() < MAX_TOLD;
            room.then_some(()).ok_or(Refusal::Full)?;
            queued.texts.push(sent);
        } else if let Some(live) = self.live.get_mut(&id) {
            guard(provider, &self.home, Path::new(folder))?;
            let ready = live.ready && !live.runner.is_closed();
            let full = match ready {
                true => live.told > MAX_TOLD,
                false => live.waiting.len() >= MAX_TOLD,
            };
            if full {
                return Err(Refusal::Full);
            }
            (live.rested, live.lasting) = (None, None);
            if !ready {
                live.waiting.push(sent);
            } else if live.runner.write(&live.adapter.say(&sent, now)) {
                live.told += 1;
            } else {
                return Err(Refusal::Unstarted);
            }
            let condition = if ready || provider == Provider::Plain {
                Condition::Working
            } else {
                Condition::Starting
            };
            self.kept(id)?.turn(condition, now);
        } else {
            self.enter(id, folder, vec![sent], now)?;
        }
        self.note(id, Act::Told(told), now);
        let kept = self.kept(id)?;
        kept.changed |= std::mem::take(&mut kept.shown.archived);
        Ok(())
    }

    pub(super) fn settle(
        &mut self,
        id: Id,
        ask: u64,
        allowed: bool,
        judge: Judge,
        rule: &str,
        now: u64,
    ) -> Result<(), Refusal> {
        let kept = self.kept.iter().find(|kept| kept.shown.id == id);
        let agent = &kept.ok_or(Refusal::Missing)?.shown;
        let asked = agent.asks.iter().find(|each| each.id == ask);
        let asked = asked.ok_or(Refusal::Missing)?;
        let cut = asked.cut;
        if allowed && cut {
            return Err(Refusal::Denied);
        }
        let live = self.live.get_mut(&id).ok_or(Refusal::Missing)?;
        if allowed && !live.takes_answers() {
            return Err(Refusal::Missing);
        }
        let kept = judged(&self.audit, agent, asked, (allowed, judge, rule), now);
        if allowed && kept.is_none() {
            return Err(Refusal::Unsaved);
        }
        let why = match judge {
            Judge::Person if cut => {
                "The user could not read the whole request, so it was refused. If it is still needed, ask again in smaller parts."
            }
            Judge::Person => "The user refused this request.",
            Judge::Time => "Nobody answered this request in time. Do not repeat it.",
            Judge::Rule => {
                "Refused without asking the user: this is never allowed, or too many requests are waiting."
            }
            Judge::End => "Nobody answered this request: the work is being stopped.",
        };
        if self.tools.approvals.contains_key(&ask) {
            self.settled(id, ask, allowed, judge, now);
            self.decide(ask, allowed, why);
            return Ok(());
        }
        let answer = live.adapter.settle(ask, allowed, why);
        let sent = match answer.ok_or(Refusal::Missing)? {
            Answer::Reply(reply) => live.runner.write(&reply),
            Answer::Run(command) => self.launch(id, ask, &command),
        };
        self.settled(id, ask, allowed && sent, judge, now);
        if allowed && !sent {
            self.report(id, ask, ("", None), now);
        }
        sent.then_some(()).ok_or(Refusal::Unstarted)
    }

    fn withdrawn(&mut self, id: Id, ask: u64, now: u64) {
        if let Ok(agent) = self.agent(id)
            && let Some(asked) = agent.asks.iter().find(|each| each.id == ask)
        {
            let _ = judged(&self.audit, agent, asked, (false, Judge::End, ""), now);
        }
        self.settled(id, ask, false, Judge::End, now);
    }

    fn launch(&mut self, id: Id, ask: u64, command: &str) -> bool {
        let live = self.live.get_mut(&id);
        let Some(live) = live.filter(|live| live.outside.len() < MAX_OUTSIDE) else {
            return false;
        };
        let (run, tell) = (live.run, self.tell.clone());
        let arguments = ["-c", SCRIPT, "kestrel", command].map(OsString::from);
        let task = Task {
            provider: Provider::Plain,
            program: Path::new(SHELL),
            folder: Path::new(&live.folder),
            arguments: &arguments,
            scratch: None,
        };
        let told = move |told| tell.send(Event::Outside((id, run, ask), told)).is_ok();
        let Some(mut runner) = Runner::start(&self.home, task, told) else {
            return false;
        };
        runner.hand(None);
        let outside = Outside {
            runner,
            printed: String::new(),
            leaving: None,
        };
        live.outside.insert(ask, outside);
        true
    }

    pub(super) fn overhear(&mut self, (id, run, ask): (Id, u64, u64), told: Told, now: u64) {
        let live = self.live.get_mut(&id).filter(|live| live.run == run);
        let Some(live) = live else {
            return;
        };
        match told {
            Told::Heard(piece) => {
                if let Some((one, piece)) = live.outside.get_mut(&ask).zip(piece.as_str()) {
                    one.printed.push_str(piece);
                    one.printed.push('\n');
                }
            }
            Told::Ended(status, _) => self.came_back(id, ask, status, now),
        }
    }

    fn came_back(&mut self, id: Id, ask: u64, status: Option<ExitStatus>, now: u64) {
        let live = self.live.get_mut(&id);
        let one = live.and_then(|live| Some((live.outside.remove(&ask)?, live)));
        let Some((one, live)) = one else {
            return;
        };
        if live.over.is_none() && !live.runner.is_closed() {
            let code = match status {
                Some(ExitStatus::Exited(code)) => Some(code),
                _ => None,
            };
            self.report(id, ask, (&mask_text(&one.printed), code), now);
        }
        self.wind_up(id, now);
    }

    fn wind_up(&mut self, id: Id, now: u64) {
        let live = self.live.get_mut(&id);
        let live = live.filter(|live| live.outside.is_empty());
        if let Some((status, words)) = live.and_then(|live| live.over.take()) {
            self.ended(id, status, &words, now);
        }
    }

    fn report(&mut self, id: Id, ask: u64, (printed, code): (&str, Option<i32>), now: u64) {
        let live = self.live.get_mut(&id);
        let heard = live.map(|live| live.adapter.report(ask, printed, code, now));
        for heard in heard.unwrap_or_default() {
            self.take(id, heard, now);
        }
    }

    fn settled(&mut self, id: Id, ask: u64, allowed: bool, judge: Judge, now: u64) {
        let Ok(kept) = self.kept(id) else {
            return;
        };
        let before = kept.shown.asks.len();
        kept.shown.asks.retain(|each| each.id != ask);
        if kept.shown.asks.len() == before {
            return;
        }
        kept.shown.changed = now;
        let act = Act::Settled {
            ask,
            allowed,
            judge,
        };
        self.note(id, act, now);
    }

    fn refuse_all(&mut self, id: Id, now: u64) {
        let asks = self.kept(id).map(|kept| kept.shown.asks.clone());
        for ask in asks.unwrap_or_default() {
            let settled = self.settle(id, ask.id, false, Judge::End, "", now);
            if settled.is_err() {
                self.settled(id, ask.id, false, Judge::End, now);
            }
        }
    }

    pub(super) fn sweep(&mut self, now: u64) {
        let idle = self.live.iter().filter(|(_, live)| !live.takes_answers());
        for id in idle.map(|(id, _)| *id).collect::<Vec<_>>() {
            self.refuse_all(id, now);
            if let Some(live) = self.live.get_mut(&id) {
                live.call_back(now);
            }
        }
    }

    pub(super) fn halt(&mut self, id: Id, now: u64) -> Result<(), Refusal> {
        let busy = self.kept(id)?.is_busy();
        for young in self.helpers(id).map(|one| one.id).collect::<Vec<_>>() {
            self.halt(young, now)?;
        }
        self.unqueue(id, now);
        if !busy || !self.live.contains_key(&id) {
            return Ok(());
        }
        self.refuse_all(id, now);
        let Some(live) = self.live.get_mut(&id) else {
            return Ok(());
        };
        live.waiting.clear();
        if live.stopping.is_none() {
            live.stopping = Some(now);
            let message = live.adapter.stop();
            let listens = live.ready && !live.runner.is_closed();
            let listens = listens && !live.adapter.has_background();
            let write = |message| live.runner.write(&message);
            if !listens || !message.is_none_or(write) {
                live.leave(now);
            }
        }
        Ok(())
    }

    pub(super) fn shelve(&mut self, id: Id, archived: bool, now: u64) -> Result<(), Refusal> {
        let kept = self.kept(id)?;
        if kept.shown.archived != archived {
            kept.shown.archived = archived;
            kept.shown.changed = now;
            kept.shown.fold();
            kept.changed = true;
        }
        let parent = kept.shown.kin.map(|kin| kin.of);
        if archived {
            self.dismiss(id, now);
            for young in self.family(id) {
                self.shelve(young, true, now)?;
            }
        } else if let Some(parent) = parent.filter(|of| self.agent(*of).is_ok_and(|a| a.archived)) {
            self.shelve(parent, false, now)?;
        }
        Ok(())
    }

    pub(super) fn describe(
        &mut self,
        id: Id,
        title: String,
        labels: Vec<String>,
    ) -> Result<(), Refusal> {
        let written = join_title(&title, &labels);
        if mask_text(&written) != written {
            return Err(Refusal::Invalid);
        }
        let kept = self.kept(id)?;
        kept.named = true;
        kept.shown.title = title;
        kept.shown.labels = labels;
        kept.changed = true;
        Ok(())
    }

    pub(super) fn erase(&mut self, id: Id, now: u64) -> Result<(), Refusal> {
        let shown = self.agent(id)?;
        if !shown.archived || self.live.contains_key(&id) {
            return Err(Refusal::Working);
        }
        let provider = shown.setup.provider;
        record(&self.audit, shown, &Decision::Erased, now).ok_or(Refusal::Unsaved)?;
        self.wipe(id).ok_or(Refusal::Unsaved)?;
        let session = self.kept(id)?.session.take();
        self.kept.retain(|kept| kept.shown.id != id);
        if let Some(adapter) = session.and_then(|session| forgetting(provider, &session)) {
            let home = self.home.clone();
            let builder = thread::Builder::new().name("forget".to_owned());
            let _ = builder.spawn(move || forget(&home, provider, adapter));
        }
        Ok(())
    }

    fn wipe(&self, id: Id) -> Option<()> {
        let dir = self.folder(id)?;
        let mut files = dir.entries().ok()?;
        files.sort_by_key(|file| file.name == FILE);
        for file in files {
            dir.remove_file(Path::new(&file.name)).ok()?;
        }
        self.dir.remove_dir(Path::new(&id.to_string())).ok()
    }

    fn dismiss(&mut self, id: Id, now: u64) {
        self.unqueue(id, now);
        self.refuse_all(id, now);
        if let Some(live) = self.live.get_mut(&id) {
            live.waiting.clear();
            live.leave(now);
        }
    }

    pub(super) fn shelve_within(&mut self, space: Id, now: u64) {
        let within = self.all().filter(|agent| agent.space == space);
        for id in within.map(|agent| agent.id).collect::<Vec<_>>() {
            let _ = self.shelve(id, true, now);
        }
    }

    pub(super) fn keep(&mut self, is_known: impl Fn(Id) -> bool, now: u64) {
        self.tools.forget(|_, order| !is_known(order.space));
        let lost = self.all().filter(|agent| !is_known(agent.space));
        for id in lost.map(|agent| agent.id).collect::<Vec<_>>() {
            let _ = self.shelve(id, true, now);
            self.save();
            self.kept.retain(|kept| kept.shown.id != id);
        }
    }

    pub(super) fn close(&mut self, now: u64) {
        let queued = self.queue.iter().map(|queued| queued.id);
        for id in self.live.keys().copied().chain(queued).collect::<Vec<_>>() {
            self.dismiss(id, now);
        }
    }

    pub(super) fn kill(&mut self) {
        for live in self.live.values_mut() {
            live.runner.signal(Signal::Kill);
            live.outside.clear();
        }
    }

    pub(super) fn hear(&mut self, id: Id, run: u64, told: Told, now: u64) {
        let setup = self.kept(id).map(|kept| &kept.shown.setup);
        let setup = setup.map(|setup| (setup.provider, setup.organizing.is_some()));
        let live = self.live.get_mut(&id).filter(|live| live.run == run);
        let (Ok((provider, closed)), Some(live)) = (setup, live) else {
            return;
        };
        let (folder, git) = (&live.folder, &self.git);
        let heard = match told {
            Told::Ended(status, words) => {
                live.over = Some((status, words));
                return self.wind_up(id, now);
            }
            Told::Heard(_) if live.is_leaving() => return,
            Told::Heard(message) => {
                let open = live.takes_answers();
                let guard = |look: &Look| match open {
                    true if look.own => Verdict::Pass,
                    true if closed => Verdict::Ask(String::new()),
                    true => judge(provider, folder, look, git),
                    false => Verdict::Ask(String::new()),
                };
                live.adapter.hear(&message, now, &guard)
            }
        };
        match heard {
            Ok(heard) => {
                let active = live.adapter.in_turn();
                if active {
                    live.rested = None;
                    live.lasting = None;
                    if let Some(kept) = self.kept(id).ok().filter(|kept| !kept.is_busy()) {
                        kept.turn(Condition::Working, now);
                    }
                }
                let acted = !heard.is_empty();
                for heard in heard {
                    self.take(id, heard, now);
                }
                if active {
                    self.stop_spent(id, now);
                }
                if acted && self.guarded(id).is_err() {
                    self.expel(id, ARMED, now);
                }
            }
            Err(unfit) => self.expel(id, unfit.0, now),
        }
    }

    fn guarded(&mut self, id: Id) -> Result<(), Refusal> {
        let provider = self.kept(id)?.shown.setup.provider;
        let live = self.live.get(&id).ok_or(Refusal::Missing)?;
        guard(provider, &self.home, Path::new(&live.folder))
    }

    fn expel(&mut self, id: Id, why: &str, now: u64) {
        if let Some(live) = self.live.get_mut(&id) {
            live.waiting.clear();
            live.leave(now);
        }
        if let Some(kept) = self.kept.iter().find(|kept| kept.shown.id == id) {
            let _ = record(&self.audit, &kept.shown, &Decision::Expelled(why), now);
        }
        self.fail(id, why, now);
    }

    fn fail(&mut self, id: Id, why: &str, now: u64) {
        self.note(id, Act::Trouble(why.to_owned()), now);
        if let Ok(kept) = self.kept(id) {
            kept.turn(Condition::Failed, now);
        }
    }

    fn take(&mut self, id: Id, heard: Heard, now: u64) {
        let Some(live) = self.live.get_mut(&id) else {
            return;
        };
        match heard {
            Heard::Known { .. } | Heard::Visit(_) => {}
            Heard::SignedOut => self.lapse(id),
            Heard::Ready => {
                live.ready = true;
                live.told += live.waiting.len();
                for text in std::mem::take(&mut live.waiting) {
                    let message = live.adapter.say(&text, now);
                    live.runner.write(&message);
                }
                if let Ok(kept) = self.kept(id) {
                    kept.turn(Condition::Working, now);
                }
            }
            Heard::Session { id: session, model } => {
                (live.rested, live.lasting) = (None, None);
                let model = kestrel_proto::clean_name(&model).map(str::to_owned);
                if let Ok(kept) = self.kept(id)
                    && (kept.session.as_ref() != Some(&session) || kept.shown.model != model)
                {
                    (kept.session, kept.copied) = (Some(session), false);
                    kept.shown.model = model;
                    kept.changed = true;
                }
            }
            Heard::Reply(message) => {
                if !live.runner.write(&message) {
                    self.expel(id, DEAF, now);
                }
            }
            Heard::Withdrawn(ask) => self.withdrawn(id, ask, now),
            Heard::Used(used) => {
                let stopping = live.stopping.is_some();
                if self.spend(id, used)
                    && (stopping || self.kept(id).is_ok_and(|kept| !kept.is_busy()))
                {
                    self.note(id, Act::Trouble(REACHED.to_owned()), now);
                }
                self.stop_spent(id, now);
            }
            Heard::Ask(ask) => self.asked(id, ask, now),
            Heard::Act(act) => self.acted(id, act, now),
        }
    }

    fn asked(&mut self, id: Id, ask: Ask, now: u64) {
        let Some(live) = self.live.get(&id) else {
            return;
        };
        let Ok(agent) = self.agent(id) else { return };
        let ask = located(agent.setup.provider, ask, &live.folder);
        let why = barred(&agent.setup, &ask, &live.folder, &self.home);
        self.enqueue(id, ask, why, now);
    }

    fn enqueue(&mut self, id: Id, ask: Ask, why: Option<&str>, now: u64) {
        let number = ask.id;
        let waiting: usize = self.all().map(|agent| agent.asks.len()).sum();
        let Ok(kept) = self.kept(id) else { return };
        kept.shown.asks.push(ask.clone());
        kept.shown.changed = now;
        let crowded = "기다리는 요청이 많아 묻지 않고 거부했습니다";
        let why = why.or((waiting >= MAX_ASKS).then_some(crowded));
        self.note(id, Act::Asked(ask), now);
        if let Some(why) = why {
            let _ = self.settle(id, number, false, Judge::Rule, why, now);
            self.note(id, Act::Trouble(why.to_owned()), now);
        }
    }

    fn spend(&mut self, id: Id, used: u64) -> bool {
        let kept = self.kept.iter_mut().find(|kept| kept.shown.id == id);
        let Some((live, kept)) = self.live.get_mut(&id).zip(kept) else {
            return false;
        };
        let spent = kept.shown.is_spent();
        let more = used.saturating_sub(live.used);
        live.used += more;
        kept.shown.tokens = kept.shown.tokens.saturating_add(more);
        kept.changed |= more > 0;
        !spent && kept.shown.is_spent()
    }

    fn acted(&mut self, id: Id, act: Act, now: u64) {
        let mut reached = match act {
            Act::Turned { input, output, .. } => self.spend(id, input.saturating_add(output)),
            _ => false,
        };
        let Some(live) = self.live.get_mut(&id) else {
            return;
        };
        let Some(kept) = self.kept.iter_mut().find(|kept| kept.shown.id == id) else {
            return;
        };
        if let Act::Turned { end, .. } = act {
            let goes_on = end == End::Done && live.adapter.has_background();
            reached &= !goes_on;
            live.rested = (!goes_on).then_some(now);
            live.lasting = goes_on.then_some(Lasting {
                since: now,
                heard: now,
            });
            live.stopping = None;
            live.calls = 0;
            live.told = 0;
            live.used = 0;
            let condition = match end {
                End::Done if goes_on => Condition::Working,
                End::Done => Condition::Resting,
                End::Stopped => Condition::Stopped,
                End::Failed => Condition::Failed,
            };
            kept.turn(condition, now);
        } else if !matches!(act, Act::Trouble(_)) {
            if live.rested.take().is_some() {
                live.lasting = Some(Lasting {
                    since: now,
                    heard: now,
                });
            }
            if let Some(lasting) = &mut live.lasting {
                lasting.heard = now;
            }
            kept.turn(Condition::Working, now);
        }
        if reached {
            self.note(id, Act::Trouble(REACHED.to_owned()), now);
        }
        if matches!(act, Act::Turned { .. }) {
            self.cancel_tools(|c| c.owner.0 == id, "작업이 멈췄습니다", now);
        }
        self.note(id, act, now);
        self.stop_spent(id, now);
    }

    fn conclude(&mut self, id: Id, status: Option<ExitStatus>, words: &str, now: u64) {
        let is_plain = |kept: &&mut Kept| kept.shown.setup.is_plain() && kept.is_busy();
        let busy = self.kept(id).ok().filter(is_plain).is_some();
        let Some(live) = self.live.get(&id).filter(|_| busy) else {
            return;
        };
        let took = now.saturating_sub(live.since);
        let end = match status {
            _ if live.stopping.is_some() => End::Stopped,
            Some(ExitStatus::Exited(0)) => End::Done,
            _ => End::Failed,
        };
        if end == End::Failed {
            let trouble = format!("명령이 실패했습니다 {}", fate(status, words));
            self.note(id, Act::Trouble(trouble), now);
        }
        let turned = Act::Turned {
            end,
            input: 0,
            output: 0,
            took,
        };
        self.acted(id, turned, now);
    }

    fn ended(&mut self, id: Id, status: Option<ExitStatus>, words: &str, now: u64) {
        self.refuse_all(id, now);
        self.conclude(id, status, words, now);
        let Some(live) = self.live.remove(&id) else {
            return;
        };
        let Ok(kept) = self.kept(id) else {
            return;
        };
        let name = kept.shown.setup.provider.name();
        if live.runner.is_closed() && !live.waiting.is_empty() {
            let entered = self.enter(id, &live.folder, live.waiting, now);
            if let Err(refusal) = entered {
                let name = self.name(id);
                let trouble = format!("{name} 다시 시작하지 못했습니다. {}", cause(refusal));
                self.fail(id, &trouble, now);
            }
            return;
        } else if !kept.is_busy() {
            return;
        } else if live.stopping.is_some() {
            kept.turn(Condition::Stopped, now);
            return;
        }
        let trouble = format!("{name}가 일하다 끝났습니다 {}", fate(status, words));
        self.fail(id, &trouble, now);
    }

    pub(super) fn refuse_late(&mut self, now: u64) {
        let late = |ask: &&Ask| now.saturating_sub(ask.at) >= PATIENCE;
        let late = self.all().flat_map(|agent| {
            let late = agent.asks.iter().filter(late);
            late.map(|ask| (agent.id, ask.id))
        });
        for (id, ask) in late.collect::<Vec<_>>() {
            let _ = self.settle(id, ask, false, Judge::Time, "", now);
        }
    }

    pub(super) fn look(&mut self, now: u64) {
        self.refuse_late(now);
        self.settle_waits(now);
        let since = |then: u64| now.saturating_sub(then);
        let (mut gone, mut unready, mut lost) = (Vec::new(), Vec::new(), Vec::new());
        let (wanted, mut over) = (!self.queue.is_empty(), Vec::new());
        for (id, live) in &mut self.live {
            for (ask, one) in &mut live.outside {
                let gone = one.runner.is_gone();
                if gone {
                    one.leaving.get_or_insert(now);
                }
                match one.leaving.is_some_and(|then| since(then) >= LEAVING) {
                    true if gone => lost.push((*id, *ask, one.runner.collect())),
                    true => one.runner.signal(Signal::Kill),
                    false => {}
                }
            }
            if live.runner.is_gone() {
                let first = *live.gone.get_or_insert(now);
                if since(first) >= LEAVING {
                    gone.push((*id, live.runner.collect()));
                }
                continue;
            }
            let deaf = live.stopping.is_some_and(|then| since(then) >= LEAVING);
            if live.runner.is_closed() {
                if deaf {
                    live.runner.signal(Signal::Kill);
                }
                continue;
            }
            let late = !live.ready && since(live.since) >= GREETING;
            if late {
                live.waiting.clear();
                unready.push(*id);
            }
            let quiet = |lasting: &&Lasting| since(lasting.heard) >= SETTLING;
            let lasting = live.lasting.as_ref().filter(quiet);
            if let Some(lasting) = lasting.filter(|_| !live.adapter.has_background()) {
                over.push((*id, since(lasting.since)));
            }
            let idle = |then| wanted || since(then) >= LINGER;
            let idle = live.rested.is_some_and(idle);
            if late || deaf || idle {
                live.leave(now);
            }
        }
        for id in unready {
            let name = self.kept(id).map(|kept| kept.shown.setup.provider.name());
            let name = name.unwrap_or_default();
            self.fail(id, &format!("{name}가 제때 준비하지 못했습니다"), now);
        }
        for (id, took) in over {
            let turned = Act::Turned {
                end: End::Done,
                input: 0,
                output: 0,
                took,
            };
            self.acted(id, turned, now);
        }
        for (id, ask, status) in lost {
            self.came_back(id, ask, status, now);
        }
        for (id, status) in gone {
            self.ended(id, status, "", now);
        }
        self.call_in(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::tests::Place;
    use kestrel_agent::{Guard, MAX_OUTPUT, Unfit};
    use std::fs;
    use std::sync::{
        Arc, Mutex,
        mpsc::{Receiver, sync_channel},
    };
    use std::time::Duration;

    #[derive(Default)]
    struct Said {
        turn: bool,
        background: bool,
        answers: Vec<(u64, bool)>,
        reports: Vec<(u64, String)>,
        verdicts: Vec<Verdict>,
    }

    struct Stub(Arc<Mutex<Said>>);

    impl Adapter for Stub {
        fn greet(&self) -> Value {
            Value::Null
        }

        fn say(&mut self, _: &str, _: u64) -> Value {
            Value::Null
        }

        fn stop(&mut self) -> Option<Value> {
            None
        }

        fn settle(&mut self, ask: u64, allowed: bool, _: &str) -> Option<Answer> {
            self.0.lock().unwrap().answers.push((ask, allowed));
            Some(match allowed {
                true => Answer::Run("sleep 30".into()),
                false => Answer::Reply(Value::Null),
            })
        }

        fn report(&mut self, ask: u64, printed: &str, _: Option<i32>, _: u64) -> Vec<Heard> {
            let reports = &mut self.0.lock().unwrap().reports;
            reports.push((ask, printed.to_owned()));
            Vec::new()
        }

        fn hear(&mut self, _: &Value, _: u64, guard: &Guard) -> Result<Vec<Heard>, Unfit> {
            let looks = [("글.md", false), (".env", true)].map(|(what, own)| Look {
                deed: Deed::Read,
                what,
                place: "/",
                own,
            });
            self.0.lock().unwrap().verdicts = looks.iter().map(guard).collect();
            Ok(Vec::new())
        }

        fn in_turn(&self) -> bool {
            self.0.lock().unwrap().turn
        }

        fn has_background(&self) -> bool {
            self.0.lock().unwrap().background
        }
    }

    struct Desk {
        agents: Agents,
        id: Id,
        said: Arc<Mutex<Said>>,
        _events: Receiver<Event>,
        _place: Place,
    }

    impl Desk {
        fn new() -> Self {
            let place = Place::new();
            let home = &place.0;
            let open = |name: &str| Dir::open(&home.join(name)).unwrap();
            for name in [FOLDER, "audit", "state"] {
                fs::create_dir(home.join(name)).unwrap();
            }
            let dirs = (
                open(FOLDER),
                open("audit"),
                [open("state"), open("state"), open("state")],
            );
            let (tell, events) = sync_channel(64);
            let mut agents = Agents::open(home, dirs, Git::new(home), tell, |_| true);
            let id = Id::new().unwrap();
            agents.dir.create_dir(Path::new(&id.to_string())).unwrap();
            let shown = Agent {
                id,
                space: id,
                setup: Setup::usual(Provider::Codex),
                title: "일".into(),
                labels: Vec::new(),
                condition: Condition::Working,
                opened: 1,
                changed: 1,
                model: None,
                tokens: 0,
                asks: Vec::new(),
                trail: Vec::new(),
                past: Past::default(),
                archived: false,
                away: false,
                note: None,
                pulls: Vec::new(),
                kin: None,
            };
            agents.kept.push(Kept::new(shown));
            let task = Task {
                provider: Provider::Plain,
                program: Path::new("/bin/cat"),
                folder: home,
                arguments: &[],
                scratch: None,
            };
            let said = Arc::<Mutex<Said>>::default();
            let live = Live {
                calls: 0,
                adapter: Box::new(Stub(said.clone())),
                runner: Runner::start(home, task, |_| true).unwrap(),
                outside: BTreeMap::new(),
                over: None,
                run: 1,
                folder: home.to_str().unwrap().to_owned(),
                ready: true,
                waiting: Vec::new(),
                told: 0,
                used: 0,
                since: 1,
                lasting: None,
                rested: None,
                stopping: None,
                gone: None,
            };
            agents.live.insert(id, live);
            Self {
                agents,
                id,
                said,
                _events: events,
                _place: place,
            }
        }

        fn ask(&mut self, id: u64) {
            let shown = &mut self.agents.kept(self.id).unwrap().shown;
            shown.asks.push(Ask {
                id,
                at: 1,
                deed: Deed::Run,
                what: "make".into(),
                detail: String::new(),
                cut: false,
            });
        }

        fn allow(&mut self, ask: u64) -> Result<(), Refusal> {
            self.agents.settle(self.id, ask, true, Judge::Person, "", 5)
        }

        fn live(&mut self) -> &mut Live {
            self.agents.live.get_mut(&self.id).unwrap()
        }
    }

    #[test]
    fn a_pull_request_is_known_by_the_command_that_made_it() {
        let mut desk = Desk::new();
        let mut run = |what: &str, text: &str, failed| {
            let kept = &mut desk.agents.kept[0];
            let (call, text) = ("c1".to_owned(), text.to_owned());
            let (what, deed) = (what.to_owned(), Deed::Run);
            kept.trace(&Act::Called { call, deed, what }, 5);
            let call = "c1".to_owned();
            kept.trace(&Act::Returned { call, text, failed }, 6);
            let pulls = kept.shown.pulls.iter();
            pulls.map(|one| (one.at, one.number)).collect::<Vec<_>>()
        };
        let address = |number: u64| format!("https://github.com/o/r/pull/{number}");
        assert_eq!(run("gh pr view 3", &address(3), false), []);
        assert_eq!(run("gh pr create", &address(3), true), []);
        assert_eq!(run("gh pr create", "만들지 못함", false), []);
        let long = format!("본문은 {}\n\n{}\n", address(1), address(4));
        let command = "cd 일 && gh  pr create --title 'a'";
        assert_eq!(run(command, &long, false), [(6, 4)]);
        assert_eq!(run("gh pr create", &address(4), false), [(6, 4)]);
        let all: Vec<_> = (5..=12)
            .map(|number| run("(gh pr create)", &address(number), false))
            .collect();
        let kept: Vec<_> = (5..=12).map(|number| (6, number)).collect();
        assert_eq!(all.last(), Some(&kept));
    }

    #[test]
    fn note_and_agent_names_are_masked_in_tool_replies() {
        use crate::daemon::store::Store;
        use kestrel_proto::{Notes, Reply};
        let mut desk = Desk::new();
        let home = &desk._place.0;
        fs::create_dir(home.join(".kestrel")).unwrap();
        let mut store = Store::open(home, Dir::open(home).unwrap());
        let vault = home.join("vault");
        fs::create_dir(&vault).unwrap();
        let vault = vault.to_str().unwrap().to_owned();
        store.add(&vault).unwrap();
        let token = "ghp_0123456789abcdef";
        fs::write(Path::new(&vault).join(format!("{token}.md")), "").unwrap();
        let k = desk.agents.kept(desk.id).unwrap();
        k.named = true;
        k.shown.title = token.into();
        k.shown.space = store.projects()[0].spaces[0].id;
        k.shown.setup.notes = Some(Notes {
            vault,
            folder: String::new(),
            adds: false,
        });
        for name in ["list_agents", "list_notes"] {
            let client = tools::Client {
                pid: 10,
                owner: (desk.id, 1),
                from: 2,
                key: kestrel_json::rpc::Id::Int(1),
            };
            let arguments = kestrel_json::parse(b"{}").unwrap();
            let reply = desk
                .agents
                .tool(
                    client,
                    &store,
                    name.into(),
                    arguments,
                    kestrel_proto::Access::Reads.into(),
                )
                .unwrap()
                .unwrap_or_else(|| {
                    let Event::Note(ticket, result) =
                        desk._events.recv_timeout(Duration::from_secs(20)).unwrap()
                    else {
                        panic!()
                    };
                    desk.agents.completed(ticket, result, 5);
                    desk.agents.tools.finished.pop().unwrap().2.unwrap()
                });
            let Reply::Tool {
                text,
                failed: false,
            } = reply
            else {
                panic!()
            };
            assert!(!text.is_empty() && !text.contains("012345"), "{text}");
        }
    }

    #[test]
    fn note_results_and_writes_follow_their_turn() {
        use crate::daemon::store::Store;
        use kestrel_proto::{Notes, Reply};
        for case in ["stop", "rest", "allowed", "waiting", "budget"] {
            let mut desk = Desk::new();
            desk.said.lock().unwrap().turn = true;
            let id = desk.id;
            let home = &desk._place.0;
            let store = Store::open(home, Dir::open(home).unwrap());
            let file = home.join("a.md");
            fs::write(&file, "before").unwrap();
            desk.agents.kept(id).unwrap().shown.setup.notes = Some(Notes {
                vault: home.to_str().unwrap().into(),
                folder: String::new(),
                adds: true,
            });
            let turn = Act::Turned {
                end: End::Done,
                input: 0,
                output: 0,
                took: 1,
            };
            let submit = |agents: &mut Agents| {
                let client = tools::Client {
                    pid: 10,
                    owner: (id, 1),
                    from: 2,
                    key: kestrel_json::rpc::Id::Int(1),
                };
                let args = kestrel_json::parse(br#"{"path":"a.md","text":"after"}"#).unwrap();
                agents
                    .tool(
                        client,
                        &store,
                        "append_to_note".into(),
                        args,
                        kestrel_proto::Access::Adds.into(),
                    )
                    .unwrap()
            };
            if case == "budget" {
                for _ in 0..200 {
                    assert!(crate::note::tools::admit(&mut desk.live().calls, 0).is_ok());
                }
                assert!(matches!(
                    submit(&mut desk.agents),
                    Some(Reply::Tool { failed: true, .. })
                ));
                desk.agents.acted(id, turn.clone(), 3);
                desk.agents.kept(id).unwrap().turn(Condition::Working, 4);
            }
            assert_eq!(submit(&mut desk.agents), None);
            let receive = |desk: &mut Desk| {
                let Event::Note(ticket, result) =
                    desk._events.recv_timeout(Duration::from_secs(20)).unwrap()
                else {
                    panic!()
                };
                desk.agents.completed(ticket, result, 5);
                ticket
            };
            if case == "stop" {
                desk.live().stopping = Some(3);
            }
            if case == "rest" {
                desk.agents.acted(id, turn.clone(), 3);
            }
            let ticket = receive(&mut desk);
            if matches!(case, "rest" | "stop") {
                assert!(
                    matches!(&desk.agents.tools.finished[0].2,Ok(Reply::Tool{failed:true,text}) if text=="작업이 멈췄습니다")
                );
            } else {
                assert_eq!(desk.agents.agent(id).unwrap().asks.len(), 1);
                if case == "allowed" {
                    desk.allow(ticket).unwrap();
                    desk.agents.cancel_tools(|c| c.from == 2, "취소했습니다", 6);
                    assert!(desk.agents.tools.finished.is_empty());
                    receive(&mut desk);
                } else {
                    desk.agents.acted(id, turn, 6);
                }
            }
            let agent = desk.agents.agent(id).unwrap();
            assert!(agent.asks.is_empty());
            let returns = agent
                .trail
                .iter()
                .filter_map(|m| match &m.act {
                    Act::Returned { failed, .. } => Some(*failed),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(returns, [case != "allowed"]);
            assert_eq!(
                fs::read_to_string(file).unwrap(),
                if case == "allowed" {
                    "before\nafter"
                } else {
                    "before"
                }
            );
        }
    }

    #[test]
    fn a_request_is_allowed_only_while_there_is_work() {
        let ends: [Option<fn(&mut Live)>; 5] = [
            None,
            Some(|live| live.over = Some((None, String::new()))),
            Some(|live| live.stopping = Some(5)),
            Some(|live| live.runner.close()),
            Some(|live| {
                live.runner.signal(Signal::Kill);
                while !live.runner.is_gone() {
                    std::thread::sleep(Duration::from_millis(1));
                }
            }),
        ];
        let works = [(true, false), (false, true), (true, true), (false, false)];
        for (works, ends) in works.into_iter().flat_map(|w| ends.map(|ends| (w, ends))) {
            let mut desk = Desk::new();
            desk.said.lock().unwrap().turn = true;
            desk.ask(1);
            desk.ask(2);
            assert_eq!(desk.allow(1), Ok(()));
            desk.agents.sweep(5);
            assert!(
                desk.live()
                    .outside
                    .values()
                    .all(|one| one.leaving.is_none())
            );
            {
                let said = &mut desk.said.lock().unwrap();
                (said.turn, said.background) = works;
            }
            if let Some(ends) = ends {
                ends(desk.live());
            }
            let open = works != (false, false) && ends.is_none();
            let told = Told::Heard(Value::Null);
            desk.agents.hear(desk.id, 1, told, 5);
            let verdict = match open {
                true => Verdict::Pass,
                false => Verdict::Ask(String::new()),
            };
            assert_eq!(desk.said.lock().unwrap().verdicts, vec![verdict; 2]);
            let expected = if open { Ok(()) } else { Err(Refusal::Missing) };
            assert_eq!(desk.allow(2), expected);
            desk.agents.sweep(6);
            assert_eq!(desk.said.lock().unwrap().answers, [(1, true), (2, open)]);
            assert!(desk.agents.agent(desk.id).unwrap().asks.is_empty());
            let left: Vec<_> = desk
                .live()
                .outside
                .values()
                .map(|one| one.leaving)
                .collect();
            assert_eq!(left, if open { vec![None; 2] } else { vec![Some(6)] });
        }
    }

    #[test]
    fn a_key_split_over_writings_is_never_recorded() {
        let [begins, ends] = ["BEGIN", "END"].map(|edge| format!("-----{edge} PRIVATE KEY-----"));
        let said = |text: &str| Act::Said(text.to_owned());
        let thought = |text: &str| Act::Thought(text.to_owned());
        let turned = || Act::Turned {
            end: End::Done,
            input: 0,
            output: 0,
            took: 0,
        };
        let mut desk = Desk::new();
        for (act, shown) in [
            (said(&begins), said("•••")),
            (thought("MIIabc"), thought("MIIabc")),
            (said("MIIabc"), said("•••")),
            (thought(&begins), thought("•••")),
            (said(&ends), said("•••")),
            (said("MIIabc"), said("MIIabc")),
            (thought("MIIabc"), thought("•••")),
            (turned(), turned()),
            (thought("MIIabc"), thought("•••")),
            (thought("MIIabc\n끝"), thought("•••\n끝")),
            (thought("MIIabc"), thought("MIIabc")),
        ] {
            desk.agents.acted(desk.id, act, 2);
            let last = desk.agents.fresh.last().unwrap();
            assert_eq!(last.timeline.moments.last().unwrap().act, shown);
        }
    }

    #[test]
    fn only_so_many_commands_run_outside_at_once() {
        let mut desk = Desk::new();
        desk.said.lock().unwrap().turn = true;
        let most = MAX_OUTSIDE as u64;
        for ask in 1..=most + 2 {
            desk.ask(ask);
        }
        for ask in 1..=most {
            assert_eq!(desk.allow(ask), Ok(()));
        }
        assert_eq!(desk.allow(most + 1), Err(Refusal::Unstarted));
        let unstarted = [(most + 1, String::new())];
        assert_eq!(desk.said.lock().unwrap().reports, unstarted);
        assert_eq!(desk.live().outside.len(), MAX_OUTSIDE);
        desk.agents.came_back(desk.id, 1, None, 6);
        assert_eq!(desk.allow(most + 2), Ok(()));
    }

    #[test]
    fn json_is_masked_before_either_end_is_kept() {
        let size = 200 << 10;
        let half = (MAX_OUTPUT - 64) / 2;
        let value = "synthetic123".repeat(10);
        let check = |start: String, value: &str, is_named: bool| {
            let rest = size - start.len() - value.len() - 10;
            let text = format!(r#"{start}"{value}","b":"{}"}}"#, "y".repeat(rest));
            assert_eq!(text.len(), size);
            let expected = match is_named {
                true => start + "•••",
                false => text.replace(value, "•••"),
            };
            let act = Act::Returned {
                call: "c".into(),
                text,
                failed: false,
            };
            let Act::Returned { text, .. } = masked(act, &mut Unended::default()) else {
                panic!()
            };
            if expected.len() <= MAX_OUTPUT {
                return assert_eq!(text, expected);
            }
            assert!(text.len() <= MAX_OUTPUT);
            let (head, tail) = text.split_once("\n… 1줄 줄임 …\n").unwrap();
            let left = expected.floor_char_boundary(half);
            let right = expected.ceil_char_boundary(expected.len() - half);
            assert_eq!((head, tail), (&expected[..left], &expected[right..]));
        };
        for edge in [half, MAX_OUTPUT, size / 2, size - MAX_OUTPUT, size - half] {
            for at in edge - 150..=edge + 50 {
                let start = |name: &str| format!(r#"{{"a":"{}","{name}":"#, "x".repeat(at));
                check(start("id"), &format!("ghp_{value}"), false);
                check(start("token"), &value, true);
            }
        }
    }
}
