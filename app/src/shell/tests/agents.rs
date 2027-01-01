use super::super::flow::Kind;
use super::projects::{Tied, project};
use super::terminals::double_click;
use super::*;
use crate::link::{Happening, Tie};
use crate::shell::commands::{
    CAP, CHOOSE, CLOSE_TAB, HALT, NEW_AGENT, SEND, SHELVE, SHOW_ASK, TOGGLE_CONTEXT, UNSHELVE,
};
use kestrel_base::id::Id as Key;
use kestrel_proto::{
    Act, Agent, Ask, Call, Checkup, Condition, Deed, End, Judge, Model, Moment, Overview, Past,
    Project, Provider, Refusal, Reply, Setup, Timeline,
};
use kestrel_ui::{ScrollPhase, ScrollUnit, WheelEvent};
use std::slice::from_ref;
use std::time::Duration;

const START: u64 = 1_700_000_000_000;
const CALM: Duration = Duration::from_millis(520);

pub(super) fn agent(project: &Project, title: &str) -> Agent {
    Agent {
        id: Key::new().unwrap(),
        space: project.spaces[0].id,
        setup: Setup::usual(Provider::Claude),
        title: title.to_owned(),
        labels: Vec::new(),
        condition: Condition::Working,
        opened: START,
        changed: START + 60_000,
        model: Some("claude-sonnet-5".to_owned()),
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

fn ask(id: u64, what: &str, detail: &str) -> Ask {
    Ask {
        id,
        at: START + id,
        deed: Deed::Run,
        what: what.to_owned(),
        detail: detail.to_owned(),
        cut: false,
    }
}

pub(super) fn overview(project: &Project, agents: &[Agent]) -> Happening {
    checked(project, agents, &[])
}

fn checked(project: &Project, agents: &[Agent], checkups: &[Checkup]) -> Happening {
    Happening::Overview(Overview {
        projects: vec![project.clone()],
        agents: agents.to_vec(),
        checkups: checkups.to_vec(),
        ..Overview::default()
    })
}

#[test]
fn a_tool_that_is_signed_out_is_entered_by_choosing_it() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, NEW_AGENT);
    let codex = |signed_out: bool, trouble: Option<&str>| Checkup {
        signed_out,
        ..checkup(Provider::Codex, &[], trouble)
    };
    let seen = |tied: &mut Tied, checkup: Checkup| {
        tied.happen([checked(&hawk, &[], from_ref(&checkup))]);
        tied.asks();
    };
    seen(&mut tied, codex(true, None));
    command(&mut tied.shell, CHOOSE);
    let rows = tied.sees(Area::Results);
    let row = "고르면 브라우저에서 로그인합니다|codex · 기본 모델";
    assert!(rows.contains(row), "{rows}");
    typed(&mut tied.shell, "codex");
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    let provider = Provider::Codex;
    assert_eq!(tied.asks(), [Call::SignIn { provider }]);
    let shown = tied.sees(Area::Feed);
    assert!(shown.contains("codex에게 일을 시킵니다"), "{shown}");
    assert!(shown.contains("도구를 다시 고르면"), "{shown}");
    seen(&mut tied, codex(true, Some("기다리는 중")));
    assert!(tied.sees(Area::Feed).contains("codex: 기다리는 중"));
    typed(&mut tied.shell, "해 줘");
    command(&mut tied.shell, SEND);
    assert_eq!(tied.asks(), []);
    let (tone, why) = told(&tied);
    assert!(tone == Role::Danger && why.contains("codex에 로그인한 뒤에"));
    seen(&mut tied, codex(false, None));
    assert!(!tied.sees(Area::Feed).contains("codex:"));
    command(&mut tied.shell, SEND);
    let asks = tied.asks();
    let [Call::Run { setup, text, .. }] = &asks[..] else {
        panic!("{asks:?}");
    };
    assert_eq!((setup, &**text), (&Setup::usual(provider), "해 줘"));
}

fn checkup(provider: Provider, models: &[(&str, &str)], trouble: Option<&str>) -> Checkup {
    let models = models.iter().map(|(id, name)| Model {
        id: (*id).to_owned(),
        name: (*name).to_owned(),
    });
    Checkup {
        provider,
        path: Some("/합성".to_owned()),
        version: trouble.is_none().then(|| "1.2.3".to_owned()),
        models: models.collect(),
        trouble: trouble.map(str::to_owned),
        signed_out: false,
    }
}

fn acts<const N: usize>(first: u64, acts: [Act; N]) -> Timeline {
    let moments = acts.map(|act| Moment { at: START, act });
    let moments = moments.to_vec();
    Timeline { first, moments }
}

pub(super) fn told(tied: &Tied) -> (Role, String) {
    tied.shell.notice.clone().unwrap()
}

pub(super) fn middle(tied: &Tied, area: Area) -> (f64, f64) {
    let window = tied.shell.size.get().unwrap();
    let regions = tied.shell.regions(&tied.shell.panes, window).unwrap();
    let place = regions.get(area);
    (place.x() + place.w() / 2.0, place.y() + place.h() / 2.0)
}

