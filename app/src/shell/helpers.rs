use super::asks::UNSURE;
use super::places::{FIRST, Purpose, row};
use super::projects::Projects;
use super::{Palette, Shell};
use crate::note::shorten;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Agent, Bond, Call, Setup};
use kestrel_ui::{Id, Measure, Result, Row};

const CHOICES: [(bool, &str, &str); 2] = [
    (false, "혼자 일하기", "하위 에이전트를 만들지 않습니다"),
    (
        true,
        "나눠 일하기",
        "같은 권한 안에서 하위 에이전트를 한 번에 4개까지 만듭니다",
    ),
];
const HINT: &str = "이 에이전트가 하위 에이전트를 만들 수 있게 할까요?";

pub(super) const fn bond_name(bond: Bond) -> &'static str {
    match bond {
        Bond::Helper => "하위",
        Bond::Advisor => "조언",
        Bond::Member => "위원",
        Bond::Heir => "인계",
    }
}

pub(super) fn is_allowing(chosen: Id) -> Option<bool> {
    let mut choices = CHOICES.iter().zip(FIRST..);
    let choice = choices.find(|(_, id)| Id(*id) == chosen);
    choice.map(|((allowed, ..), _)| *allowed)
}

impl Projects {
    pub(super) fn parent(&self, agent: &Agent) -> Option<&Agent> {
        let parent = self.agent_by(agent.kin?.of)?;
        (parent.space == agent.space && parent.id != agent.id).then_some(parent)
    }

    pub(super) fn family<'a>(&self, crew: &[&'a Agent]) -> Vec<(usize, &'a Agent)> {
        let has = |id: Key| crew.iter().any(|one| one.id == id);
        let root = |one: &&&Agent| !one.kin.is_some_and(|kin| has(kin.of));
        let mut rows = Vec::new();
        for parent in crew.iter().filter(root) {
            rows.push((0, *parent));
            let young = |one: &&&Agent| one.kin.is_some_and(|kin| kin.of == parent.id);
            rows.extend(crew.iter().filter(young).map(|one| (1, *one)));
        }
        rows
    }

    pub(super) fn known_as(&self, agent: &Agent) -> String {
        let title = shorten(&agent.title);
        match self.parent(agent) {
            Some(parent) => format!("{} › {title}", shorten(&parent.title)),
            None => title,
        }
    }

    pub(super) fn kinship(&self, agent: &Agent) -> Vec<String> {
        let parent = self.parent(agent).zip(agent.kin);
        let parent = parent
            .map(|(parent, kin)| format!("{} · ‘{}’", bond_name(kin.bond), shorten(&parent.title)));
        let young = self.agents.iter();
        let young = young.filter(|one| one.kin.is_some_and(|kin| kin.of == agent.id));
        let young = match young.count() {
            0 if agent.setup.helpers => Some("하위 에이전트 허용".to_owned()),
            0 => None,
            count => Some(format!("딸린 에이전트 {count}개")),
        };
        parent.into_iter().chain(young).collect()
    }
}

impl Shell {
    pub(super) fn can_allow_helpers(&self) -> bool {
        match self.chosen_agent() {
            Some(agent) => agent.takes_helpers() && !agent.condition.is_busy(),
            None => self.is_fresh() && !self.projects.choice().is_plain(),
        }
    }

    pub(super) fn ask_helpers(&mut self, measure: &dyn Measure) -> Result<()> {
        if !self.can_allow_helpers() {
            return Ok(());
        }
        let agent = self.chosen_agent();
        let now = agent.map_or_else(|| self.projects.choice().helpers, |one| one.setup.helpers);
        let agent = agent.map(|agent| agent.id);
        let rows = CHOICES.iter().zip(FIRST..);
        let rows = rows.map(|((allowed, title, told), id)| Row {
            detail: if *allowed == now {
                "지금 고른 것"
            } else {
                *told
            }
            .to_owned(),
            ..row(Id(id), *title, true)
        });
        let palette = Palette::new(rows.collect(), HINT)?;
        self.ask(Purpose::Helpers(agent), palette, measure)
    }

    pub(super) fn allow_helpers(&mut self, agent: Option<Key>, allowed: bool) {
        match agent {
            None => {
                let choice = self.projects.choice();
                self.projects.picked = Some(Setup {
                    helpers: allowed,
                    ..choice
                });
            }
            Some(id) if self.is_pressed() => self.projects.ask(Call::Helpers { id, allowed }),
            Some(_) => self.warn(UNSURE),
        }
    }
}
