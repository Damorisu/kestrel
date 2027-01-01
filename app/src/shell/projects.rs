use super::crew::named;
use super::flow::Log;
use super::{Shell, agents, terminals};
use crate::link::{Happening, Link, Step, Tie};
use crate::note::{demo_organized, shorten};
use crate::reason::reason;
use kestrel_base::id::Id as Key;
use kestrel_proto::{
    Agent, Ask, Call, Checkup, Ledger, Organized, Overview, Profile, Project, Refusal, Reply,
    Setup, Shelf, Space, Stage, Terminal, is_path,
};
use kestrel_ui::{Id, Role, Row};
use kestrel_vault::fold;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const FIRST_ID: u64 = 1 << 20;
const LOOK: Duration = Duration::from_secs(5);
const PACE: Duration = Duration::from_millis(250);
const SLOW_PACE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Projects {
    pub(super) link: Option<Link>,
    tie: Option<Tie>,
    list: Option<Vec<Project>>,
    terminals: Vec<Terminal>,
    pub(super) agents: Vec<Agent>,
    pub(super) checkups: Vec<Checkup>,
    pub(super) profiles: Vec<Profile>,
    pub(super) schedules: Vec<kestrel_proto::Schedule>,
    journal: Option<String>,
    serial: u64,
    asked: Option<(String, u64)>,
    organized: Option<Shelf>,
    ledger: (u64, Option<Ledger>),
    pub(super) picked: Option<Setup>,
    pub(super) manner_chosen: bool,
    seen: Vec<Key>,
    chosen: Option<Key>,
    looked: Option<Instant>,
    waiting: Vec<&'static str>,
}

fn row(id: u64, title: &str, detail: &str, enabled: bool) -> Row {
    Row {
        id: Id(id),
        depth: 0,
        title: shorten(title),
        detail: shorten(detail),
        enabled,
    }
}

fn work(call: &Call) -> Option<&'static str> {
    match call {
        Call::Clone { .. } => Some("저장소 복제 중"),
        Call::Make { .. } => Some("작업 공간 만드는 중"),
        _ => None,
    }
}

fn open_spaces(project: &Project) -> Vec<&Space> {
    let spaces = project.spaces.iter();
    spaces.filter(|space| !space.archived).collect()
}