pub(super) fn touch(tied: &mut Tied, area: Area, kind: PointerKind, by_hand: bool) {
    let (x, y) = middle(tied, area);
    tied.shell.touched(by_hand);
    point(&mut tied.shell, kind, x, y);
    tied.shell.touched(false);
}

pub(super) fn push(tied: &mut Tied, area: Area) {
    touch(tied, area, PointerKind::Down, true);
    touch(tied, area, PointerKind::Up, true);
}

fn waiting(asks: Vec<Ask>) -> (Tied, Project, Agent) {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let mut worker = agent(&hawk, "시험 고치기");
    tied.happen([overview(&hawk, from_ref(&worker))]);
    worker.asks = asks;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    tied.asks();
    (tied, hawk, worker)
}

#[test]
fn an_agent_is_given_work_in_a_tab_of_its_own() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    assert!(tied.can(NEW_AGENT) && !tied.can(SEND));
    assert_eq!(tied.sees(Area::AgentButton), "새 에이전트  ⌘T");
    click(&mut tied.shell, Area::AgentButton, 10.0);
    assert_eq!(tied.asks(), [Call::Check]);
    assert_eq!(tied.sees(Area::Tabs), "흐름|새 에이전트");
    assert!(tied.sees(Area::Feed).contains("허용을 묻습니다"));
    command(&mut tied.shell, SEND);
    assert_eq!(told(&tied).1, "보낼 지시를 적으세요");
    typed(&mut tied.shell, "시험을 고쳐 줘");
    command(&mut tied.shell, SEND);
    let run = Call::Run {
        space: hawk.spaces[0].id,
        setup: Setup::usual(Provider::Claude),
        text: "시험을 고쳐 줘".to_owned(),
        attached: Vec::new(),
    };
    assert_eq!(tied.asks(), from_ref(&run));
    assert_eq!(tied.sees(Area::Foot), "보내는 중");
    command(&mut tied.shell, SEND);
    assert!(tied.asks().is_empty());
    tied.happen([Happening::Answer(run.clone(), Err(Refusal::Uninstalled))]);
    assert!(told(&tied).1.starts_with("그 도구를 찾을 수 없습니다"));
    assert_eq!(tied.sees(Area::Composer), "시험을 고쳐 줘");
    command(&mut tied.shell, SEND);
    tied.asks();
    let worker = agent(&hawk, "시험을 고쳐 줘");
    let id = worker.id;
    let added = Happening::Answer(run, Ok(Reply::Added(id)));
    tied.happen([overview(&hawk, from_ref(&worker)), added]);
    assert_eq!(tied.sees(Area::Tabs), "흐름|시험을 고쳐 줘");
    assert_eq!(tied.shell.tree.selected(), tied.shell.projects.id(id));
    assert_eq!(tied.asks(), [Call::Follow { id }]);
    assert_eq!(tied.sees(Area::Composer), "시킬 일을 적으세요");
    assert_eq!(tied.sees(Area::Foot), "일하는 중");
    let about = tied.sees(Area::Summary);
    assert!(
        about.contains("claude · claude-sonnet-5|방식: 묻고 하기|상태: 일하는 중|토큰: 12,345"),
        "{about}"
    );
    typed(&mut tied.shell, "커밋은 하지 마");
    command(&mut tied.shell, SEND);
    let text = "커밋은 하지 마".to_owned();
    let say = Call::Say {
        id,
        text,
        attached: Vec::new(),
    };
    assert_eq!(tied.asks(), from_ref(&say));
    tied.happen([Happening::Answer(say, Ok(Reply::Done))]);
    assert_eq!(tied.sees(Area::Composer), "시킬 일을 적으세요");
    command(&mut tied.shell, HALT);
    assert_eq!(tied.asks(), [Call::Halt { id }]);
}

#[test]
fn an_unsent_instruction_survives_closing_its_tab() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, NEW_AGENT);
    typed(&mut tied.shell, "나중에");
    command(&mut tied.shell, CLOSE_TAB);
    assert!(!tied.sees(Area::Tabs).contains("새 에이전트"));
    command(&mut tied.shell, NEW_AGENT);
    assert_eq!(tied.sees(Area::Composer), "나중에");
}

