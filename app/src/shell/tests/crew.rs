use super::agents::{agent, overview, told};
use super::profiles::{enter, write};
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::asks::UNSURE;
use crate::shell::commands::{ERASE, RENAME};
use crate::shell::terminals;
use kestrel_base::id::Id as Key;
use kestrel_proto::{Agent, Call, Condition, Project, Refusal, Reply};
use std::slice::from_ref;

fn staffed() -> (Tied, Project, Agent) {
    let hawk = project("매", None);
    let mut tied = Tied::new(from_ref(&hawk));
    let worker = Agent {
        condition: Condition::Resting,
        ..agent(&hawk, "표 고치기")
    };
    tied.happen([overview(&hawk, from_ref(&worker))]);
    press_text(&mut tied.shell, Area::Tree, "표 고치기");
    tied.asks();
    (tied, hawk, worker)
}

fn renamed(id: Key, title: &str, labels: &[&str]) -> Call {
    Call::Describe {
        id,
        title: title.to_owned(),
        labels: labels.iter().map(|label| (*label).to_owned()).collect(),
    }
}

#[test]
fn an_agent_gets_a_name_and_labels_on_one_line() {
    let (mut tied, hawk, mut worker) = staffed();
    assert!(!tied.sees(Area::Summary).contains("라벨"));
    command(&mut tied.shell, RENAME);
    assert_eq!(tied.sees(Area::Field), "표 고치기");
    let same = "뒤에 #라벨을 붙일 수 있습니다|지금 이름과 같습니다";
    assert_eq!(tied.sees(Area::Results), same);
    enter(&mut tied, true);
    assert_eq!(tied.asks(), []);
    press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    for (written, row) in [
        (" ", "뒤에 #라벨을 붙일 수 있습니다|새 이름을 적으세요"),
        (
            "빈 칸",
            "뒤에 #라벨을 붙일 수 있습니다|‘빈 칸’ 이름으로 바꾸기",
        ),
        (
            "빈 칸 #",
            "뒤에 #라벨을 붙일 수 있습니다|‘빈 칸 #’ 이름으로 바꾸기",
        ),
        ("빈 칸 #표 #급함", "라벨 표 · 급함|‘빈 칸’ 이름으로 바꾸기"),
        (
            "빈 칸 #1 #2 #3 #4 #5 #6",
            "뒤에 #라벨을 붙일 수 있습니다|너무 길거나 쓸 수 없는 글자가 있습니다. 라벨은 20자까지 다섯 개입니다",
        ),
        (
            "API_TOKEN=abcdef0123456789",
            "뒤에 #라벨을 붙일 수 있습니다|열쇠처럼 보이는 글은 적을 수 없습니다",
        ),
    ] {
        command(&mut tied.shell, RENAME);
        typed(&mut tied.shell, written);
        assert_eq!(tied.sees(Area::Results), row);
        press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    }
    command(&mut tied.shell, RENAME);
    write(&mut tied, "빈 칸 #표 #급함", false);
    assert_eq!(tied.asks(), [renamed(worker.id, "빈 칸", &["표", "급함"])]);
    worker.title = "빈 칸".to_owned();
    worker.labels = vec!["표".to_owned(), "급함".to_owned()];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    assert_eq!(tied.sees(Area::Tabs), "흐름|빈 칸");
    assert!(tied.sees(Area::Tree).contains("빈 칸 #표 #급함"));
    assert!(tied.sees(Area::Summary).contains("|라벨: 표 · 급함|"));
    command(&mut tied.shell, RENAME);
    assert_eq!(tied.sees(Area::Field), "빈 칸 #표 #급함");
}

#[test]
fn a_name_goes_to_the_row_in_hand_and_else_to_the_open_tab() {
    let (mut tied, hawk, worker) = staffed();
    let other = agent(&hawk, "찾기");
    tied.happen([overview(&hawk, &[worker, other.clone()])]);
    let name = |tied: &mut Tied| {
        assert!(tied.can(RENAME));
        command(&mut tied.shell, RENAME);
        write(tied, "새 이름", false);
        tied.asks()
    };
    tied.shell.focus = Area::Tree;
    let row = tied.shell.projects.id(other.id).unwrap();
    tied.shell.tree.show(row).unwrap();
    assert_eq!(name(&mut tied), [renamed(other.id, "새 이름", &[])]);
    let row = tied.shell.projects.id(hawk.id).unwrap();
    tied.shell.focus = Area::Tree;
    tied.shell.tree.show(row).unwrap();
    let (id, title) = (hawk.id, "새 이름".to_owned());
    assert_eq!(name(&mut tied), [Call::Rename { id, name: title }]);
}

#[test]
fn an_agent_is_erased_only_when_shelved_and_only_by_a_person() {
    let (mut tied, hawk, mut worker) = staffed();
    assert!(!tied.can(ERASE));
    worker.archived = true;
    worker.labels = vec!["급함".to_owned()];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    let pick = |tied: &mut Tied| {
        command(&mut tied.shell, ERASE);
        let day = terminals::day(worker.changed);
        assert_eq!(tied.sees(Area::Results), format!("{day}|표 고치기 #급함"));
        assert!(day.starts_with("2023-11-1") && day.contains(':'), "{day}");
        enter(tied, true);
        let rows = "그대로 두기|되돌릴 수 없습니다|‘표 고치기 #급함’ 지우기";
        assert_eq!(
            (tied.sees(Area::Results).as_str(), tied.asks()),
            (rows, vec![])
        );
    };
    pick(&mut tied);
    enter(&mut tied, true);
    assert!(tied.shell.palette.is_none());
    assert_eq!(tied.asks(), []);
    pick(&mut tied);
    write(&mut tied, "지우기", false);
    let unsure = (Role::Danger, UNSURE.to_owned());
    assert_eq!((told(&tied), tied.asks()), (unsure, vec![]));
    pick(&mut tied);
    write(&mut tied, "지우기", true);
    let erase = Call::Erase { id: worker.id };
    assert_eq!(tied.asks(), from_ref(&erase));
    for (refusal, why) in [
        (
            Refusal::Working,
            "보관하고 일이 끝난 에이전트만 지울 수 있습니다",
        ),
        (
            Refusal::Unsaved,
            "감사 기록을 남기지 못했거나 파일을 지우지 못했습니다",
        ),
    ] {
        tied.happen([Happening::Answer(erase.clone(), Err(refusal))]);
        assert_eq!(told(&tied), (Role::Danger, why.to_owned()));
    }
    let done = Happening::Answer(erase, Ok(Reply::Done));
    tied.happen([overview(&hawk, &[]), done]);
    assert_eq!(told(&tied).1, "에이전트와 그 기록을 지웠습니다");
    assert!(!tied.can(ERASE));
}
