use super::notes::{Folder, look_around, shown, vault};
use super::*;
use crate::shell::commands::{CLOSE_TAB, DISCARD, READ_OR_EDIT, SAVE_NOTE};
use std::fs;

const ORDER: &str =
    "# 순서\n\n검색을 먼저 고친다.\n\n- 전문 검색\n- 빠른 전환\n- 검색 화면\n- 검색 시험\n";

fn sample() -> Folder {
    let folder = Folder::new();
    fs::create_dir(folder.0.join("일")).unwrap();
    folder.write("일/순서.md", ORDER);
    folder.write("검색 메모.md", "---\n상태: 초안\n---\n\n값 #일/검색\n");
    folder.write("회의.md", "검정 색연필 #일\n");
    folder
}

fn answered(shell: &mut Shell) {
    let clock = Instant::now();
    while shell.wake() == Some(Duration::from_millis(4)) {
        assert!(clock.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
        shell.on_tick(Instant::now()).unwrap();
    }
}

fn searching(folder: &Folder) -> Shell {
    let mut shell = vault(folder);
    look_around(&mut shell);
    command(&mut shell, SEARCH_NOTES);
    shell
}

pub(super) fn find(shell: &mut Shell, query: &str) -> String {
    send(shell, Event::Edit(Edit::SelectAll));
    typed(shell, query);
    answered(shell);
    shown(shell, Area::Found)
}

#[test]
fn a_search_lists_notes_with_their_lines_and_opens_there() {
    let folder = sample();
    let mut shell = searching(&folder);
    assert!(shown(&shell, Area::Found).contains("tag:회의"));
    let found =
        "노트 2개|검색 메모|값 #일/검색|일|순서|검색을 먼저 고친다.|- 전문 검색|- 검색 화면";
    assert_eq!(find(&mut shell, "검색"), found);
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(shell.note().unwrap().title, "검색 메모");
    command(&mut shell, SEARCH_NOTES);
    assert_eq!(shown(&shell, Area::Found), found);
    assert_eq!(shell.copied().as_deref(), Some("검색"));
    press_text(&mut shell, Area::Found, "- 검색 화면");
    assert_eq!(shell.note().unwrap().title, "순서");
    command(&mut shell, READ_OR_EDIT);
    command(&mut shell, SEARCH_NOTES);
    for _ in 0..6 {
        press(&mut shell, NamedKey::Down, Modifiers::NONE);
    }
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    let caret = shell.writing().unwrap().editor.selection().start;
    assert!(ORDER[caret..].starts_with("검색 화면"));
    command(&mut shell, SEARCH_NOTES);
    assert_eq!(find(&mut shell, "없는말"), "찾은 노트가 없습니다");
}

#[test]
fn filters_narrow_the_words_and_work_alone() {
    let folder = sample();
    let mut shell = searching(&folder);
    for (query, expected) in [
        ("tag:일", "노트 2개|검색 메모|회의"),
        ("tag:일 검정", "노트 1개|회의|검정 색연필 #일"),
        ("tag:일/검색", "노트 1개|검색 메모"),
        ("path:일/ 전문", "노트 1개|일|순서|- 전문 검색"),
        ("상태:초안", "노트 1개|검색 메모"),
        ("상태:초안 tag:없음", "찾은 노트가 없습니다"),
        ("\"검색 메모\"", "노트 1개|검색 메모"),
    ] {
        assert_eq!(find(&mut shell, query), expected, "{query}");
    }
    assert!(find(&mut shell, " ").contains("이어진 구절"));
}

#[test]
fn a_letter_being_typed_keeps_the_results() {
    let folder = sample();
    let mut shell = searching(&folder);
    for (text, grown) in [
        ("거", true),
        ("검", false),
        ("검ㅅ", true),
        ("검새", true),
        ("검색", false),
    ] {
        let found = find(&mut shell, text);
        assert!(found.contains("검색 메모"), "{text}");
        assert_eq!(found.contains("이어질 글자까지 찾음"), grown, "{text}");
        assert_eq!(
            find(&mut shell, &format!("{text} ")).contains("검색 메모"),
            !grown
        );
    }
}

#[test]
fn results_follow_changes_made_outside() {
    let folder = sample();
    let mut shell = searching(&folder);
    find(&mut shell, "검색");
    press(&mut shell, NamedKey::Down, Modifiers::NONE);
    press(&mut shell, NamedKey::Down, Modifiers::NONE);
    folder.write("검색.md", "새 글\n");
    fs::remove_file(folder.0.join("검색 메모.md")).unwrap();
    look_around(&mut shell);
    let later = Instant::now() + Duration::from_secs(1);
    shell.on_tick(later).unwrap();
    answered(&mut shell);
    let found = "노트 2개|검색|일|순서|검색을 먼저 고친다.|- 전문 검색|- 검색 화면";
    assert_eq!(shown(&shell, Area::Found), found);
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(shell.note().unwrap().title, "순서");
}

#[test]
fn a_discarded_note_leaves_the_results() {
    let folder = sample();
    let mut shell = searching(&folder);
    press_text(&mut shell, Area::Tree, "검색 메모");
    command(&mut shell, DISCARD);
    command(&mut shell, SEARCH_NOTES);
    find(&mut shell, "검색");
    look_around(&mut shell);
    shell
        .on_tick(Instant::now() + Duration::from_secs(1))
        .unwrap();
    answered(&mut shell);
    assert!(shown(&shell, Area::Found).starts_with("노트 1개|일|순서|"));
}

#[test]
fn an_answer_to_words_already_erased_is_dropped() {
    let folder = sample();
    let mut shell = searching(&folder);
    let help = shown(&shell, Area::Found);
    typed(&mut shell, "검색");
    send(&mut shell, Event::Edit(Edit::SelectAll));
    send(&mut shell, Event::Edit(Edit::Backspace));
    answered(&mut shell);
    assert_eq!(shown(&shell, Area::Found), help);
}

#[test]
fn the_search_tab_opens_once_and_closes_with_its_vault() {
    let folder = sample();
    let mut shell = searching(&folder);
    command(&mut shell, SEARCH_NOTES);
    assert_eq!(shown(&shell, Area::Tabs), "검색");
    press(&mut shell, NamedKey::Tab, Modifiers::NONE);
    assert_eq!(shell.focus, Area::Found);
    assert!(shell.editor().is_none());
    press(&mut shell, NamedKey::Tab, Modifiers::SHIFT);
    assert_eq!(shell.focus, Area::SearchField);
    find(&mut shell, "검정");
    command(&mut shell, CLOSE_TAB);
    assert_eq!(shown(&shell, Area::Tabs), "시작");
    command(&mut shell, SEARCH_NOTES);
    assert!(shown(&shell, Area::Found).contains("tag:회의"));
    shell
        .folder(Binding::OPEN_FOLDER, folder.0.clone(), &Fixed)
        .unwrap();
    assert_eq!(shown(&shell, Area::Tabs), "시작");
    let mut empty = Shell::new(false).unwrap();
    show(&empty, 960.0, 600.0);
    command(&mut empty, SEARCH_NOTES);
    assert!(empty.finders.is_empty());
}

fn gathered() -> (Folder, Shell) {
    let folder = Folder::with_notes();
    folder.write("자료.md", "- [x] 모으기\n- [ ] 나누기\n  - [ ] 표 #일\n");
    fs::create_dir(folder.0.join("템플릿")).unwrap();
    folder.write("템플릿/회의.md", "- [ ] 안건\n");
    let mut shell = vault(&folder);
    command(&mut shell, SHOW_TASKS);
    assert_eq!(shown(&shell, Area::Found), "찾는 중|할 일|찾는 중|끝낸 일");
    look_around(&mut shell);
    let later = Instant::now() + Duration::from_secs(1);
    shell.on_tick(later).unwrap();
    (folder, shell)
}

#[test]
fn every_task_is_gathered_and_opens_in_its_note() {
    let (folder, mut shell) = gathered();
    let all = "3|할 일|회의|첫 모임|장소 정하기|자료|나누기|표 #일|1|끝낸 일";
    assert_eq!(shown(&shell, Area::Found), all);
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(shell.note().unwrap().title, "첫 모임");
    press_text(&mut shell, Area::Tabs, "할 일");
    press_text(&mut shell, Area::Found, "끝낸 일");
    assert_eq!(shown(&shell, Area::Found), format!("{all}|자료|모으기"));
    press_text(&mut shell, Area::Found, "나누기");
    command(&mut shell, READ_OR_EDIT);
    command(&mut shell, SHOW_TASKS);
    press_text(&mut shell, Area::Found, "표 #일");
    let editor = &shell.writing().unwrap().editor;
    assert!(editor.text()[editor.selection().start..].starts_with(" ] 표"));
    command(&mut shell, READ_OR_EDIT);
    let at = editor_at(&shell, " ] 나누기");
    shell.note_mut().unwrap().check(at).unwrap();
    command(&mut shell, SAVE_NOTE);
    look_around(&mut shell);
    command(&mut shell, SHOW_TASKS);
    let done = "2|할 일|회의|첫 모임|장소 정하기|자료|표 #일|2|끝낸 일|자료|모으기|나누기";
    assert_eq!(shown(&shell, Area::Found), done);
    assert!(folder.read("자료.md").contains("- [x] 나누기"));
}

fn editor_at(shell: &Shell, text: &str) -> usize {
    shell.note().unwrap().editor.text().find(text).unwrap()
}

#[test]
fn tasks_are_sifted_by_words_and_filters() {
    let (_folder, mut shell) = gathered();
    for (query, expected) in [
        ("표", "1|할 일|자료|표 #일|없음|끝낸 일"),
        ("자료 모으", "없음|할 일|1|끝낸 일"),
        ("첫", "1|할 일|회의|첫 모임|장소 정하기|없음|끝낸 일"),
        ("tag:일", "2|할 일|자료|나누기|표 #일|1|끝낸 일"),
        (
            "path:회의/",
            "1|할 일|회의|첫 모임|장소 정하기|없음|끝낸 일",
        ),
        ("안건", "없음|할 일|없음|끝낸 일"),
    ] {
        assert_eq!(find(&mut shell, query), expected, "{query}");
    }
    find(&mut shell, "모으");
    press_text(&mut shell, Area::Found, "끝낸 일");
    command(&mut shell, SHOW_TASKS);
    for (query, expected) in [
        ("모으기", "없음|할 일|1|끝낸 일|자료|모으기"),
        ("표", "1|할 일|자료|표 #일|없음|끝낸 일"),
        ("모으", "없음|할 일|1|끝낸 일|자료|모으기"),
    ] {
        assert_eq!(find(&mut shell, query), expected, "{query}");
    }
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(shell.note().unwrap().title, "자료");
    command(&mut shell, SEARCH_NOTES);
    assert_eq!(shown(&shell, Area::Tabs), "할 일|자료|검색");
    assert_eq!(find(&mut shell, "참고"), "찾은 노트가 없습니다");
    command(&mut shell, CLOSE_TAB);
    command(&mut shell, SHOW_TASKS);
    assert_eq!(shell.copied().as_deref(), Some("모으"));
    command(&mut shell, CLOSE_TAB);
    assert_eq!(shown(&shell, Area::Tabs), "자료");
}

#[test]
fn a_long_list_of_tasks_says_how_many_are_left_out() {
    let folder = Folder::new();
    folder.write("많음.md", &"- [ ] 일\n".repeat(4_000));
    folder.write("하나 더.md", &"- [ ] 일\n- [x] 끝\n".repeat(1_500));
    let mut shell = vault(&folder);
    look_around(&mut shell);
    command(&mut shell, SHOW_TASKS);
    let finder = shell.finder().unwrap();
    assert!(shown(&shell, Area::Found).starts_with("5500|할 일|많음|일|일|"));
    assert_eq!(finder.tree.is_open(kestrel_ui::Id(2)), Some(false));
    for key in [
        NamedKey::Left,
        NamedKey::Left,
        NamedKey::Down,
        NamedKey::Left,
    ] {
        press(&mut shell, key, Modifiers::NONE);
    }
    let folded = "5500|할 일|많음|하나 더|외 500개|1500|끝낸 일";
    assert_eq!(shown(&shell, Area::Found), folded);
}

#[test]
fn the_demo_searches_its_own_notes() {
    let mut shell = Shell::new(true).unwrap();
    shell.present(View::Search, &Fixed).unwrap();
    assert!(shell.event(Event::Focus(true), &Fixed).unwrap());
    show(&shell, 960.0, 600.0);
    let found = shown(&shell, Area::Found);
    assert!(
        found.starts_with("노트 5개|노트|조합 글자 표시|"),
        "{found}"
    );
    assert!(shell.editor().is_some());
}
