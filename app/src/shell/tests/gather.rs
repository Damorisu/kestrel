use super::agents::told;
use super::notes::{Folder, look_around};
use super::profiles::write;
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::note::digest;
use crate::shell::commands::{CONFIRM, SHOW_ORGANIZED};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Organized, Overview, Refusal, Reply, Shelf};

pub(super) fn shelf(folder: &str, all: &[Organized]) -> Reply {
    Reply::Organized(Shelf {
        folder: folder.to_owned(),
        all: all.to_vec(),
    })
}

fn note(id: Key, status: &str, title: &str) -> String {
    format!(
        "---\ntype: organized\norganized: \"{id}\"\nform: decision\nstatus: {status}\n---\n\n# {title}\n"
    )
}

#[test]
fn organized_notes_are_listed_by_standing_and_kept_by_hand() {
    let folder = Folder::with_notes();
    std::fs::create_dir(folder.0.join("정리")).unwrap();
    let vault = folder.0.to_str().unwrap().to_owned();
    let mut known = Vec::new();
    for (name, status, kept) in [
        ("초안", "draft", None),
        ("확정", "kept", Some("확정")),
        ("고친", "kept", Some("처음")),
        ("속인", "kept", None),
    ] {
        let id = Key::new().unwrap();
        let text = note(id, status, name);
        let path = format!("정리/{name}.md");
        folder.write(&path, &text);
        known.push(Organized {
            id,
            vault: vault.clone(),
            path,
            form: if name == "초안" {
                "summary"
            } else {
                "decision"
            }
            .to_owned(),
            agent: id,
            sources: Vec::new(),
            created: known.len() as u64,
            kept: kept.map(|title| digest(&note(id, status, title))),
        });
    }
    folder.write("정리/없던.md", &note(Key::new().unwrap(), "draft", "없던"));
    let hawk = project("매", None);
    let mut tied = Tied::new(std::slice::from_ref(&hawk));
    assert!(!tied.can(SHOW_ORGANIZED) && !tied.can(CONFIRM));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    command(&mut tied.shell, SHOW_ORGANIZED);
    let rows = tied.sees(Area::Found);
    assert!(
        rows.starts_with("5|초안|") && rows.contains("결정 기록 · 확인 전"),
        "{rows}"
    );
    let listed = |serial: u64| {
        Happening::Overview(Overview {
            projects: vec![hawk.clone()],
            organized: serial,
            ..Overview::default()
        })
    };
    let answer = |all: &[Organized]| {
        let call = Call::Organized {
            vault: vault.clone(),
        };
        Happening::Answer(call, Ok(shelf("정리", all)))
    };
    tied.happen([answer(&known[1..])]);
    tied.happen([listed(1), answer(&known)]);
    assert!(told(&tied).1.contains("초안이 왔습니다: 정리/초안.md"));
    assert_eq!(
        tied.sees(Area::Found),
        "1|초안|요약|초안|3|바뀜|결정 기록 · 파일에서 바뀜|속인|결정 기록 · 확정 뒤 바뀜|고친|\
         결정 기록 · 파일에서 바뀜|없던|1|확정함|결정 기록|확정"
    );
    typed(&mut tied.shell, "요약");
    assert_eq!(
        tied.sees(Area::Found),
        "1|초안|요약|초안|없음|바뀜|없음|확정함"
    );
    press_text(&mut tied.shell, Area::Found, "요약");
    super::press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
    assert!(tied.sees(Area::Summary).contains("정리 · 요약 · 초안"));
    let text = note(known[0].id, "draft", "초안");
    let call = Call::Confirm {
        id: known[0].id,
        path: known[0].path.clone(),
        digest: digest(&text),
    };
    tied.asks();
    let before = super::widths(&mut tied.shell);
    command(&mut tied.shell, CONFIRM);
    write(&mut tied, "그대로 두기", true);
    assert_eq!(super::widths(&mut tied.shell), before);
    assert_eq!(tied.asks(), []);
    for (by_hand, asked) in [(false, vec![]), (true, vec![call.clone()])] {
        command(&mut tied.shell, CONFIRM);
        write(&mut tied, "확정하기", by_hand);
        assert_eq!(tied.asks(), asked);
    }
    tied.happen([Happening::Answer(call.clone(), Err(Refusal::Invalid))]);
    assert!(told(&tied).1.contains("보던 글과 파일이 다릅니다"));
    tied.happen([Happening::Answer(call, Ok(Reply::Done))]);
    assert!(told(&tied).1.contains("확정했습니다"));
    for (name, can) in [("확정", false), ("고친", true), ("없던", false)] {
        let id = tied
            .shell
            .notes
            .as_ref()
            .unwrap()
            .placed(&format!("정리/{name}.md"));
        tied.shell.visit(id.unwrap(), None, &Fixed).unwrap();
        assert_eq!(tied.can(CONFIRM), can, "{name}");
    }
}
