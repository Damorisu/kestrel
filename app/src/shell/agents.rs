use super::asks::UNSURE;
use super::choice::{manner_name, rules};
use super::commands::{SHOW_ASK, hint};
use super::crew::named;
use super::flow::{Kind, Part, Record, Summary};
use super::helpers::bond_name;
use super::paint::{Painter, line};
use super::places::Purpose;
use super::profiles::UNASKED;
use super::regions::{Area, GAP, Regions};
use super::{AGENT_TAB, FlowView, Palette, START_TAB, Shell, terminals};
use crate::note::shorten;
use crate::reason::reason;
use crate::talk::{self, Talk, counted, ended, judged, length, state};
use crate::turn::Turn;
use kestrel_base::id::Id as Key;
use kestrel_proto::{
    Act, Agent, Call, Condition, End, MAX_INSTRUCTION, Manner, Moment, Refusal, Reply, Setup,
    Timeline, clean_instruction,
};
use kestrel_ui::{Face, Font, Id, Measure, Rect, Result, Role, Row, Tabs};

const FONT_PT: f64 = 13.0;
const LINE: f64 = 24.0;
const NEW: &str = "새 에이전트";
pub(super) const HINT: &str = "시킬 일을 적으세요";
const SHELVED: &str = "되살릴 에이전트";
const QUEUED: &str = "다른 에이전트가 끝나거나 메모리가 나면 시작합니다";
const IN_LINE: &str = "차례를 기다립니다";
const AWAY: &str = "Ghostty에서 이어 열려 있습니다. 그 탭에서 끝내면 여기서 이어 갑니다";
const ANSWER: &str = "오른쪽에서 답하기 ⌘4";
const SHELL: u64 = 1 << 40;
const RESULTS: u32 = 41;

const ASKING: (&str, Role) = ("허용 대기", Role::Warning);

fn told(agent: &Agent) -> (&'static str, Role) {
    match () {
        () if !agent.asks.is_empty() => ASKING,
        () if agent.away => ("Ghostty에 열림", Role::Focus),
        () if agent.is_spent() && !agent.condition.is_busy() => ("상한에 닿음", Role::Warning),
        () => state(agent.condition),
    }
}

pub(super) fn row(agent: &Agent, id: Id, depth: usize) -> Row {
    Row {
        id,
        depth,
        title: named(agent),
        detail: match agent.kin {
            Some(kin) => format!("{} · {}", bond_name(kin.bond), told(agent).0),
            None => told(agent).0.to_owned(),
        },
        enabled: true,
    }
}

fn kind(agent: &Agent) -> String {
    let name = agent.setup.provider.name();
    match agent.setup.manner {
        _ if agent.setup.is_plain() => UNASKED.to_owned(),
        Manner::Asks => name.to_owned(),
        Manner::Reads => format!("{name} · {}", manner_name(Manner::Reads)),
    }
}

pub(super) fn part(agent: &Agent, id: Id, under: bool) -> Part {
    let (state, tone) = told(agent);
    Part {
        id: id.0,
        column: if under { 2 } else { 1 },
        title: shorten(&agent.title),
        kind: match agent.kin {
            Some(kin) => format!("{} · {}", bond_name(kin.bond), kind(agent)),
            None => kind(agent),
        },
        state: state.to_owned(),
        tone,
    }
}

pub(super) const fn owner(id: Id) -> Id {
    Id(id.0 & (SHELL - 1))
}

pub(super) const fn shared(id: Id, at: usize) -> Id {
    Id(id.0 | (at as u64 + 1) << RESULTS)
}

fn waits(agent: &Agent, ask: u64) -> bool {
    agent.asks.iter().any(|one| one.id == ask)
}

