use super::asks::UNSURE;
use super::places::{FIRST, NEW, Purpose, row};
use super::regions::Area;
use super::{Palette, Shell};
use crate::note::shorten;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Agent, Bond, Call, Manner, Setup, clean_instruction};
use kestrel_ui::{Edit, EditState, Field, Id, Measure, Result, Role, Row};

const MEMBERS: usize = 2;
const FEW: &str = "쓸 수 있는 도구가 둘 있어야 위원회에 물을 수 있습니다";

pub(super) struct Question {
    of: Key,
    bond: Bond,
    setups: Vec<Setup>,
}

const fn hint(bond: Bond) -> &'static str {
    match bond {
        Bond::Advisor => "누구에게 조언을 구할까요?",
        _ => "누구에게 넘길까요?",
    }
}

const fn usual(bond: Bond) -> &'static str {
    match bond {
        Bond::Heir => "이어서 해 줘",
        Bond::Member => "이 방향이 맞는지, 더 나은 길이 있는지 판단해 줘",
        _ => "지금까지 한 일에서 빠뜨린 것과 위험을 짚어 줘",
    }
}

impl Question {
    pub(super) fn row(&self, written: &str) -> Row {
        let names = self.setups.iter().map(|setup| setup.provider.name());
        let names: Vec<_> = names.collect();
        let title = match self.bond {
            Bond::Heir => "인계하기",
            _ => "묻기",
        };
        Row {
            detail: names.join(" · "),
            ..row(NEW, title, clean_instruction(written).is_some())
        }
    }
}

impl Shell {
    pub(super) fn can_consult(&self) -> bool {
        let agent = self.chosen_agent();
        self.projects.is_linked()
            && agent.is_some_and(|one| !one.setup.is_plain() && one.past.told + told(one) > 0)
    }

    pub(super) fn ask_recipe(&mut self, bond: Bond, measure: &dyn Measure) -> Result<()> {
        let Some(of) = self.chosen_agent().map(|agent| agent.id) else {
            return Ok(());
        };
        let (mut rows, choices) = self.projects.choices();
        let usable = |setup: &Setup| {
            let out = self.projects.is_signed_out(setup.provider);
            !setup.is_plain() && !out
        };
        let setups = choices.into_iter().map(|one| one.setup.filter(usable));
        let setups: Vec<_> = setups.collect();
        if bond == Bond::Member {
            let mut panel: Vec<Setup> = Vec::new();
            for setup in setups
                .into_iter()
                .flatten()
                .filter(|one| one.model.is_none())
            {
                if !panel.iter().any(|one| one.provider == setup.provider) {
                    panel.push(setup);
                }
            }
            if panel.len() < MEMBERS {
                self.warn(FEW);
                return Ok(());
            }
            panel.truncate(MEMBERS);
            return self.ask_question(of, bond, panel, measure);
        }
        for (row, setup) in rows.iter_mut().zip(&setups) {
            row.enabled &= setup.is_some();
        }
        let palette = Palette::new(rows, hint(bond))?;
        self.ask(Purpose::Consult(of, bond, setups), palette, measure)
    }

    pub(super) fn ask_question(
        &mut self,
        of: Key,
        bond: Bond,
        setups: Vec<Setup>,
        measure: &dyn Measure,
    ) -> Result<()> {
        let mut state = EditState::new(usual(bond))?;
        state.apply(Edit::SelectAll)?;
        let mut palette = Palette::new(Vec::new(), "")?;
        palette.field = Field::new(Area::Field.id(), state).with_hint("무엇을 물을까요?")?;
        let question = Question { of, bond, setups };
        self.ask(Purpose::Question(question), palette, measure)
    }

    pub(super) fn consult(&mut self, question: Question, written: &str) {
        if !self.is_pressed() {
            return self.warn(UNSURE);
        }
        let Some(text) = clean_instruction(written) else {
            return;
        };
        let Question { of, bond, setups } = question;
        for setup in setups {
            let manner = match bond {
                Bond::Heir => setup.manner,
                _ => Manner::Reads,
            };
            self.projects.ask(Call::Recipe {
                of,
                bond,
                setup: Setup { manner, ..setup },
                text: text.to_owned(),
            });
        }
    }

    pub(super) fn consulted(&mut self, bond: Bond, key: Key) -> Result<()> {
        self.list()?;
        if let Some(id) = self.projects.id(key).filter(|_| bond == Bond::Heir) {
            self.pick(id)?;
            let _ = self.tree.show(id);
        }
        let told = match bond {
            Bond::Heir => "새 에이전트가 이어받았습니다",
            _ => "물었습니다. 답이 오면 ‘답을 지시 칸에 붙이기’로 가져오세요",
        };
        self.notice = Some((Role::Focus, told.to_owned()));
        Ok(())
    }

    pub(super) fn counsel(&self) -> Option<(Key, Vec<Key>)> {
        let chosen = self.chosen_agent()?;
        let asked = |one: &Agent| {
            let kin = one.kin.filter(|kin| kin.bond != Bond::Helper)?;
            let over = !one.condition.is_busy() && kin.bond != Bond::Heir;
            over.then_some((kin.of, kin.bond))
        };
        let (of, bond) = asked(chosen)?;
        self.projects.agent_by(of)?;
        let all = self.projects.agents().iter();
        let all = all.filter(|one| asked(one) == Some((of, bond)) && !one.archived);
        let all = all.filter(|one| bond == Bond::Member || one.id == chosen.id);
        Some((of, all.map(|one| one.id).collect()))
    }

    pub(super) fn take_counsel(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some((of, all)) = self.counsel() else {
            return Ok(());
        };
        let Some(id) = self.projects.id(of) else {
            return Ok(());
        };
        self.open_agent(id, measure)?;
        for id in all {
            self.projects.ask(Call::Answer { id });
        }
        self.place_focus(Area::Composer, measure)
    }

    pub(super) fn hear_counsel(&mut self, from: Key, text: &str) -> Result<()> {
        let Some(agent) = self.projects.agent_by(from) else {
            return Ok(());
        };
        let name = format!(
            "{} ({})",
            shorten(&agent.title),
            agent.setup.provider.name()
        );
        let of = agent.kin.map(|kin| kin.of);
        let Some(talk) = of.and_then(|of| self.talk_of(of)) else {
            return Ok(());
        };
        if talk.quote(&name, text).is_err() {
            self.warn("지시 칸이 가득 차 답을 붙이지 못했습니다");
        }
        Ok(())
    }
}

fn told(agent: &Agent) -> u64 {
    let acts = agent.trail.iter();
    let told = acts.filter(|one| matches!(one.act, kestrel_proto::Act::Told(_)));
    told.count() as u64
}

pub(super) fn at(setups: Vec<Option<Setup>>, chosen: Id) -> Option<Setup> {
    let mut setups = setups.into_iter().zip(FIRST..);
    setups.find(|(_, id)| Id(*id) == chosen)?.0
}
