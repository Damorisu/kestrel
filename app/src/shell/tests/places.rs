use super::notes::{Folder, look_around, meeting, section, shown, writing};
use super::*;
use crate::shell::commands::{DISCARD, NEW_NOTE, RELOCATE, RENAME, RESTORE};

pub(super) fn notice(shell: &Shell) -> &str {
    shell.notice.as_ref().map_or("", |(_, notice)| notice)
}

fn finish(shell: &mut Shell) {
    let clock = Instant::now();
    while shell.is_moving() {
        assert!(clock.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
        shell.on_tick(Instant::now()).unwrap();
    }
    shell.list_context(&Fixed).unwrap();
}

fn answer(shell: &mut Shell, id: u16, text: &str) -> String {
    command(shell, id);
    typed(shell, text);
    let rows = shown(shell, Area::Results);
    press(shell, NamedKey::Enter, Modifiers::NONE);
    finish(shell);
    rows
}

pub(super) fn paths(folder: &Folder) -> Vec<String> {
    let entries = kestrel_vault::Vault::open(&folder.0).unwrap().scan();
    entries.unwrap().into_iter().map(|e| e.path).collect()
}

#[test]
fn a_new_name_is_written_over_the_old_one_and_every_link_follows() {
    let folder = Folder::with_notes();
    folder.write("자료.md", "[[첫 모임#다음|지난 모임]]\n");
    folder.write("표.md", "[모임](회의/첫%20모임.md)\n");
    let mut shell = writing(&folder);
    typed(&mut shell, "더 쓴 글");
    command(&mut shell, RENAME);
    assert_eq!(shown(&shell, Area::Field), "첫 모임");
    assert_eq!(shell.copied().as_deref(), Some("첫 모임"));
    assert_eq!(shown(&shell, Area::Results), "지금 이름과 같습니다");
    typed(&mut shell, "둘째 모임");
    assert_eq!(shown(&shell, Area::Results), "‘둘째 모임’ 이름으로 바꾸기");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    finish(&mut shell);
    let told = "이름을 바꿨습니다: 회의/둘째 모임.md · 노트 2개의 링크를 고쳤습니다";
    assert_eq!(notice(&shell), told);
    assert_eq!(folder.read("자료.md"), "[[둘째 모임#다음|지난 모임]]\n");
    assert_eq!(folder.read("표.md"), "[모임](회의/둘째%20모임.md)\n");
    assert!(folder.read("회의/둘째 모임.md").ends_with("끝\n더 쓴 글"));
    assert_eq!(
        paths(&folder),
        ["회의", "회의/둘째 모임.md", "자료.md", "표.md"]
    );
    assert_eq!(shown(&shell, Area::Tabs), "둘째 모임");
    assert!(shown(&shell, Area::Tree).contains("회의|둘째 모임|자료"));
    look_around(&mut shell);
    let links = "2|자료|[[둘째 모임#다음|지난 모임]]|표|[모임](회의/둘째%20모임.md)";
    assert_eq!(section(&shell, "백링크"), links);
    assert!(shell.writing().is_some());
    typed(&mut shell, "!");
    shell.closing();
    assert!(folder.read("회의/둘째 모임.md").ends_with("더 쓴 글!"));
}

#[test]
fn a_name_that_cannot_be_used_says_why_and_does_nothing() {
    let folder = Folder::with_notes();
    folder.write("회의/둘째.md", "");
    let before = paths(&folder);
    let mut shell = meeting(&folder);
    let cases = [
        ("첫 모임", "지금 이름과 같습니다"),
        (" 둘째 ", "같은 이름의 파일이 이미 있습니다"),
        ("a/b", "쓸 수 없는 이름입니다"),
        ("[가]", "쓸 수 없는 이름입니다"),
        (".가", "쓸 수 없는 이름입니다"),
    ];
    for (name, why) in cases {
        assert_eq!(answer(&mut shell, RENAME, name), why, "{name}");
        assert!(shell.palette.is_some());
        press(&mut shell, NamedKey::Escape, Modifiers::NONE);
    }
    command(&mut shell, RENAME);
    send(&mut shell, Event::Edit(Edit::Backspace));
    assert_eq!(shown(&shell, Area::Results), "새 이름을 적으세요");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(paths(&folder), before);
}

#[test]
fn a_note_moves_to_a_folder_that_exists_or_not() {
    let folder = Folder::with_notes();
    std::fs::create_dir(folder.0.join("보관")).unwrap();
    folder.write("보관/옛 글.md", "[[첫 모임]]");
    let mut shell = meeting(&folder);
    command(&mut shell, RELOCATE);
    assert_eq!(shown(&shell, Area::Field), "첫 모임 · 옮길 폴더 찾기");
    let hint = "새 폴더로 옮기려면 이름을 적으세요";
    let rows = format!("볼트 맨 위|보관|{hint}");
    assert_eq!(shown(&shell, Area::Results), rows);
    press(&mut shell, NamedKey::Escape, Modifiers::NONE);
    assert_eq!(
        answer(&mut shell, RELOCATE, "보"),
        "보관|‘보’ 폴더를 만들어 옮기기"
    );
    assert_eq!(notice(&shell), "옮겼습니다: 보관/첫 모임.md");
    let rows = answer(&mut shell, RELOCATE, "2026/12월");
    assert_eq!(rows, "‘2026/12월’ 폴더를 만들어 옮기기");
    assert_eq!(notice(&shell), "옮겼습니다: 2026/12월/첫 모임.md");
    assert_eq!(
        answer(&mut shell, RELOCATE, "맨 위"),
        "볼트 맨 위|‘맨 위’ 폴더를 만들어 옮기기"
    );
    assert_eq!(
        paths(&folder),
        ["보관", "보관/옛 글.md", "자료.md", "첫 모임.md"]
    );
    command(&mut shell, RELOCATE);
    assert_eq!(shown(&shell, Area::Results), format!("보관|{hint}"));
    typed(&mut shell, "보관/..");
    assert_eq!(shown(&shell, Area::Results), "쓸 수 없는 이름입니다");
}

#[test]
fn a_folder_chosen_in_the_sidebar_moves_with_its_open_notes() {
    let folder = Folder::with_notes();
    folder.write("자료.md", "[[회의/첫 모임]] [가](회의/첫%20모임.md)\n");
    std::fs::create_dir(folder.0.join("회의/2027")).unwrap();
    folder.write(
        "회의/2027/계획.md",
        "[위](../첫%20모임.md) [밖](../../자료.md)",
    );
    let mut shell = meeting(&folder);
    press_text(&mut shell, Area::Tree, "회의");
    press_text(&mut shell, Area::Tree, "회의");
    command(&mut shell, RELOCATE);
    assert_eq!(shown(&shell, Area::Field), "회의 · 옮길 폴더 찾기");
    let hint = "새 폴더로 옮기려면 이름을 적으세요";
    assert_eq!(shown(&shell, Area::Results), hint);
    press(&mut shell, NamedKey::Escape, Modifiers::NONE);
    answer(&mut shell, RELOCATE, "회의/안");
    assert_eq!(notice(&shell), "쓸 수 없는 이름입니다");
    answer(&mut shell, RENAME, "모임");
    assert_eq!(
        notice(&shell),
        "이름을 바꿨습니다: 모임 · 노트 1개의 링크를 고쳤습니다"
    );
    assert_eq!(
        folder.read("자료.md"),
        "[[모임/첫 모임]] [가](모임/첫%20모임.md)\n"
    );
    answer(&mut shell, RELOCATE, "묶음");
    let plan = folder.read("묶음/모임/2027/계획.md");
    assert_eq!(plan, "[위](../첫%20모임.md) [밖](../../../자료.md)");
    assert_eq!(shell.note().unwrap().path, "묶음/모임/첫 모임.md");
    assert_eq!(shell.focus, Area::Tree);
    let selected = shell.tree.selected().unwrap();
    assert_eq!(
        shell.notes.as_ref().unwrap().entry(selected).unwrap().path,
        "묶음/모임"
    );
}

#[test]
fn a_discarded_note_leaves_its_tab_and_comes_back() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    typed(&mut shell, "마지막 글");
    command(&mut shell, RESTORE);
    assert_eq!(notice(&shell), "휴지통이 비었습니다");
    assert!(shell.palette.is_none());
    command(&mut shell, DISCARD);
    assert!(notice(&shell).starts_with("휴지통으로 옮겼습니다: 회의/첫 모임.md"));
    assert_eq!(
        (shown(&shell, Area::Tabs).as_str(), shell.focus),
        ("시작", Area::Tabs)
    );
    assert_eq!(paths(&folder), ["자료.md"]);
    assert!(folder.read(".trash/회의/첫 모임.md").ends_with("마지막 글"));
    command(&mut shell, DISCARD);
    assert_eq!(paths(&folder), ["자료.md"]);
    assert_eq!(answer(&mut shell, RESTORE, "모임"), "회의|첫 모임");
    assert_eq!(notice(&shell), "되살렸습니다: 회의/첫 모임.md");
    assert!(folder.0.join("회의").is_dir() && !folder.0.join("회의 2").exists());
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
    assert!(folder.read("회의/첫 모임.md").ends_with("마지막 글"));
    press_text(&mut shell, Area::Tree, "회의");
    command(&mut shell, DISCARD);
    assert_eq!(
        (shown(&shell, Area::Tabs).as_str(), shell.focus),
        ("시작", Area::Tree)
    );
    assert!(shown(&shell, Area::Tree).ends_with("자료"));
    command(&mut shell, RESTORE);
    assert_eq!(shown(&shell, Area::Results), "폴더|회의|회의|첫 모임");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert_eq!(paths(&folder), ["회의", "회의/첫 모임.md", "자료.md"]);
}