fn running(agent: &Agent, at: usize) -> Option<(&'static str, Role)> {
    let mut rest = agent.trail.iter().skip(at).map(|moment| &moment.act);
    let Some(Act::Called { call, what, .. }) = rest.next() else {
        return None;
    };
    let over = |act: &Act| matches!(act, Act::Returned { call: id, .. } if id == call);
    if !agent.condition.is_busy() || rest.clone().any(over) {
        return None;
    }
    let held =
        |act: &Act| matches!(act, Act::Asked(ask) if ask.what == *what && waits(agent, ask.id));
    Some(if rest.any(held) {
        ASKING
    } else {
        ("실행 중", Role::Focus)
    })
}

pub(super) fn shell(agent: &Agent, id: Id, column: usize) -> Option<Part> {
    let commands = agent.trail.iter().map(|moment| &moment.act);
    let last = commands.rev().find(|act| act.is_command());
    if last.is_none() && agent.past.called.max(agent.past.returned) == 0 {
        return None;
    }
    let open = (0..agent.trail.len()).filter_map(|at| running(agent, at));
    let open = open.max_by_key(|state| *state == ASKING);
    let (state, tone) = open.unwrap_or(match last {
        Some(Act::Returned { failed: true, .. }) => ("실패", Role::Danger),
        Some(Act::Returned { .. }) => ("성공", Role::Muted),
        _ => ("끝남", Role::Muted),
    });
    Some(Part {
        id: id.0 | SHELL,
        column,
        title: String::new(),
        kind: shorten(&agent.title),
        state: state.to_owned(),
        tone,
    })
}

fn asked(before: &[Moment], ask: u64) -> &str {
    let mut before = before.iter().rev();
    let what = before.find_map(|moment| match &moment.act {
        Act::Asked(asked) if asked.id == ask => Some(asked.what.as_str()),
        _ => None,
    });
    what.unwrap_or_default()
}

pub(super) fn records(
    agent: &Agent,
    (space, id): (Id, Id),
    parent: Option<Id>,
) -> Vec<(u64, Record)> {
    let shell = Id(id.0 | SHELL);
    let (down, up) = ((space, id), (id, space));
    let giver = parent.unwrap_or(space);
    let (ordered, answered) = ((giver, id), (id, giver));
    let done = if parent.is_some() {
        Kind::Reply
    } else {
        Kind::Outcome
    };
    let record = |(from, to): (Id, Id), kind, text: &str, tone| Record {
        at: String::new(),
        from: from.0,
        to: to.0,
        kind,
        text: shorten(text),
        tone,
        count: 1,
    };
    let past = agent.past;
    let past = [
        (past.told, ordered, Kind::Order),
        (past.turned, answered, done),
        (past.asked, up, Kind::Permission),
        (past.settled, down, Kind::Reply),
        (past.called, (id, shell), Kind::Run),
        (past.returned, (shell, id), Kind::Output),
    ];
    let past = past.into_iter().filter(|(count, ..)| *count > 0);
    let past = past.map(|(count, ends, kind)| {
        let text = format!("{}건", counted(count));
        let old = Record {
            at: "이전".to_owned(),
            count: u32::try_from(count).unwrap_or(u32::MAX),
            ..record(ends, kind, &text, Role::Muted)
        };
        (0, old)
    });
    let trail = agent.trail.iter().enumerate();
    let trail = trail.filter_map(|(at, moment)| {
        let made = match &moment.act {
            Act::Told(text) => record(ordered, Kind::Order, text, Role::Muted),
            Act::Turned { end, took, .. } => {
                let took = (*took >= 1_000).then(|| format!(" · {}", length(*took)));
                let text = format!("{}{}", ended(*end), took.unwrap_or_default());
                let tone = match end {
                    End::Failed => Role::Danger,
                    End::Done | End::Stopped => Role::Muted,
                };
                record(answered, done, &text, tone)
            }
            Act::Asked(ask) => {
                let tone = if waits(agent, ask.id) {
                    Role::Warning
                } else {
                    Role::Muted
                };
                record(up, Kind::Permission, &ask.what, tone)
            }
            Act::Settled {
                ask,
                allowed,
                judge,
            } => {
                let what = asked(agent.trail.get(..at).unwrap_or_default(), *ask);
                let judged = judged(*allowed, *judge);
                let text = match what {
                    "" => judged.to_owned(),
                    _ => format!("{judged}: {what}"),
                };
                record(down, Kind::Reply, &text, Role::Muted)
            }
            Act::Called { what, .. } => {
                let tone = running(agent, at).map_or(Role::Muted, |(_, tone)| tone);
                record((id, shell), Kind::Run, what, tone)
            }
            Act::Returned { text, failed, .. } => {
                let (none, tone) = match failed {
                    true => ("중단됨", Role::Danger),
                    false => ("출력 없음", Role::Muted),
                };
                let text = if text.is_empty() { none } else { text };
                record((shell, id), Kind::Output, text, tone)
            }
            _ => return None,
        };
        let at = terminals::clock(moment.at);
        Some((moment.at, Record { at, ..made }))
    });
    past.chain(trail).collect()
}