#[test]
fn what_an_agent_does_appears_as_it_happens() {
    let (mut tied, _, worker) = waiting(Vec::new());
    let id = worker.id;
    press_text(&mut tied.shell, Area::Tree, "시험 고치기");
    assert_eq!(tied.asks(), [Call::Follow { id }]);
    assert_eq!(tied.sees(Area::Tabs), "흐름|시험 고치기");
    let call = || "c1".to_owned();
    let called = Act::Called {
        call: call(),
        deed: Deed::Run,
        what: "cargo test".to_owned(),
    };
    let first = acts(0, [Act::Told("고쳐 줘".to_owned()), called]);
    let first = Happening::Answer(Call::Follow { id }, Ok(Reply::Timeline(first)));
    tied.happen([first]);
    assert_eq!(tied.sees(Area::Feed), "고쳐 줘|실행|cargo test");
    let returned = Act::Returned {
        call: call(),
        text: "하나\n둘".to_owned(),
        failed: false,
    };
    let more = acts(2, [returned, Act::Said("모두 **통과**했습니다".to_owned())]);
    tied.happen([Happening::Moments(id, more.clone())]);
    let seen = tied.sees(Area::Feed);
    assert!(seen.contains("cargo test|2줄|모두"), "{seen}");
    tied.happen([Happening::Moments(id, more)]);
    assert_eq!(tied.sees(Area::Feed), seen);
    assert!(!seen.contains("하나"));
    press_text(&mut tied.shell, Area::Feed, "cargo test");
    assert!(tied.sees(Area::Feed).contains("하나|둘"));
    let refused = [
        Act::Called {
            call: call(),
            deed: Deed::Run,
            what: "git\u{a0}push\nrm\u{a0}-r".to_owned(),
        },
        Act::Returned {
            call: call(),
            text: String::new(),
            failed: true,
        },
        Act::Called {
            call: call(),
            deed: Deed::Read,
            what: "사진.png".to_owned(),
        },
        Act::Returned {
            call: call(),
            text: String::new(),
            failed: false,
        },
    ];
    tied.happen([Happening::Moments(id, acts(4, refused))]);
    assert!(tied.sees(Area::Feed).contains("사진.png|끝"));
    assert!(tied.sees(Area::Feed).contains("git<U+00A0>push …|중단됨"));
    press_text(&mut tied.shell, Area::Feed, "git<U+00A0>push …");
    assert!(tied.sees(Area::Feed).contains("|rm<U+00A0>-r"));
    let late = acts(9, [Act::Said("늦음".to_owned())]);
    tied.happen([Happening::Moments(id, late)]);
    assert_eq!(tied.asks(), [Call::Follow { id }]);
    tied.happen([Happening::Tie(Tie::Joined)]);
    assert_eq!(tied.asks(), [Call::Follow { id }]);
}

#[test]
fn only_a_hand_allows_and_only_after_everything_was_seen() {
    let long = "줄\n".repeat(200);
    let (mut tied, hawk, mut worker) = waiting(vec![ask(1, "git push", &long)]);
    let id = worker.id;
    assert!(tied.sees(Area::Ask).contains("허용 요청 1"));
    let is_dim = |tied: &Tied| {
        let window = tied.shell.size.get().unwrap();
        let list = tied.shell.frame(window, false, &Fixed).unwrap();
        let mut inks = list.commands().iter().filter_map(|command| match command {
            Command::Text { text, color, .. } if text == "허용" => Some(*color),
            _ => None,
        });
        inks.next().unwrap() == Theme::new(Mode::Light).color(Role::Muted)
    };
    assert!(is_dim(&tied));
    std::thread::sleep(CALM);
    push(&mut tied, Area::Allow);
    assert!(
        told(&tied).1.starts_with("끝까지 내려"),
        "{:?}",
        told(&tied)
    );
    let (x, y) = middle(&tied, Area::AskText);
    let (at, still) = (Point::new(x, y).unwrap(), ScrollPhase::default());
    let wheel = WheelEvent::new(at, 0.0, -100_000.0, ScrollUnit::Points, still, still);
    send(&mut tied.shell, Event::Wheel(wheel.unwrap()));
    assert!(!is_dim(&tied));
    for (down, up) in [(false, false), (false, true), (true, false)] {
        touch(&mut tied, Area::Allow, PointerKind::Down, down);
        touch(&mut tied, Area::Allow, PointerKind::Up, up);
        assert!(told(&tied).1.starts_with("마우스나 키보드로 직접"));
    }
    tied.shell.place_focus(Area::Allow, &Fixed).unwrap();
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert!(told(&tied).1.starts_with("마우스나 키보드로 직접"));
    assert!(tied.asks().is_empty());
    let settle = |ask, allowed| Call::Settle { id, ask, allowed };
    tied.shell.touched(true);
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    tied.shell.touched(false);
    assert_eq!(tied.asks(), [settle(1, true)]);
    touch(&mut tied, Area::Allow, PointerKind::Down, true);
    worker.asks = vec![ask(2, "rm -r target", "")];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    touch(&mut tied, Area::Allow, PointerKind::Up, true);
    assert!(tied.asks().is_empty());
    push(&mut tied, Area::Allow);
    assert!(told(&tied).1.starts_with("방금 나타난 요청"));
    assert!(tied.asks().is_empty());
    push(&mut tied, Area::Refuse);
    assert_eq!(tied.asks(), [settle(2, false)]);
    worker.asks = vec![Ask {
        cut: true,
        ..ask(3, "echo", "")
    }];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    std::thread::sleep(CALM);
    push(&mut tied, Area::Allow);
    assert!(told(&tied).1.starts_with("너무 길어"));
    assert!(tied.asks().is_empty());
}