#[test]
fn nothing_else_happens_until_a_move_is_done() {
    let (folder, other) = (Folder::with_notes(), Folder::with_notes());
    let mut shell = writing(&folder);
    let id = shell.note().unwrap().id;
    let notes = shell.notes.as_mut().unwrap();
    notes.relocate(id, "회의/새 모임").unwrap();
    assert!(shell.is_moving() && shell.editor().is_none());
    let (text, files) = (shown(&shell, Area::Page), 3);
    for ignored in [Edit::SelectAll, Edit::Backspace] {
        assert!(!shell.event(Event::Edit(ignored), &Fixed).unwrap());
    }
    command(&mut shell, NEW_NOTE);
    shell
        .folder(Binding::OPEN_FOLDER, other.0.clone(), &Fixed)
        .unwrap();
    send(&mut shell, Event::Focus(false));
    send(&mut shell, Event::Focus(true));
    let off = shell.bindings().into_iter().filter(|b| !b.enabled);
    assert!(off.map(|b| b.id).any(|id| id == NEW_NOTE));
    assert_eq!(shell.wake(), Some(Duration::from_millis(100)));
    shell.closing();
    assert!(!shell.is_moving());
    assert_eq!(shown(&shell, Area::Page), text);
    assert_eq!(paths(&folder).len(), files);
    assert!(folder.read("회의/새 모임.md").ends_with("끝\n"));
}