fn news(before: &Agent, agent: &Agent, shown: bool) -> Option<(Role, String)> {
    let turn = Turn::of(before, agent)?;
    let tone = match turn {
        Turn::Asks | Turn::Spent => Role::Warning,
        Turn::Failed => Role::Danger,
        Turn::Done if shown => return None,
        Turn::Done => Role::Focus,
    };
    let key = hint(SHOW_ASK).filter(|_| turn == Turn::Asks);
    let key = key.map_or_else(String::new, |(key, _)| format!("({key})"));
    let title = shorten(&agent.title);
    Some((tone, format!("{}{key}: {title}", turn.told())))
}

impl Shell {
    fn tab(&self, talk: &Talk) -> Option<Id> {
        match talk.agent {
            Some(agent) => self.projects.id(agent),
            None => Some(AGENT_TAB),
        }
    }

    pub(super) fn talk(&self) -> Option<&Talk> {
        let tab = self.tabs.selected()?;
        self.talks.iter().find(|talk| self.tab(talk) == Some(tab))
    }

    pub(super) fn talk_mut(&mut self) -> Option<&mut Talk> {
        let tab = self.tabs.selected()?;
        let at = self.talks.iter();
        let at = at
            .map(|talk| self.tab(talk))
            .position(|id| id == Some(tab))?;
        self.talks.get_mut(at)
    }

    pub(super) fn talk_of(&mut self, agent: Key) -> Option<&mut Talk> {
        let mut talks = self.talks.iter_mut();
        talks.find(|talk| talk.agent == Some(agent))
    }

    pub(super) fn composing(&self) -> Option<&Talk> {
        let shown = self.focus == Area::Composer && self.palette.is_none() && !self.is_moving();
        self.talk().filter(|_| shown)
    }

    pub(super) fn talking_to(&self) -> Option<&Agent> {
        self.projects.agent_by(self.talk()?.agent?)
    }

    pub(super) fn agent_in_view(&self) -> Option<&Agent> {
        let card = self.open_flow().and_then(FlowView::node);
        let card = card.and_then(|id| self.projects.agent(id));
        card.or_else(|| self.talking_to())
    }

    pub(super) fn chosen_agent(&self) -> Option<&Agent> {
        let row = self.tree.selected().filter(|_| self.focus == Area::Tree);
        let row = row.and_then(|id| self.projects.agent(id));
        row.or_else(|| self.agent_in_view())
    }

    pub(super) fn setup_here(&self) -> Option<Setup> {
        let agent = self.chosen_agent().map(|agent| agent.setup.clone());
        agent.or_else(|| self.is_fresh().then(|| self.projects.choice()))
    }

    pub(super) fn has_agent(&self) -> (bool, bool) {
        let agent = self.chosen_agent();
        (
            agent.is_some(),
            agent.is_some_and(|agent| agent.condition.is_busy()),
        )
    }

    fn show_tab(&mut self, id: Id, title: &str, measure: &dyn Measure) -> Result<()> {
        self.signal(false, measure)?;
        self.tabs.put(id, title)?;
        if std::mem::take(&mut self.start) {
            self.tabs.close(START_TAB)?;
        }
        self.tabs.select(id)?;
        self.focus = Area::Composer;
        self.signal(self.active, measure)
    }

