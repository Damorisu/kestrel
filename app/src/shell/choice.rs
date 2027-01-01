use super::asks::UNSURE;
use super::places::{FIRST, Purpose, row};
use super::profiles::UNASKED;
use super::projects::Projects;
use super::regions::Area;
use super::{FONT_PT, Palette, Shell};
use crate::note::shorten;
use crate::talk::counted;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Checkup, Manner, Notes, Profile, Provider, Setup};
use kestrel_ui::{Face, Font, Id, Label, Measure, Result, Role, Row};

#[derive(PartialEq)]
pub(super) enum Source {
    Profile(String),
    Default(Provider),
    Model(Provider, String),
}

pub(super) struct Choice {
    pub(super) source: Source,
    pub(super) setup: Option<Setup>,
}

const USUAL: &str = "기본 모델";
const HINT: &str = "일을 시킬 도구와 모델";
const CHOSEN: &str = "고름";
const CAP_HINT: &str = "이만큼 쓰면 멈춥니다";
const ENTER: &str = "고르면 브라우저에서 로그인합니다";
const OUT: &str = "로그인하지 않았습니다. 도구를 다시 고르면 브라우저가 열립니다";
const MANNER_HINT: &str = "파일 변경과 명령을 어떻게 할지";
const MANNERS: [(Manner, &str); 2] = [
    (Manner::Asks, "파일 변경과 명령을 하나씩 묻습니다"),
    (Manner::Reads, "파일 변경과 명령을 모두 거부합니다"),
];
const CAPS: [Option<u64>; 5] = [
    None,
    Some(1_000_000),
    Some(5_000_000),
    Some(20_000_000),
    Some(100_000_000),
];

pub(super) fn cap_at(chosen: Id) -> Option<Option<u64>> {
    let mut caps = CAPS.into_iter().zip(FIRST..);
    caps.find(|(_, id)| Id(*id) == chosen).map(|(cap, _)| cap)
}

fn cap_name(cap: Option<u64>) -> String {
    let told = cap.map_or_else(|| "없음".to_owned(), counted);
    format!("상한 {told}")
}

fn access(adds: bool) -> &'static str {
    if adds {
        "읽고 덧붙이기"
    } else {
        "읽기"
    }
}

pub(super) fn scope_name(notes: &Notes) -> String {
    let vault = notes.vault.rsplit('/').next().unwrap_or_default();
    format!("노트: {vault}/{} {}", notes.folder, access(notes.adds))
}

pub(super) fn manner_at(chosen: Id) -> Option<Manner> {
    let mut manners = MANNERS.into_iter().zip(FIRST..);
    let manner = manners.find(|(_, id)| Id(*id) == chosen);
    manner.map(|((manner, _), _)| manner)
}

pub(super) const fn manner_name(manner: Manner) -> &'static str {
    match manner {
        Manner::Asks => "묻고 하기",
        Manner::Reads => "읽기만",
    }
}

pub(super) const fn rules(setup: &Setup) -> [&'static str; 2] {
    let changes = match (setup.provider, setup.manner) {
        (Provider::Plain, _) => "승인 없음: 파일 변경과 명령을 묻지 않습니다",
        (Provider::Codex, Manner::Asks) => {
            "파일 변경과, 쓰거나 네트워크가 필요한 명령은 오른쪽에서 허용을 묻습니다"
        }
        (Provider::Codex, Manner::Reads) => {
            "파일 변경과, 쓰거나 네트워크가 필요한 명령은 묻지 않고 거부합니다"
        }
        (_, Manner::Asks) => "파일 변경과 명령 실행은 오른쪽에서 허용을 묻습니다",
        (_, Manner::Reads) => "파일 변경과 명령 실행은 묻지 않고 거부합니다",
    };
    let rest = match setup.provider {
        Provider::Claude => "작업 폴더 안의 읽기와 찾기는 비밀 파일만 묻습니다",
        Provider::Agy => "비밀 파일 말고는 읽기와 웹 검색을 묻지 않고, 거부하면 일을 멈춥니다",
        Provider::Codex => "작업 폴더를 읽기만 하는 명령은 묻지 않고, 비밀 파일은 읽지 못합니다",
        Provider::Plain => "지시마다 새로 실행하고, 앞에서 한 일은 기억하지 않습니다",
    };
    [changes, rest]
}

