use super::agents;
use crate::talk::counted;
use kestrel_ui::{Flow, FlowLink, FlowNode, Id, Pick, Result, Role, Row, Tree};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Order,
    Reply,
    Question,
    Permission,
    Run,
    Output,
    Save,
    Submit,
    Open,
    Outcome,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Order => "지시",
            Self::Reply => "답",
            Self::Question => "질문",
            Self::Permission => "권한",
            Self::Run => "명령",
            Self::Output => "출력",
            Self::Save => "저장",
            Self::Submit => "제출",
            Self::Open => "열기",
            Self::Outcome => "결과",
        }
    }

    const fn asks_for_work(self) -> bool {
        matches!(
            self,
            Self::Order | Self::Run | Self::Save | Self::Submit | Self::Open
        )
    }
}

#[derive(PartialEq, Eq)]
pub(super) struct Part {
    pub(super) id: u64,
    pub(super) column: usize,
    pub(super) title: String,
    pub(super) kind: String,
    pub(super) state: String,
    pub(super) tone: Role,
}

#[derive(PartialEq, Eq)]
pub(super) struct Record {
    pub(super) at: String,
    pub(super) from: u64,
    pub(super) to: u64,
    pub(super) kind: Kind,
    pub(super) text: String,
    pub(super) tone: Role,
    pub(super) count: u32,
}

#[derive(PartialEq, Eq)]
pub(super) struct Log {
    pub(super) parts: Vec<Part>,
    pub(super) records: Vec<Record>,
}

#[derive(Clone)]
pub(super) struct Summary {
    pub(super) title: String,
    pub(super) note: String,
    pub(super) relations: Vec<String>,
    pub(super) list: String,
}

pub(super) struct FlowView {
    log: Log,
    pub(super) flow: Flow,
    pub(super) records: Tree,
    pub(super) summary: Summary,
    pub(super) near: Vec<String>,
    pub(super) near_at: Option<(Id, u64)>,
    shown: Option<Pick>,
}

fn part(id: u64, column: usize, title: &str, kind: &str, state: &str, tone: Role) -> Part {
    Part {
        id,
        column,
        title: title.to_owned(),
        kind: kind.to_owned(),
        state: state.to_owned(),
        tone,
    }
}

fn record(at: &str, (from, to): (u64, u64), kind: Kind, text: &str, tone: Role) -> Record {
    Record {
        at: at.to_owned(),
        from,
        to,
        kind,
        text: text.to_owned(),
        tone,
        count: 1,
    }
}

pub(super) const fn width(ch: char) -> usize {
    if ch < '\u{1100}' { 1 } else { 2 }
}

fn cut(name: &str, mut room: usize) -> String {
    let mut kept = String::new();
    for ch in name.chars() {
        let Some(left) = room.checked_sub(width(ch)) else {
            return format!("{}…", kept.trim_end());
        };
        room = left;
        kept.push(ch);
    }
    kept
}

fn pair(from: &str, to: &str) -> String {
    let spare = |name: &str| NAME.saturating_sub(name.chars().map(width).sum());
    let (from, to) = (cut(from, NAME + spare(to)), cut(to, NAME + spare(from)));
    format!("{from} → {to}")
}

const NAME: usize = 13;
const RELATED: usize = 22;
const SPACE: u64 = 101;
const DESIGN: u64 = 102;
const BUILD: u64 = 103;
const STUDY: u64 = 104;
const TESTS: u64 = 105;
const SERVER: u64 = 106;
const CHANGE: u64 = 107;
const NOTE: u64 = 108;

pub(super) const DEMO_NOTE: &str = "입력 사건 순서";
const AGENT: &str = "에이전트";
const HELPER: &str = "하위 에이전트";
pub(super) const TERMINAL: &str = "Ghostty · 백그라운드";
const HINT: &str = "노드나 칸을 고르면 관계를 보입니다";
const EMPTY: &str = "⇧⌘T 터미널 열기 · ⌘R 명령 실행";