    pub(super) fn new_agent(&mut self, measure: &dyn Measure) -> Result<()> {
        let Some((space, folder)) = self.here().map(|one| (one.id, one.path.clone())) else {
            return Ok(());
        };
        match self.talks.iter_mut().find(|talk| talk.agent.is_none()) {
            Some(talk) if talk.space == space || talk.sending.is_some() => {}
            Some(talk) => {
                let text = talk.composer.text().to_owned();
                *talk = Talk::new(None, space, &folder, Area::Composer.id())?;
                talk.composer.reload(&text)?;
            }
            None => {
                let talk = Talk::new(None, space, &folder, Area::Composer.id())?;
                self.talks.push(talk);
            }
        }
        self.projects.ask(Call::Check);
        self.show_tab(AGENT_TAB, NEW, measure)
    }

    pub(super) fn present_agent(&mut self, measure: &dyn Measure) -> Result<()> {
        let made = talk::demo().map_err(|_| kestrel_ui::Error::Invalid("demo agent"))?;
        let (overview, timeline) = made;
        self.projects.put(overview);
        let agent = self.projects.agents().first().map(|agent| agent.id);
        if let Some((key, id)) = agent.and_then(|key| Some((key, self.projects.id(key)?))) {
            self.open_agent(id, measure)?;
            self.heard(key, timeline);
        }
        self.show_ask()
    }

    pub(super) fn open_agent(&mut self, id: Id, measure: &dyn Measure) -> Result<bool> {
        let Some(agent) = self.projects.agent(id) else {
            return Ok(false);
        };
        let (key, space, title) = (agent.id, agent.space, shorten(&agent.title));
        let raw = agent.setup.is_plain();
        if self.talk_of(key).is_none() {
            let folder = self.projects.space_by(space);
            let folder = folder.map_or("", |space| space.path.as_str());
            let mut talk = Talk::new(Some(key), space, folder, Area::Composer.id())?;
            talk.feed.get_mut().raw = raw;
            self.talks.push(talk);
            self.projects.ask(Call::Follow { id: key });
        }
        self.projects.choose(id);
        self.show_project()?;
        self.show_tab(id, &title, measure)?;
        let _ = self.tree.show(id);
        Ok(true)
    }

    pub(super) fn leave_talk(&mut self) -> Option<Id> {
        let (tab, talk) = (self.tabs.selected()?, self.talk()?);
        if talk.is_blank() {
            let agent = talk.agent;
            self.talks.retain(|talk| talk.agent != agent);
        }
        Some(tab)
    }

    pub(super) fn keep_talks(&mut self, old: &Tabs) -> Result<()> {
        for talk in &self.talks {
            let agent = talk.agent.and_then(|id| self.projects.agent_by(id));
            let title = agent.map_or_else(|| NEW.to_owned(), |agent| shorten(&agent.title));
            if let Some(tab) = self.tab(talk).filter(|tab| old.has(*tab)) {
                self.tabs.put(tab, &title)?;
            }
        }
        Ok(())
    }

    pub(super) fn send(&mut self) -> Result<()> {
        let agent = self.talking_to().map(|agent| agent.setup.clone());
        let setup = agent.unwrap_or_else(|| self.projects.choice());
        let sure = !setup.is_plain() && setup.grant().is_empty() || self.is_pressed();
        let signed_out = self.projects.is_signed_out(setup.provider);
        if self.talking_to().is_some_and(|agent| agent.away) {
            self.warn(reason(Refusal::Away));
            return Ok(());
        }
        let Some(talk) = self.talk_mut().filter(|talk| talk.sending.is_none()) else {
            return Ok(());
        };
        let written = talk.composer.text();
        let Some(text) = clean_instruction(written).map(str::to_owned) else {
            let empty = written.trim().is_empty();
            let long = written.len() > MAX_INSTRUCTION;
            self.warn(match (empty, long) {
                (true, _) => "보낼 지시를 적으세요",
                (_, true) => "지시가 너무 깁니다. 파일에 적고 그 파일을 읽으라고 하세요",
                _ => "보낼 수 없는 글자가 있습니다",
            });
            return Ok(());
        };
        if !sure {
            self.warn(UNSURE);
            return Ok(());
        }
        if signed_out {
            let name = setup.provider.name();
            self.warn(format!(
                "{name}에 로그인한 뒤에 보낼 수 있습니다. 새 에이전트에서 {name}를 고르면 브라우저가 열립니다"
            ));
            return Ok(());
        }
        let (agent, space) = (talk.agent, talk.space);
        let Some(attached) = self.attached() else {
            return Ok(());
        };
        if let Some(talk) = self.talk_mut() {
            talk.hand_over()?;
        }
        self.projects.ask(match agent {
            Some(id) => Call::Say { id, text, attached },
            None => Call::Run {
                space,
                setup,
                text,
                attached,
            },
        });
        Ok(())
    }