impl Projects {
    fn checkup(&self, provider: Provider) -> Option<&Checkup> {
        let mut all = self.checkups.iter();
        all.find(|checkup| checkup.provider == provider)
    }

    fn entrance(&self, provider: Provider) -> Option<&str> {
        let checkup = self.checkup(provider);
        let checkup = checkup.filter(|checkup| checkup.signed_out)?;
        Some(checkup.trouble.as_deref().unwrap_or(ENTER))
    }

    pub(super) fn is_signed_out(&self, provider: Provider) -> bool {
        self.entrance(provider).is_some()
    }

    pub(super) fn choice(&self) -> Setup {
        let setups = self.agents.iter().map(|agent| (agent.opened, &agent.setup));
        let setups = setups.filter(|(_, one)| !one.is_plain() && one.organizing.is_none());
        let newest = setups.max_by_key(|(opened, _)| *opened);
        let newest = newest.map(|(_, setup)| setup);
        self.picked.clone().unwrap_or_else(|| Setup {
            notes: None,
            ..newest.cloned().unwrap_or(Setup::usual(Provider::Claude))
        })
    }

    pub(super) fn named(&self, choice: &Setup) -> String {
        if let Some(command) = &choice.command {
            return command.clone();
        }
        let known = |id: &String| {
            let checkup = self.checkup(choice.provider);
            let mut models = checkup.into_iter().flat_map(|checkup| &checkup.models);
            let known = models.find(|model| model.id == *id);
            known.map_or_else(|| id.clone(), |model| model.name.clone())
        };
        let model = choice.model.as_ref().map(known);
        let model = model.unwrap_or_else(|| USUAL.to_owned());
        format!("{} · {model}", choice.provider.name())
    }

    pub(super) fn diagnosis(&self, provider: Provider) -> (String, Role) {
        let name = provider.name();
        match self.checkup(provider) {
            None => (format!("{name} 확인하는 중"), Role::Muted),
            Some(checkup) if checkup.signed_out => {
                let why = checkup.trouble.as_deref().unwrap_or(OUT);
                (format!("{name}: {why}"), Role::Warning)
            }
            Some(Checkup {
                trouble: Some(why), ..
            }) => (format!("{name}: {why}"), Role::Danger),
            Some(Checkup { version, .. }) => {
                let version = version.as_deref().unwrap_or_default();
                (format!("{name} {version}"), Role::Muted)
            }
        }
    }

    pub(super) fn facts(&self, choice: &Setup) -> Vec<String> {
        if choice.is_plain() {
            return vec![shorten(&self.named(choice)), UNASKED.to_owned()];
        }
        let path = self.checkup(choice.provider);
        let path = path.and_then(|checkup| checkup.path.as_deref());
        let told = [self.named(choice), self.diagnosis(choice.provider).0];
        told.into_iter()
            .chain(choice.notes.as_ref().map(scope_name))
            .chain(path.map(shorten))
            .collect()
    }

    fn told(&self, profile: &Profile) -> String {
        let note = match &*profile.note {
            "" => self.named(&profile.setup),
            note => note.to_owned(),
        };
        if profile.setup.is_plain() {
            return format!("{UNASKED} · {note}");
        }
        note
    }

    pub(super) fn choices(&self) -> (Vec<Row>, Vec<Choice>) {
        let (mut rows, mut choices) = (Vec::new(), Vec::new());
        let now = self.choice();
        let mut put = |source: Source, title: String, detail: &str, choice: Option<Setup>| {
            rows.push(Row {
                id: Id(FIRST + rows.len() as u64),
                depth: 0,
                title: shorten(&title),
                detail: shorten(detail),
                enabled: choice.is_some(),
            });
            choices.push(Choice {
                source,
                setup: choice,
            });
        };
        for profile in &self.profiles {
            let (name, setup) = (profile.name.clone(), profile.setup.clone());
            let source = Source::Profile(name.clone());
            let checkup = self.checkup(setup.provider);
            match checkup.and_then(|checkup| checkup.trouble.as_deref()) {
                _ if let Some(why) = self.entrance(setup.provider) => {
                    put(source, name, why, Some(setup))
                }
                Some(why) => put(source, name, why, None),
                None if setup == now => put(source, name, CHOSEN, Some(setup)),
                None => put(source, name, &self.told(profile), Some(setup)),
            }
        }
        let mut models = Vec::new();
        for provider in Provider::ALL {
            let source = Source::Default(provider);
            let name = provider.name().to_owned();
            let usual = Setup {
                provider,
                model: None,
                command: None,
                notes: now.notes.clone(),
                organizing: None,
                ..now
            };
            match self.checkup(provider) {
                _ if let Some(why) = self.entrance(provider) => {
                    put(source, self.named(&usual), why, Some(usual));
                }
                None => put(source, name, "확인하는 중", None),
                Some(Checkup {
                    trouble: Some(why), ..
                }) => put(source, name, why, None),
                Some(checkup) => {
                    let version = checkup.version.as_deref().unwrap_or_default();
                    let detail = if usual == now { CHOSEN } else { version };
                    put(source, self.named(&usual), detail, Some(usual));
                    models.extend(checkup.models.iter().map(|model| {
                        let choice = Setup {
                            provider,
                            model: Some(model.id.clone()),
                            command: None,
                            notes: now.notes.clone(),
                            organizing: None,
                            ..now
                        };
                        (Source::Model(provider, model.id.clone()), choice)
                    }));
                }
            }
        }
        for (source, choice) in models {
            let detail = if choice == now { CHOSEN } else { "" };
            put(source, self.named(&choice), detail, Some(choice));
        }
        (rows, choices)
    }
}