impl Projects {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            organized: demo.then(|| Shelf {
                folder: "정리".to_owned(),
                all: demo_organized(),
            }),
            ledger: (0, None),
            ..Self::default()
        }
    }

    pub(super) fn is_linked(&self) -> bool {
        self.link.is_some()
    }

    fn tell(&self, step: Step) {
        if let Some(link) = &self.link {
            link.tell(step);
        }
    }

    fn list(&self) -> &[Project] {
        self.list.as_deref().unwrap_or_default()
    }

    pub(super) fn tie(&self) -> &'static str {
        match self.tie {
            Some(Tie::Joined) => self.waiting.last().unwrap_or(&"데몬 연결됨"),
            Some(Tie::Joining) => "데몬 연결 중",
            Some(Tie::Apart) | None => "데몬 연결 안 됨",
        }
    }

    pub(super) fn rows(&self) -> Vec<Row> {
        let mut rows = vec![row(1, "프로젝트", "", false)];
        let empty = match (&self.list, self.tie) {
            (Some(list), _) if !list.is_empty() => None,
            (Some(_), _) => Some("프로젝트 없음 (⇧⌘O로 열기)"),
            (None, Some(Tie::Joining | Tie::Joined)) => Some("불러오는 중"),
            (None, _) => Some("프로젝트 없음"),
        };
        rows.extend(empty.map(|title| row(2, title, "", false)));
        for project in self.list() {
            rows.extend(self.project_rows(project));
        }
        rows
    }

    fn project_rows(&self, project: &Project) -> Vec<Row> {
        let shown = |key: Key, title: &str, space: &Space| {
            let detail = match &space.branch {
                _ if space.missing => "열 수 없음",
                Some(branch) if branch != title => branch,
                _ => "",
            };
            Some(row(self.id(key)?.0, title, detail, true))
        };
        let inside = |space: &Space, depth: usize| {
            let own = |agent: &&Agent| agent.space == space.id && !agent.archived;
            let crew: Vec<_> = self.agents.iter().filter(own).collect();
            let crew = self.family(&crew).into_iter();
            let crew = crew
                .filter_map(|(under, one)| Some(agents::row(one, self.id(one.id)?, depth + under)));
            let own = |terminal: &&Terminal| terminal.space == space.id && !terminal.closed;
            let live = self.terminals.iter().filter(own);
            let live = live.filter_map(|one| Some(terminals::row(one, self.id(one.id)?, depth)));
            let schedules = self.schedules.iter().filter_map(|s| {
                if !matches!(s.target,kestrel_proto::Target::Space{space:id,..} if id==space.id) {
                    return None;
                }
                Some(Row {
                    depth,
                    ..row(
                        self.id(s.id)?.0,
                        &format!("일정 {}", s.name),
                        &super::schedules::detail(s),
                        true,
                    )
                })
            });
            crew.chain(live).chain(schedules).collect::<Vec<_>>()
        };
        let mut rows = Vec::new();
        if let Some(first) = project.spaces.first() {
            rows.extend(shown(project.id, &project.name, first));
        }
        match open_spaces(project).as_slice() {
            [only] => rows.extend(inside(only, 1)),
            spaces => {
                for space in spaces {
                    let row = shown(space.id, &space.name, space);
                    rows.extend(row.map(|row| Row { depth: 1, ..row }));
                    rows.extend(inside(space, 2));
                }
            }
        }
        rows
    }

    pub(super) fn id(&self, key: Key) -> Option<Id> {
        let at = self.seen.iter().position(|seen| *seen == key)?;
        Some(Id(FIRST_ID + at as u64))
    }

    pub(super) fn key(&self, id: Id) -> Option<Key> {
        let at = usize::try_from(id.0.checked_sub(FIRST_ID)?).ok()?;
        self.seen.get(at).copied()
    }

    pub(super) fn at(&self, id: Id) -> Option<&Project> {
        let key = self.key(id)?;
        self.list().iter().find(|project| project.id == key)
    }

    pub(super) fn terminal(&self, id: Id) -> Option<&Terminal> {
        let key = self.key(id)?;
        self.terminals.iter().find(|terminal| terminal.id == key)
    }

    pub(super) fn away(&self, agent: Key) -> Option<Key> {
        let open = |one: &&Terminal| one.agent == Some(agent) && one.stage() == Stage::Running;
        self.terminals.iter().find(open).map(|one| one.id)
    }

    pub(super) fn serving(&self, space: Key, name: &str) -> Option<Key> {
        let mut all = self.terminals.iter().filter(|one| one.space == space);
        let same = |one: &&Terminal| {
            let live = matches!(one.stage(), Stage::Opening | Stage::Running);
            live && one.service.as_ref().is_some_and(|one| one.name == name)
        };
        all.find(same).map(|one| one.id)
    }

    pub(super) fn agents(&self) -> &[Agent] {
        &self.agents
    }

    pub(super) fn agent_by(&self, key: Key) -> Option<&Agent> {
        self.agents.iter().find(|agent| agent.id == key)
    }

    pub(super) fn agent(&self, id: Id) -> Option<&Agent> {
        self.agent_by(self.key(id)?)
    }

    pub(super) fn asks(&self) -> Vec<(&Agent, &Ask)> {
        let agents = self.agents.iter();
        let asks = agents.flat_map(|agent| agent.asks.iter().map(move |ask| (agent, ask)));
        let mut asks: Vec<_> = asks.collect();
        asks.sort_by_key(|(_, ask)| ask.at);
        asks
    }

    pub(super) fn space_by(&self, key: Key) -> Option<&Space> {
        let mut spaces = self.list().iter().flat_map(|project| &project.spaces);
        spaces.find(|space| space.id == key)
    }

    pub(super) fn place(&self, space: Key) -> String {
        let Some(project) = self.owner(space) else {
            return String::new();
        };
        let name = shorten(&project.name);
        let mut others = project
            .spaces
            .iter()
            .filter(|_| open_spaces(project).len() > 1);
        let within = others.find(|one| one.id == space);
        within.map_or_else(
            || name.clone(),
            |one| format!("{name} · {}", shorten(&one.name)),
        )
    }

    fn crew(&self, archived: bool) -> Vec<&Agent> {
        let spaces = self.current().map(open_spaces).unwrap_or_default();
        let own = |agent: &&Agent| spaces.iter().any(|space| space.id == agent.space);
        let crew = self.agents.iter().filter(own);
        crew.filter(|agent| agent.archived == archived).collect()
    }

    pub(super) fn shelved(&self) -> Vec<Row> {
        let crew = self.crew(true).into_iter().rev();
        let rows = crew.filter_map(|one| {
            let day = terminals::day(one.changed);
            Some(row(self.id(one.id)?.0, &named(one), &day, true))
        });
        rows.collect()
    }

    pub(super) fn holds(&self, id: Id) -> bool {
        self.key(id).is_some_and(|key| self.owner(key).is_some())
    }

    fn inside(&self, key: Key) -> Option<Key> {
        let mut terminals = self.terminals.iter();
        let terminal = terminals.find(|one| one.id == key).map(|one| one.space);
        let mut notes = self.organized().unwrap_or_default().iter();
        let agent = notes.find(|one| one.id == key).map_or(key, |one| one.agent);
        terminal.or_else(|| self.agent_by(agent).map(|agent| agent.space))
    }

    fn owner(&self, key: Key) -> Option<&Project> {
        let space = self.inside(key);
        let is_it =
            |space: Key| move |project: &Project| project.spaces.iter().any(|s| s.id == space);
        let within = is_it(space.unwrap_or(key));
        let mut projects = self.list().iter();
        projects.find(|project| project.id == key || within(project))
    }

    pub(super) fn space(&self, picked: Option<Id>) -> Option<&Space> {
        let project = self.current()?;
        let key = picked.and_then(|id| self.key(id));
        let key = key.map(|key| self.inside(key).unwrap_or(key));
        let open = project.spaces.iter().filter(|space| !space.archived);
        let mut picked = open.filter(|space| Some(space.id) == key);
        picked.next().or_else(|| project.spaces.first())
    }

    pub(super) fn base(&self) -> Option<&str> {
        self.current()?.spaces.first()?.branch.as_deref()
    }

    pub(super) fn is_versioned(&self) -> bool {
        self.is_linked() && self.base().is_some()
    }

    pub(super) fn archived(&self) -> Vec<Row> {
        let spaces = self.current().map(|project| project.spaces.as_slice());
        let spaces = spaces.unwrap_or_default().iter();
        let rows = spaces.filter(|space| space.archived);
        let rows = rows.filter_map(|space| Some(row(self.id(space.id)?.0, &space.name, "", true)));
        rows.collect()
    }

    pub(super) fn terminals(&self) -> Vec<&Terminal> {
        let spaces = self.current().map(open_spaces).unwrap_or_default();
        let own = |terminal: &&Terminal| spaces.iter().any(|space| space.id == terminal.space);
        self.terminals.iter().filter(own).collect()
    }

    pub(super) fn crew_of(&self, ids: &HashSet<String>) -> Vec<Row> {
        let own = |agent: &&Agent| ids.contains(&fold(&agent.id.to_string()));
        let row = |agent: &Agent| Some(agents::row(agent, self.id(agent.id)?, 0));
        self.agents.iter().filter(own).filter_map(row).collect()
    }

    pub(super) fn log(&self) -> Option<Log> {
        let (project, terminals) = (self.current()?, self.terminals());
        let spaces = open_spaces(project);
        let spent = |space: Key| {
            let own = self.agents.iter().filter(|agent| agent.space == space);
            own.fold(0_u64, |sum, agent| sum.saturating_add(agent.tokens))
        };
        let spaces = spaces.into_iter().map(|space| (space, spent(space.id)));
        let id = |key| self.id(key);
        let crew = self.crew(false);
        Some(terminals::log(
            &project.name,
            &spaces.collect::<Vec<_>>(),
            &terminals,
            &crew,
            self.organized().unwrap_or_default(),
            id,
        ))
    }

    pub(super) fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub(super) const fn journal(&self) -> Option<&String> {
        self.journal.as_ref()
    }

    pub(super) fn organized(&self) -> Option<&[Organized]> {
        Some(&self.organized.as_ref()?.all)
    }

    pub(super) fn shelf(&self) -> Option<&str> {
        Some(&self.organized.as_ref()?.folder)
    }

    fn ask_organized(&mut self, vault: Option<&str>) {
        let wanted = vault.map(|vault| (vault.to_owned(), self.serial));
        if self.asked == wanted {
            return;
        }
        let same = |(old, _): &(String, u64)| Some(&**old) == vault;
        if !self.asked.as_ref().is_some_and(same) {
            self.organized = None;
            self.ledger = (self.ledger.0 + 1, None);
        }
        self.asked = wanted;
        if let Some(vault) = vault.map(str::to_owned) {
            self.ask(Call::Organized {
                vault: vault.clone(),
            });
            self.ask(Call::Ledger { vault });
        }
    }

    pub(super) const fn ledger(&self) -> Option<&Ledger> {
        self.ledger.1.as_ref()
    }

    pub(super) const fn ledger_version(&self) -> u64 {
        self.ledger.0
    }

    pub(super) fn asks_of(&self, vault: &str) -> bool {
        self.asked.as_ref().is_some_and(|(asked, _)| asked == vault)
    }

    pub(super) fn put_ledger(&mut self, ledger: Ledger) -> Option<Ledger> {
        self.ledger.0 += 1;
        self.ledger.1.replace(ledger)
    }

    pub(super) fn chosen(&self) -> Option<Key> {
        self.chosen
    }

    pub(super) fn current(&self) -> Option<&Project> {
        let chosen = |project: &&Project| Some(project.id) == self.chosen;
        self.list().iter().find(chosen)
    }

    pub(super) fn choose(&mut self, id: Id) {
        let project = self.key(id).and_then(|key| self.owner(key));
        if let Some(project) = project.map(|project| project.id) {
            self.chosen = Some(project);
        }
    }

    pub(super) fn put(&mut self, overview: Overview) {
        let Overview {
            projects,
            terminals,
            agents,
            checkups,
            profiles,
            journal,
            organized,
            schedules,
        } = overview;
        self.schedules = schedules;
        self.journal = journal;
        self.serial = organized;
        let inside = |project: &Project| {
            let spaces = project.spaces.iter().map(|space| space.id);
            [project.id].into_iter().chain(spaces).collect::<Vec<_>>()
        };
        let keys = projects.iter().flat_map(inside);
        let keys = keys.chain(terminals.iter().map(|terminal| terminal.id));
        let keys = keys.chain(self.schedules.iter().map(|s| s.id));
        let keys = keys.chain(agents.iter().map(|agent| agent.id));
        self.meet(keys.collect());
        (self.list, self.terminals) = (Some(projects), terminals);
        (self.agents, self.checkups, self.profiles) = (agents, checkups, profiles);
        if self.current().is_none() {
            self.chosen = self.list().first().map(|project| project.id);
        }
    }

    fn meet(&mut self, keys: Vec<Key>) {
        for key in keys {
            if !self.seen.contains(&key) {
                self.seen.push(key);
            }
        }
    }

    pub(super) fn rename(&self, id: Id, name: String) {
        if let Some(project) = self.at(id) {
            let id = project.id;
            self.ask(Call::Rename { id, name });
        }
    }

    pub(super) fn ask(&self, call: Call) {
        self.tell(Step::Ask(call));
    }

    pub(super) fn start(&mut self, call: Call) {
        self.waiting.extend(work(&call));
        self.ask(call);
    }

    fn finish(&mut self, call: &Call) {
        let work = work(call);
        if let Some(at) = self.waiting.iter().position(|one| Some(*one) == work) {
            self.waiting.remove(at);
        }
    }

    pub(super) fn look(&mut self, now: Instant) {
        self.looked = Some(now);
        self.tell(Step::Look);
    }

    pub(super) fn pace(&self, active: bool) -> Option<Duration> {
        self.link.as_ref()?;
        Some(if active { PACE } else { SLOW_PACE })
    }
}

