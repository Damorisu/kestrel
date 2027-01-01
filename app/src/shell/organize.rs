use super::asks::UNSURE;
use super::places::{FIRST, NEW, Purpose, row};
use super::{Palette, SEARCH_TAB, Shell};
use crate::note::{Form, shorten};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, MAX_EXCERPTS, Manner, Material, Notes, Organizing, Provider, Setup};
use kestrel_ui::{Id, Measure, Result, Role, Row};
use kestrel_vault::{Kind, stem};

const CAP: u64 = 2_000_000;
const DAYS: [(u32, &str); 2] = [(7, "최근 7일에 고친 노트"), (30, "최근 30일에 고친 노트")];
const NOTHING: &str = "형태는 에이전트에게 맡김";
const LATER: Id = Id(FIRST + 100);

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Plan {
    name: String,
    from: Material,
    forms: Vec<Form>,
}

impl Plan {
    fn new(name: String, from: Material) -> Self {
        Self {
            name,
            from,
            forms: Vec::new(),
        }
    }

    fn toggle(&mut self, form: Form) {
        match self.forms.iter().position(|one| *one == form) {
            Some(at) => drop(self.forms.remove(at)),
            None => self.forms.push(form),
        }
    }
}

pub(super) fn is_chosen(chosen: Id) -> bool {
    chosen == NEW
}

impl Shell {
    pub(super) fn can_organize(&self) -> bool {
        self.projects.is_linked() && self.can_open() && self.open_vault_path().is_some()
    }

    fn plans(&self) -> Vec<(Plan, String)> {
        let Some(notes) = &self.notes else {
            return Vec::new();
        };
        let mut plans = Vec::new();
        let mut add = |name: String, from: Material, detail: &str| {
            plans.push((Plan::new(name, from), detail.to_owned()));
        };
        if let Some(agent) = self.chosen_agent() {
            let title = format!("에이전트 ‘{}’", shorten(&agent.title));
            add(title, Material::Agent(agent.id), "나눈 대화와 한 일");
        }
        if let Some(note) = self.note() {
            let title = format!("노트 ‘{}’", shorten(&note.title));
            add(
                title,
                Material::Notes(vec![note.path.clone()]),
                "지금 연 노트",
            );
        }
        let found = self.finder().filter(|finder| finder.is(SEARCH_TAB));
        let found = found.map(|finder| finder.notes(notes)).unwrap_or_default();
        if !found.is_empty() {
            let count = found.len().min(MAX_EXCERPTS);
            let names = found.into_iter().take(MAX_EXCERPTS).collect();
            add(
                format!("검색 결과 {count}개"),
                Material::Notes(names),
                "앞에서부터 16개까지",
            );
        }
        let entry = self.chosen().and_then(|id| notes.entry(id));
        if let Some(entry) = entry.filter(|entry| entry.kind == Kind::Folder) {
            let title = format!("‘{}’ 폴더", shorten(stem(&entry.path)));
            add(
                title,
                Material::Folder(entry.path.clone()),
                "새로 고친 16개까지",
            );
        }
        for (days, name) in DAYS {
            add(name.to_owned(), Material::Days(days), "새로 고친 16개까지");
        }
        plans
    }

    pub(super) fn ask_source(&mut self, measure: &dyn Measure) -> Result<()> {
        let plans = self.plans();
        let rows = plans.iter().zip(FIRST..).map(|((plan, detail), id)| Row {
            detail: detail.clone(),
            ..row(Id(id), plan.name.clone(), true)
        });
        let palette = Palette::new(rows.collect(), "무엇을 정리할까요?")?;
        let plans = plans.into_iter().map(|(plan, _)| plan).collect();
        self.ask(Purpose::Source(plans), palette, measure)
    }

    pub(super) fn ask_forms(&mut self, plan: Plan, measure: &dyn Measure) -> Result<()> {
        let chosen: Vec<_> = plan.forms.iter().map(|form| form.title()).collect();
        let chosen = match chosen.as_slice() {
            [] => NOTHING.to_owned(),
            chosen => chosen.join(", "),
        };
        let mut rows = vec![Row {
            detail: chosen,
            ..row(NEW, format!("{} 정리 시작", plan.name), true)
        }];
        rows.push(Row {
            detail: "정한 때마다 새 초안".to_owned(),
            ..row(LATER, "일정으로 만들기…", true)
        });
        rows.extend(Form::all().zip(FIRST..).map(|(form, id)| {
            let detail = if plan.forms.contains(&form) {
                "고름"
            } else {
                ""
            };
            Row {
                detail: detail.to_owned(),
                ..row(Id(id), form.title(), true)
            }
        }));
        let palette = Palette::new(rows, "형태를 고르거나 바로 시작하세요")?;
        self.ask(Purpose::Forms(plan), palette, measure)
    }

    pub(super) fn choose_form(
        &mut self,
        mut plan: Plan,
        chosen: Id,
        measure: &dyn Measure,
    ) -> Result<()> {
        if is_chosen(chosen) {
            self.organize(plan);
            return Ok(());
        }
        if chosen == LATER {
            return match self.order(plan) {
                Some((space, setup, text)) => self.schedule_setup(space, setup, text, measure),
                None => Ok(()),
            };
        }
        let form = Form::all().zip(FIRST..).find(|(_, id)| Id(*id) == chosen);
        if let Some((form, _)) = form {
            plan.toggle(form);
        }
        self.ask_forms(plan, measure)
    }

    fn organizer(&self, vault: String, organizing: Organizing) -> Setup {
        let choice = self.projects.choice();
        let ready = |one: &Provider| one.organizes() && !self.projects.is_signed_out(*one);
        let provider = Some(choice.provider).filter(ready);
        let other = || Provider::ALL.into_iter().find(ready);
        let provider = provider.or_else(other).unwrap_or(Provider::Claude);
        Setup {
            model: choice.model.filter(|_| choice.provider == provider),
            manner: Manner::Reads,
            cap: choice.cap.or(Some(CAP)),
            notes: Some(Notes {
                vault,
                folder: String::new(),
                adds: false,
            }),
            organizing: Some(organizing),
            ..Setup::usual(provider)
        }
    }

    fn order(&self, plan: Plan) -> Option<(Key, Setup, String)> {
        let space = self.here()?.id;
        let vault = self.open_vault_path()?.to_owned();
        let forms = plan.forms.iter().map(|form| form.name().to_owned());
        let organizing = Organizing {
            from: plan.from,
            forms: forms.collect(),
        };
        let text = format!("{} 정리하기", plan.name);
        Some((space, self.organizer(vault, organizing), text))
    }

    fn organize(&mut self, plan: Plan) {
        if !self.is_pressed() {
            return self.warn(UNSURE);
        }
        let Some((space, setup, text)) = self.order(plan) else {
            return;
        };
        let told = format!("{}에게 정리를 맡깁니다", setup.provider.name());
        self.projects.ask(Call::Run {
            space,
            setup,
            text,
            attached: Vec::new(),
        });
        self.notice = Some((Role::Focus, told));
    }

    pub(super) fn organizer_began(&mut self, key: Key) -> Result<()> {
        self.list()?;
        if let Some(id) = self.projects.id(key) {
            self.pick(id)?;
            let _ = self.tree.show(id);
        }
        let told = "정리 에이전트를 시작했습니다. 초안이 오면 알립니다";
        self.notice = Some((Role::Focus, told.to_owned()));
        Ok(())
    }
}
