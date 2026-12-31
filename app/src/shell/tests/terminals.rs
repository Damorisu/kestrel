use super::agents::agent;
use super::notes::{Folder, vault};
use super::projects::{Tied, project, tied};
use super::*;
use crate::link::{Happening, Tie};
use crate::shell::commands::{OPEN_TERMINAL, RUN_COMMAND, SHOW_TERMINAL};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Ending, Overview, Project, Refusal, Reply, Space, Terminal};

const START: u64 = 1_700_000_000_000;

fn terminal(project: &Project, number: u64, command: Option<&str>) -> Terminal {
    let opened = START + number * 60_000;
    Terminal {
        id: Key::new().unwrap(),
        space: project.spaces[0].id,
        number,
        command: command.map(str::to_owned),
        opened,
        began: Some(opened + 1_000),
        ended: None,
        closed: false,
    }
}

fn ended(terminal: &Terminal, code: Option<u8>, seconds: u64) -> Terminal {
    let at = terminal.began.unwrap() + seconds * 1_000;
    Terminal {
        ended: Some(Ending { at, code }),
        ..terminal.clone()
    }
}

fn overview(projects: &[Project], terminals: &[Terminal]) -> Happening {
    Happening::Overview(Overview {
        projects: projects.to_vec(),
        terminals: terminals.to_vec(),
        agents: Vec::new(),
        checkups: Vec::new(),
        profiles: Vec::new(),
    })
}

pub(super) fn double_click(tied: &mut Tied, area: Area, text: &str) {
    let at = spot(&tied.shell, area, text);
    for clicks in [1, 2] {
        for kind in [PointerKind::Down, PointerKind::Up] {
            point_again(&mut tied.shell, kind, (at.x() + 1.0, at.y()), clicks);
        }
    }
}

fn notice(tied: &Tied) -> (Role, String) {
    tied.shell.notice.clone().unwrap()
}

#[test]
fn what_shares_a_workspace_stays_together_in_the_flow() {
    let mut hawk = project("매", Some("main"));
    let far = Space {
        id: Key::new().unwrap(),
        name: "가지".to_owned(),
        ..hawk.spaces[0].clone()
    };
    hawk.spaces.push(far.clone());
    let run = |space, title| {
        let mut worker = agent(&hawk, title);
        (worker.space, worker.past.called) = (space, 1);
        worker
    };
    let agents = vec![run(far.id, "먼 일"), run(hawk.spaces[0].id, "가까운 일")];
    let terminals = vec![terminal(&hawk, 1, None)];
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    tied.happen([Happening::Overview(Overview {
        projects: vec![hawk],
        terminals,
        agents,
        checkups: Vec::new(),
        profiles: Vec::new(),
    })]);
    let parts = tied.shell.projects.log().unwrap().parts;
    let names = parts.iter().map(|part| part.title.as_str());
    let ordered = [
        "기본",
        "가지",
        "가까운 일",
        "터미널 1",
        "먼 일",
        "셸 1",
        "셸 2",
    ];
    assert_eq!(names.collect::<Vec<_>>(), ordered);
    let kinds = parts[5..].iter().map(|part| part.kind.as_str());
    assert_eq!(kinds.collect::<Vec<_>>(), ["가까운 일", "먼 일"]);
}

#[test]
fn a_project_shows_its_terminals_and_what_ran_in_them() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    assert_eq!(tied.sees(Area::Tabs), "흐름|시작");
    assert!(tied.sees(Area::Page).contains("노트가 있는 폴더"));
    command(&mut tied.shell, SHOW_FLOW);
    let empty = tied.sees(Area::Page);
    assert!(
        empty.contains("작업 공간 · main") && !empty.contains("폴더"),
        "{empty}"
    );
    assert!(tied.sees(Area::Summary).contains("⇧⌘T 터미널 열기"));
    let shell = terminal(&hawk, 1, None);
    let run = terminal(&hawk, 2, Some("cargo test"));
    let old = terminal(&hawk, 3, Some("make"));
    let old = Terminal {
        closed: true,
        ..ended(&old, Some(2), 75)
    };
    tied.happen([overview(std::slice::from_ref(&hawk), &[shell, run, old])]);
    let rows = tied.sees(Area::Tree);
    let live = "열림|터미널 1|실행 중|cargo test|";
    assert!(
        rows.starts_with(&format!("프로젝트|main|매|{live}")),
        "{rows}"
    );
    assert!(!rows.contains("make"));
    let page = tied.sees(Area::Page);
    for text in ["Ghostty · 백그라운드", "실행 중", "닫힘", "make", "1 결과"] {
        assert!(page.contains(text), "{text}: {page}");
    }
    let records = tied.sees(Area::Records);
    for text in [
        "매 → 터미널 1",
        "열기 셸",
        "명령 cargo test",
        "터미널 3 → 매",
        "결과 실패(종료 2) · 1분 15초",
    ] {
        assert!(records.contains(text), "{text}: {records}");
    }
}