#[test]
fn the_next_request_starts_unread_and_unfocused() {
    let (mut tied, hawk, mut worker) = waiting(vec![ask(1, "git push", "")]);
    tied.shell.place_focus(Area::Allow, &Fixed).unwrap();
    worker.asks = vec![ask(2, "rm -r target", "")];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(tied.shell.focus, Area::AskText);
    command(&mut tied.shell, TOGGLE_CONTEXT);
    worker.asks = vec![ask(3, "a\u{202e}b\u{1b}[8m", "")];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    std::thread::sleep(CALM);
    command(&mut tied.shell, SHOW_ASK);
    let seen = tied.sees(Area::AskText);
    assert!(!seen.contains(['\u{202e}', '\u{1b}']), "{seen:?}");
    assert!(
        seen.contains("<U+202E>") && seen.contains("<U+001B>"),
        "{seen:?}"
    );
    push(&mut tied, Area::Allow);
    assert!(told(&tied).1.starts_with("방금 나타난 요청"));
    assert!(tied.asks().is_empty());
}

#[test]
fn a_request_hides_nothing_and_comes_before_all_else() {
    let detail = "+ 끝\u{200b}\r\n+\u{3164}\u{e0041}";
    let asked = ask(1, "rm\u{a0}-r 합성", detail);
    let (mut tied, _, worker) = waiting(vec![asked.clone()]);
    let id = worker.id;
    press_text(&mut tied.shell, Area::Tree, "시험 고치기");
    let flood = |_| Act::Said("\u{1}".repeat(60_000));
    let flood = acts(0, [0; 12].map(flood));
    tied.happen([Happening::Answer(
        Call::Follow { id },
        Ok(Reply::Timeline(flood)),
    )]);
    assert!(tied.sees(Area::Feed).contains("<U+0001>"));
    let shown = "rm<U+00A0>-r 합성+ 끝<U+200B><U+000D>+<U+3164><U+E0041>";
    assert_eq!(tied.sees(Area::AskText).replace('|', ""), shown);
    tied.happen([Happening::Moments(id, acts(12, [Act::Asked(asked)]))]);
    let seen = tied.sees(Area::Feed).replace('|', "");
    assert!(seen.contains(shown), "{seen}");
    assert_eq!(seen.matches("rm<U+00A0>-r").count(), 2, "{seen}");
}

#[test]
fn the_signs_of_a_change_stand_apart_from_its_text() {
    let long = "길다 ".repeat(40);
    let write = Ask {
        deed: Deed::Write,
        ..ask(1, "노트.md", &format!("-짧다\n+{long}\n 그대로\n@@"))
    };
    let (tied, ..) = waiting(vec![write]);
    let window = tied.shell.size.get().unwrap();
    let regions = tied.shell.regions(&tied.shell.panes, window).unwrap();
    let place = regions.get(Area::AskText);
    let list = tied.shell.frame(window, false, &Fixed).unwrap();
    let texts = list.commands().iter().filter_map(|command| match command {
        Command::Text { text, origin, .. } if place.contains(*origin) => {
            Some((text.trim(), origin.x()))
        }
        _ => None,
    });
    let texts: Vec<_> = texts.filter(|(text, _)| !text.is_empty()).collect();
    let left = texts[0].1;
    let signs = texts.iter().filter(|(text, _)| ["+", "-"].contains(text));
    assert!(signs.clone().all(|(_, x)| *x == left));
    assert_eq!((texts[0].0, signs.count()), ("노트.md", 2));
    let rest = texts.iter().skip(1);
    let mut rest = rest.filter(|(text, _)| !["+", "-"].contains(text));
    assert!(rest.clone().count() > 5);
    assert!(rest.all(|(_, x)| *x == left + 14.0), "{texts:?}");
}