impl Shell {
    pub(crate) fn linked(mut self) -> Self {
        let link = self.home.clone().map(Link::start);
        self.projects.link = link.and_then(Result::ok);
        self
    }

    pub(super) fn open_project(&mut self, path: PathBuf) {
        match path.into_os_string().into_string() {
            Ok(path) if is_path(&path) => self.projects.ask(Call::Add { path }),
            _ => self.warn(reason(Refusal::Unusable)),
        }
    }

    pub(super) fn drop_project(&mut self) {
        if let Some(project) = self.projects.current() {
            let id = project.id;
            self.projects.ask(Call::Remove { id });
        }
    }

    pub(super) fn hear(&mut self, now: Instant) -> kestrel_ui::Result<bool> {
        let Some(link) = &self.projects.link else {
            return Ok(false);
        };
        let happened: Vec<Happening> = link.happened.try_iter().collect();
        let changed = !happened.is_empty();
        let listed = |one: &Happening| !matches!(one, Happening::Moments(..));
        let listed = happened.iter().any(listed);
        for one in happened {
            match one {
                Happening::Tie(tie) => {
                    self.projects.tie = Some(tie);
                    if tie == Tie::Joined {
                        self.projects.asked = None;
                        self.follow_again();
                    }
                }
                Happening::Unsent(call) => {
                    self.projects.finish(&call);
                    self.take_back(&call)?;
                }
                Happening::Unreached => self.warn("데몬에 연결하지 못했습니다"),
                Happening::Overview(overview) => {
                    let old = std::mem::take(&mut self.projects.terminals);
                    let crew = std::mem::take(&mut self.projects.agents);
                    for new in &overview.schedules {
                        if let Some(why) = &new.last_error
                            && self.projects.schedules.iter().any(|old| {
                                old.id == new.id
                                    && (old.last_error != new.last_error || old.state != new.state)
                            })
                        {
                            self.notice =
                                Some((Role::Danger, format!("{} · {}", shorten(&new.name), why)));
                            break;
                        }
                    }
                    self.projects.put(overview);
                    let ran = |new: &&Terminal| {
                        let mut old = old.iter();
                        old.any(|old| old.id == new.id && old.ended.is_none())
                    };
                    let ended = self.projects.terminals.iter().filter(ran);
                    let told = ended.filter_map(terminals::news).next_back();
                    self.notice = told.or_else(|| self.notice.take());
                    self.review_crew(&crew)?;
                    self.renew_choices()?;
                }
                Happening::Moments(agent, timeline) => self.heard(agent, timeline),
                Happening::Answer(call, result) => self.answered(call, result)?,
            }
        }
        if listed {
            self.list()?;
            self.show_project()?;
        }
        let joined = self.projects.tie == Some(Tie::Joined) && self.projects.list.is_some();
        let looked = self.projects.looked;
        let rested = looked.is_none_or(|at| now.saturating_duration_since(at) >= LOOK);
        if joined && self.active && rested {
            self.projects.look(now);
        }
        if joined {
            let vault = self.vault.as_ref().and_then(|vault| vault.to_str());
            self.projects.ask_organized(vault);
        }
        Ok(changed)
    }

