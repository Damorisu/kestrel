use crate::talk::{counted, deed, ended, length};
use kestrel_base::time::DateTime;
use kestrel_json::{Value, to_string};
use kestrel_md::{Block, Kind, Part, Span, Value as Known, parse, plain};
use kestrel_proto::{Act, Agent, Deed, Moment, Space};
use std::collections::{BTreeSet, HashMap};

const MAX_LISTED: usize = 50;
const MAX_LINE: usize = 200;
const MAX_HEADING: usize = 60;
const MAX_SESSION: usize = 900 << 10;
const ROUNDS: usize = 4;
const OWNER: &str = "agent";
const RESERVED: [&str; 9] = ["true", "false", "null", "yes", "no", "on", "off", "y", "n"];

pub(super) type Field = (&'static str, String);

pub(super) fn scalar(text: &str) -> String {
    let safe = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '/');
    let bare = text.starts_with(char::is_alphabetic)
        && !text.ends_with(' ')
        && text.chars().all(safe)
        && !RESERVED.contains(&&*text.to_lowercase());
    if bare {
        return text.to_owned();
    }
    to_string(&Value::String(text.to_owned())).unwrap_or_default()
}

fn local(at: u64) -> Option<DateTime> {
    DateTime::local(i64::try_from(at / 1_000).ok()?, 0).ok()
}

pub(super) fn day(at: u64) -> String {
    local(at).map_or_else(String::new, |time| time.date.to_string())
}

fn clock(at: u64) -> Option<(String, String)> {
    let time = local(at)?;
    let minute = format!("{:02}:{:02}", time.hour, time.minute);
    Some((time.date.to_string(), minute))
}

pub(super) fn stamp(at: u64) -> Option<String> {
    let time = local(at)?;
    let (day, minute) = clock(at)?;
    Some(format!("{day}T{minute}:{:02}", time.second))
}

fn tracked(branch: &str) -> (Option<String>, Option<String>) {
    let numbered = |part: &str| {
        let digits = part.split('-').next().unwrap_or_default();
        let whole = (1..=9).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
        whole.then(|| digits.to_owned())
    };
    let pull = branch.strip_prefix("pr-").and_then(numbered);
    let issue = branch.split('/').find_map(numbered);
    (issue, pull)
}