    pub(super) fn take_back(&mut self, call: &Call) -> Result<()> {
        let mut talks = self.talks.iter_mut();
        let waiting = match call {
            Call::Run { .. } => talks.find(|talk| talk.agent.is_none()),
            Call::Say { id, .. } => talks.find(|talk| talk.agent == Some(*id)),
            _ => None,
        };
        waiting.map_or(Ok(()), Talk::take_back)
    }

    pub(super) fn halt(&mut self) {
        if let Some(id) = self.chosen_agent().map(|agent| agent.id) {
            self.projects.ask(Call::Halt { id });
        }
    }

    pub(super) fn shelve(&mut self, archived: bool, id: Option<Id>) {
        let picked = id.and_then(|id| self.projects.agent(id));
        let agent = picked.or_else(|| self.chosen_agent().filter(|_| id.is_none()));
        if let Some(id) = agent.map(|agent| agent.id) {
            self.projects.ask(Call::Shelve { id, archived });
        }
    }

    pub(super) fn ask_shelved(&mut self, measure: &dyn Measure) -> Result<()> {
        let palette = Palette::new(self.projects.shelved(), SHELVED)?;
        self.ask(Purpose::Shelved, palette, measure)
    }

    pub(super) fn heard(&mut self, agent: Key, timeline: Timeline) {
        let taken = self
            .talk_of(agent)
            .is_none_or(|talk| talk.feed.get_mut().take(timeline));
        if !taken {
            self.projects.ask(Call::Follow { id: agent });
        }
    }

    pub(super) fn follow_again(&self) {
        for id in self.talks.iter().filter_map(|talk| talk.agent) {
            self.projects.ask(Call::Follow { id });
        }
    }

    pub(super) fn review_crew(&mut self, old: &[Agent]) -> Result<()> {
        let (projects, mut closed) = (&self.projects, Vec::new());
        self.talks.retain(|talk| {
            let Some(id) = talk.agent else {
                return true;
            };
            let agent = projects.agent_by(id);
            if agent.is_some_and(|agent| !agent.archived) {
                return true;
            }
            closed.extend(projects.id(id));
            agent.is_some() && !talk.is_blank()
        });
        for tab in closed {
            self.drop_tab(tab)?;
        }
        for agent in self.projects.agents() {
            let mut before = old.iter().filter(|before| before.id == agent.id);
            let renamed = before.any(|before| before.title != agent.title);
            if let Some(tab) = self.projects.id(agent.id).filter(|_| renamed) {
                self.tabs.retitle(tab, &shorten(&agent.title))?;
            }
        }
        let shown = self.talking_to().map(|agent| agent.id);
        if !self.active {
            let ended = self.projects.agents().iter().filter(|agent| {
                let before = old.iter().find(|one| one.id == agent.id);
                let turn = before.and_then(|before| Turn::of(before, agent));
                turn.is_some_and(|turn| turn != Turn::Asks)
            });
            self.unseen.extend(ended.map(|agent| agent.id));
        }
        let agents = self.projects.agents().iter();
        let mut news = agents.filter_map(|agent| {
            let before = old.iter().find(|one| one.id == agent.id)?;
            news(before, agent, Some(agent.id) == shown)
        });
        self.notice = news.next_back().or_else(|| self.notice.take());
        self.show_ask()
    }

