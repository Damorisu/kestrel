use super::agents::{agent, told};
use super::notes::{Folder, look_around};
use super::profiles::write;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{JOURNAL, SESSION_NOTE};
use kestrel_proto::{Agent, Call, Noted, Overview, Reply};

#[test]
fn session_notes_are_turned_on_by_hand_and_opened_from_their_agent() {
    let folder = Folder::with_notes();
    folder.write("회의/세션.md", "# 한 일\n");
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    assert!(!tied.can(JOURNAL) && !tied.can(SESSION_NOTE));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    let here = folder.0.to_str().unwrap().to_owned();
    let vault = Some(here.clone());
    for by_hand in [false, true] {
        command(&mut tied.shell, JOURNAL);
        assert!(
            tied.sees(Area::Results)
                .starts_with("지금 고른 것|남기지 않음|‘kestrel-shell")
        );
        write(&mut tied, "폴더에 남기기", by_hand);
        let call = Call::Journal {
            vault: vault.clone(),
        };
        let mut asked = tied.asks();
        asked.retain(|call| !matches!(call, Call::Ledger { .. }));
        assert_eq!(asked, if by_hand { vec![call] } else { vec![] });
    }
    let call = Call::Journal {
        vault: vault.clone(),
    };
    tied.happen([Happening::Answer(call, Ok(Reply::Done))]);
    assert!(told(&tied).1.contains("세션 노트를 남깁니다"));
    let noted = |vault: &str, path: &str| Agent {
        note: Some(Noted {
            vault: vault.to_owned(),
            path: path.to_owned(),
        }),
        ..agent(&hawk, "표 고치기")
    };
    let seen = |tied: &mut Tied, one: Agent, journal: Option<String>| {
        tied.happen([Happening::Overview(Overview {
            projects: vec![hawk.clone()],
            agents: vec![one],
            journal,
            ..Overview::default()
        })]);
    };
    let other = Some("/다른".to_owned());
    seen(&mut tied, noted("/다른", "회의/세션.md"), other);
    press_text(&mut tied.shell, Area::Tree, "표 고치기");
    assert!(tied.sees(Area::Summary).contains("세션 노트: 회의/세션.md"));
    assert!(!tied.can(SESSION_NOTE));
    command(&mut tied.shell, JOURNAL);
    let rows = tied.sees(Area::Results);
    assert!(
        rows.ends_with("지금 고른 것|‘다른’ 볼트의 ‘에이전트’ 폴더에 남기기"),
        "{rows}"
    );
    super::press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    seen(&mut tied, noted(&here, "회의/세션.md"), vault);
    press_text(&mut tied.shell, Area::Tree, "표 고치기");
    assert!(tied.can(SESSION_NOTE));
    command(&mut tied.shell, SESSION_NOTE);
    assert_eq!(tied.shell.note().unwrap().title, "세션");
}