#[test]
fn everything_that_went_between_is_counted_in_the_flow() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let mut worker = agent(&hawk, "시험 고치기");
    let ran = |call: &str, what: &str| Act::Called {
        call: call.to_owned(),
        deed: Deed::Run,
        what: what.to_owned(),
    };
    let returned = |call: &str, text: &str, failed| Act::Returned {
        call: call.to_owned(),
        text: text.to_owned(),
        failed,
    };
    let settled = Act::Settled {
        ask: 1,
        allowed: false,
        judge: Judge::Person,
    };
    let turned = Act::Turned {
        end: End::Done,
        input: 0,
        output: 0,
        took: 65_000,
    };
    let acts = [
        Act::Told("시험을 고쳐 줘".to_owned()),
        ran("c1", "cargo test"),
        returned("c1", "1 failed", true),
        Act::Asked(ask(1, "git push", "")),
        settled,
        turned,
        Act::Told("다시 해 줘".to_owned()),
        ran("c1", "cargo check"),
    ];
    let trail = (1..).zip(acts).map(|(at, act)| {
        let at = START + at * 60_000;
        Moment { at, act }
    });
    worker.trail = trail.collect();
    (worker.past.told, worker.past.called) = (3, 1_200);
    let mut other = agent(&hawk, "읽기만 하는 일");
    let act = Act::Settled {
        ask: 9,
        allowed: true,
        judge: Judge::Person,
    };
    other.trail = vec![Moment { at: START, act }];
    tied.happen([overview(&hawk, &[worker.clone(), other])]);
    command(&mut tied.shell, SHOW_FLOW);
    let summary = &tied.shell.flow.as_ref().unwrap().summary;
    assert_eq!(summary.list, "명령 기록 1,212건");
    let page = tied.sees(Area::Page);
    assert!(
        page.contains("셸 1|") && page.contains("1202 명령"),
        "{page}"
    );
    assert!(!page.contains("셸 2"), "{page}");
    assert!(page.ends_with("|1212"), "{page}");
    let seen = tied.sees(Area::Records);
    for row in [
        "시험 고치기 → 셸 1|명령 cargo check|",
        "|지시 다시 해 줘|",
        "|결과 마침 · 1분 5초|",
        "|답 거부함: git push|",
        "|권한 git push|",
        "|답 허용함|",
        "셸 1 → 시험 고치기|출력 1 failed|",
        "|이전 시험 고치기 → 셸 1|명령 1,200건",
    ] {
        assert!(seen.contains(row), "{row} / {seen}");
    }
    assert!(tied.sees(Area::Page).contains("셸 1|시험 고치기"));
    let shell = |tied: &Tied| {
        let id = tied.shell.projects.id(worker.id).unwrap();
        let parts = tied.shell.projects.log().unwrap().parts;
        let part = parts.into_iter().find(|part| part.id == id.0 | 1 << 40);
        part.map(|part| (part.state, part.tone))
    };
    assert_eq!(shell(&tied), Some(("실행 중".to_owned(), Role::Focus)));
    let mut held = worker.clone();
    let asked = ask(2, "cargo check", "");
    held.asks = vec![asked.clone()];
    let at = START + 540_000;
    let act = Act::Asked(asked);
    held.trail.push(Moment { at, act });
    tied.happen([overview(&hawk, from_ref(&held))]);
    assert_eq!(shell(&tied), Some(("허용 대기".to_owned(), Role::Warning)));
    let records = tied.shell.projects.log().unwrap().records;
    let mut records = records.iter().rev();
    let ran = records.find(|one| one.text == "cargo check" && one.kind == Kind::Run);
    assert_eq!(ran.unwrap().tone, Role::Warning);
    held.asks.clear();
    tied.happen([overview(&hawk, from_ref(&held))]);
    assert_eq!(shell(&tied), Some(("실행 중".to_owned(), Role::Focus)));
    tied.happen([overview(&hawk, from_ref(&worker))]);
    double_click(&mut tied, Area::Page, "셸 1");
    assert_eq!(tied.sees(Area::Tabs), "흐름|시험 고치기");
    worker.condition = Condition::Stopped;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(shell(&tied), Some(("끝남".to_owned(), Role::Muted)));
    let done = returned("c1", "", false);
    let at = START + 600_000;
    worker.trail.push(Moment { at, act: done });
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(shell(&tied), Some(("성공".to_owned(), Role::Muted)));
    assert!(tied.sees(Area::Tabs).contains("시험 고치기"));
}

#[test]
fn a_long_name_hides_neither_the_other_one_nor_the_count() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let mut worker = agent(&hawk, "표 모듈에서 빈 칸을 버리는 곳을 찾아 고치기");
    worker.past.called = 1_200;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    command(&mut tied.shell, SHOW_FLOW);
    press_text(&mut tied.shell, Area::Page, "셸 1");
    let told = tied.sees(Area::Summary);
    assert!(
        told.contains("← 표 모듈에서 빈 칸을 버… · 명령 1,200"),
        "{told}"
    );
    let row = "이전 표 모듈에서 빈 칸을 버… → 셸 1|명령 1,200건";
    let rows = tied.sees(Area::Records);
    assert!(rows.contains(row), "{rows}");
    press_text(&mut tied.shell, Area::Page, "1200 명령");
    let told = tied.sees(Area::Summary);
    assert!(told.contains("표 모듈에서 빈 칸을 버… → 셸 1"), "{told}");
}

#[test]
fn a_long_talk_lets_go_of_its_beginning_without_moving() {
    let (mut tied, _, worker) = waiting(Vec::new());
    let id = worker.id;
    press_text(&mut tied.shell, Area::Tree, "시험 고치기");
    let said = |from: u64, to: u64| {
        let act = |at| Act::Said(format!("{at}번째"));
        let moment = |at| Moment {
            at: START,
            act: act(at),
        };
        let moments = (from..to).map(moment).collect();
        Happening::Moments(
            id,
            Timeline {
                first: from,
                moments,
            },
        )
    };
    tied.happen([said(0, 2_000)]);
    assert!(tied.sees(Area::Feed).ends_with("1999번째"));
    let (x, y) = middle(&tied, Area::Feed);
    let (at, still) = (Point::new(x, y).unwrap(), ScrollPhase::default());
    let wheel = WheelEvent::new(at, 0.0, 900.0, ScrollUnit::Points, still, still);
    send(&mut tied.shell, Event::Wheel(wheel.unwrap()));
    show(&tied.shell, 1440.0, 900.0);
    let seen = tied.sees(Area::Feed);
    assert!(!seen.contains("1999번째"));
    tied.happen([said(2_000, 2_001)]);
    assert_eq!(tied.sees(Area::Feed), seen);
    tied.asks();
    tied.happen([said(2_001, 2_002)]);
    assert!(tied.asks().is_empty());
}