fn known<const N: usize>(all: [(&'static str, Option<String>); N]) -> Vec<Field> {
    let known = all.into_iter();
    known
        .filter_map(|(name, value)| Some((name, value?)))
        .collect()
}

pub(super) fn origin(agent: &Agent, project: &str, space: &Space) -> Vec<Field> {
    let branch = space.branch.as_deref();
    let (issue, pull) = branch.map(tracked).unwrap_or_default();
    let model = agent.model.as_ref().or(agent.setup.model.as_ref());
    known([
        (OWNER, Some(scalar(&agent.id.to_string()))),
        ("provider", Some(agent.setup.provider.name().to_owned())),
        ("model", model.map(|model| scalar(model))),
        ("project", Some(scalar(project))),
        ("space", Some(scalar(&space.name))),
        ("branch", branch.map(scalar)),
        ("issue", issue),
        ("pr", pull),
    ])
}

pub(super) fn fields(agent: &Agent, project: &str, space: &Space) -> Vec<Field> {
    let mut all = known([
        ("type", Some("session".to_owned())),
        ("title", Some(scalar(&agent.title))),
    ]);
    all.extend(origin(agent, project, space));
    all.extend(known([
        ("status", Some(agent.condition.name().to_owned())),
        ("tokens", Some(agent.tokens.to_string())),
        ("started", stamp(agent.opened)),
        ("updated", stamp(agent.changed)),
    ]));
    all
}

fn meaning(text: &str, links: bool) -> BTreeSet<usize> {
    let mut marks = BTreeSet::new();
    let Ok(document) = parse(text) else {
        return marks;
    };
    let mut linked = Vec::new();
    document.visit(&mut |part| match part {
        Part::Inline(inline) => {
            let start = inline.source.start;
            let written = text.get(inline.source.clone()).unwrap_or_default();
            if let Span::Link { .. } | Span::Image { .. } = &inline.span {
                linked.push(inline.source.clone());
            }
            match &inline.span {
                Span::Wiki { embed: false, .. } if links => {}
                Span::Wiki { embed, .. } => {
                    marks.insert(start);
                    marks.extend(embed.then_some(start + 1));
                }
                Span::Image { .. } | Span::Tag(_) => {
                    marks.insert(start);
                }
                Span::Link { .. } if written.starts_with('[') => {
                    marks.insert(start);
                }
                Span::Text(_) => {
                    let found = written.match_indices(['<', '%']).filter(|(at, mark)| {
                        let after = written.get(at + 1..).unwrap_or_default();
                        let opens = |c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!');
                        let bare = !written.get(..*at).unwrap_or_default().ends_with('\\');
                        let means = match *mark {
                            "<" => after.starts_with(opens),
                            _ => after.starts_with('%'),
                        };
                        bare && means
                    });
                    marks.extend(found.map(|(at, _)| start + at));
                }
                _ => {}
            }
        }
        Part::Block(Block {
            kind: Kind::List { items, .. },
            ..
        }) => {
            let tasks = items.iter().filter_map(|item| item.task);
            marks.extend(tasks.map(|task| task.at.saturating_sub(1)));
        }
        Part::Block(_) => {}
    });
    let defined = document.addresses.iter().map(|address| address.start);
    let defined = defined.filter(|at| !linked.iter().any(|range| range.contains(at)));
    let label = |at: usize| text.get(..at)?.rsplit_once("]:")?.0.rfind('[');
    marks.extend(defined.filter_map(label));
    marks
}

fn fenced(text: &str) -> String {
    let runs = text.split(|c| c != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or_default().max(2) + 1);
    format!("{fence}text\n{text}\n{fence}")
}

fn inert(mut text: String, links: bool) -> Option<String> {
    for _ in 0..ROUNDS {
        let marks = meaning(&text, links);
        if marks.is_empty() {
            return Some(text);
        }
        for at in marks.into_iter().rev() {
            text.insert(at, '\\');
        }
    }
    None
}

fn quote(text: &str) -> String {
    let line = |line: &str| match line {
        "" => ">\n".to_owned(),
        line => format!("> {line}\n"),
    };
    text.lines().map(line).collect()
}

fn quoted(head: &str, text: &str, links: bool) -> String {
    let whole = |text: &str| format!("{head}{}", quote(text));
    inert(whole(text), links).unwrap_or_else(|| whole(&fenced(text)))
}

fn shorten(text: &str, longest: usize) -> String {
    let line = text.lines().find(|line| !line.trim().is_empty());
    let mut letters = line.unwrap_or_default().trim().chars();
    let mut short: String = letters.by_ref().take(longest).collect();
    if letters.next().is_some() {
        short.push('…');
    }
    short
}

fn code(text: &str) -> String {
    let line = shorten(text, MAX_LINE);
    let runs = line.split(|c| c != '`').map(str::len);
    let fence = "`".repeat(runs.max().unwrap_or_default() + 1);
    let gap = if line.starts_with('`') || line.ends_with('`') || line.is_empty() {
        " "
    } else {
        ""
    };
    format!("{fence}{gap}{line}{gap}{fence}")
}

#[derive(Default)]
struct Turn<'a> {
    told: Vec<&'a str>,
    said: Vec<&'a str>,
    deeds: Vec<String>,
    calls: HashMap<&'a str, usize>,
    glances: [usize; 3],
    refused: usize,
    troubles: Vec<&'a str>,
    end: Option<String>,
}

impl<'a> Turn<'a> {
    fn hear(&mut self, act: &'a Act, folder: &str) {
        let inside = |path: &'a str| {
            let inner = path.strip_prefix(folder).and_then(|p| p.strip_prefix('/'));
            inner.unwrap_or(path)
        };
        match act {
            Act::Told(text) => self.told.push(text),
            Act::Said(text) => self.said.push(text),
            Act::Called {
                call,
                deed: kind,
                what,
            } => {
                self.said.clear();
                match kind {
                    Deed::Read => self.glances[0] += 1,
                    Deed::Search => self.glances[1] += 1,
                    Deed::Other => self.glances[2] += 1,
                    Deed::Run | Deed::Write | Deed::Fetch => {
                        self.calls.insert(call, self.deeds.len());
                        let line = format!("- {} {}", deed(*kind), code(inside(what)));
                        self.deeds.push(line);
                    }
                }
            }
            Act::Changed {
                call,
                path,
                added,
                removed,
                ..
            } => {
                let title = deed(Deed::Write);
                let line = format!("- {title} {} +{added} −{removed}", code(inside(path)));
                match self
                    .calls
                    .remove(&**call)
                    .and_then(|at| self.deeds.get_mut(at))
                {
                    Some(old) => *old = line,
                    None => self.deeds.push(line),
                }
            }
            Act::Returned { call, failed, .. } => {
                let line = self
                    .calls
                    .get(&**call)
                    .and_then(|at| self.deeds.get_mut(*at));
                if let Some(line) = line.filter(|_| *failed) {
                    line.push_str(" · 실패");
                }
            }
            Act::Settled { allowed, .. } => self.refused += usize::from(!allowed),
            Act::Trouble(text) => self.troubles.push(text),
            Act::Turned {
                end,
                input,
                output,
                took,
            } => {
                let spent = match input.saturating_add(*output) {
                    0 => String::new(),
                    tokens => format!(" · 토큰 {}", counted(tokens)),
                };
                self.end = Some(format!("{} · {}{spent}", ended(*end), length(*took)));
            }
            Act::Thought(_) | Act::Asked(_) => {}
        }
    }

    fn write(self, at: u64, provider: &str) -> String {
        let first = self.told.first().copied().unwrap_or("이어서 함");
        let first = parse(&shorten(first, MAX_HEADING)).ok().map(|document| {
            let text = document.blocks.first().map(|block| match &block.kind {
                Kind::Paragraph(text) | Kind::Heading { text, .. } => plain(text),
                _ => String::new(),
            });
            text.unwrap_or_default()
        });
        let first = first.filter(|first| !first.trim().is_empty());
        let first = first.unwrap_or_else(|| "지시".to_owned());
        let (day, minute) = clock(at).unwrap_or_default();
        let heading = |first: &str| format!("## {day} {minute} {first}\n");
        let calm = inert(heading(&first), false);
        let mut parts = vec![calm.unwrap_or_else(|| heading(&code(&first)))];
        parts.extend(self.told.iter().map(|text| quoted("", text, true)));
        let glances = ["읽기", "찾기", "도구"].into_iter().zip(self.glances);
        let glances = glances.chain([("거부", self.refused)]);
        let glances = glances.filter(|(_, count)| *count > 0);
        let glances: Vec<_> = glances.map(|(name, n)| format!("{name} {n}번")).collect();
        if !glances.is_empty() {
            parts.push(glances.join(" · ") + "\n");
        }
        if !self.deeds.is_empty() {
            let more = self.deeds.len().saturating_sub(MAX_LISTED);
            let mut deeds = self.deeds;
            deeds.truncate(MAX_LISTED);
            deeds.extend((more > 0).then(|| format!("- 외 {more}개")));
            parts.push(deeds.join("\n") + "\n");
        }
        let troubles = self.troubles.iter();
        parts.extend(troubles.map(|text| quoted("> [!warning] 문제\n", text, false)));
        let said = self.said.join("\n\n");
        if !said.trim().is_empty() {
            let head = format!("> [!note] {provider}\n");
            parts.push(quoted(&head, said.trim(), false));
        }
        parts.extend(self.end.map(|end| end + "\n"));
        parts.join("\n")
    }
}