#[test]
fn a_terminal_is_opened_in_the_chosen_space() {
    let mut hawk = project("매", None);
    hawk.spaces.push(Space {
        id: Key::new().unwrap(),
        name: "실험".to_owned(),
        path: "/실험".to_owned(),
        branch: Some("try".to_owned()),
        missing: false,
        archived: false,
    });
    let spaces = [hawk.spaces[0].id, hawk.spaces[1].id];
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let rows = tied.sees(Area::Tree);
    assert!(rows.starts_with("프로젝트|매|기본|try|실험|"), "{rows}");
    let open = |space| Call::Open {
        space,
        command: None,
    };
    assert_eq!(tied.sees(Area::TerminalButton), "터미널 열기  ⇧⌘T");
    click(&mut tied.shell, Area::TerminalButton, 10.0);
    assert_eq!(tied.asks(), [open(spaces[0])]);
    assert!(notice(&tied).1.contains("여는 중"));
    press_text(&mut tied.shell, Area::Tree, "실험");
    command(&mut tied.shell, OPEN_TERMINAL);
    assert_eq!(tied.asks(), [open(spaces[1])]);
    let id = Key::new().unwrap();
    tied.happen([Happening::Answer(open(spaces[1]), Ok(Reply::Added(id)))]);
    let opened = "터미널을 Ghostty 뒤쪽에서 열었습니다".to_owned();
    assert_eq!(notice(&tied), (Role::Focus, opened));
    for (refusal, told) in [
        (Refusal::Barred, "자동화"),
        (Refusal::Disabled, "macos-applescript"),
        (Refusal::Absent, "ghostty.org"),
        (Refusal::Unopened, "열지 못했습니다"),
        (Refusal::Unusable, "작업 공간의 폴더"),
    ] {
        tied.happen([Happening::Answer(open(spaces[0]), Err(refusal))]);
        let (mark, text) = notice(&tied);
        assert!(mark == Role::Danger && text.contains(told), "{text}");
    }
    hawk.spaces.truncate(1);
    hawk.spaces[0].missing = true;
    tied.happen([overview(std::slice::from_ref(&hawk), &[])]);
    assert!(!tied.can(OPEN_TERMINAL) && !tied.can(RUN_COMMAND));
    assert_eq!(tied.sees(Area::TerminalButton), "");
    assert_eq!(tied.sees(Area::AgentButton), "");
}

#[test]
fn a_command_is_written_or_taken_from_the_last_ones() {
    let hawk = project("매", None);
    let space = hawk.spaces[0].id;
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let run = |command: &str| {
        let command = Some(command.to_owned());
        [Call::Open { space, command }]
    };
    command(&mut tied.shell, RUN_COMMAND);
    assert_eq!(tied.sees(Area::Results), "실행할 명령을 적으세요");
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.asks(), []);
    typed(&mut tied.shell, "  echo '가 나' $(id)");
    assert_eq!(tied.sees(Area::Results), "‘echo '가 나' $(id)’ 실행");
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.asks(), run("echo '가 나' $(id)"));
    let commands = ["cargo test", "make", "KEY=••• run", "cargo test"];
    let terminals = commands.map(|command| terminal(&hawk, 1, Some(command)));
    tied.happen([overview(std::slice::from_ref(&hawk), &terminals)]);
    command(&mut tied.shell, RUN_COMMAND);
    assert_eq!(tied.sees(Area::Results), "cargo test|make");
    press(&mut tied.shell, NamedKey::Down, Modifiers::NONE);
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.asks(), run("make"));
    command(&mut tied.shell, RUN_COMMAND);
    typed(&mut tied.shell, "ma");
    assert_eq!(tied.sees(Area::Results), "‘ma’ 실행|make");
    typed(&mut tied.shell, &"a".repeat(1_000));
    assert!(tied.sees(Area::Results).starts_with("너무 길거나"));
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.asks(), []);
}

#[test]
fn ghostty_comes_forward_only_when_a_terminal_is_opened() {
    let hawk = project("매", None);
    let first = terminal(&hawk, 1, None);
    let second = Terminal {
        closed: true,
        ..terminal(&hawk, 2, None)
    };
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    let show = [Call::Show { id: first.id }];
    tied.happen([overview(&[hawk], &[first, second])]);
    let row = "터미널 1";
    assert!(!tied.can(SHOW_TERMINAL));
    press_text(&mut tied.shell, Area::Tree, row);
    assert_eq!(tied.asks(), []);
    assert!(tied.can(SHOW_TERMINAL));
    assert_eq!(tied.sees(Area::Tabs), "흐름|시작");
    command(&mut tied.shell, SHOW_TERMINAL);
    assert_eq!(tied.asks(), show);
    double_click(&mut tied, Area::Tree, row);
    assert_eq!(tied.asks(), show);
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(tied.asks(), show);
    double_click(&mut tied, Area::Page, "터미널 1");
    assert_eq!(tied.asks(), show);
    double_click(&mut tied, Area::Page, "매");
    assert_eq!(tied.asks(), []);
    double_click(&mut tied, Area::Page, "터미널 2");
    assert_eq!(tied.asks(), []);
    assert_eq!(notice(&tied).1, "이미 닫힌 터미널입니다");
    assert!(!tied.can(SHOW_TERMINAL));
    let missing = Err(Refusal::Missing);
    let [show] = show;
    tied.happen([Happening::Answer(show, missing)]);
    assert!(notice(&tied).1.contains("찾을 수 없습니다"));
}