    pub(super) fn agent_answered(
        &mut self,
        call: &Call,
        result: std::result::Result<Reply, Refusal>,
    ) -> Result<()> {
        let refused = match (call, result) {
            (Call::Run { .. }, Ok(Reply::Added(key))) => return self.started(key),
            (Call::Follow { id }, Ok(Reply::Timeline(timeline))) => {
                if let Some(talk) = self.talk_of(*id) {
                    talk.feed.get_mut().restart(timeline);
                }
                return Ok(());
            }
            (Call::Say { id, .. }, Ok(_)) => {
                if let Some(talk) = self.talk_of(*id) {
                    talk.sending = None;
                }
                return Ok(());
            }
            (Call::Shelve { id, archived }, Ok(_)) => return self.shelved(*id, *archived),
            (Call::Erase { .. }, Ok(_)) => {
                self.notice = Some((Role::Focus, "에이전트와 그 기록을 지웠습니다".to_owned()));
                return Ok(());
            }
            (Call::Manner { manner, .. }, Ok(_)) => {
                let told = format!("다음 지시부터 바뀝니다: {}", manner_name(*manner));
                self.notice = Some((Role::Focus, told));
                return Ok(());
            }
            (Call::Helpers { allowed, .. }, Ok(_)) => {
                let told = match allowed {
                    true => "다음 지시부터 하위 에이전트를 만들 수 있습니다",
                    false => "이제 하위 에이전트를 만들 수 없습니다. 이미 만든 것은 그대로입니다",
                };
                self.notice = Some((Role::Focus, told.to_owned()));
                return Ok(());
            }
            (_, Ok(_)) => return Ok(()),
            (_, Err(refusal)) => refusal,
        };
        self.take_back(call)?;
        self.warn(match (call, refused) {
            (Call::Settle { .. }, Refusal::Missing) => "이미 끝난 요청입니다",
            (_, Refusal::Missing) => "에이전트를 찾을 수 없습니다",
            (
                Call::Settle { .. } | Call::Cap { .. } | Call::Manner { .. } | Call::Notes { .. },
                Refusal::Unsaved,
            ) => "감사 기록을 남기지 못해 받아들이지 않았습니다",
            (Call::Erase { .. }, Refusal::Working) => {
                "보관하고 일이 끝난 에이전트만 지울 수 있습니다"
            }
            (Call::Erase { .. }, Refusal::Unsaved) => {
                "감사 기록을 남기지 못했거나 파일을 지우지 못했습니다"
            }
            (Call::Run { .. } | Call::Say { .. }, Refusal::Unsaved) => {
                "기록을 남기지 못해 시작하지 않았습니다"
            }
            (_, Refusal::Full) => "에이전트나 기다리는 지시가 너무 많습니다",
            (_, Refusal::Unusable) => "작업 공간의 폴더를 열 수 없습니다",
            (_, refused) => reason(refused),
        });
        Ok(())
    }

    fn shelved(&mut self, key: Key, archived: bool) -> Result<()> {
        let agent = self.projects.agent_by(key);
        let title = agent.map_or_else(String::new, |agent| shorten(&agent.title));
        let told = if archived {
            "에이전트를 보관했습니다"
        } else {
            "에이전트를 되살렸습니다"
        };
        self.notice = Some((Role::Focus, format!("{told}: {title}")));
        self.list()?;
        if let Some(row) = self.projects.id(key).filter(|_| !archived) {
            self.tree.show(row)?;
        }
        Ok(())
    }