#[test]
fn no_command_settles_a_request() {
    let (mut tied, ..) = waiting(vec![ask(1, "git push", "")]);
    std::thread::sleep(CALM);
    tied.shell.touched(true);
    for binding in tied.shell.bindings() {
        command(&mut tied.shell, binding.id);
        let settled = |call: &Call| matches!(call, Call::Settle { .. });
        assert!(!tied.asks().iter().any(settled), "{}", binding.title);
    }
}

#[test]
fn a_waiting_agent_is_seen_wherever_the_user_is() {
    let (mut tied, hawk, mut worker) = waiting(vec![ask(1, "git push", "")]);
    assert_eq!(tied.sees(Area::ToolbarSpace), "에이전트 1 · 허용 대기 1");
    let notice = "허용을 기다립니다(⌘4): 시험 고치기".to_owned();
    assert_eq!(told(&tied), (Role::Warning, notice));
    let rows = tied.sees(Area::Tree);
    assert!(
        rows.contains("시험 고치기") && rows.contains("허용 대기"),
        "{rows}"
    );
    command(&mut tied.shell, SHOW_FLOW);
    assert!(tied.sees(Area::Page).contains("시험 고치기"));
    command(&mut tied.shell, TOGGLE_CONTEXT);
    assert_eq!(tied.sees(Area::Ask), "");
    command(&mut tied.shell, SHOW_ASK);
    assert!(tied.sees(Area::Ask).contains("git push"));
    assert_eq!(tied.shell.focus, Area::AskText);
    worker.asks.clear();
    worker.condition = Condition::Resting;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(told(&tied).1, "일을 마쳤습니다: 시험 고치기");
    assert_eq!(tied.sees(Area::ToolbarSpace), "");
    assert!(!tied.can(SHOW_ASK));
    press_text(&mut tied.shell, Area::Tree, "시험 고치기");
    tied.asks();
    worker.asks = vec![ask(2, "git push", "")];
    worker.condition = Condition::Working;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(tied.sees(Area::Foot), "오른쪽에서 답하기 ⌘4");
    command(&mut tied.shell, SHELVE);
    let id = worker.id;
    let shelve = |archived| Call::Shelve { id, archived };
    assert_eq!(tied.asks(), [shelve(true)]);
    worker.archived = true;
    let shelved = Happening::Answer(shelve(true), Ok(Reply::Done));
    tied.happen([overview(&hawk, from_ref(&worker)), shelved]);
    assert!(!tied.sees(Area::Tabs).contains("시험 고치기"));
    assert!(!tied.sees(Area::Tree).contains("시험 고치기"));
    command(&mut tied.shell, UNSHELVE);
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.asks(), [shelve(false)]);
}

#[test]
fn the_tool_and_the_model_are_chosen_before_the_first_instruction() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    assert!(!tied.can(CHOOSE));
    command(&mut tied.shell, NEW_AGENT);
    assert!(tied.can(CHOOSE));
    assert_eq!(tied.sees(Area::Choice), "claude · 기본 모델  ▾");
    assert!(tied.sees(Area::Summary).contains("claude 확인하는 중"));
    click(&mut tied.shell, Area::Choice, 10.0);
    assert_eq!(
        tied.sees(Area::Results),
        "확인하는 중|claude|확인하는 중|agy|확인하는 중|codex"
    );
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.sees(Area::Choice), "claude · 기본 모델  ▾");
    let known = [
        checkup(Provider::Claude, &[("opus", "Opus 5.6")], None),
        checkup(Provider::Agy, &[("a-1", "Gemini 4"), ("b-2", "GPT")], None),
    ];
    assert!(tied.shell.palette.is_some());
    tied.happen([checked(&hawk, &[], &known)]);
    assert_eq!(
        tied.sees(Area::Results),
        "고름|claude · 기본 모델|1.2.3|agy · 기본 모델|claude · Opus 5.6|agy · Gemini 4|agy · GPT|확인하는 중|codex"
    );
    typed(&mut tied.shell, "gemini");
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.sees(Area::Choice), "agy · Gemini 4  ▾");
    let feed = tied.sees(Area::Feed);
    assert!(feed.contains("agy에게 일을 시킵니다") && feed.contains("웹 검색"));
    assert!(
        tied.sees(Area::Summary)
            .contains("agy · Gemini 4|agy 1.2.3|/합성")
    );
    tied.asks();
    typed(&mut tied.shell, "찾아 줘");
    command(&mut tied.shell, SEND);
    let setup = Setup {
        model: Some("a-1".to_owned()),
        ..Setup::usual(Provider::Agy)
    };
    let run = Call::Run {
        space: hawk.spaces[0].id,
        setup: setup.clone(),
        text: "찾아 줘".to_owned(),
        attached: Vec::new(),
    };
    assert_eq!(tied.asks(), from_ref(&run));
    let worker = Agent {
        setup,
        ..agent(&hawk, "찾아 줘")
    };
    let added = Happening::Answer(run, Ok(Reply::Added(worker.id)));
    tied.happen([checked(&hawk, from_ref(&worker), &known), added]);
    assert!(!tied.can(CHOOSE));
    assert_eq!(tied.sees(Area::Choice), "");
}