    fn answered(&mut self, call: Call, result: Result<Reply, Refusal>) -> kestrel_ui::Result<()> {
        self.projects.finish(&call);
        let told = match (call, result) {
            (Call::Run { setup, .. }, result) if setup.organizing.is_some() => {
                let refused = match result {
                    Ok(Reply::Added(key)) => return self.organizer_began(key),
                    Ok(_) => return Ok(()),
                    Err(refused) => refused,
                };
                self.warn(match refused {
                    Refusal::Missing => "정리할 글이 없습니다",
                    Refusal::Unusable => "그 볼트의 폴더를 열 수 없습니다",
                    refused => reason(refused),
                });
                return Ok(());
            }
            (Call::Recipe { bond, .. }, Ok(Reply::Added(key))) => {
                return self.consulted(bond, key);
            }
            (
                call @ (Call::Run { .. }
                | Call::Say { .. }
                | Call::Halt { .. }
                | Call::Shelve { .. }
                | Call::Describe { .. }
                | Call::Erase { .. }
                | Call::Follow { .. }
                | Call::Cap { .. }
                | Call::Manner { .. }
                | Call::Notes { .. }
                | Call::Helpers { .. }
                | Call::Settle { .. }),
                result,
            ) => return self.agent_answered(&call, result),
            (
                call @ (Call::ScheduleAdd { .. }
                | Call::ScheduleSet { .. }
                | Call::ScheduleDelete { .. }),
                result,
            ) => {
                self.schedule_answered(&call, result.err());
                return Ok(());
            }
            (call @ (Call::Keep { .. } | Call::Forget { .. }), result) => {
                self.profile_answered(&call, result.map(drop));
                return Ok(());
            }
            (Call::Branches { project }, Ok(Reply::Branches(names))) => {
                return self.hear_branches(project, Ok(names));
            }
            (Call::Branches { project }, Err(refusal)) => {
                return self.hear_branches(project, Err(refusal));
            }
            (Call::Open { command, .. }, Ok(Reply::Added(key))) => {
                self.opened(key, command.as_deref());
                return Ok(());
            }
            (Call::Sessions { space }, Ok(Reply::Sessions(found))) => {
                return self.hear_sessions(space, Ok(found));
            }
            (Call::Sessions { space }, Err(refusal)) => {
                return self.hear_sessions(space, Err(refusal));
            }
            (Call::Adopt { .. }, Ok(Reply::Added(key))) => return self.adopted(key),
            (Call::Adopt { .. }, Err(Refusal::Missing)) => {
                self.warn("그 세션을 찾을 수 없습니다. 목록을 다시 열어 고르세요");
                return Ok(());
            }
            (Call::Reopen { .. }, Ok(_)) => {
                "Ghostty에서 이어 열었습니다. 그 탭에서 끝내면 여기서 이어 갑니다".to_owned()
            }
            (Call::Reopen { .. }, Err(Refusal::Missing)) => {
                self.warn("이어 열 세션이 아직 없습니다. 여기서 지시를 보낸 뒤 다시 해 보세요");
                return Ok(());
            }
            (Call::Open { .. } | Call::Reopen { .. }, Err(Refusal::Unusable)) => {
                self.warn("작업 공간의 폴더를 열 수 없습니다");
                return Ok(());
            }
            (Call::Clone { .. }, Err(Refusal::Unusable)) => {
                self.warn("그 폴더에는 복제할 수 없습니다");
                return Ok(());
            }
            (Call::Make { .. }, Err(Refusal::Unusable)) => {
                self.warn("작업 공간으로 쓸 수 없는 폴더입니다");
                return Ok(());
            }
            (Call::Clone { .. }, Ok(Reply::Added(key))) => {
                self.arrive_at(key, "저장소를 복제했습니다")?
            }
            (Call::Make { source, .. }, Ok(Reply::Added(key))) => {
                self.made_space(key, &source);
                self.arrive_at(key, "작업 공간을 열었습니다")?
            }
            (Call::Scripts { space }, Ok(Reply::Scripts(scripts))) => {
                return self.hear_scripts(space, Ok(scripts));
            }
            (Call::Scripts { space }, Err(refusal)) => {
                return self.hear_scripts(space, Err(refusal));
            }
            (Call::Trust { space, digest }, Ok(_)) => {
                self.trusted(space, &digest);
                return Ok(());
            }
            (Call::Launch { name, .. }, Ok(_)) => {
                format!("Ghostty 뒤쪽에서 실행합니다: {}", shorten(&name))
            }
            (Call::Launch { .. }, Err(Refusal::Taken(_))) => "이미 돌고 있습니다".to_owned(),
            (Call::Launch { .. } | Call::Trust { .. }, Err(Refusal::Uninstalled)) => {
                self.warn("kestrel.json에 적힌 프로그램을 찾을 수 없습니다");
                return Ok(());
            }
            (Call::End { .. }, Ok(_)) => "서버를 끄는 중입니다".to_owned(),
            (Call::Archive { id, archived }, Ok(_)) => {
                if archived {
                    "작업 공간을 보관했습니다. 폴더와 브랜치는 그대로입니다".to_owned()
                } else {
                    self.go_to(id, "작업 공간을 되살렸습니다")?
                }
            }
            (_, Ok(Reply::Added(key))) => self.go_to(key, "프로젝트를 열었습니다")?,
            (_, Err(Refusal::Taken(key))) => self.go_to(key, reason(Refusal::Taken(key)))?,
            (Call::Rename { name, .. }, Ok(_)) => {
                format!("이름을 바꿨습니다: {}", shorten(&name))
            }
            (Call::Remove { .. }, Ok(_)) => {
                "프로젝트를 목록에서 뺐습니다. 폴더는 그대로입니다".to_owned()
            }
            (Call::Remove { .. }, Err(Refusal::Working)) => {
                self.warn("Ghostty에서 이어 연 에이전트가 돌고 있습니다. 끝낸 뒤 빼세요");
                return Ok(());
            }
            (Call::Recipe { .. }, Err(Refusal::Missing)) => {
                self.warn("아직 나눈 대화가 없어 넘길 것이 없습니다");
                return Ok(());
            }
            (Call::Answer { id }, Ok(Reply::Answer(text))) => {
                return self.hear_counsel(id, &text);
            }
            (Call::Organized { vault }, Ok(Reply::Organized(shelf))) => {
                return self.hear_organized(&vault, shelf);
            }
            (Call::Shelf { folder, .. }, Ok(_)) => {
                format!("이제 정리 노트를 모읍니다: {}", shorten(&folder))
            }
            (Call::Shelf { .. }, Err(Refusal::Invalid)) => {
                self.warn("정리 노트를 모을 수 없는 폴더 이름입니다");
                return Ok(());
            }
            (Call::Ledger { vault }, Ok(Reply::Ledger(ledger))) => {
                self.hear_ledger(&vault, ledger);
                return Ok(());
            }
            (Call::Judge(judged), Ok(_)) => {
                format!("{}의 판정을 확정했습니다", judged.item)
            }
            (Call::Judge(_), Err(Refusal::Invalid)) => {
                self.warn("저장된 표가 판정한 것과 다릅니다. 보고 다시 확정하세요");
                return Ok(());
            }
            (Call::Dismiss { .. }, Ok(_)) => "제안을 반려했습니다".to_owned(),
            (Call::Confirm { .. }, Ok(_)) => "정리 노트를 확정했습니다".to_owned(),
            (Call::Confirm { .. }, Err(Refusal::Invalid)) => {
                self.warn("보던 글과 파일이 다릅니다. 저장된 글을 보고 다시 확정하세요");
                return Ok(());
            }
            (Call::Journal { vault: None }, Ok(_)) => {
                "이제 세션 노트를 남기지 않습니다. 남긴 노트는 그대로입니다".to_owned()
            }
            (Call::Journal { .. }, Ok(_)) => {
                "에이전트가 한 차례를 마칠 때마다 세션 노트를 남깁니다".to_owned()
            }
            (Call::Journal { .. }, Err(Refusal::Unusable)) => {
                self.warn("그 볼트의 폴더를 열 수 없습니다");
                return Ok(());
            }
            (call, Err(refusal)) => {
                if call == Call::Watch {
                    self.projects.tie = Some(Tie::Apart);
                }
                self.warn(reason(refusal));
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.notice = Some((Role::Focus, told));
        Ok(())
    }

    fn hear_organized(&mut self, vault: &str, shelf: Shelf) -> kestrel_ui::Result<()> {
        if !self.projects.asks_of(vault) {
            return Ok(());
        }
        let made = shelf.all.iter().map(|one| one.id);
        self.projects.meet(made.collect());
        let old = self.projects.organized.replace(shelf);
        let known = |one: &&Organized| {
            let mut old = old.iter().flat_map(|old| &old.all);
            old.any(|old| old.id == one.id)
        };
        let mut all = self.projects.organized().unwrap_or_default().iter();
        if let Some(new) = all.rfind(|one| old.is_some() && !known(one)) {
            let told = format!("정리 노트의 초안이 왔습니다: {}", shorten(&new.path));
            self.notice = Some((Role::Focus, told));
        }
        self.search(false)
    }

    fn arrive_at(&mut self, key: Key, told: &str) -> kestrel_ui::Result<String> {
        let busy = self.note().is_some() || self.finder().is_some();
        let tab = self.tabs.selected().filter(|_| busy);
        let told = self.go_to(key, told)?;
        if let Some(tab) = tab {
            self.tabs.select(tab)?;
        }
        Ok(told)
    }

    fn go_to(&mut self, key: Key, told: &str) -> kestrel_ui::Result<String> {
        self.list()?;
        let Some((id, project)) = self.projects.id(key).zip(self.projects.owner(key)) else {
            return Ok(told.to_owned());
        };
        let space = project.spaces.iter().find(|space| space.id == key);
        let name = shorten(space.map_or(&project.name, |space| &space.name));
        let alone = open_spaces(project).len() == 1;
        let row = if alone { project.id } else { key };
        let row = self.projects.id(row);
        self.pick(id)?;
        if let Some(row) = row {
            self.tree.show(row)?;
        }
        Ok(format!("{told}: {name}"))
    }
}
