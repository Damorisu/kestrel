use super::Shell;
use crate::link::{Happening, Link, Step, Tie};
use crate::note::shorten;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Project, Refusal, Reply, is_path};
use kestrel_ui::{Id, Role, Row};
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
    seen: Vec<Key>,
    chosen: Option<Key>,
    looked: Option<Instant>,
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

fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Stranger => "다른 판의 Kestrel이 켜져 있습니다. 앱을 끝내고 다시 여세요",
        Refusal::Denied => "이 창에서는 프로젝트를 다룰 수 없습니다",
        Refusal::Missing => "프로젝트를 찾을 수 없습니다",
        Refusal::Taken(_) => "이미 있는 프로젝트입니다",
        Refusal::Unusable => "프로젝트로 쓸 수 없는 폴더입니다",
        Refusal::Full => "프로젝트가 너무 많습니다",
        Refusal::Unsaved => "프로젝트 목록을 저장하지 못했습니다",
        Refusal::Unknown | Refusal::Invalid => "데몬이 요청을 받지 않았습니다",
    }
}

impl Projects {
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
            Some(Tie::Joined) => "데몬 연결됨",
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
        let shown = |project: &Project| {
            let space = project.spaces.first()?;
            let detail = match &space.branch {
                _ if space.missing => "열 수 없음",
                Some(branch) => branch,
                None => "",
            };
            Some(row(self.id(project.id)?.0, &project.name, detail, true))
        };
        rows.extend(self.list().iter().filter_map(shown));
        rows
    }

    fn id(&self, key: Key) -> Option<Id> {
        let at = self.seen.iter().position(|seen| *seen == key)?;
        Some(Id(FIRST_ID + at as u64))
    }

    pub(super) fn at(&self, id: Id) -> Option<&Project> {
        let at = usize::try_from(id.0.checked_sub(FIRST_ID)?).ok()?;
        let key = self.seen.get(at)?;
        self.list().iter().find(|project| project.id == *key)
    }

    pub(super) fn current(&self) -> Option<&Project> {
        let chosen = |project: &&Project| Some(project.id) == self.chosen;
        self.list().iter().find(chosen)
    }

    pub(super) fn choose(&mut self, id: Id) {
        if let Some(project) = self.at(id) {
            self.chosen = Some(project.id);
        }
    }

    fn put(&mut self, list: Vec<Project>) {
        for project in &list {
            if !self.seen.contains(&project.id) {
                self.seen.push(project.id);
            }
        }
        self.list = Some(list);
        if self.current().is_none() {
            self.chosen = self.list().first().map(|project| project.id);
        }
    }

    pub(super) fn rename(&self, id: Id, name: String) {
        if let Some(project) = self.at(id) {
            let id = project.id;
            self.tell(Step::Ask(Call::Rename { id, name }));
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
            Ok(path) if is_path(&path) => self.projects.tell(Step::Ask(Call::Add { path })),
            _ => self.warn(reason(Refusal::Unusable)),
        }
    }

    pub(super) fn drop_project(&mut self) {
        if let Some(project) = self.projects.current() {
            let id = project.id;
            self.projects.tell(Step::Ask(Call::Remove { id }));
        }
    }

    pub(super) fn hear(&mut self, now: Instant) -> kestrel_ui::Result<bool> {
        let Some(link) = &self.projects.link else {
            return Ok(false);
        };
        let happened: Vec<Happening> = link.happened.try_iter().collect();
        let changed = !happened.is_empty();
        for one in happened {
            match one {
                Happening::Tie(tie) => self.projects.tie = Some(tie),
                Happening::Unreached => self.warn("데몬에 연결하지 못했습니다"),
                Happening::Overview(list) => self.projects.put(list),
                Happening::Answer(call, result) => self.answered(call, result)?,
            }
        }
        if changed {
            self.list()?;
        }
        let joined = self.projects.tie == Some(Tie::Joined) && self.projects.list.is_some();
        let looked = self.projects.looked;
        let rested = looked.is_none_or(|at| now.saturating_duration_since(at) >= LOOK);
        if joined && self.active && rested {
            self.projects.look(now);
        }
        Ok(changed)
    }

    fn answered(&mut self, call: Call, result: Result<Reply, Refusal>) -> kestrel_ui::Result<()> {
        let told = match (call, result) {
            (_, Ok(Reply::Added(key))) => self.go_project(key, "프로젝트를 열었습니다")?,
            (_, Err(Refusal::Taken(key))) => self.go_project(key, reason(Refusal::Taken(key)))?,
            (Call::Rename { name, .. }, Ok(_)) => {
                format!("이름을 바꿨습니다: {}", shorten(&name))
            }
            (Call::Remove { .. }, Ok(_)) => {
                "프로젝트를 목록에서 뺐습니다. 폴더는 그대로입니다".to_owned()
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

    fn go_project(&mut self, key: Key, told: &str) -> kestrel_ui::Result<String> {
        self.projects.chosen = Some(key);
        self.list()?;
        if let Some(id) = self.projects.id(key) {
            self.tree.show(id)?;
        }
        let name = self
            .projects
            .current()
            .map(|project| shorten(&project.name));
        Ok(format!("{told}: {}", name.unwrap_or_default()))
    }
}