#[test]
fn a_cap_is_chosen_before_the_first_instruction() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    assert!(!tied.can(CAP));
    command(&mut tied.shell, NEW_AGENT);
    assert_eq!(tied.sees(Area::Cap), "상한 없음  ▾");
    click(&mut tied.shell, Area::Cap, 10.0);
    let rows = "고름|상한 없음|상한 1,000,000|상한 5,000,000|상한 20,000,000|상한 100,000,000";
    assert_eq!(tied.sees(Area::Results), rows);
    typed(&mut tied.shell, "5,000");
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.sees(Area::Cap), "상한 5,000,000  ▾");
    assert_eq!(tied.sees(Area::Choice), "claude · 기본 모델  ▾");
    tied.asks();
    typed(&mut tied.shell, "해 줘");
    command(&mut tied.shell, SEND);
    let asked = tied.asks();
    let [Call::Run { setup, .. }] = &asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!(setup.cap, Some(5_000_000));
}

#[test]
fn an_agent_at_its_cap_goes_on_once_a_person_raises_it() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let mut worker = agent(&hawk, "시험 고치기");
    worker.setup.cap = Some(1_000_000);
    tied.happen([overview(&hawk, from_ref(&worker))]);
    let id = tied.shell.projects.id(worker.id).unwrap();
    assert!(tied.shell.open_agent(id, &Fixed).unwrap());
    assert!(
        tied.sees(Area::Summary)
            .contains("토큰: 12,345 / 1,000,000")
    );
    assert_eq!(tied.sees(Area::Cap), "");
    worker.tokens = 1_000_001;
    worker.condition = Condition::Stopped;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(
        told(&tied),
        (
            Role::Warning,
            "토큰 상한에 닿아 멈췄습니다: 시험 고치기".to_owned()
        )
    );
    assert_eq!(tied.sees(Area::Foot), "상한에 닿음");
    assert_eq!(tied.sees(Area::Cap), "상한 1,000,000  ▾");
    tied.asks();
    let mut choose = |by_hand: bool| {
        push(&mut tied, Area::Cap);
        typed(&mut tied.shell, "없음");
        tied.shell.touched(by_hand);
        super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
        tied.shell.touched(false);
        tied.asks()
    };
    assert_eq!(choose(false), []);
    let (id, cap) = (worker.id, None);
    assert_eq!(choose(true), [Call::Cap { id, cap }]);
    let mut pick = |down: bool, up: bool| {
        push(&mut tied, Area::Cap);
        touch(&mut tied, Area::Results, PointerKind::Down, down);
        touch(&mut tied, Area::Results, PointerKind::Up, up);
        tied.asks()
    };
    for (down, up) in [(false, false), (false, true), (true, false)] {
        assert_eq!(pick(down, up), []);
    }
    let middle = Some(5_000_000);
    assert_eq!(pick(true, true), [Call::Cap { id, cap: middle }]);
    let refused = Happening::Answer(Call::Cap { id, cap }, Err(Refusal::Unsaved));
    tied.happen([refused]);
    assert!(told(&tied).1.contains("감사 기록"));
    worker.setup.cap = None;
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(
        (tied.sees(Area::Foot), tied.sees(Area::Cap)),
        ("멈춤".to_owned(), String::new())
    );
    assert!(tied.can(CAP));
}

#[test]
fn the_dock_counts_what_waits_and_what_ended_out_of_sight() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let count = |tied: &Tied| tied.shell.badge();
    let mut crew = ["하나", "둘", "셋"].map(|title| agent(&hawk, title));
    tied.happen([overview(&hawk, &crew)]);
    assert_eq!(count(&tied), 0);
    crew[0].asks = vec![ask(1, "git push", ""), ask(2, "make", "")];
    crew[1].condition = Condition::Resting;
    tied.happen([overview(&hawk, &crew)]);
    assert_eq!(count(&tied), 2);
    send(&mut tied.shell, Event::Focus(false));
    crew[0].asks.truncate(1);
    crew[1].asks = vec![ask(3, "ls", "")];
    crew[2].condition = Condition::Failed;
    tied.happen([overview(&hawk, &crew)]);
    assert_eq!(count(&tied), 3);
    send(&mut tied.shell, Event::Focus(true));
    assert_eq!(count(&tied), 2);
    crew[0].asks.clear();
    crew[1].asks.clear();
    crew[0].condition = Condition::Stopped;
    tied.happen([overview(&hawk, &crew)]);
    assert_eq!(count(&tied), 0);
    assert!(!told(&tied).1.contains("하나"), "{:?}", told(&tied));
}

