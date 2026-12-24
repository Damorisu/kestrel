use super::notes::{Folder, look_around, meeting, section, shown, vault, writing};
use super::places::{notice, paths};
use super::*;
use crate::shell::commands::{READ_OR_EDIT, SAVE_NOTE, TEMPLATE, TODAY, UNDO};
use std::fs;

fn on_a_fixed_day(mut shell: Shell) -> Shell {
    shell.clock = || Date::new(2026, 12, 23);
    shell
}

fn with_template(name: &str, text: &str) -> Folder {
    let folder = Folder::with_notes();
    fs::create_dir(folder.0.join("템플릿")).unwrap();
    folder.write(&format!("템플릿/{name}.md"), text);
    folder
}

fn insert_first(shell: &mut Shell) {
    command(shell, TEMPLATE);
    press(shell, NamedKey::Enter, Modifiers::NONE);
}

#[test]
fn today_has_one_note_however_often_it_is_opened() {
    let folder = Folder::with_notes();
    let mut shell = on_a_fixed_day(meeting(&folder));
    command(&mut shell, TODAY);
    let told = "오늘 노트를 만들었습니다: 데일리/2026-12-23.md";
    assert_eq!(notice(&shell), told);
    assert_eq!(folder.read("데일리/2026-12-23.md"), "");
    typed(&mut shell, "할 일");
    command(&mut shell, SAVE_NOTE);
    let made = paths(&folder);
    command(&mut shell, TODAY);
    assert_eq!(notice(&shell), "");
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임|2026-12-23");
    fs::rename(folder.0.join("데일리"), folder.0.join("일지")).unwrap();
    let mut shell = on_a_fixed_day(vault(&folder));
    command(&mut shell, TODAY);
    assert_eq!(folder.read("일지/2026-12-23.md"), "할 일");
    assert_eq!(paths(&folder).len(), made.len());
    assert_eq!(shown(&shell, Area::Page), "할 일");
}

#[test]
fn today_starts_from_its_template_beside_the_day_before() {
    let text = "---\n날짜: {{date}}\n---\n# {{title}}\n\n{{time}}\n\n- ";
    let folder = with_template("데일리", text);
    fs::create_dir(folder.0.join("일지")).unwrap();
    folder.write("일지/2026-12-21.md", "그제");
    let mut shell = on_a_fixed_day(vault(&folder));
    command(&mut shell, TODAY);
    let filled = "---\n날짜: 2026-12-23\n---\n# 2026-12-23\n\n{{time}}\n\n- ";
    assert_eq!(folder.read("일지/2026-12-23.md"), filled);
    typed(&mut shell, "첫 일");
    command(&mut shell, SAVE_NOTE);
    let after = format!("{filled}첫 일");
    assert_eq!(folder.read("일지/2026-12-23.md"), after);
    look_around(&mut shell);
    assert_eq!(section(&shell, "속성"), "1|2026-12-23|날짜");
}

#[test]
fn the_real_clock_names_the_note() {
    let now = || DateTime::now_local().unwrap().date.to_string();
    let folder = Folder::with_notes();
    let mut shell = vault(&folder);
    let before = now();
    command(&mut shell, TODAY);
    let title = shown(&shell, Area::Tabs);
    assert!([before, now()].contains(&title), "{title}");
}

#[test]
fn a_template_goes_in_at_the_caret_and_comes_out_in_one_step() {
    let folder = with_template("정한 것", "## {{title}} ({{date}})\n\n- [ ] ");
    let mut shell = on_a_fixed_day(writing(&folder));
    let before = folder.read("회의/첫 모임.md");
    command(&mut shell, OPEN_PALETTE);
    typed(&mut shell, "템플릿");
    assert_eq!(shown(&shell, Area::Results), "템플릿 넣기…");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(shown(&shell, Area::Field), "템플릿 찾기");
    assert_eq!(shown(&shell, Area::Results), "템플릿|정한 것");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    typed(&mut shell, "장소");
    command(&mut shell, SAVE_NOTE);
    let filled = format!("{before}## 첫 모임 (2026-12-23)\n\n- [ ] 장소");
    assert_eq!(folder.read("회의/첫 모임.md"), filled);
    for _ in 0..2 {
        command(&mut shell, UNDO);
    }
    command(&mut shell, SAVE_NOTE);
    assert_eq!(folder.read("회의/첫 모임.md"), before);
    command(&mut shell, READ_OR_EDIT);
    let bindings = shell.bindings();
    let template = bindings.iter().find(|binding| binding.id == TEMPLATE);
    assert!(!template.unwrap().enabled);
}

