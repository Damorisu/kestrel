use kestrel_diagram::Kind as Drawn;
use kestrel_mcp::{MAX_BODY, MAX_TITLE};
use kestrel_md::{Block, Document, Kind, Part, parse, plain};
use kestrel_vault::fold;

const MAX_POINTS: usize = 30;
const LEVEL: u8 = 2;
const POINTS: &str = "요점";
const DECIDED: [&str; 4] = ["맥락", "결정", "근거", "대안"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Form {
    Summary,
    Decision,
    Comparison,
    Checklist,
    Flowchart,
    Sequence,
    Mindmap,
    Timeline,
}

const FORMS: [(Form, &str, &str); 8] = [
    (Form::Summary, "summary", "요약"),
    (Form::Decision, "decision", "결정 기록"),
    (Form::Comparison, "comparison", "비교표"),
    (Form::Checklist, "checklist", "체크리스트"),
    (Form::Flowchart, "flowchart", "흐름도"),
    (Form::Sequence, "sequence", "시퀀스"),
    (Form::Mindmap, "mindmap", "마인드맵"),
    (Form::Timeline, "timeline", "연표"),
];

fn section<'a>(document: &'a Document, title: &str) -> Option<&'a [Block]> {
    let heading = |block: &Block| match &block.kind {
        Kind::Heading { level, text } => Some((*level, fold(plain(text).trim()))),
        _ => None,
    };
    let wanted = Some((LEVEL, fold(title)));
    let at = document.blocks.iter().position(|b| heading(b) == wanted)?;
    let rest = document.blocks.get(at + 1..)?;
    let end = rest.iter().position(|block| {
        let level = heading(block).map(|(level, _)| level);
        level.is_some_and(|level| level <= LEVEL)
    });
    rest.get(..end.unwrap_or(rest.len()))
}

fn says(blocks: &[Block]) -> bool {
    blocks.iter().any(|block| match &block.kind {
        Kind::Paragraph(text) | Kind::Heading { text, .. } => !plain(text).trim().is_empty(),
        Kind::Rule => false,
        Kind::List { items, .. } => items.iter().any(|item| says(&item.blocks)),
        _ => true,
    })
}

fn cells(line: &str) -> usize {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut count = 1;
    let mut escaped = false;
    let mut ends = false;
    for c in line.chars() {
        ends = c == '|' && !escaped;
        count += usize::from(ends);
        escaped = c == '\\' && !escaped;
    }
    count - usize::from(ends)
}

fn compares(text: &str, block: &Block) -> bool {
    let Kind::Table { head, rows, .. } = &block.kind else {
        return false;
    };
    let written = text.get(block.source.clone()).unwrap_or_default();
    let mut lines = written.lines().filter(|line| !line.trim().is_empty());
    let even = lines.all(|line| cells(line.trim_start_matches(['>', ' '])) == head.len());
    head.len() >= 2 && rows.len() >= 2 && even
}

fn blocks<'a>(document: &'a Document, see: &mut dyn FnMut(&'a Block)) {
    document.visit(&mut |part| {
        if let Part::Block(block) = part {
            see(block);
        }
    });
}

impl Form {
    pub(crate) fn all() -> impl Iterator<Item = Self> {
        FORMS.iter().map(|(form, ..)| *form)
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        let found = FORMS.iter().find(|(_, known, _)| *known == name);
        found.map(|(form, ..)| *form)
    }

    fn known(self) -> (&'static str, &'static str) {
        let found = FORMS.iter().find(|(form, ..)| *form == self);
        found.map_or(("", ""), |(_, name, title)| (name, title))
    }