#[test]
fn an_agent_without_a_seat_says_so_and_can_be_stopped() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let worker = Agent {
        condition: Condition::Waiting,
        tokens: 0,
        ..agent(&hawk, "시험 고치기")
    };
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert!(tied.sees(Area::Tree).contains("기다리는 중|시험 고치기"));
    let id = tied.shell.projects.id(worker.id).unwrap();
    assert!(tied.shell.open_agent(id, &Fixed).unwrap());
    let whole = "다른 에이전트가 끝나거나 메모리가 나면 시작합니다";
    for (width, told) in [(1440.0, whole), (960.0, "차례를 기다립니다")] {
        show(&tied.shell, width, 600.0);
        assert_eq!(tied.sees(Area::Foot), told);
    }
    tied.asks();
    push(&mut tied, Area::Halt);
    assert_eq!(tied.asks(), [Call::Halt { id: worker.id }]);
}

#[test]
fn a_press_is_not_lost_when_the_list_changes_under_it() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, NEW_AGENT);
    touch(&mut tied, Area::Choice, PointerKind::Down, true);
    tied.happen([overview(&hawk, &[agent(&hawk, "먼저")])]);
    touch(&mut tied, Area::Choice, PointerKind::Up, true);
    assert!(tied.shell.palette.is_some());
}

#[test]
fn a_new_agent_starts_with_what_the_last_one_used() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let old = agent(&hawk, "먼저");
    let new = Agent {
        setup: Setup {
            model: Some("b-2".to_owned()),
            cap: Some(1_000_000),
            ..Setup::usual(Provider::Agy)
        },
        opened: START + 1,
        ..agent(&hawk, "나중")
    };
    tied.happen([overview(&hawk, &[new, old])]);
    command(&mut tied.shell, NEW_AGENT);
    assert_eq!(tied.sees(Area::Choice), "agy · b-2  ▾");
    assert_eq!(tied.sees(Area::Cap), "상한 1,000,000  ▾");
}

#[test]
fn a_tool_that_cannot_work_tells_why_and_cannot_be_chosen() {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, NEW_AGENT);
    let known = [
        checkup(Provider::Claude, &[], Some("설치되어 있지 않습니다")),
        checkup(Provider::Agy, &[], Some("로그인해야 합니다")),
    ];
    tied.happen([checked(&hawk, &[], &known)]);
    let why = "claude: 설치되어 있지 않습니다";
    assert!(tied.sees(Area::Feed).contains(why));
    assert!(tied.sees(Area::Summary).contains(why));
    command(&mut tied.shell, CHOOSE);
    let rows = "설치되어 있지 않습니다|claude|로그인해야 합니다|agy|확인하는 중|codex";
    assert_eq!(tied.sees(Area::Results), rows);
    typed(&mut tied.shell, "agy");
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    super::press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    assert_eq!(tied.sees(Area::Choice), "claude · 기본 모델  ▾");
}

#[test]
fn note_calls_count_once_in_both_directions() {
    let (mut tied, hawk, mut worker) = waiting(vec![]);
    let mut trail = Vec::new();
    for (n, (deed, what)) in [
        (Deed::Search, "회의"),
        (Deed::Read, "회의/첫.md"),
        (Deed::Write, "회의/첫.md"),
    ]
    .into_iter()
    .enumerate()
    {
        let call = format!("note-{n}");
        trail.push(Moment {
            at: START,
            act: Act::Called {
                call: call.clone(),
                deed,
                what: what.into(),
            },
        });
        trail.push(Moment {
            at: START + 1,
            act: Act::Returned {
                call,
                text: String::new(),
                failed: false,
            },
        });
    }
    worker.trail = trail.clone();
    tied.happen([overview(&hawk, from_ref(&worker))]);
    command(&mut tied.shell, SHOW_FLOW);
    assert_eq!(
        tied.shell.flow.as_ref().unwrap().summary.list,
        "명령 기록 6건"
    );
    assert!(tied.sees(Area::Page).contains("3 명령"));
    press_text(&mut tied.shell, Area::Tree, "시험 고치기");
    tied.happen([Happening::Answer(
        Call::Follow { id: worker.id },
        Ok(Reply::Timeline(Timeline {
            first: 0,
            moments: trail,
        })),
    )]);
    let feed = tied.sees(Area::Feed);
    for title in ["찾기", "읽기", "쓰기"] {
        assert_eq!(feed.matches(title).count(), 1, "{feed}");
    }
}

#[test]
fn append_card_shows_the_path_and_every_line() {
    let request = Ask {
        deed: Deed::Write,
        ..ask(1, "노트에 덧붙이기", "모임/첫.md\n첫 줄\n끝 줄")
    };
    let (mut tied, _, _) = waiting(vec![request]);
    command(&mut tied.shell, SHOW_ASK);
    let frame = show(&tied.shell, 960., 600.);
    for part in ["노트에 덧붙이기", "모임/첫.md", "첫 줄", "끝 줄"] {
        assert!(frame.contains(part), "{frame}");
    }
}