impl Shell {
    pub(super) fn ask_choice(&mut self, measure: &dyn Measure) -> Result<()> {
        let (rows, choices) = self.projects.choices();
        let palette = Palette::new(rows, HINT)?;
        self.ask(Purpose::Choice(choices), palette, measure)
    }

    pub(super) fn settle_on(
        &mut self,
        choice: Setup,
        profile: bool,
        measure: &dyn Measure,
    ) -> Result<()> {
        if profile && !self.is_pressed() {
            self.warn(UNSURE);
            return Ok(());
        }
        let provider = choice.provider;
        if self.projects.is_signed_out(provider) {
            self.projects.ask(Call::SignIn { provider });
        }
        self.projects.manner_chosen |= profile;
        self.projects.picked = Some(choice);
        self.place_focus(Area::Composer, measure)
    }

    pub(super) fn ask_scope(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some((vault, notes)) = self
            .vault
            .as_ref()
            .and_then(|p| p.to_str())
            .zip(self.notes.as_ref())
        else {
            return Ok(());
        };
        let agent = self.talking_to();
        let current = agent.map_or_else(|| self.projects.choice().notes, |a| a.setup.notes.clone());
        let mut choices = vec![None];
        let mut rows = vec![row(Id(FIRST), "노트 쓰지 않음", true)];
        for folder in std::iter::once("").chain(notes.top_folders()) {
            let name = if folder.is_empty() {
                "모든 노트".into()
            } else {
                format!("{folder}/")
            };
            for adds in [false, true] {
                let mode = access(adds);
                rows.push(row(
                    Id(FIRST + rows.len() as u64),
                    format!("{name} {mode}"),
                    true,
                ));
                choices.push(Some(Notes {
                    vault: vault.into(),
                    folder: folder.into(),
                    adds,
                }));
            }
        }
        for (row, choice) in rows.iter_mut().zip(&choices) {
            if choice == &current {
                row.detail = CHOSEN.into();
            }
        }
        let palette = Palette::new(rows, "노트 범위와 권한 찾기")?;
        self.ask(
            Purpose::Scope(agent.map(|a| a.id), choices),
            palette,
            measure,
        )
    }

    pub(super) fn set_scope(
        &mut self,
        agent: Option<Key>,
        notes: Option<Notes>,
        measure: &dyn Measure,
    ) -> Result<()> {
        if !self.is_pressed() {
            self.warn(UNSURE);
        } else if let Some(agent) = agent {
            self.projects.ask(Call::Notes { agent, notes });
        } else {
            self.projects.picked = Some(Setup {
                notes,
                ..self.projects.choice()
            });
        }
        self.place_focus(Area::Composer, measure)
    }

    pub(super) fn ask_manner(&mut self, measure: &dyn Measure) -> Result<()> {
        let agent = self.chosen_agent();
        if agent.is_none() && !self.is_fresh() {
            return Ok(());
        }
        let now = agent.map_or_else(|| self.projects.choice().manner, |agent| agent.setup.manner);
        let agent = agent.map(|agent| agent.id);
        let rows = MANNERS.into_iter().zip(FIRST..);
        let rows = rows.map(|((manner, told), id)| Row {
            detail: if manner == now { CHOSEN } else { told }.to_owned(),
            ..row(Id(id), manner_name(manner), true)
        });
        let palette = Palette::new(rows.collect(), MANNER_HINT)?;
        self.ask(Purpose::Manner(agent), palette, measure)
    }

