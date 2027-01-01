use super::asks::UNSURE;
use super::crew::named;
use super::places::{FIRST, NEW, Purpose, row};
use super::terminals::day;
use super::{Palette, Shell};
use crate::reason::reason;
use kestrel_agent::reopening;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Refusal, Session};
use kestrel_ui::{Id, Measure, Result, Role, Row};

const RULES: &str = "Ghostty에서는 앱의 허용 요청, 읽기만, 토큰 상한이 적용되지 않습니다";
const APART: &str = "끝낼 때까지 여기서는 지시할 수 없습니다";
const OPENING: &str = "Ghostty에서 여는 중…";
const PAST: &str = "이 폴더에서 claude CLI로 나눈 세션";
const FINDING: &str = "찾는 중…";
const NONE: &str = "가져올 세션이 없습니다";

impl Shell {
    pub(super) fn can_reopen(&self) -> bool {
        let agent = self.chosen_agent().filter(|_| self.projects.is_linked());
        agent.is_some_and(|one| {
            let rests = !one.condition.is_busy() && one.asks.is_empty();
            let can = reopening(one.setup.provider).is_some() && one.setup.organizing.is_none();
            can && (rests || one.away)
        })
    }

    pub(super) fn ask_reopen(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some(agent) = self.chosen_agent() else {
            return Ok(());
        };
        let (id, title) = (agent.id, named(agent));
        if agent.away {
            if let Some(id) = self.projects.away(id) {
                self.projects.ask(Call::Show { id });
            }
            return Ok(());
        }
        let rows = vec![
            row(Id(FIRST), "그대로 두기", true),
            Row {
                detail: APART.to_owned(),
                ..row(NEW, format!("‘{title}’ Ghostty에서 이어 열기"), true)
            },
        ];
        let palette = Palette::new(rows, RULES)?;
        self.ask(Purpose::Reopen(id), palette, measure)
    }

    pub(super) fn reopen(&mut self, id: Key) {
        if self.is_pressed() {
            self.projects.ask(Call::Reopen { id });
            self.notice = Some((Role::Focus, OPENING.to_owned()));
        } else {
            self.warn(UNSURE);
        }
    }

    pub(super) fn ask_sessions(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some(space) = self.here().map(|space| space.id) else {
            return Ok(());
        };
        self.projects.ask(Call::Sessions { space });
        let palette = Palette::new(vec![row(NEW, FINDING, false)], PAST)?;
        self.ask(Purpose::Adopt(space, Vec::new()), palette, measure)
    }

    pub(super) fn hear_sessions(
        &mut self,
        space: Key,
        result: std::result::Result<Vec<Session>, Refusal>,
    ) -> Result<()> {
        let waits = |one: &&mut Palette| matches!(&one.purpose, Purpose::Adopt(id, known) if *id == space && known.is_empty());
        let Some(palette) = self.palette.as_mut().filter(waits) else {
            return Ok(());
        };
        let (sessions, refused) = match result {
            Ok(sessions) => (sessions, None),
            Err(refusal) => (Vec::new(), Some(refusal)),
        };
        let rows = sessions.iter().zip(FIRST..).map(|(one, id)| Row {
            detail: day(one.changed),
            ..row(Id(id), one.title.clone(), true)
        });
        palette.all = rows.collect();
        if sessions.is_empty() {
            palette.all.push(row(NEW, NONE, false));
        }
        palette.purpose = Purpose::Adopt(space, sessions);
        if let Some(refusal) = refused {
            self.warn(reason(refusal));
        }
        self.search_palette()
    }

    pub(super) fn adopted(&mut self, key: Key) -> Result<()> {
        self.list()?;
        if let Some(id) = self.projects.id(key) {
            self.pick(id)?;
            let _ = self.tree.show(id);
        }
        let told = "가져왔습니다. 지시를 보내면 원래 세션의 사본으로 이어 갑니다";
        self.notice = Some((Role::Focus, told.to_owned()));
        Ok(())
    }
}