pub(super) fn demo() -> Log {
    let parts = vec![
        part(
            SPACE,
            0,
            "연습 공간",
            "작업 공간 · sample",
            "열림",
            Role::Muted,
        ),
        part(DESIGN, 1, "설계 담당", AGENT, "실행 중", Role::Focus),
        part(BUILD, 2, "구현 담당", HELPER, "실행 중", Role::Focus),
        part(STUDY, 2, "조사 담당", HELPER, "허용 대기", Role::Warning),
        part(TESTS, 3, "시험 터미널", TERMINAL, "실행 중", Role::Focus),
        part(SERVER, 3, "서버 터미널", TERMINAL, "실행 중", Role::Focus),
        part(
            CHANGE,
            3,
            "변경 묶음",
            "결과 · PR",
            "검토 대기",
            Role::Muted,
        ),
        part(NOTE, 3, "조사 노트", "결과 · 노트", "초안", Role::Muted),
    ];
    let records = vec![
        record(
            "10:02",
            (SPACE, DESIGN),
            Kind::Order,
            "중복 입력 고치기",
            Role::Muted,
        ),
        record(
            "10:03",
            (DESIGN, STUDY),
            Kind::Order,
            "사건 순서 찾기",
            Role::Muted,
        ),
        record(
            "10:05",
            (STUDY, NOTE),
            Kind::Save,
            "입력 사건 순서",
            Role::Muted,
        ),
        record(
            "10:06",
            (STUDY, DESIGN),
            Kind::Reply,
            "확정 뒤 키가 또 온다",
            Role::Muted,
        ),
        record(
            "10:07",
            (DESIGN, BUILD),
            Kind::Order,
            "겹친 키 버리기",
            Role::Muted,
        ),
        record(
            "10:09",
            (BUILD, TESTS),
            Kind::Run,
            "cargo test editor",
            Role::Muted,
        ),
        record(
            "10:09",
            (TESTS, BUILD),
            Kind::Output,
            "12 passed",
            Role::Muted,
        ),
        record(
            "10:12",
            (BUILD, TESTS),
            Kind::Run,
            "cargo test",
            Role::Muted,
        ),
        record(
            "10:13",
            (TESTS, BUILD),
            Kind::Output,
            "1 failed",
            Role::Danger,
        ),
        record(
            "10:14",
            (BUILD, DESIGN),
            Kind::Question,
            "빈 조합도 확정인가",
            Role::Muted,
        ),
        record(
            "10:15",
            (DESIGN, BUILD),
            Kind::Reply,
            "확정으로 보지 않는다",
            Role::Muted,
        ),
        record(
            "10:16",
            (BUILD, SERVER),
            Kind::Run,
            "cargo run serve",
            Role::Muted,
        ),
        record("10:16", (SERVER, BUILD), Kind::Output, "ready", Role::Muted),
        record(
            "10:18",
            (BUILD, CHANGE),
            Kind::Submit,
            "sample → main",
            Role::Muted,
        ),
        record(
            "10:19",
            (STUDY, SPACE),
            Kind::Permission,
            "자료 폴더 읽기",
            Role::Warning,
        ),
        record(
            "10:20",
            (DESIGN, SPACE),
            Kind::Reply,
            "시험 1건을 다시 본다",
            Role::Muted,
        ),
        record(
            "10:21",
            (BUILD, TESTS),
            Kind::Run,
            "cargo test marked",
            Role::Focus,
        ),
    ];
    Log { parts, records }
}

impl Log {
    fn title(&self, id: u64) -> &str {
        let found = self.parts.iter().find(|part| part.id == id);
        found.map_or("", |part| &part.title)
    }

    fn nodes(&self) -> Vec<FlowNode> {
        let latest = |id: u64| {
            let mut records = self.records.iter().rev();
            records.find(|record| record.to == id && record.kind.asks_for_work())
        };
        let node = |part: &Part| FlowNode {
            id: Id(part.id),
            column: part.column,
            title: part.title.clone(),
            kind: part.kind.clone(),
            state: part.state.clone(),
            detail: latest(part.id).map_or_else(String::new, |record| record.text.clone()),
            tone: part.tone,
        };
        self.parts.iter().map(node).collect()
    }

    fn links(&self) -> Vec<FlowLink> {
        let mut links: Vec<FlowLink> = Vec::new();
        for (last, record) in self.records.iter().enumerate() {
            let (from, to, kind) = (Id(record.from), Id(record.to), record.kind.name());
            let same =
                |link: &&mut FlowLink| link.from == from && link.to == to && link.kind == kind;
            if let Some(link) = links.iter_mut().find(same) {
                link.count = link.count.saturating_add(record.count);
                (link.tone, link.last) = (record.tone, last);
            } else {
                links.push(FlowLink {
                    from,
                    to,
                    kind: kind.to_owned(),
                    count: record.count,
                    tone: record.tone,
                    last,
                });
            }
        }
        links
    }

    fn picked(&self, pick: Option<Pick>) -> Vec<(u64, &Record)> {
        let touches = |(_, record): &(u64, &Record)| {
            let ends = (Id(record.from), Id(record.to));
            match pick {
                None => true,
                Some(Pick::Node(id)) => ends.0 == id || ends.1 == id,
                Some(Pick::Pair { from, to }) => ends == (from, to),
            }
        };
        let mut picked: Vec<_> = (0..).zip(&self.records).filter(touches).collect();
        picked.reverse();
        picked
    }