    pub(super) fn set_manner(
        &mut self,
        agent: Option<Key>,
        manner: Manner,
        measure: &dyn Measure,
    ) -> Result<()> {
        match agent {
            None => {
                let choice = self.projects.choice();
                self.projects.manner_chosen = true;
                self.projects.picked = Some(Setup { manner, ..choice });
            }
            Some(id) if self.is_pressed() => self.projects.ask(Call::Manner { id, manner }),
            Some(_) => self.warn(UNSURE),
        }
        if self.talk().is_some() {
            self.place_focus(Area::Composer, measure)?;
        }
        Ok(())
    }

    pub(super) fn ask_cap(&mut self, measure: &dyn Measure) -> Result<()> {
        let agent = self.chosen_agent();
        if agent.is_none() && !self.is_fresh() {
            return Ok(());
        }
        let now = agent.map_or_else(|| self.projects.choice().cap, |agent| agent.setup.cap);
        let agent = agent.map(|agent| agent.id);
        let rows = CAPS.into_iter().zip(FIRST..).map(|(cap, id)| Row {
            detail: if cap == now { CHOSEN } else { "" }.to_owned(),
            ..row(Id(id), cap_name(cap), true)
        });
        let palette = Palette::new(rows.collect(), CAP_HINT)?;
        self.ask(Purpose::Cap(agent), palette, measure)
    }

    pub(super) fn set_cap(
        &mut self,
        agent: Option<Key>,
        cap: Option<u64>,
        measure: &dyn Measure,
    ) -> Result<()> {
        match agent {
            None => {
                let choice = self.projects.choice();
                self.projects.picked = Some(Setup { cap, ..choice });
            }
            Some(id) if self.is_pressed() => self.projects.ask(Call::Cap { id, cap }),
            Some(_) => self.warn(UNSURE),
        }
        if self.talk().is_some() {
            self.place_focus(Area::Composer, measure)?;
        }
        Ok(())
    }

    pub(super) fn label_choice(&mut self) -> Result<()> {
        let choice = self.projects.choice();
        let cap = self
            .talking_to()
            .map_or(choice.cap, |agent| agent.setup.cap);
        let name = shorten(&self.projects.named(&choice));
        let setup = self.talking_to().map_or(&choice, |a| &a.setup);
        let scope = setup.notes.as_ref().map_or_else(
            || "노트".into(),
            |n| {
                let vault = n.vault.rsplit('/').next().unwrap_or_default();
                let label = if n.folder.is_empty() {
                    vault.to_owned()
                } else {
                    format!("{vault}/{}", n.folder)
                };
                format!("노트: {} {label}", if n.adds { "덧붙이기" } else { "읽기" })
            },
        );
        let labels = [
            (&mut self.scope_button, scope),
            (&mut self.choice_button, name),
            (
                &mut self.manner_button,
                manner_name(choice.manner).to_owned(),
            ),
            (&mut self.cap_button, cap_name(cap)),
        ];
        for (button, name) in labels {
            let font = Font::new(Face::System, FONT_PT)?;
            button.relabel(Label::with_tail(&name, "  ▾", font)?);
        }
        Ok(())
    }

    pub(super) fn renew_choices(&mut self) -> Result<()> {
        self.label_choice()?;
        let (rows, choices) = self.projects.choices();
        let palette = self.palette.as_mut();
        let Some(palette) = palette else {
            return Ok(());
        };
        let Purpose::Choice(old) = &palette.purpose else {
            return Ok(());
        };
        let held = palette.results.selected();
        let mut old = palette.all.iter().zip(old);
        let held = old.find(|(row, _)| Some(row.id) == held);
        let same = |(_, choice): &(&Row, &Choice)| {
            held.is_some_and(|(_, old)| old.source == choice.source)
        };
        let held = rows.iter().zip(&choices).find(same);
        let held = held.map(|(row, _)| row.id);
        palette.all = rows;
        palette.purpose = Purpose::Choice(choices);
        self.search_palette()?;
        if let Some((palette, held)) = self.palette.as_mut().zip(held) {
            let _ = palette.results.show(held);
        }
        Ok(())
    }
}
