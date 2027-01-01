use super::agents::told;
use super::notes::{Folder, look_around};
use super::profiles::{enter, write};
use super::projects::{Tied, project};
use super::*;
use crate::shell::commands::{CITE, CLOSE_TAB, NEW_AGENT, READ_OR_EDIT, SEND};
use kestrel_proto::{Call, Excerpt};
use std::slice::from_ref;

const MEETING: &str =
    "---\n날짜: 2027-01-01\n---\n# 모임\n\n할 말\n\n## 다음\n\n끝 ^b1\n\n# 부록\n\n표\n";

fn start() -> (Folder, Tied) {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", MEETING);
    let mut tied = Tied::new(from_ref(&project("매", None)));
    assert!(!tied.can(CITE));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    assert!(!tied.can(CITE));
    (folder, tied)
}

fn sent(tied: &mut Tied) -> Vec<Excerpt> {
    command(&mut tied.shell, SEND);
    let asked = tied.asks().into_iter().find_map(|call| match call {
        Call::Run { attached, .. } => Some(attached),
        _ => None,
    });
    tied.shell.talk_mut().unwrap().sending = None;
    asked.unwrap()
}

#[test]
fn a_part_of_a_note_is_chosen_and_goes_with_the_instruction() {
    let (_folder, mut tied) = start();
    command(&mut tied.shell, NEW_AGENT);
    assert!(tied.can(CITE));
    typed(&mut tied.shell, "정리해 줘");
    command(&mut tied.shell, CITE);
    assert_eq!(tied.sees(Area::Field), "붙일 노트 찾기");
    write(&mut tied, "첫 모임", true);
    assert_eq!(tied.sees(Area::Field), "붙일 부분 고르기");
    let parts = "노트 전체|제목 1|모임|제목 2|다음|제목 1|부록";
    assert_eq!(tied.sees(Area::Results), parts);
    write(&mut tied, "다음", true);
    assert_eq!(
        tied.sees(Area::Composer),
        "정리해 줘 [[회의/첫 모임#다음]] "
    );
    assert_eq!(tied.sees(Area::Cited), "붙이는 노트  회의/첫 모임#다음");
    let part = Excerpt::new("회의/첫 모임#다음", "## 다음\n\n끝 ^b1");
    assert_eq!(sent(&mut tied), [part]);
}

#[test]
fn an_open_note_is_handed_to_a_new_agent() {
    let (_folder, mut tied) = start();
    press_text(&mut tied.shell, Area::Tree, "자료");
    command(&mut tied.shell, READ_OR_EDIT);
    typed(&mut tied.shell, "쓰던 글 ");
    assert!(tied.can(CITE));
    command(&mut tied.shell, CITE);
    assert_eq!(tied.sees(Area::Composer), "[[자료]] ");
    let excerpt = Excerpt::new("자료", "쓰던 글 참고할 글");
    assert_eq!(sent(&mut tied), [excerpt]);
    press_text(&mut tied.shell, Area::Tabs, "자료");
    command(&mut tied.shell, CLOSE_TAB);
    press_text(&mut tied.shell, Area::Tree, "회의");
    press_text(&mut tied.shell, Area::Tree, "첫 모임");
    command(&mut tied.shell, CITE);
    enter(&mut tied, true);
    assert_eq!(tied.sees(Area::Composer), "[[회의/첫 모임]] ");
    assert_eq!(sent(&mut tied)[0].text, MEETING.trim());
}

#[test]
fn only_links_to_notes_that_exist_are_attached() {
    let (folder, mut tied) = start();
    command(&mut tied.shell, NEW_AGENT);
    let kept = "[[자료]] [[자료|그것]] [[없는 것]] `[[첫 모임]]` [[첫 모임#^b1]] if [[ -f a ]]";
    typed(&mut tied.shell, kept);
    let shown = "붙이는 노트  자료 · 회의/첫 모임#^b1";
    assert_eq!(tied.sees(Area::Cited), shown);
    let names = sent(&mut tied).into_iter().map(|one| one.text);
    assert_eq!(names.collect::<Vec<_>>(), ["참고할 글", "끝 ^b1"]);
    typed(&mut tied.shell, "보통 지시");
    assert_eq!(tied.sees(Area::Cited), "");
    assert_eq!(sent(&mut tied), []);
    folder.write("큰 글.md", &"가".repeat(30_000));
    folder.write("하나.md", &"가".repeat(20_000));
    folder.write("둘.md", &"가".repeat(20_000));
    folder.write("셋.md", &"가".repeat(20_000));
    folder.write("빈 글.md", "\n");
    folder.write("값들.md", "# 값?\n\n하나\n\n# 값!\n\n둘\n");
    let many: Vec<String> = (0..17).map(|one| format!("[[n{one}]]")).collect();
    for one in 0..17 {
        folder.write(&format!("n{one}.md"), "글\n");
    }
    look_around(&mut tied.shell);
    for (text, why) in [
        (&*many.join(" "), "한 번에 16개까지"),
        ("[[큰 글]] 읽어 줘", "64 KiB를 넘는 글은"),
        ("[[하나]] [[둘]] [[셋]] 읽어 줘", "모두 합해 128 KiB"),
        ("[[자료#없음]] 읽어 줘", "없는 제목이라"),
        ("[[빈 글]] 읽어 줘", "글이 없어"),
        ("[[값들#값]] 읽어 줘", "비슷한 제목이 여럿이라"),
    ] {
        command(&mut tied.shell, NEW_AGENT);
        send(&mut tied.shell, Event::Edit(Edit::SelectAll));
        typed(&mut tied.shell, text);
        command(&mut tied.shell, SEND);
        let asked = tied.asks();
        let ran = asked.iter().any(|call| matches!(call, Call::Run { .. }));
        assert!(!ran && told(&tied).1.contains(why), "{:?}", told(&tied));
        assert_eq!(tied.shell.talk().unwrap().composer.text(), text);
    }
    command(&mut tied.shell, NEW_AGENT);
    send(&mut tied.shell, Event::Edit(Edit::SelectAll));
    typed(&mut tied.shell, &many[1..].join(" "));
    assert_eq!(sent(&mut tied).len(), 16);
}