    fn rows(&self, records: &[(u64, &Record)]) -> Vec<Row> {
        let row = |(id, record): &(u64, &Record)| {
            let (from, to) = (self.title(record.from), self.title(record.to));
            let row = |id: u64, depth: usize, title: String| Row {
                id: Id(id),
                depth,
                title,
                detail: String::new(),
                enabled: true,
            };
            [
                row(id * 2, 0, format!("{} {}", record.at, pair(from, to))),
                row(
                    id * 2 + 1,
                    1,
                    format!("{} {}", record.kind.name(), record.text),
                ),
            ]
        };
        records.iter().flat_map(row).collect()
    }

    fn summary(&self, pick: Option<Pick>, records: &[(u64, &Record)]) -> Summary {
        let count = records.iter().map(|(_, record)| u64::from(record.count));
        let count: u64 = count.sum();
        let (title, note) = match pick {
            None => {
                let hint = if self.records.is_empty() { EMPTY } else { HINT };
                ("모든 명령".to_owned(), hint.to_owned())
            }
            Some(Pick::Node(Id(id))) => {
                let part = self.parts.iter().find(|part| part.id == id);
                let note = part.map(|part| format!("{} · {}", part.kind, part.state));
                (self.title(id).to_owned(), note.unwrap_or_default())
            }
            Some(Pick::Pair { from, to }) => {
                let (from, to) = (self.title(from.0), self.title(to.0));
                (pair(from, to), "보낸 쪽 → 받은 쪽".to_owned())
            }
        };
        let (center, only) = match pick {
            None => (None, None),
            Some(Pick::Node(id)) => (Some(id), None),
            Some(Pick::Pair { from, to }) => (Some(from), Some(to)),
        };
        let relation = |link: &FlowLink| {
            let (arrow, end) = if Some(link.from) == center {
                ("→", link.to)
            } else if Some(link.to) == center {
                ("←", link.from)
            } else {
                return None;
            };
            let shown = only.is_none_or(|only| only == end);
            let (title, count) = (cut(self.title(end.0), RELATED), counted(link.count.into()));
            shown.then(|| format!("{arrow} {title} · {} {count}", link.kind))
        };
        Summary {
            title,
            note,
            relations: self.links().iter().filter_map(relation).collect(),
            list: format!("명령 기록 {}건", counted(count)),
        }
    }
}

impl FlowView {
    pub(super) fn new(log: Log) -> Result<Self> {
        let records = log.picked(None);
        Ok(Self {
            flow: Flow::new(&log.nodes(), &log.links(), "보낸 쪽 → 받은 쪽", "합계")?,
            records: Tree::new(&log.rows(&records))?,
            summary: log.summary(None, &records),
            near: Vec::new(),
            near_at: None,
            shown: None,
            log,
        })
    }

    pub(super) fn update(&mut self, log: Log) -> Result<()> {
        if self.log == log {
            return Ok(());
        }
        self.flow.update(&log.nodes(), &log.links())?;
        self.log = log;
        let pick = self.flow.picked();
        let records = self.log.picked(pick);
        let rows = self.log.rows(&records);
        if pick == self.shown {
            self.records.update(&rows, |_| true)?;
        } else {
            self.records = Tree::new(&rows)?;
        }
        self.summary = self.log.summary(pick, &records);
        self.shown = pick;
        Ok(())
    }

    pub(super) fn pick(&mut self, id: Id) -> Result<bool> {
        let known = self.log.parts.iter().any(|part| Id(part.id) == id);
        self.flow.pick(known.then_some(Pick::Node(id)))?;
        self.follow()?;
        Ok(known)
    }

    pub(super) fn node(&self) -> Option<Id> {
        match self.flow.picked()? {
            Pick::Node(id) => Some(agents::owner(id)),
            Pick::Pair { .. } => None,
        }
    }

    pub(super) fn follow(&mut self) -> Result<()> {
        let pick = self.flow.picked();
        if pick != self.shown {
            let records = self.log.picked(pick);
            self.records = Tree::new(&self.log.rows(&records))?;
            self.summary = self.log.summary(pick, &records);
            self.shown = pick;
        }
        Ok(())
    }
}

pub(super) fn sidebar_rows() -> Vec<Row> {
    let demo = demo();
    let part = |id: u64, depth: usize| (id, depth, demo.title(id), true);
    let rows = [
        (1, 0, "프로젝트", false),
        (2, 0, "솔개", true),
        part(SPACE, 1),
        part(DESIGN, 2),
        part(BUILD, 3),
        part(STUDY, 3),
        part(TESTS, 2),
        part(SERVER, 2),
        (900, 2, "일정 아침 점검 · 다음 09:00", false),
    ];
    let row = |(id, depth, title, enabled): (u64, usize, &str, bool)| Row {
        id: Id(id),
        depth,
        title: title.to_owned(),
        detail: String::new(),
        enabled,
    };
    rows.map(row).into()
}