    pub(crate) fn name(self) -> &'static str {
        self.known().0
    }

    pub(crate) fn title(self) -> &'static str {
        self.known().1
    }

    pub(crate) const fn guide(self) -> &'static str {
        match self {
            Self::Summary => "`## 요점` 제목 아래에 목록 항목 1~30개",
            Self::Decision => {
                "`## 맥락`, `## 결정`, `## 근거`, `## 대안` 제목 네 개와 제목마다 그 아래 글"
            }
            Self::Comparison => "머리 행, 본문 2행 이상, 열 2개 이상이고 행마다 열 수가 같은 표",
            Self::Checklist => "`- [ ]`나 `- [x]` 항목 1개 이상",
            Self::Flowchart => "`flowchart`로 시작하는 mermaid 코드 블록",
            Self::Sequence => "`sequenceDiagram`으로 시작하는 mermaid 코드 블록",
            Self::Mindmap => "`mindmap`으로 시작하는 mermaid 코드 블록",
            Self::Timeline => "`timeline`으로 시작하는 mermaid 코드 블록",
        }
    }

    const fn drawn(self) -> Option<Drawn> {
        match self {
            Self::Flowchart => Some(Drawn::Flowchart),
            Self::Sequence => Some(Drawn::Sequence),
            Self::Mindmap => Some(Drawn::Mindmap),
            Self::Timeline => Some(Drawn::Timeline),
            _ => None,
        }
    }

    pub(crate) fn check(self, body: &str) -> Result<(), String> {
        let need = || {
            Err(format!(
                "{}에는 {}가 있어야 합니다",
                self.title(),
                self.guide()
            ))
        };
        if body.len() > MAX_BODY {
            return Err("본문은 256 KiB까지입니다".to_owned());
        }
        let document = parse(body).map_err(|_| "본문을 읽을 수 없습니다")?;
        let mut drawn = Vec::new();
        let mut trouble = None;
        blocks(&document, &mut |block| {
            if let Kind::Code { info, text } = &block.kind
                && info.trim().eq_ignore_ascii_case("mermaid")
            {
                match kestrel_diagram::read(text) {
                    Ok(diagram) => drawn.push(diagram.kind()),
                    Err(one) => trouble = trouble.take().or(Some(one)),
                }
            }
        });
        if let Some(trouble) = trouble {
            return Err(format!("mermaid 블록을 그릴 수 없습니다: {trouble}"));
        }
        let fits = match self {
            Self::Summary => section(&document, POINTS).is_some_and(|blocks| {
                let count = blocks.iter().map(|block| match &block.kind {
                    Kind::List { items, .. } => items.len(),
                    _ => 0,
                });
                (1..=MAX_POINTS).contains(&count.sum())
            }),
            Self::Decision => {
                let mut titles = DECIDED.iter();
                titles.all(|title| section(&document, title).is_some_and(says))
            }
            Self::Comparison => {
                let (mut found, mut even) = (false, true);
                blocks(&document, &mut |block| {
                    if matches!(block.kind, Kind::Table { .. }) {
                        found = true;
                        even &= compares(body, block);
                    }
                });
                found && even
            }
            Self::Checklist => {
                let mut found = false;
                blocks(&document, &mut |block| {
                    if let Kind::List { items, .. } = &block.kind {
                        found |= items.iter().any(|item| item.task.is_some());
                    }
                });
                found
            }
            _ => self.drawn().is_some_and(|kind| drawn.contains(&kind)),
        };
        if fits { Ok(()) } else { need() }
    }
}

