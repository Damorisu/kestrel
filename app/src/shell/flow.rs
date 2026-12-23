use kestrel_ui::{Flow, FlowLink, FlowNode, Id, Pick, Result, Role, Row, Tree};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Order,
    Reply,
    Question,
    Permission,
    Run,
    Output,
    Save,
    Submit,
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
        }
    }

    const fn asks_for_work(self) -> bool {
        matches!(self, Self::Order | Self::Run | Self::Save | Self::Submit)
    }
}

struct Part {
    id: u64,
    column: usize,
    title: &'static str,
    kind: &'static str,
    state: &'static str,
    tone: Role,
}

struct Record {
    at: &'static str,
    from: u64,
    to: u64,
    kind: Kind,
    text: &'static str,
    tone: Role,
}

pub(super) struct Log {
    parts: &'static [Part],
    records: &'static [Record],
}

#[derive(Clone)]
pub(super) struct Summary {
    pub(super) title: String,
    pub(super) note: String,
    pub(super) relations: Vec<String>,
    pub(super) list: String,
}

pub(super) struct FlowView {
    log: &'static Log,
    pub(super) flow: Flow,
    pub(super) records: Tree,
    pub(super) summary: Summary,
    shown: Option<Pick>,
}

const fn part(
    id: u64,
    column: usize,
    title: &'static str,
    kind: &'static str,
    state: &'static str,
    tone: Role,
) -> Part {
    Part {
        id,
        column,
        title,
        kind,
        state,
        tone,
    }
}

const fn record(
    at: &'static str,
    (from, to): (u64, u64),
    kind: Kind,
    text: &'static str,
    tone: Role,
) -> Record {
    Record {
        at,
        from,
        to,
        kind,
        text,
        tone,
    }
}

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
const TERMINAL: &str = "Ghostty · 백그라운드";

pub(super) static DEMO: Log = Log {
    parts: &[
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
        part(STUDY, 2, "조사 담당", HELPER, "권한 대기", Role::Warning),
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
    ],
    records: &[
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
    ],
};

impl Log {
    fn title(&self, id: u64) -> &'static str {
        let found = self.parts.iter().find(|part| part.id == id);
        found.map_or("", |part| part.title)
    }

    fn nodes(&self) -> Vec<FlowNode> {
        let latest = |id: u64| {
            let mut records = self.records.iter().rev();
            records.find(|record| record.to == id && record.kind.asks_for_work())
        };
        let node = |part: &Part| FlowNode {
            id: Id(part.id),
            column: part.column,
            title: part.title.to_owned(),
            kind: part.kind.to_owned(),
            state: part.state.to_owned(),
            detail: latest(part.id).map_or("", |record| record.text).to_owned(),
            tone: part.tone,
        };
        self.parts.iter().map(node).collect()
    }

    fn links(&self) -> Vec<FlowLink> {
        let mut links: Vec<FlowLink> = Vec::new();
        for record in self.records {
            let (from, to, kind) = (Id(record.from), Id(record.to), record.kind.name());
            let same =
                |link: &&mut FlowLink| link.from == from && link.to == to && link.kind == kind;
            if let Some(link) = links.iter_mut().find(same) {
                link.count += 1;
                link.tone = record.tone;
            } else {
                links.push(FlowLink {
                    from,
                    to,
                    kind: kind.to_owned(),
                    count: 1,
                    tone: record.tone,
                });
            }
        }
        links
    }

    fn picked(&self, pick: Option<Pick>) -> Vec<&'static Record> {
        let touches = |record: &&Record| {
            let ends = (Id(record.from), Id(record.to));
            match pick {
                None => true,
                Some(Pick::Node(id)) => ends.0 == id || ends.1 == id,
                Some(Pick::Pair { from, to }) => ends == (from, to),
            }
        };
        self.records.iter().rev().filter(touches).collect()
    }

    fn rows(&self, records: &[&Record]) -> Vec<Row> {
        let row = |(id, record): (u64, &&Record)| {
            let (from, to) = (self.title(record.from), self.title(record.to));
            let row = |id: u64, depth: usize, title: String| Row {
                id: Id(id),
                depth,
                title,
                detail: String::new(),
                enabled: true,
            };
            [
                row(id * 2, 0, format!("{} {from} → {to}", record.at)),
                row(
                    id * 2 + 1,
                    1,
                    format!("{} {}", record.kind.name(), record.text),
                ),
            ]
        };
        (0..).zip(records).flat_map(row).collect()
    }

    fn summary(&self, pick: Option<Pick>, records: usize) -> Summary {
        let (title, note) = match pick {
            None => (
                "모든 명령".to_owned(),
                "노드나 칸을 고르면 관계를 보인다".to_owned(),
            ),
            Some(Pick::Node(Id(id))) => {
                let part = self.parts.iter().find(|part| part.id == id);
                let note = part.map(|part| format!("{} · {}", part.kind, part.state));
                (self.title(id).to_owned(), note.unwrap_or_default())
            }
            Some(Pick::Pair { from, to }) => {
                let (from, to) = (self.title(from.0), self.title(to.0));
                (format!("{from} → {to}"), "보낸 쪽 → 받은 쪽".to_owned())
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
            let title = self.title(end.0);
            shown.then(|| format!("{arrow} {title} · {} {}", link.kind, link.count))
        };
        Summary {
            title,
            note,
            relations: self.links().iter().filter_map(relation).collect(),
            list: format!("명령 기록 {records}건"),
        }
    }
}

impl FlowView {
    pub(super) fn new(log: &'static Log) -> Result<Self> {
        let records = log.picked(None);
        Ok(Self {
            log,
            flow: Flow::new(&log.nodes(), &log.links(), "보낸 쪽 → 받은 쪽", "합계")?,
            records: Tree::new(&log.rows(&records))?,
            summary: log.summary(None, records.len()),
            shown: None,
        })
    }

    pub(super) fn pick(&mut self, id: Id) -> Result<bool> {
        let known = self.log.parts.iter().any(|part| Id(part.id) == id);
        self.flow.pick(known.then_some(Pick::Node(id)))?;
        self.follow()?;
        Ok(known)
    }

    pub(super) fn follow(&mut self) -> Result<()> {
        let pick = self.flow.picked();
        if pick != self.shown {
            let records = self.log.picked(pick);
            self.records = Tree::new(&self.log.rows(&records))?;
            self.summary = self.log.summary(pick, records.len());
            self.shown = pick;
        }
        Ok(())
    }
}

pub(super) fn sidebar_rows() -> Vec<Row> {
    let part = |id: u64, depth: usize| (id, depth, DEMO.title(id), true);
    let rows = [
        (1, 0, "프로젝트", false),
        (2, 0, "솔개", true),
        part(SPACE, 1),
        part(DESIGN, 2),
        part(BUILD, 3),
        part(STUDY, 3),
        part(TESTS, 2),
        part(SERVER, 2),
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
