use super::flow::{Kind, Log, Part, Record, TERMINAL};
use super::places::{FIRST, NEW, Purpose, row as choice};
use super::results::{Made, results};
use super::scripts::{service_name, service_state};
use super::{FLOW_TAB, FlowView, Palette};
use super::{Shell, agents};
use crate::note::shorten;
use crate::talk::{counted, length};
use kestrel_base::id::Id as Key;
use kestrel_base::time::DateTime;
use kestrel_guard::{HIDDEN, mask};
use kestrel_proto::{Agent, Call, Organized, Space, Stage, Terminal, clean_command};
use kestrel_ui::{Id, Measure, Result, Role, Row};

const MAX_RECENT: usize = 20;
const HINT: &str = "실행할 명령 (예: cargo test)";
const OPENING: &str = "Ghostty에서 터미널을 여는 중…";

fn state(terminal: &Terminal) -> (&'static str, Role) {
    if let Some(state) = service_state(terminal) {
        return state;
    }
    match (terminal.stage(), terminal.ended.map(|ending| ending.code)) {
        (Stage::Opening, _) => ("여는 중", Role::Muted),
        (Stage::Running, _) => ("실행 중", Role::Focus),
        (Stage::Closed, _) => ("닫힘", Role::Muted),
        (Stage::Open, None) => ("열림", Role::Muted),
        (Stage::Open, Some(None)) => ("끝남", Role::Muted),
        (Stage::Open, Some(Some(0))) => ("성공", Role::Muted),
        (Stage::Open, Some(Some(_))) => ("실패", Role::Danger),
    }
}

fn outcome(terminal: &Terminal) -> Option<(String, Role)> {
    let ended = terminal.ended?;
    let (told, tone) = match ended.code {
        None => ("끝남".to_owned(), Role::Muted),
        Some(0) => ("성공".to_owned(), Role::Muted),
        Some(code) => (format!("실패(종료 {code})"), Role::Danger),
    };
    let took = ended.at.saturating_sub(terminal.began?);
    Some((format!("{told} · {}", length(took)), tone))
}

pub(super) fn day(milliseconds: u64) -> String {
    let local = DateTime::local((milliseconds / 1_000).cast_signed(), 0);
    let date = local.map(|local| format!("{} ", local.date));
    format!("{}{}", date.unwrap_or_default(), clock(milliseconds))
}

pub(super) fn clock(milliseconds: u64) -> String {
    let local = DateTime::local((milliseconds / 1_000).cast_signed(), 0);
    local.map_or_else(
        |_| String::new(),
        |at| format!("{:02}:{:02}", at.hour, at.minute),
    )
}

fn title(terminal: &Terminal) -> String {
    if let Some(name) = service_name(terminal) {
        return name;
    }
    let kind = match terminal.agent {
        Some(_) => "이어 열기",
        None => "터미널",
    };
    format!("{kind} {}", terminal.number)
}

fn space_part(title: &str, space: &Space, tokens: u64, id: Id) -> Part {
    let branch = space.branch.iter().filter(|branch| *branch != title);
    let branch = branch.map(|branch| format!(" · {branch}"));
    let (state, tone) = match tokens {
        _ if space.missing => ("열 수 없음".to_owned(), Role::Danger),
        0 => ("열림".to_owned(), Role::Muted),
        tokens => (format!("토큰 {}", counted(tokens)), Role::Muted),
    };
    Part {
        id: id.0,
        column: 0,
        title: shorten(title),
        kind: shorten(&format!("작업 공간{}", branch.collect::<String>())),
        state,
        tone,
    }
}