    fn started(&mut self, key: Key) -> Result<()> {
        let selected = self.tabs.selected() == Some(AGENT_TAB);
        let agent = self.projects.agent_by(key);
        let raw = agent.is_some_and(|agent| agent.setup.is_plain());
        let title = agent.map(|agent| shorten(&agent.title));
        let tab = self.projects.id(key);
        let Some(talk) = self.talks.iter_mut().find(|talk| talk.agent.is_none()) else {
            return Ok(());
        };
        talk.sending = None;
        let (Some(title), Some(tab)) = (title, tab) else {
            return Ok(());
        };
        talk.agent = Some(key);
        talk.feed.get_mut().raw = raw;
        self.projects.picked.take_if(|picked| picked.is_plain());
        if self.tabs.has(AGENT_TAB) {
            self.tabs.put(tab, &title)?;
        }
        if selected {
            self.tabs.select(tab)?;
            self.list()?;
            let _ = self.tree.show(tab);
        }
        self.drop_tab(AGENT_TAB)?;
        self.projects.ask(Call::Follow { id: key });
        Ok(())
    }

    pub(super) fn about_agent(&self, talk: &Talk) -> Summary {
        let place = self.projects.place(talk.space);
        let Some(agent) = talk.agent.and_then(|id| self.projects.agent_by(id)) else {
            let choice = self.projects.choice();
            return Summary {
                title: NEW.to_owned(),
                note: place,
                relations: self.projects.facts(&choice),
                list: String::new(),
            };
        };
        let setup = &agent.setup;
        let state = format!("상태: {}", told(agent).0);
        let mut relations = match &setup.command {
            Some(command) => vec![shorten(command), UNASKED.to_owned(), state],
            None => {
                let model = agent.model.iter().map(|model| format!(" · {model}"));
                let cap = setup.cap.map(|cap| format!(" / {}", counted(cap)));
                vec![
                    format!("{}{}", setup.provider.name(), model.collect::<String>()),
                    format!("방식: {}", manner_name(setup.manner)),
                    state,
                    format!("토큰: {}{}", counted(agent.tokens), cap.unwrap_or_default()),
                ]
            }
        };
        for s in &self.projects.schedules {
            match s.target {
                kestrel_proto::Target::Agent { agent: id } if id == agent.id => {
                    relations.push(format!(
                        "하트비트: {} · {}",
                        s.cadence.label(),
                        super::schedules::detail(s)
                    ))
                }
                kestrel_proto::Target::Space { .. } if s.last_agent == Some(agent.id) => {
                    relations.push(format!("일정: {}", s.name))
                }
                _ => {}
            }
        }
        match &setup.organizing {
            Some(_) => relations.push("정리 에이전트: 초안을 저장하는 것만 합니다".to_owned()),
            None => relations.extend(setup.notes.as_ref().map(super::choice::scope_name)),
        }
        let note = agent.note.as_ref().map(|note| shorten(&note.path));
        relations.extend(note.map(|note| format!("세션 노트: {note}")));
        relations.extend(self.projects.kinship(agent));
        if !agent.labels.is_empty() {
            relations.insert(0, format!("라벨: {}", agent.labels.join(" · ")));
        }
        Summary {
            title: shorten(&agent.title),
            note: place,
            relations,
            list: String::new(),
        }
    }

    pub(super) fn talk_foot(
        &self,
        talk: &Talk,
        foot: Rect,
        measure: &dyn Measure,
    ) -> Result<(String, Role)> {
        let font = Font::new(Face::System, FONT_PT)?;
        let agent = talk.agent.and_then(|id| self.projects.agent_by(id));
        if talk.sending.is_some() {
            return Ok(("보내는 중".to_owned(), Role::Muted));
        }
        let Some(agent) = agent else {
            return Ok((String::new(), Role::Muted));
        };
        let fits = |text| Ok(measure.metrics(font, text)?.width.ceil() <= foot.w());
        if agent.condition == Condition::Waiting {
            let text = if fits(QUEUED)? { QUEUED } else { IN_LINE };
            return Ok((text.to_owned(), Role::Muted));
        }
        if agent.away && fits(AWAY)? {
            return Ok((AWAY.to_owned(), Role::Focus));
        }
        if !agent.asks.is_empty() {
            return Ok((ANSWER.to_owned(), Role::Warning));
        }
        if agent.setup.is_plain() {
            return Ok((format!("{UNASKED} · {}", told(agent).0), Role::Warning));
        }
        let (text, role) = told(agent);
        Ok((text.to_owned(), role))
    }