#[test]
fn a_template_never_breaks_the_properties_of_a_note() {
    let template = "---\n상태: 준비\n---\n본문\n";
    let left_out = "속성은 빼고 넣었습니다: 회의";
    let own = "---\n날짜: 1\n---";
    let cases = [
        (String::new(), template.to_owned(), ""),
        ("글\n".to_owned(), format!("{template}글\n"), ""),
        (
            format!("{own}\n글\n"),
            format!("{own}\n본문\n글\n"),
            left_out,
        ),
        (own.to_owned(), format!("{own}\n본문\n"), left_out),
    ];
    for (before, after, told) in cases {
        let folder = with_template("회의", template);
        folder.write("글.md", &before);
        let mut shell = vault(&folder);
        press_text(&mut shell, Area::Tree, "글");
        if !before.is_empty() {
            command(&mut shell, READ_OR_EDIT);
        }
        insert_first(&mut shell);
        assert_eq!(notice(&shell), told);
        command(&mut shell, SAVE_NOTE);
        assert_eq!(folder.read("글.md"), after);
        send(&mut shell, Event::Edit(Edit::SelectAll));
        insert_first(&mut shell);
        command(&mut shell, SAVE_NOTE);
        assert_eq!(folder.read("글.md"), template);
    }
}

#[test]
fn a_template_before_the_first_line_leaves_it_a_line() {
    let own = "---\n날짜: 1\n---\n";
    let cases = [
        ("# 제목\n", 0, "- [ ] 안건\n# 제목\n"),
        ("\n글", 0, "- [ ] 안건\n글"),
        ("글자", 1, "글- [ ] 안건자"),
        ("", 0, "- [ ] 안건"),
    ];
    for front in ["", own] {
        for (before, right, after) in cases {
            let folder = with_template("회의", "- [ ] ");
            let before = format!("{front}{before}");
            folder.write("글.md", &before);
            let mut shell = vault(&folder);
            press_text(&mut shell, Area::Tree, "글");
            if !before.is_empty() {
                command(&mut shell, READ_OR_EDIT);
            }
            for _ in 0..right * (front.chars().count() + 1) {
                send(&mut shell, Event::Edit(Edit::Right { shift: false }));
            }
            insert_first(&mut shell);
            typed(&mut shell, "안건");
            command(&mut shell, SAVE_NOTE);
            assert_eq!(folder.read("글.md"), format!("{front}{after}"));
            for _ in 0..2 {
                command(&mut shell, UNDO);
            }
            command(&mut shell, SAVE_NOTE);
            assert_eq!(folder.read("글.md"), before);
        }
    }
}

#[test]
fn unusable_templates_say_why_and_change_nothing() {
    let folder = Folder::with_notes();
    let mut shell = on_a_fixed_day(writing(&folder));
    command(&mut shell, TEMPLATE);
    assert!(shell.palette.is_none());
    assert!(notice(&shell).starts_with("템플릿이 없습니다."));
    fs::create_dir(folder.0.join("템플릿")).unwrap();
    fs::write(folder.0.join("템플릿/데일리.md"), [0xff, 0xfe]).unwrap();
    shell.rescan().unwrap();
    let (text, made) = (folder.read("회의/첫 모임.md"), paths(&folder));
    command(&mut shell, TODAY);
    assert_eq!(notice(&shell), "템플릿을 읽을 수 없습니다");
    insert_first(&mut shell);
    assert_eq!(notice(&shell), "템플릿을 읽을 수 없습니다");
    command(&mut shell, SAVE_NOTE);
    assert_eq!(folder.read("회의/첫 모임.md"), text);
    assert_eq!(paths(&folder), made);
}

#[test]
fn the_demo_has_a_day_and_templates_to_try() {
    let mut shell = on_a_fixed_day(opened(1440.0, 900.0));
    command(&mut shell, TODAY);
    assert!(notice(&shell).ends_with("데일리/2026-12-23.md"));
    assert!(shown(&shell, Area::Page).contains("# 2026-12-23"));
    command(&mut shell, TEMPLATE);
    assert_eq!(shown(&shell, Area::Results), "템플릿|데일리|템플릿|회의");
}