#[test]
fn a_move_that_cannot_finish_says_why_and_changes_nothing() {
    let folder = Folder::with_notes();
    folder.write("자료.md", "[[첫 모임]]");
    folder.allow("자료.md", 0o444);
    let mut shell = meeting(&folder);
    answer(&mut shell, RENAME, "새 이름");
    let told = "링크를 고칠 수 없는 노트가 있어 그대로 두었습니다: 자료.md";
    assert_eq!(notice(&shell), told);
    assert_eq!(paths(&folder), ["회의", "회의/첫 모임.md", "자료.md"]);
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
    folder.write("회의/새 이름.txt", "");
    std::fs::rename(
        folder.0.join("회의/새 이름.txt"),
        folder.0.join("회의/숨은.MD"),
    )
    .unwrap();
    answer(&mut shell, RENAME, "숨은");
    assert_eq!(notice(&shell), "같은 이름의 파일이 이미 있습니다");
}

#[test]
fn a_note_changed_outside_is_settled_before_it_is_renamed() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    typed(&mut shell, "내 글");
    folder.write("회의/첫 모임.md", "바깥 글");
    answer(&mut shell, RENAME, "새 이름");
    assert!(notice(&shell).starts_with("바깥에서 바뀌어 내 글을 따로 저장했습니다"));
    let expected = [
        "회의",
        "회의/첫 모임.md",
        "회의/첫 모임 (충돌).md",
        "자료.md",
    ];
    assert_eq!(paths(&folder), expected);
}

#[test]
fn the_demo_moves_and_discards_only_in_memory() {
    let mut shell = Shell::new(true).unwrap();
    show(&shell, 1440.0, 900.0);
    send(&mut shell, Event::Focus(true));
    press_text(&mut shell, Area::Tree, "시작");
    answer(&mut shell, RENAME, "첫 화면");
    assert_eq!(notice(&shell), "이름을 바꿨습니다: 첫 화면.md");
    answer(&mut shell, RELOCATE, "자료");
    assert_eq!(shell.note().unwrap().path, "자료/첫 화면.md");
    answer(&mut shell, RENAME, "용어");
    assert!(shell.palette.is_some());
    press(&mut shell, NamedKey::Escape, Modifiers::NONE);
    command(&mut shell, DISCARD);
    assert!(!shown(&shell, Area::Tree).contains("첫 화면"));
    assert!(answer(&mut shell, RESTORE, "").ends_with("자료|첫 화면"));
    assert_eq!(shell.note().unwrap().path, "자료/첫 화면.md");
}