#[test]
fn a_late_answer_does_not_hide_how_a_command_ended() {
    let hawk = project("매", None);
    let run = terminal(&hawk, 1, Some("true"));
    let list = std::slice::from_ref(&hawk);
    let mut tied = Tied::new(list);
    let done = ended(&run, Some(0), 0);
    for (seen, told) in [
        (&run, "Ghostty에서 실행합니다: true"),
        (&done, "‘true’ 성공 · 0초"),
    ] {
        let open = Call::Open {
            space: run.space,
            command: run.command.clone(),
        };
        let answer = Happening::Answer(open, Ok(Reply::Added(run.id)));
        tied.happen([overview(list, std::slice::from_ref(seen)), answer]);
        assert_eq!(notice(&tied), (Role::Focus, told.to_owned()));
    }
}

#[test]
fn a_command_that_ends_is_told_once() {
    let hawk = project("매", None);
    let run = terminal(&hawk, 1, Some("cargo test"));
    let list = std::slice::from_ref(&hawk);
    let mut tied = Tied::new(list);
    let done = ended(&run, Some(0), 3_725);
    tied.happen([overview(list, std::slice::from_ref(&done))]);
    assert!(tied.shell.notice.is_none());
    tied.happen([overview(list, std::slice::from_ref(&run))]);
    assert!(tied.shell.notice.is_none());
    tied.happen([overview(list, std::slice::from_ref(&done))]);
    let told = "‘cargo test’ 성공 · 1시간 2분".to_owned();
    assert_eq!(notice(&tied), (Role::Focus, told));
    press(&mut tied.shell, NamedKey::Right, Modifiers::NONE);
    tied.happen([overview(list, std::slice::from_ref(&done))]);
    assert!(tied.shell.notice.is_none());
    for (code, mark, text) in [
        (Some(101), Role::Danger, "‘cargo test’ 실패(종료 101) · 2초"),
        (None, Role::Focus, "‘cargo test’ 끝남 · 2초"),
    ] {
        let run = std::slice::from_ref(&run);
        tied.happen([overview(list, run)]);
        tied.happen([overview(list, &[ended(&run[0], code, 2)])]);
        assert_eq!(notice(&tied), (mark, text.to_owned()));
    }
}

#[test]
fn the_flow_tab_follows_the_project() {
    let [first, second] = [project("매", None), project("솔개", None)];
    let mut tied = Tied::new(&[first.clone(), second.clone()]);
    press_text(&mut tied.shell, Area::Tree, "솔개");
    assert!(tied.sees(Area::Page).contains("솔개"));
    let run = terminal(&second, 1, Some("make"));
    tied.happen([overview(&[first.clone(), second], &[run])]);
    press_text(&mut tied.shell, Area::Page, "터미널 1");
    assert!(tied.sees(Area::Summary).contains("Ghostty · 백그라운드"));
    press_text(&mut tied.shell, Area::Tree, "매");
    assert!(!tied.sees(Area::Page).contains("터미널 1"));
    let summary = tied.sees(Area::Summary);
    assert!(summary.contains("모든 명령"), "{summary}");
    tied.happen([overview(&[], &[])]);
    assert_eq!(tied.sees(Area::Tabs), "시작");
    assert!(!tied.can(SHOW_FLOW));
    tied.happen([overview(&[first], &[])]);
    assert_eq!(tied.sees(Area::Tabs), "흐름|시작");
    assert!(tied.sees(Area::Page).contains("노트가 있는 폴더"));
}

#[test]
fn opening_a_vault_keeps_the_flow() {
    let folder = Folder::new();
    let hawk = project("매", None);
    let mut tied = tied(vault(&folder));
    tied.happen([Happening::Tie(Tie::Joined), overview(&[hawk], &[])]);
    assert_eq!(tied.sees(Area::Tabs), "흐름|시작");
    let path = folder.0.clone();
    tied.shell.open_vault(&path).unwrap();
    assert_eq!(tied.sees(Area::Tabs), "흐름|시작");
    assert!(tied.sees(Area::Page).contains("열린 노트가 없습니다"));
}

#[test]
fn command_feedback_hides_secrets() {
    let mut tied = Tied::new(&[project("매", None)]);
    let input = "TOKEN=sample make";
    tied.shell.opened(Key::new().unwrap(), Some(input));
    assert!(!notice(&tied).1.contains("sample"));
    command(&mut tied.shell, RUN_COMMAND);
    typed(&mut tied.shell, input);
    assert!(!tied.sees(Area::Results).contains("sample"));
}