fn records(terminal: &Terminal, (space, id): (Id, Id)) -> impl Iterator<Item = (u64, Record)> {
    let (kind, text) = match &terminal.command {
        Some(command) => (Kind::Run, shorten(command)),
        None if terminal.agent.is_some() => (Kind::Run, "에이전트 세션".to_owned()),
        None if terminal.service.is_some() => (Kind::Run, title(terminal)),
        None => (Kind::Open, "셸".to_owned()),
    };
    let tone = match terminal.stage() {
        Stage::Running => Role::Focus,
        _ => Role::Muted,
    };
    let asked = Record {
        at: clock(terminal.opened),
        from: space.0,
        to: id.0,
        kind,
        text,
        tone,
        count: 1,
    };
    let told = terminal.ended.zip(outcome(terminal));
    let told = told.map(|(ended, (text, tone))| {
        let told = Record {
            at: clock(ended.at),
            from: id.0,
            to: space.0,
            kind: Kind::Outcome,
            text,
            tone,
            count: 1,
        };
        (ended.at, told)
    });
    [(terminal.opened, asked)].into_iter().chain(told)
}

pub(super) fn log(
    project: &str,
    spaces: &[(&Space, u64)],
    terminals: &[&Terminal],
    crew: &[&Agent],
    organized: &[Organized],
    id: impl Fn(Key) -> Option<Id>,
) -> Log {
    let alone = spaces.len() == 1;
    let rank = |space: Key| spaces.iter().position(|(one, _)| one.id == space);
    let mut crew = crew.to_vec();
    crew.sort_by_cached_key(|agent| rank(agent.space));
    let rooms = spaces.iter().filter_map(|(space, tokens)| {
        let title = if alone { project } else { &space.name };
        Some(space_part(title, space, *tokens, id(space.id)?))
    });
    let parts = terminals.iter().filter_map(|terminal| {
        let (state, tone) = state(terminal);
        let part = Part {
            id: id(terminal.id)?.0,
            column: 1,
            title: title(terminal),
            kind: TERMINAL.to_owned(),
            state: state.to_owned(),
            tone,
        };
        Some((terminal.space, part))
    });
    let parent = |agent: &Agent| {
        let of = agent.kin?.of;
        let mut crew = crew.iter();
        let same = |one: &&&Agent| one.id == of && one.space == agent.space;
        id(crew.find(same)?.id)
    };
    let agents = crew.iter().filter_map(|agent| {
        let part = agents::part(agent, id(agent.id)?, parent(agent).is_some());
        Some((agent.space, part))
    });
    let last = if crew.iter().any(|agent| parent(agent).is_some()) {
        3
    } else {
        2
    };
    let mut within: Vec<_> = agents.chain(parts).collect();
    within.sort_by_cached_key(|(space, _)| rank(*space));
    let within = within.into_iter().map(|(_, part)| part);
    let shells = crew.iter();
    let shells = shells.filter_map(|agent| agents::shell(agent, id(agent.id)?, last));
    let shells = (1_usize..).zip(shells).map(|(number, shell)| Part {
        title: format!("셸 {number}"),
        ..shell
    });
    let ends = |space, one| id(space).zip(id(one));
    let told = terminals.iter();
    let told = told.filter_map(|one| Some(records(one, ends(one.space, one.id)?)));
    let asked = crew.iter();
    let asked =
        asked.filter_map(|one| Some(agents::records(one, ends(one.space, one.id)?, parent(one))));
    let made = results(&crew, organized, last, &id).into_iter();
    let (results, saved): (Vec<_>, Vec<_>) = made.map(Made::apart).unzip();
    let told = told.flatten().chain(asked.flatten()).chain(saved);
    let mut told: Vec<_> = told.collect();
    told.sort_by_key(|(at, _)| *at);
    Log {
        parts: rooms.chain(within).chain(shells).chain(results).collect(),
        records: told.into_iter().map(|(_, record)| record).collect(),
    }
}

pub(super) fn row(terminal: &Terminal, id: Id, depth: usize) -> Row {
    let command = terminal.command.as_deref().map(shorten);
    Row {
        id,
        depth,
        title: command.unwrap_or_else(|| title(terminal)),
        detail: state(terminal).0.to_owned(),
        enabled: true,
    }
}