pub(crate) fn clean_title(title: &str) -> Option<&str> {
    let title = title.trim();
    let fits = (1..=MAX_TITLE).contains(&title.chars().count());
    (fits && kestrel_ui::visible(title).is_ok_and(|shown| shown == title)).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUMMARY: &str = "# 모임\n\n앞글\n\n## 요점\n\n- 하나\n- 둘\n\n## 덧붙임\n\n글\n";
    const DECISION: &str =
        "## 맥락\n\n글\n\n## 결정\n\n- 이것\n\n## 근거\n\n### 하나\n\n글\n\n## 대안\n\n> 글\n";
    const TABLE: &str = "글\n\n| 이름 | 값 |\n|---|---|\n| 가 | 1 |\n| 나 \\| 다 | 2 |\n";

    fn told(form: Form, body: &str) -> bool {
        let checked = form.check(body);
        if let Err(why) = &checked {
            assert!(why.contains(form.title()) || why.contains("mermaid") || why.contains("KiB"));
        }
        checked.is_ok()
    }

    #[test]
    fn every_form_takes_what_it_asks_for_and_refuses_the_rest() {
        let mermaid = |text: &str| format!("글\n\n```mermaid\n{text}\n```\n");
        let flow = mermaid("flowchart LR\nA --> B");
        let sequence = mermaid("sequenceDiagram\nA->>B: 안녕");
        let mindmap = mermaid("mindmap\n  뿌리\n    가지");
        let timeline = mermaid("timeline\n  2026 : 시작");
        let task = "글\n\n- [ ] 하나\n- [x] 둘\n";
        let good = [
            (Form::Summary, SUMMARY),
            (Form::Decision, DECISION),
            (Form::Comparison, TABLE),
            (Form::Checklist, task),
            (Form::Flowchart, &flow),
            (Form::Sequence, &sequence),
            (Form::Mindmap, &mindmap),
            (Form::Timeline, &timeline),
        ];
        for (at, (form, _)) in good.iter().enumerate() {
            for (other, (_, body)) in good.iter().enumerate() {
                assert_eq!(told(*form, body), at == other, "{form:?} {body}");
            }
        }
        for (form, body) in [
            (Form::Summary, "## 요점\n\n글만 있다\n".to_owned()),
            (Form::Summary, "# 요점\n\n- 단계가 다르다\n".to_owned()),
            (Form::Summary, format!("## 요점\n\n{}", "- 일\n".repeat(31))),
            (Form::Decision, DECISION.replace("## 대안", "## 다른 것")),
            (Form::Decision, DECISION.replace("\n- 이것\n", "\n---\n")),
            (Form::Decision, DECISION.replace("> 글\n", "")),
            (Form::Comparison, TABLE.replace("| 나 \\| 다 | 2 |\n", "")),
            (
                Form::Comparison,
                TABLE.replace("| 가 | 1 |", "| 가 | 1 | 2 |"),
            ),
            (Form::Comparison, TABLE.replace("| 가 | 1 |", "| 가 |")),
            (Form::Comparison, "| 가 |\n|---|\n| 1 |\n| 2 |\n".to_owned()),
            (
                Form::Checklist,
                "- 보통\n\n```\n- [ ] 코드\n```\n".to_owned(),
            ),
            (Form::Flowchart, flow.replace("A --> B", "A ==")),
            (Form::Flowchart, format!("{flow}\n{}", mermaid("gantt\n글"))),
            (Form::Flowchart, flow.replace("mermaid", "text")),
            (Form::Checklist, format!("{task}{}", "가".repeat(90_000))),
        ] {
            assert!(
                !told(form, &body),
                "{form:?} {}",
                &body[..60.min(body.floor_char_boundary(60))]
            );
        }
        let most = format!("## 요점\n\n{}", "- 일\n".repeat(30));
        assert!(told(Form::Summary, &most));
        assert!(told(
            Form::Comparison,
            &format!("> {}", TABLE.replace('\n', "\n> "))
        ));
    }

    #[test]
    fn names_and_titles_are_told_apart() {
        for (form, ..) in FORMS {
            assert_eq!(Form::named(form.name()), Some(form));
            assert!(!form.title().is_empty() && !form.guide().is_empty());
        }
        assert_eq!(Form::named("요약"), None);
        let longest = "가".repeat(MAX_TITLE);
        for (title, clean) in [
            (" 회의 ", Some("회의")),
            (&longest, Some(longest.as_str())),
            (&format!("{longest}가"), None),
            (" ", None),
            ("둘째\n줄", None),
            ("뒤\u{202E}집기", None),
        ] {
            assert_eq!(clean_title(title), clean, "{title:?}");
        }
    }
}
