use super::asks::UNSURE;
use super::crew::KEYLIKE;
use super::places::{FIRST, NEW, Purpose, row};
use super::{Palette, Shell};
use crate::daemon::locate;
use crate::note::shorten;
use kestrel_guard::{mask_command, mask_text};
use kestrel_proto::{
    Call, Profile, Provider, Refusal, Setup, clean_command, clean_name, clean_note,
};
use kestrel_ui::{Id, Measure, Result, Role, Row};

pub(super) const UNASKED: &str = "승인 없음";
const COMMAND_HINT: &str = "승인 없이 실행할 명령 (예: aider --message {지시})";
const NAME_HINT: &str = "프로필 이름";
const NOTE_HINT: &str = "언제 쓰는지 한 줄 (비워도 됩니다)";
const FORGET_HINT: &str = "지울 프로필";

pub(super) struct Draft {
    pub(super) setup: Setup,
    name: Option<String>,
}

impl Draft {
    fn needs_command(&self) -> bool {
        self.setup.is_plain() && self.setup.command.is_none()
    }

    fn hint(&self) -> &'static str {
        match self.name {
            _ if self.needs_command() => COMMAND_HINT,
            None => NAME_HINT,
            Some(_) => NOTE_HINT,
        }
    }

    fn typed_name(written: &str, known: &[Profile]) -> Row {
        match clean_name(written) {
            _ if written.is_empty() => row(NEW, "프로필 이름을 적으세요", false),
            None => row(NEW, "쓸 수 없는 이름입니다", false),
            Some(name) if mask_text(name) != name => row(NEW, KEYLIKE, false),
            Some(name) if known.iter().any(|one| one.name == name) => {
                row(NEW, format!("이미 있는 ‘{}’ 바꾸기", shorten(name)), true)
            }
            Some(name) => row(NEW, format!("‘{}’ 이름으로 저장", shorten(name)), true),
        }
    }

    fn typed_note(written: &str) -> Row {
        match clean_note(written) {
            None => row(NEW, "메모가 너무 길거나 쓸 수 없는 글자가 있습니다", false),
            Some("") => row(NEW, "메모 없이 저장", true),
            Some(note) if mask_text(note) != note => row(NEW, KEYLIKE, false),
            Some(note) => row(NEW, format!("‘{}’ 메모로 저장", shorten(note)), true),
        }
    }
}

impl Shell {
    pub(super) const fn is_pressed(&self) -> bool {
        self.pressed
    }

    fn typed_command(&self, written: &str) -> Row {
        let setup = |command: &str| Setup {
            command: Some(command.to_owned()),
            ..Setup::usual(Provider::Plain)
        };
        let home = self.home.clone().unwrap_or_default();
        let refused = match clean_command(written) {
            _ if written.is_empty() => "실행할 명령을 적으세요",
            None => "너무 길거나 쓸 수 없는 글자가 있습니다",
            Some(command) if mask_command(command) != command => {
                "열쇠처럼 보이는 글은 저장하지 않습니다. 그 도구의 설정에 넣으세요"
            }
            Some(command) => match locate(&home, &setup(command)) {
                Ok(_) => {
                    return Row {
                        detail: UNASKED.to_owned(),
                        ..row(NEW, format!("‘{}’ 쓰기", shorten(command)), true)
                    };
                }
                Err(Refusal::Uninstalled) => "그 프로그램이 없습니다. 전체 경로로 적어 보세요",
                Err(_) => "셸 문법은 쓸 수 없습니다. 스크립트로 만들어 그 경로를 적으세요",
            },
        };
        row(NEW, refused, false)
    }

    pub(super) fn drafted(&self, draft: &Draft, written: &str) -> Row {
        match draft.name {
            _ if draft.needs_command() => self.typed_command(written),
            None => Draft::typed_name(written, self.projects.profiles()),
            Some(_) => Draft::typed_note(written),
        }
    }

    fn ask_draft(&mut self, draft: Draft, measure: &dyn Measure) -> Result<()> {
        let palette = Palette::new(Vec::new(), draft.hint())?;
        self.ask(Purpose::Draft(draft), palette, measure)
    }

    pub(super) fn ask_profile(&mut self, measure: &dyn Measure) -> Result<()> {
        match self.setup_here() {
            Some(setup) => self.ask_draft(Draft { setup, name: None }, measure),
            None => Ok(()),
        }
    }

    pub(super) fn ask_plain(&mut self, measure: &dyn Measure) -> Result<()> {
        let setup = Setup::usual(Provider::Plain);
        self.ask_draft(Draft { setup, name: None }, measure)
    }

    pub(super) fn go_on(
        &mut self,
        draft: Draft,
        written: &str,
        measure: &dyn Measure,
    ) -> Result<()> {
        if draft.needs_command() {
            let command = clean_command(written).map(str::to_owned);
            let setup = Setup {
                command,
                ..draft.setup
            };
            return self.ask_draft(Draft { setup, name: None }, measure);
        }
        let Draft { setup, name } = draft;
        let Some(name) = name else {
            let name = clean_name(written).map(str::to_owned);
            return self.ask_draft(Draft { setup, name }, measure);
        };
        if !self.is_pressed() {
            self.warn(UNSURE);
            return Ok(());
        }
        let note = clean_note(written).unwrap_or_default().to_owned();
        let profile = Profile { name, note, setup };
        self.projects.ask(Call::Keep { profile });
        Ok(())
    }

    pub(super) fn ask_forget(&mut self, measure: &dyn Measure) -> Result<()> {
        let profiles = self.projects.profiles();
        let names: Vec<_> = profiles.iter().map(|one| one.name.clone()).collect();
        let rows = profiles.iter().zip(FIRST..).map(|(profile, id)| Row {
            detail: shorten(&profile.note),
            ..row(Id(id), shorten(&profile.name), true)
        });
        let palette = Palette::new(rows.collect(), FORGET_HINT)?;
        self.ask(Purpose::Forget(names), palette, measure)
    }

    pub(super) fn forget(&mut self, name: String) {
        if self.is_pressed() {
            self.projects.ask(Call::Forget { name });
        } else {
            self.warn(UNSURE);
        }
    }

    pub(super) fn profile_answered(
        &mut self,
        call: &Call,
        result: std::result::Result<(), Refusal>,
    ) {
        let told = match (call, result) {
            (Call::Keep { profile }, Ok(())) => {
                let name = shorten(&profile.name);
                format!("프로필을 저장했습니다: {name} (도구 단추에서 고릅니다)")
            }
            (Call::Forget { name }, Ok(())) => {
                format!("프로필을 지웠습니다: {}", shorten(name))
            }
            (_, Err(refusal)) => {
                return self.warn(match refusal {
                    Refusal::Full => "프로필이 너무 많습니다. 쓰지 않는 것을 지우세요",
                    Refusal::Missing => "이미 지운 프로필입니다",
                    Refusal::Unsaved => {
                        "프로필을 저장하지 못했습니다. ~/.kestrel/config.json을 확인하세요"
                    }
                    other => crate::reason::reason(other),
                });
            }
            _ => return,
        };
        self.notice = Some((Role::Focus, told));
    }
}