pub(super) fn news(terminal: &Terminal) -> Option<(Role, String)> {
    let command = shorten(terminal.command.as_deref()?);
    let (told, tone) = outcome(terminal)?;
    let tone = if tone == Role::Danger {
        tone
    } else {
        Role::Focus
    };
    Some((tone, format!("‘{command}’ {told}")))
}

impl Shell {
    pub(super) fn show_project(&mut self) -> Result<()> {
        if self.demo {
            return Ok(());
        }
        let (log, key) = (self.projects.log(), self.projects.chosen());
        match (log, &mut self.flow) {
            (Some(log), Some(view)) if self.shown == key => view.update(log)?,
            (Some(log), _) => {
                self.flow = Some(FlowView::new(log)?);
                self.tabs.put_first(FLOW_TAB, "흐름")?;
            }
            (None, Some(_)) => {
                self.flow = None;
                self.drop_tab(FLOW_TAB)?;
            }
            (None, None) => {}
        }
        self.shown = key;
        Ok(())
    }

    pub(super) fn here(&self) -> Option<&Space> {
        let node = self.flow.as_ref().and_then(FlowView::node);
        self.projects.space(node)
    }

    pub(super) fn can_open(&self) -> bool {
        self.here().is_some_and(|space| !space.missing)
    }

    pub(super) fn chosen_terminal(&self) -> Option<Id> {
        let node = self.flow.as_ref()?.node()?;
        let terminal = self.projects.terminal(node)?;
        (!terminal.closed).then_some(node)
    }

    pub(super) fn start_terminal(&mut self, command: Option<String>) {
        if let Some(space) = self.here().map(|space| space.id) {
            self.projects.ask(Call::Open { space, command });
            self.notice = Some((Role::Focus, OPENING.to_owned()));
        }
    }

    pub(super) fn show_terminal(&mut self, id: Id) {
        match self.projects.terminal(id) {
            Some(terminal) if terminal.closed => self.warn("이미 닫힌 터미널입니다"),
            Some(terminal) => self.projects.ask(Call::Show { id: terminal.id }),
            None => {}
        }
    }

    pub(super) fn ask_command(&mut self, measure: &dyn Measure) -> Result<()> {
        let mut recent: Vec<String> = Vec::new();
        let commands = self.projects.terminals().into_iter().rev();
        for command in commands.filter_map(|terminal| terminal.command.as_ref()) {
            let shown = !command.contains(HIDDEN) && !recent.contains(command);
            if shown && recent.len() < MAX_RECENT {
                recent.push(command.clone());
            }
        }
        let rows = recent.iter().zip(FIRST..);
        let rows = rows.map(|(command, id)| choice(Id(id), shorten(command), true));
        let palette = Palette::new(rows.collect(), HINT)?;
        self.ask(Purpose::Command(recent), palette, measure)
    }

    pub(super) fn opened(&mut self, key: Key, command: Option<&str>) {
        let mut terminals = self.projects.terminals().into_iter();
        let ended = terminals.find(|one| one.id == key).and_then(news);
        self.notice = ended.or_else(|| {
            let told = match command {
                Some(command) => format!("Ghostty에서 실행합니다: {}", shorten(&mask(command))),
                None => "터미널을 Ghostty 뒤쪽에서 열었습니다".to_owned(),
            };
            Some((Role::Focus, told))
        });
    }
}

pub(super) fn typed(written: &str, has_recent: bool) -> Option<Row> {
    let row = |title: &str, enabled| choice(NEW, title, enabled);
    match clean_command(written) {
        _ if written.is_empty() && has_recent => None,
        _ if written.is_empty() => Some(row("실행할 명령을 적으세요", false)),
        Some(command) => Some(row(&format!("‘{}’ 실행", shorten(&mask(command))), true)),
        None => Some(row("너무 길거나 쓸 수 없는 글자가 있습니다", false)),
    }
}