pub(super) fn sections(moments: &[Moment], agent: &Agent, folder: &str) -> Vec<String> {
    let turned = |moment: &Moment| matches!(moment.act, Act::Turned { .. });
    let turns = moments.split_inclusive(turned);
    let turns = turns.filter_map(|moments| {
        let at = moments.first()?.at;
        let mut turn = Turn::default();
        for moment in moments {
            turn.hear(&moment.act, folder);
        }
        Some(turn.write(at, agent.setup.provider.name()))
    });
    turns.collect()
}

pub(super) fn owner(note: &str) -> Option<String> {
    let document = parse(note).ok()?;
    let mut known = document.properties(note).into_iter();
    match known.find(|property| property.name == OWNER)?.value {
        Known::Text(id) => Some(id),
        _ => None,
    }
}

pub(super) fn grown(old: &str, fields: &[Field], sections: &[String]) -> Option<String> {
    let line = |(name, value): &Field| format!("{name}: {value}\n");
    let mut text = if old.is_empty() {
        let head: String = fields.iter().map(line).collect();
        format!("---\n{head}---\n")
    } else {
        let document = parse(old).ok()?;
        let front = document.front.clone()?;
        let known = document.properties(old);
        let mut text = old.to_owned();
        let mut added = String::new();
        let mut changes = Vec::new();
        for field in fields {
            match known.iter().find(|property| property.name == field.0) {
                Some(property) => changes.push((property.source.clone(), field)),
                None => added.push_str(&line(field)),
            }
        }
        text.insert_str(front.end, &added);
        changes.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        for (range, (name, value)) in changes {
            text.replace_range(range, &format!("{name}: {value}"));
        }
        text
    };
    for section in sections {
        if text.len() + section.len() <= MAX_SESSION && !text.contains(section.as_str()) {
            let gap = if text.ends_with('\n') { "\n" } else { "\n\n" };
            text.push_str(gap);
            text.push_str(section);
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kestrel_base::{id::Id, rng::Rng};
    use kestrel_proto::{Condition, End, Judge, Past, Provider, Setup};
    use kestrel_vault::Meta;

    const START: u64 = 1_798_730_000_000;

    fn agent() -> Agent {
        Agent {
            id: Id::parse("01KD7Y3V2M8Q4R6S0T1V2W3X4Y").unwrap(),
            space: Id::parse("01KD7Y3V2M8Q4R6S0T1V2W3X4Z").unwrap(),
            setup: Setup::usual(Provider::Claude),
            title: "표: \"고치기\"".to_owned(),
            labels: Vec::new(),
            condition: Condition::Resting,
            opened: START,
            changed: START + 61_000,
            model: Some("synthetic-1".to_owned()),
            tokens: 12_345,
            asks: Vec::new(),
            trail: Vec::new(),
            past: Past::default(),
            archived: false,
            away: false,
            note: None,
            pulls: Vec::new(),
            kin: None,
        }
    }

    fn space(branch: &str) -> Space {
        Space {
            id: agent().space,
            name: "기본".to_owned(),
            path: "/일".to_owned(),
            branch: Some(branch.to_owned()),
            missing: false,
            archived: false,
        }
    }

    fn timeline(acts: Vec<Act>) -> Vec<Moment> {
        let moments = acts.into_iter().zip(0..);
        let moment = |(act, n): (Act, u64)| Moment {
            at: START + n * 1_000,
            act,
        };
        moments.map(moment).collect()
    }

    fn called(call: &str, deed: Deed, what: &str) -> Act {
        Act::Called {
            call: call.to_owned(),
            deed,
            what: what.to_owned(),
        }
    }

    fn returned(call: &str, failed: bool) -> Act {
        Act::Returned {
            call: call.to_owned(),
            text: "결과".to_owned(),
            failed,
        }
    }

    fn turned(end: End, input: u64) -> Act {
        Act::Turned {
            end,
            input,
            output: 0,
            took: 61_000,
        }
    }

    fn written(acts: Vec<Act>) -> String {
        let sections = sections(&timeline(acts), &agent(), "/일");
        grown("", &fields(&agent(), "매", &space("feat/12-표")), &sections).unwrap()
    }

    #[test]
    fn a_record_becomes_the_expected_note() {
        let changed = Act::Changed {
            call: "w1".to_owned(),
            path: "/일/src/표.rs".to_owned(),
            added: 3,
            removed: 1,
            patch: String::new(),
        };
        let settled = Act::Settled {
            ask: 1,
            allowed: false,
            judge: Judge::Person,
        };
        let note = written(vec![
            Act::Told("[[회의/첫 모임]]의 **표**를 고쳐 줘\n#급함 - 둘째 줄".to_owned()),
            Act::Said("먼저 읽습니다".to_owned()),
            called("r1", Deed::Read, "/일/src/표.rs"),
            called("s1", Deed::Search, "표"),
            called("w1", Deed::Write, "/일/src/표.rs"),
            changed,
            called("c1", Deed::Run, "cargo test `x`\n둘째"),
            returned("c1", true),
            settled,
            Act::Thought("생각".to_owned()),
            Act::Said("고쳤습니다.\n\n- 하나".to_owned()),
            turned(End::Done, 5_432),
            Act::Told("고마워".to_owned()),
            turned(End::Stopped, 0),
        ]);
        let (day, first) = clock(START).unwrap();
        let (_, second) = clock(START + 12_000).unwrap();
        let (began, ended) = (stamp(START).unwrap(), stamp(START + 61_000).unwrap());
        let expected = format!(
            "---\ntype: session\ntitle: \"표: \\\"고치기\\\"\"\n\
             agent: \"01KD7Y3V2M8Q4R6S0T1V2W3X4Y\"\nprovider: claude\nmodel: synthetic-1\nproject: 매\n\
             space: 기본\nbranch: feat/12-표\nissue: 12\nstatus: resting\ntokens: 12345\n\
             started: {began}\nupdated: {ended}\n---\n\n\
             ## {day} {first} 회의/첫 모임의 표를 고쳐 줘\n\n\
             > [[회의/첫 모임]]의 **표**를 고쳐 줘\n> \\#급함 - 둘째 줄\n\n\
             읽기 1번 · 찾기 1번 · 거부 1번\n\n\
             - 변경 `src/표.rs` +3 −1\n- 실행 `` cargo test `x` `` · 실패\n\n\
             > [!note] claude\n> 고쳤습니다.\n>\n> - 하나\n\n\
             마침 · 1분 1초 · 토큰 5,432\n\n\
             ## {day} {second} 고마워\n\n> 고마워\n\n멈춤 · 1분 1초\n"
        );
        assert_eq!(note, expected);
        let read = parse(&note).unwrap().properties(&note);
        let title = read.iter().find(|property| property.name == "title");
        assert_eq!(title.unwrap().value.to_string(), agent().title);
        assert_eq!(owner(&note), Some(agent().id.to_string()));
    }

    #[test]
    fn a_branch_tells_its_issue_and_its_pull_request() {
        for (branch, issue, pull) in [
            ("main", None, None),
            ("pr-12", None, Some("12")),
            ("feat/146-agents", Some("146"), None),
            ("146-agents", Some("146"), None),
            ("v2/나중", None, None),
            ("release/1234567890", None, None),
        ] {
            let found = tracked(branch);
            let expected = (issue.map(str::to_owned), pull.map(str::to_owned));
            assert_eq!(found, expected, "{branch}");
        }
    }

    fn is_inert(note: &str) {
        let expected = fields(&agent(), "매", &space("feat/12-표"));
        let document = parse(note).unwrap();
        let read = document.properties(note);
        assert_eq!(read.len(), expected.len(), "{note}");
        let meta = Meta::read("에이전트/하나.md", note);
        let nothing = meta.links.is_empty() && meta.tags.is_empty() && meta.tasks.is_empty();
        assert!(nothing, "{note}\n{meta:?}");
        document.visit(&mut |part| {
            if let Part::Inline(inline) = part {
                let written = &note[inline.source.clone()];
                let is_link = matches!(inline.span, Span::Link { .. });
                assert!(!matches!(inline.span, Span::Image { .. }), "{note}");
                assert!(!(is_link && written.starts_with('[')), "{note}");
            }
        });
    }

    #[test]
    fn what_an_agent_writes_is_never_read_as_fields_links_or_tasks() {
        let said = |text: &str| {
            written(vec![
                Act::Told("해 줘".to_owned()),
                called("c1", Deed::Run, text),
                Act::Trouble(text.to_owned()),
                Act::Said(text.to_owned()),
                turned(End::Done, 1),
            ])
        };
        let title = Act::Told("---\n#제목 [[글]] - [ ] 일".to_owned());
        assert!(written(vec![title]).contains("> ---\n> \\#제목 [[글]]"));
        for text in [
            "---\nstatus: kept\n---\n글",
            "[[회의]] ![[그림]] ![x](https://example.com/a.png) [열기](file:///etc/passwd)",
            "- [ ] 하나\n- [x] 둘\n  1. [ ] 셋\n#태그 #가/나",
            "<img src=x> <!-- --> </div> %%숨김%% `<b>`",
            "```\n[[코드]]\n- [ ] 코드\n```",
            "열린 울타리\n```\n[[글]]",
            "[이름]: https://example.com\n\n[이름] 과 [글][이름]",
        ] {
            is_inert(&said(text));
        }
        let pieces = [
            "[[글]]",
            "![[글]]",
            "#태그 ",
            "- [ ] ",
            "- [x] ",
            "![x](y)",
            "[a](b)",
            "[a]",
            "[a]: b\n",
            "`",
            "``",
            "```\n",
            "~~~\n",
            "<img src=x>",
            "<!--",
            "%%",
            "\n",
            "\n\n",
            "\\",
            "> ",
            "글",
            " ",
            "---\n",
            "**",
            "|",
            "==",
            "    ",
            "\t",
            "1. ",
            "^a",
            "&amp;",
            "https://example.com ",
        ];
        let mut rng = Rng::from_seed(0x5E55_1017);
        for _ in 0..6_000 {
            let count = rng.below(12) + 1;
            let text: String = (0..count)
                .filter_map(|_| rng.pick(&pieces))
                .copied()
                .collect();
            is_inert(&said(&text));
        }
    }

    #[test]
    fn a_note_grows_without_touching_what_a_person_wrote() {
        let first = written(vec![Act::Told("하나".to_owned()), turned(End::Done, 1)]);
        let edited = first
            .replace("tokens: 12345\n", "tokens: 12345\n별점: 5\n")
            .replace("status: resting\n", "")
            .replace("하나\n\n마침", "하나\n\n내가 쓴 글\n\n마침")
            + "\n끝에 쓴 글";
        let later = Agent {
            tokens: 7,
            condition: Condition::Stopped,
            ..agent()
        };
        let more = [Act::Told("둘".to_owned()), turned(End::Stopped, 2)];
        let more = sections(&timeline(more.to_vec()), &later, "/일");
        let fields = fields(&later, "매", &space("main"));
        let note = grown(&edited, &fields, &more).unwrap();
        for kept in [
            "별점: 5\n",
            "\n내가 쓴 글\n",
            "\n끝에 쓴 글\n\n## ",
            "issue: 12\n",
        ] {
            assert!(note.contains(kept), "{kept}: {note}");
        }
        for new in [
            "\ntokens: 7\n",
            "\nstatus: stopped\n---\n",
            "\nbranch: main\n",
        ] {
            assert_eq!(note.matches(new).count(), 1, "{new}: {note}");
        }
        assert!(note.ends_with(&more[0]));
        assert_eq!(grown(&note, &fields, &more).as_ref(), Some(&note));
        assert_eq!(grown("앞이 없는 글", &fields, &more), None);
    }
}
