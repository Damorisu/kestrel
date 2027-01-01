use super::agents::{agent, told};
use super::find::find;
use super::notes::{Folder, look_around};
use super::profiles::write;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{ORGANIZE, SEARCH_NOTES};
use kestrel_proto::{
    Agent, Cadence, Call, Manner, Material, Notes, Organizing, Overview, Provider, Refusal, Reply,
    Setup, Target,
};

#[test]
fn what_to_organize_and_its_forms_are_chosen_and_started_by_hand() {
    let folder = Folder::with_notes();
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    assert!(!tied.can(ORGANIZE));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    press_text(&mut tied.shell, Area::Tree, "매");
    assert!(tied.can(ORGANIZE));
    command(&mut tied.shell, ORGANIZE);
    let days = "새로 고친 16개까지|최근 7일에 고친 노트|새로 고친 16개까지|최근 30일에 고친 노트";
    assert_eq!(tied.sees(Area::Results), days);
    super::press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    press_text(&mut tied.shell, Area::Tree, "회의");
    command(&mut tied.shell, ORGANIZE);
    assert!(tied.sees(Area::Results).contains("‘회의’ 폴더"));
    super::press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    command(&mut tied.shell, SEARCH_NOTES);
    let found = find(&mut tied.shell, "참고할");
    assert!(found.starts_with("노트 1개|"), "{found}");
    command(&mut tied.shell, ORGANIZE);
    write(&mut tied, "검색 결과", false);
    let rows = tied.sees(Area::Results);
    let later = "정한 때마다 새 초안|일정으로 만들기…";
    assert!(rows.starts_with(&format!(
        "형태는 에이전트에게 맡김|검색 결과 1개 정리 시작|{later}|요약|결정 기록"
    )));
    for form in ["흐름도", "요약", "결정 기록", "요약"] {
        write(&mut tied, form, false);
    }
    let rows = tied.sees(Area::Results);
    assert!(
        rows.starts_with(&format!(
            "흐름도, 결정 기록|검색 결과 1개 정리 시작|{later}|요약|고름|결정 기록"
        )),
        "{rows}"
    );
    tied.asks();
    write(&mut tied, "정리 시작", false);
    assert_eq!(tied.asks(), []);
    assert_eq!(told(&tied).0, Role::Danger);
    command(&mut tied.shell, ORGANIZE);
    write(&mut tied, "검색 결과", true);
    write(&mut tied, "흐름도", true);
    write(&mut tied, "정리 시작", true);
    let setup = Setup {
        manner: Manner::Reads,
        cap: Some(2_000_000),
        notes: Some(Notes {
            vault: folder.0.to_str().unwrap().to_owned(),
            folder: String::new(),
            adds: false,
        }),
        organizing: Some(Organizing {
            from: Material::Notes(vec!["자료.md".into()]),
            forms: vec!["flowchart".into()],
        }),
        ..Setup::usual(Provider::Claude)
    };
    let call = Call::Run {
        space: hawk.spaces[0].id,
        setup: setup.clone(),
        text: "검색 결과 1개 정리하기".into(),
        attached: Vec::new(),
    };
    assert_eq!(tied.asks(), std::slice::from_ref(&call));
    for by_hand in [false, true] {
        command(&mut tied.shell, ORGANIZE);
        write(&mut tied, "검색 결과", true);
        write(&mut tied, "흐름도", true);
        write(&mut tied, "일정으로", true);
        write(&mut tied, "0 9 * * *", true);
        for _ in ["횟수", "만료"] {
            super::profiles::enter(&mut tied, true);
        }
        write(&mut tied, "아침 정리", by_hand);
        let target = Target::Space {
            space: hawk.spaces[0].id,
            setup: setup.clone(),
        };
        let daily = Call::ScheduleAdd {
            name: Some("아침 정리".into()),
            target,
            cadence: Cadence::Cron("0 9 * * *".into()),
            text: "검색 결과 1개 정리하기".into(),
            max_runs: None,
            expires_at: None,
        };
        let asked = if by_hand { vec![daily] } else { Vec::new() };
        assert_eq!(tied.asks(), asked);
    }
    tied.happen([Happening::Answer(call.clone(), Err(Refusal::Missing))]);
    assert_eq!(
        told(&tied),
        (Role::Danger, "정리할 글이 없습니다".to_owned())
    );
    let one = Agent {
        setup,
        ..agent(&hawk, "자료 정리하기")
    };
    let id = one.id;
    tied.happen([
        Happening::Overview(Overview {
            projects: vec![hawk.clone()],
            agents: vec![one],
            ..Overview::default()
        }),
        Happening::Answer(call, Ok(Reply::Added(id))),
    ]);
    assert!(told(&tied).1.contains("정리 에이전트를 시작했습니다"));
    assert!(tied.shell.projects.choice().organizing.is_none());
    press_text(&mut tied.shell, Area::Tree, "자료 정리하기");
    assert!(
        tied.sees(Area::Summary)
            .contains("정리 에이전트: 초안을 저장하는 것만 합니다")
    );
    command(&mut tied.shell, ORGANIZE);
    assert!(
        tied.sees(Area::Results)
            .contains("에이전트 ‘자료 정리하기’")
    );
}