    pub(super) fn paint_talk(
        &self,
        p: &mut Painter<'_>,
        talk: &Talk,
        regions: &Regions,
    ) -> Result<()> {
        let feed = regions.get(Area::Feed);
        let font = Font::new(Face::System, FONT_PT)?;
        talk.feed.borrow_mut().lay(feed, p.measure)?;
        talk.feed
            .borrow()
            .paint(feed, &p.theme, p.measure, &mut p.out)?;
        if talk.agent.is_none() {
            let middle = (feed.y() + feed.h() / 2.0).floor();
            let title = Font::new(Face::System, FONT_PT + 2.0)?;
            let choice = self.projects.choice();
            let told = match &choice.command {
                Some(command) => format!("‘{}’ 명령을 실행합니다", shorten(command)),
                None => format!("{}에게 일을 시킵니다", choice.provider.name()),
            };
            let place = line(feed, middle - LINE, LINE)?;
            p.text(place, &told, title, Role::Text, true)?;
            let [changes, rest] = rules(&choice);
            let place = line(feed, middle + GAP, LINE)?;
            if choice.is_plain() {
                p.marked(
                    p.centered(place, changes, font)?,
                    changes,
                    font,
                    Role::Warning,
                )?;
            } else {
                p.text(place, changes, font, Role::Muted, true)?;
            }
            let place = line(feed, middle + GAP + LINE, LINE)?;
            p.text(place, rest, font, Role::Muted, true)?;
            let (told, tone) = self.projects.diagnosis(choice.provider);
            let place = line(feed, middle + GAP + LINE * 2.0, LINE)?;
            match tone {
                Role::Danger => p.text(place, &told, font, tone, true)?,
                Role::Warning => p.marked(p.centered(place, &told, font)?, &told, font, tone)?,
                _ => {}
            }
            p.widget(&self.choice_button, regions.get(Area::Choice))?;
            if regions.shows(Area::Scope) {
                p.widget(&self.scope_button, regions.get(Area::Scope))?;
            }
            if regions.shows(Area::Manner) {
                p.widget(&self.manner_button, regions.get(Area::Manner))?;
            }
        }
        let area = regions.get(Area::Composer);
        p.rule(regions.get(Area::Page), area.y() - 1.0)?;
        if !talk.cited.is_empty() {
            let names: Vec<&str> = talk.cited.iter().map(|cited| &*cited.name).collect();
            let told = format!("붙이는 노트  {}", names.join(" · "));
            p.text(regions.get(Area::Cited), &told, font, Role::Muted, false)?;
        }
        p.widget(&talk.composer, area)?;
        let view = talk.composer.view(area, p.measure)?;
        if talk.composer.text().is_empty()
            && let Some(view) = &view
        {
            let place = Rect::new(
                view.text.x() + 2.0,
                view.text.y(),
                area.w() / 2.0,
                view.text.h(),
            )?;
            p.text(place, HINT, font, Role::Muted, false)?;
        }
        if self.composing().is_some() {
            self.editor.set(view);
        }
        let agent = talk.agent.and_then(|id| self.projects.agent_by(id));
        let away = agent.is_some_and(|agent| agent.away);
        let nothing = talk.sending.is_some() || talk.is_blank() || away;
        let send = regions.get(Area::Send);
        self.send_button
            .draw(send, nothing, &p.theme, p.measure, &mut p.out)?;
        let foot = regions.get(Area::Foot);
        let (told, tone) = self.talk_foot(talk, foot, p.measure)?;
        p.marked(foot, &told, font, tone)?;
        if regions.shows(Area::Cap) {
            p.widget(&self.cap_button, regions.get(Area::Cap))?;
        }
        if agent.is_some_and(|agent| agent.condition.is_busy()) {
            p.widget(&self.halt_button, regions.get(Area::Halt))?;
        }
        Ok(())
    }
}
