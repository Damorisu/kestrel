use super::asks::UNSURE;
use super::places::{FIRST, NEW, Purpose, row};
use super::regions::Area;
use super::{Palette, Shell};
use crate::note::shorten;
use kestrel_base::id::Id as Key;
use kestrel_guard::mask_text;
use kestrel_proto::{Agent, Call, join_title, split_title};
use kestrel_ui::{Edit, EditState, Field, Id, Measure, Result, Row};

const NAME_HINT: &str = "새 이름 #라벨";
const LABELS: &str = "뒤에 #라벨을 붙일 수 있습니다";
const DOOMED: &str = "지울 에이전트";
const RECORDS: &str = "대화와 명령 기록을 지웁니다";
pub(super) const KEYLIKE: &str = "열쇠처럼 보이는 글은 적을 수 없습니다";

pub(super) fn named(agent: &Agent) -> String {
    shorten(&join_title(&agent.title, &agent.labels))
}

impl Shell {
    pub(super) fn agent_to_name(&self) -> Option<&Agent> {
        match self.tree.selected().filter(|_| self.focus == Area::Tree) {
            Some(row) => self.projects.agent(row),
            None => self.agent_in_view(),
        }
    }

    pub(super) fn ask_title(&mut self, id: Key, measure: &dyn Measure) -> Result<()> {
        let written = self.projects.agent_by(id);
        let written = written.map(|agent| join_title(&agent.title, &agent.labels));
        let mut state = EditState::new(&written.unwrap_or_default()).unwrap_or_default();
        state.apply(Edit::SelectAll)?;
        let mut palette = Palette::new(Vec::new(), "")?;
        palette.field = Field::new(Area::Field.id(), state).with_hint(NAME_HINT)?;
        self.ask(Purpose::Title(id), palette, measure)
    }

    pub(super) fn describing(&self, id: Key, written: &str) -> Row {
        let is_same = |title: &str, labels: &[String]| {
            let agent = self.projects.agent_by(id);
            agent.is_some_and(|agent| agent.title == title && agent.labels == labels)
        };
        let refused = match split_title(written) {
            _ if written.trim().is_empty() => "새 이름을 적으세요",
            None => "너무 길거나 쓸 수 없는 글자가 있습니다. 라벨은 20자까지 다섯 개입니다",
            Some(_) if mask_text(written) != written => KEYLIKE,
            Some((title, labels)) if is_same(&title, &labels) => "지금 이름과 같습니다",
            Some((title, labels)) => {
                let detail = match labels.is_empty() {
                    true => LABELS.to_owned(),
                    false => format!("라벨 {}", labels.join(" · ")),
                };
                return Row {
                    detail,
                    ..row(NEW, format!("‘{}’ 이름으로 바꾸기", shorten(&title)), true)
                };
            }
        };
        Row {
            detail: LABELS.to_owned(),
            ..row(NEW, refused, false)
        }
    }

    pub(super) fn describe(&mut self, id: Key, written: &str) {
        if let Some((title, labels)) = split_title(written) {
            self.projects.ask(Call::Describe { id, title, labels });
        }
    }

    pub(super) fn ask_doomed(&mut self, measure: &dyn Measure) -> Result<()> {
        let palette = Palette::new(self.projects.shelved(), DOOMED)?;
        self.ask(Purpose::Doomed, palette, measure)
    }

    pub(super) fn ask_sure(&mut self, id: Id, measure: &dyn Measure) -> Result<()> {
        let Some(agent) = self.projects.agent(id) else {
            return Ok(());
        };
        let (key, title) = (agent.id, named(agent));
        let rows = vec![
            row(Id(FIRST), "그대로 두기", true),
            Row {
                detail: "되돌릴 수 없습니다".to_owned(),
                ..row(NEW, format!("‘{title}’ 지우기"), true)
            },
        ];
        let palette = Palette::new(rows, RECORDS)?;
        self.ask(Purpose::Erase(key), palette, measure)
    }

    pub(super) fn erase(&mut self, id: Key) {
        if self.is_pressed() {
            self.projects.ask(Call::Erase { id });
        } else {
            self.warn(UNSURE);
        }
    }
}
