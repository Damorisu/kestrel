use super::*;
use crate::shell::commands::{
    CLOSE_TAB, FIND_TAG, NEW_NOTE, OPEN_PALETTE, READ_OR_EDIT, REDO, SAVE_NOTE, SWITCH_NOTE, UNDO,
};
use kestrel_base::rng::Rng;
use kestrel_macos::CoreMeasure;
use kestrel_ui::{Motion, contrast};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

const MEETING: &str =
    "# 모임\n\n- [ ] 장소 정하기\n\n[[자료]]와 [[빈 이름]]을 본다.\n\n## 다음\n\n끝\n";

pub(super) struct Folder(pub(super) PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        for path in ["", "회의"] {
            let _ = fs::set_permissions(self.0.join(path), fs::Permissions::from_mode(0o755));
        }
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let (process, next) = (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let folder = std::env::temp_dir().join(format!("kestrel-shell-{process}-{next}"));
        fs::create_dir(&folder).unwrap();
        Self(folder.canonicalize().unwrap())
    }

    pub(super) fn with_notes() -> Self {
        let folder = Self::new();
        fs::create_dir(folder.0.join("회의")).unwrap();
        folder.write("회의/첫 모임.md", MEETING);
        folder.write("자료.md", "참고할 글\n");
        folder
    }

    pub(super) fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join(path), text).unwrap();
    }

    pub(super) fn allow(&self, path: &str, mode: u32) {
        fs::set_permissions(self.0.join(path), fs::Permissions::from_mode(mode)).unwrap();
    }

    pub(super) fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }
}

pub(super) fn vault(folder: &Folder) -> Shell {
    let mut shell = Shell::new(false).unwrap();
    show(&shell, 1440.0, 900.0);
    send(&mut shell, Event::Focus(true));
    shell
        .folder(Binding::OPEN_FOLDER, folder.0.clone(), &Fixed)
        .unwrap();
    show(&shell, 1440.0, 900.0);
    shell
}

pub(super) fn meeting(folder: &Folder) -> Shell {
    let mut shell = vault(folder);
    press_text(&mut shell, Area::Tree, "회의");
    press_text(&mut shell, Area::Tree, "첫 모임");
    shell
}

pub(super) fn writing(folder: &Folder) -> Shell {
    let mut shell = meeting(folder);
    command(&mut shell, READ_OR_EDIT);
    go(&mut shell, Motion::TextEnd);
    shell
}

fn go(shell: &mut Shell, to: Motion) {
    send(shell, Event::Edit(Edit::Move { to, shift: false }));
}

pub(super) fn shown(shell: &Shell, area: Area) -> String {
    let window = shell.size.get().unwrap();
    let place = shell.regions(&shell.panes, window).unwrap().get(area);
    let list = shell.frame(window, false, &Fixed).unwrap();
    let texts = list.commands().iter().filter_map(|command| match command {
        Command::Text { text, origin, .. } if place.contains(*origin) => Some(text.as_str()),
        _ => None,
    });
    texts.collect::<Vec<_>>().join("|")
}

fn wait(shell: &mut Shell, seconds: u64) {
    let now = Instant::now() + Duration::from_secs(seconds);
    shell.on_tick(now).unwrap();
    shell.list_context(&Fixed).unwrap();
}

pub(super) fn look_around(shell: &mut Shell) -> Duration {
    shell.notes.as_mut().unwrap().hurry();
    let (clock, mut longest) = (Instant::now(), Duration::ZERO);
    loop {
        let tick = Instant::now();
        shell.on_tick(tick).unwrap();
        shell.list_context(&Fixed).unwrap();
        longest = longest.max(tick.elapsed());
        if shell.wake() != Some(Duration::from_millis(100)) {
            break;
        }
        assert!(clock.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    longest
}

pub(super) fn section(shell: &Shell, name: &str) -> String {
    let all = shown(shell, Area::Records);
    let words: Vec<_> = all.split('|').collect();
    let at = words.iter().position(|word| *word == name).unwrap();
    let names = [
        "에이전트",
        "백링크",
        "링크 안 된 언급",
        "개요",
        "태그",
        "속성",
    ];
    let next = words.iter().skip(at + 1).position(|w| names.contains(w));
    let end = next.map_or(words.len(), |next| at + next);
    let count = [words[at - 1]];
    let rows = words.get(at + 1..end).unwrap_or_default();
    count
        .iter()
        .chain(rows)
        .copied()
        .collect::<Vec<_>>()
        .join("|")
}

fn at_top(shell: &Shell, text: &str) -> bool {
    let window = shell.size.get().unwrap();
    let page = shell.regions(&shell.panes, window).unwrap();
    spot(shell, Area::Page, text).y() - page.get(Area::Page).y() < 80.0
}

fn fills(shell: &Shell, area: Area, wanted: Rgba) -> Vec<Rect> {
    let window = shell.size.get().unwrap();
    let place = shell.regions(&shell.panes, window).unwrap().get(area);
    let list = shell.frame(window, false, &Fixed).unwrap();
    let fill = |command: &Command| match command {
        Command::Fill { rect, color, .. } if *color == wanted => place.intersect(*rect),
        _ => None,
    };
    list.commands().iter().filter_map(fill).collect()
}

#[test]
fn the_first_window_asks_for_a_vault_by_mouse_and_by_key() {
    let folder = Folder::with_notes();
    let ways: [fn(&mut Shell); 2] = [
        |shell| click(shell, Area::OpenButton, 16.0),
        |shell| press(shell, NamedKey::Enter, Modifiers::NONE),
    ];
    for ask in ways {
        let home = Folder::new();
        let shell = Shell::new(false).unwrap();
        let mut shell = shell.at_home(home.0.clone()).unwrap();
        show(&shell, 960.0, 600.0);
        send(&mut shell, Event::Focus(true));
        assert_eq!(shown(&shell, Area::OpenButton), "볼트 열기…  ⌘O");
        ask(&mut shell);
        assert_eq!(shell.requested(), Some(Binding::OPEN_FOLDER));
        let vault = folder.0.clone();
        shell.folder(Binding::OPEN_FOLDER, vault, &Fixed).unwrap();
        assert_eq!(shell.focus, Area::Tabs);
        let start =
            "열린 노트가 없습니다|⌘P|빠른 전환|⇧⌘F|검색|⌘N|새 노트|⌘D|오늘 노트|⌘K|명령 팔레트";
        assert_eq!(shown(&shell, Area::Page), start);
        command(&mut shell, SWITCH_NOTE);
        assert!(shell.palette.is_some());
        let shell = Shell::new(false).unwrap();
        let shell = shell.at_home(home.0.clone()).unwrap();
        assert_eq!(shell.focus, Area::Tabs);
    }
}

#[test]
fn the_palette_says_what_it_finds_and_where_it_is() {
    let folder = Folder::with_notes();
    folder.write("회의/자료.md", "같은 제목");
    let mut shell = vault(&folder);
    command(&mut shell, OPEN_PALETTE);
    assert_eq!(shown(&shell, Area::Field), "명령 찾기");
    let commands = shown(&shell, Area::Results);
    assert!(
        commands.starts_with("⌘N|새 노트|⌘D|오늘 노트|⌘O|볼트 열기…|⌘P|빠른 전환"),
        "{commands}"
    );
    command(&mut shell, SWITCH_NOTE);
    assert_eq!(shown(&shell, Area::Field), "노트 찾기");
    typed(&mut shell, "자료");
    assert_eq!(shown(&shell, Area::Field), "자료");
    assert_eq!(shown(&shell, Area::Results), "회의|자료|자료");
}

#[test]
fn a_notice_is_marked_red_only_when_something_failed() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", "[바깥](주소) [[그림.png]]");
    let mut shell = meeting(&folder);
    let theme = Theme::new(Mode::Light);
    let (red, blue) = (theme.color(Role::Danger), theme.color(Role::Focus));
    for (text, marks) in [("바깥", [0, 1]), ("그림.png", [1, 0])] {
        press_text(&mut shell, Area::Page, text);
        let seen = [red, blue].map(|color| fills(&shell, Area::Status, color).len());
        assert_eq!(seen, marks, "{text}");
    }
    press(&mut shell, NamedKey::Down, Modifiers::NONE);
    assert!(fills(&shell, Area::Status, red).is_empty());
}

#[test]
fn only_a_long_note_shows_how_far_it_is_read() {
    let folder = Folder::with_notes();
    folder.write("자료.md", &"한 문단\n\n".repeat(200));
    let Rgba { r, g, b, .. } = Theme::new(Mode::Light).color(Role::Muted);
    let bars = |shell: &Shell| fills(shell, Area::Page, Rgba::new(r, g, b, 0xC0));
    let mut shell = meeting(&folder);
    assert!(bars(&shell).is_empty());
    command(&mut shell, READ_OR_EDIT);
    assert!(bars(&shell).is_empty());
    press_text(&mut shell, Area::Tree, "자료");
    let start = bars(&shell);
    press(&mut shell, NamedKey::End, Modifiers::NONE);
    let end = bars(&shell);
    assert_eq!((start.len(), end.len()), (1, 1));
    assert!(end[0].y() > start[0].bottom());
    command(&mut shell, READ_OR_EDIT);
    go(&mut shell, Motion::TextEnd);
    let editing = bars(&shell);
    assert_eq!(editing.len(), 1);
    assert!(editing[0].y() > start[0].bottom());
}

#[test]
fn a_struck_word_is_crossed_by_a_whole_point() {
    let folder = Folder::with_notes();
    folder.write("자료.md", "앞 ~~지운 글~~ 뒤");
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "자료");
    let color = Theme::new(Mode::Light).color(Role::Muted);
    let lines = fills(&shell, Area::Page, color);
    assert_eq!(lines.len(), 1);
    assert_eq!((lines[0].h(), lines[0].y().fract()), (1.0, 0.0));
    assert!(lines[0].w() > 30.0);
}

#[test]
fn a_note_opens_for_reading_then_edits_save_after_a_pause() {
    let folder = Folder::with_notes();
    let mut shell = vault(&folder);
    assert!(!shown(&shell, Area::Tree).contains("첫 모임"));
    press_text(&mut shell, Area::Tree, "회의");
    press_text(&mut shell, Area::Tree, "첫 모임");
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
    let page = shown(&shell, Area::Page);
    assert!(
        page.starts_with("모임|") && page.contains("장소 정하기"),
        "{page}"
    );
    command(&mut shell, READ_OR_EDIT);
    assert!(shown(&shell, Area::Page).starts_with("# 모임|"));
    go(&mut shell, Motion::TextEnd);
    typed(&mut shell, "- [ ] 자료 모으기");
    let saved = format!("{MEETING}- [ ] 자료 모으기");
    assert!(shown(&shell, Area::Summary).contains("저장 대기"));
    assert!(shell.wake().unwrap() <= Duration::from_secs(1));
    wait(&mut shell, 0);
    assert_eq!(folder.read("회의/첫 모임.md"), MEETING);
    wait(&mut shell, 1);
    assert_eq!(folder.read("회의/첫 모임.md"), saved);
    assert!(shown(&shell, Area::Summary).contains("저장됨"));
}

#[test]
fn leaving_closing_and_quitting_save_at_once() {
    let ways: [fn(&mut Shell); 4] = [
        |shell| send(shell, Event::Focus(false)),
        |shell| command(shell, SAVE_NOTE),
        |shell| command(shell, CLOSE_TAB),
        Client::closing,
    ];
    for leave in ways {
        let folder = Folder::with_notes();
        let mut shell = writing(&folder);
        typed(&mut shell, "덧붙임");
        leave(&mut shell);
        assert!(folder.read("회의/첫 모임.md").ends_with("끝\n덧붙임"));
    }
}

#[test]
fn hangul_is_composed_in_the_note_and_undone_as_one_step() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    for step in ["ㅎ", "하", "한"] {
        let mark = Edit::Mark {
            text: step.to_owned(),
            selected: step.len()..step.len(),
            replace: None,
        };
        send(&mut shell, Event::Edit(mark));
        assert!(shell.editor().is_some());
        assert!(shown(&shell, Area::Page).ends_with(step));
    }
    typed(&mut shell, "한");
    assert_eq!(shell.note().unwrap().editor.text(), format!("{MEETING}한"));
    command(&mut shell, UNDO);
    assert_eq!(shell.note().unwrap().editor.text(), MEETING);
    command(&mut shell, REDO);
    command(&mut shell, SAVE_NOTE);
    assert_eq!(folder.read("회의/첫 모임.md"), format!("{MEETING}한"));
}

#[test]
fn outside_changes_show_up_unless_text_is_waiting_to_be_saved() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    folder.write("회의/첫 모임.md", "# 새 제목\n");
    wait(&mut shell, 0);
    assert_eq!(shown(&shell, Area::Page), "새 제목");
    command(&mut shell, READ_OR_EDIT);
    go(&mut shell, Motion::TextEnd);
    typed(&mut shell, "내 글");
    folder.write("회의/첫 모임.md", "바깥 글\n");
    wait(&mut shell, 1);
    assert_eq!(folder.read("회의/첫 모임.md"), "바깥 글\n");
    assert_eq!(folder.read("회의/첫 모임 (충돌).md"), "# 새 제목\n내 글");
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임 (충돌)");
    typed(&mut shell, "!");
    wait(&mut shell, 1);
    assert_eq!(folder.read("회의/첫 모임 (충돌).md"), "# 새 제목\n내 글!");
    press_text(&mut shell, Area::Tree, "첫 모임");
    assert_eq!(shown(&shell, Area::Page), "바깥 글");
}

#[test]
fn a_note_deleted_outside_is_written_again() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    typed(&mut shell, "남길 글");
    fs::remove_file(folder.0.join("회의/첫 모임.md")).unwrap();
    wait(&mut shell, 1);
    assert!(folder.read("회의/첫 모임.md").ends_with("남길 글"));
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
}

#[test]
fn a_failed_save_keeps_the_note_open_and_says_why() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    typed(&mut shell, "\n# 새 제목\n내 글");
    folder.allow("회의", 0o555);
    command(&mut shell, CLOSE_TAB);
    assert!(shell.note().unwrap().is_unsaved());
    assert_eq!(section(&shell, "개요"), "3|모임|다음|새 제목");
    assert!(shown(&shell, Area::Status).contains("쓸 권한이 없어"));
    assert!(shell.wake().unwrap() > Duration::ZERO);
    folder.allow("회의", 0o755);
    command(&mut shell, CLOSE_TAB);
    assert!(shell.note().is_none());
    assert_eq!(shown(&shell, Area::Tabs), "시작");
    assert!(folder.read("회의/첫 모임.md").ends_with("내 글"));
}

#[test]
fn one_failed_note_does_not_hold_back_the_others() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    typed(&mut shell, "막힌 글");
    press_text(&mut shell, Area::Tree, "자료");
    command(&mut shell, READ_OR_EDIT);
    typed(&mut shell, "둘 ");
    folder.allow("회의", 0o555);
    wait(&mut shell, 1);
    assert_eq!(folder.read("자료.md"), "둘 참고할 글\n");
    assert!(shown(&shell, Area::Status).contains("쓸 권한이 없어"));
    folder.allow("회의", 0o755);
    wait(&mut shell, 20);
    assert!(folder.read("회의/첫 모임.md").ends_with("막힌 글"));
}

#[test]
fn a_read_only_note_is_kept_as_a_copy() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    folder.allow("회의/첫 모임.md", 0o444);
    typed(&mut shell, "내 글");
    wait(&mut shell, 1);
    assert_eq!(folder.read("회의/첫 모임.md"), MEETING);
    assert!(folder.read("회의/첫 모임 (사본).md").ends_with("내 글"));
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임 (사본)");
    assert!(shown(&shell, Area::Status).contains("쓸 수 없는 노트라"));
}

#[test]
fn text_that_cannot_be_saved_is_kept_aside_when_quitting() {
    let (home, folder) = (Folder::new(), Folder::with_notes());
    let start = || Shell::new(false).unwrap().at_home(home.0.clone()).unwrap();
    let mut shell = start();
    show(&shell, 1440.0, 900.0);
    send(&mut shell, Event::Focus(true));
    shell
        .folder(Binding::OPEN_FOLDER, folder.0.clone(), &Fixed)
        .unwrap();
    show(&shell, 1440.0, 900.0);
    press_text(&mut shell, Area::Tree, "자료");
    command(&mut shell, READ_OR_EDIT);
    typed(&mut shell, "내 글 ");
    folder.allow("", 0o555);
    shell.closing();
    folder.allow("", 0o755);
    assert_eq!(folder.read("자료.md"), "참고할 글\n");
    assert_eq!(
        home.read(".kestrel/app/unsaved/자료.md"),
        "내 글 참고할 글\n"
    );
    let shell = start();
    assert!(show(&shell, 1440.0, 900.0).contains("저장하지 못했던 글"));
}

#[test]
fn copies_of_oddly_named_notes_keep_their_own_numbers() {
    let folder = Folder::new();
    for name in ["C# [초안].md", "C   초안 (충돌).md", "끝.md"] {
        folder.write(name, "처음\n");
    }
    let mut shell = vault(&folder);
    fs::remove_file(folder.0.join("C   초안 (충돌).md")).unwrap();
    press_text(&mut shell, Area::Tree, "C# [초안]");
    command(&mut shell, READ_OR_EDIT);
    typed(&mut shell, "내 글 ");
    folder.write("C# [초안].md", "바깥\n");
    wait(&mut shell, 1);
    assert_eq!(folder.read("C   초안 (충돌).md"), "내 글 처음\n");
    folder.write("새 글.md", "");
    send(&mut shell, Event::Focus(true));
    let rows = shell.notes.as_ref().unwrap().note_rows();
    let ids: std::collections::HashSet<_> = rows.iter().map(|row| row.id).collect();
    assert_eq!((rows.len(), ids.len()), (4, 4));
}

#[test]
fn too_many_open_notes_are_refused_with_a_reason() {
    let folder = Folder::new();
    for n in 0..101 {
        folder.write(&format!("{n}.md"), "글");
    }
    let mut shell = vault(&folder);
    let rows = shell.notes.as_ref().unwrap().note_rows();
    for row in &rows {
        shell.open_note(row.id, &Fixed).unwrap();
    }
    let (_, notice) = shell.notice.as_ref().unwrap();
    assert!(notice.contains("열린 노트가 너무 많습니다"));
    assert_eq!(shell.tabs.selected(), rows.get(99).map(|row| row.id));
}

#[test]
fn quick_switch_finds_notes_by_initials() {
    let folder = Folder::with_notes();
    let mut shell = vault(&folder);
    command(&mut shell, SWITCH_NOTE);
    typed(&mut shell, "ㅊㅁㅇ");
    assert_eq!(shell.palette.as_ref().unwrap().rows, 1);
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert!(shell.palette.is_none());
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
    assert!(shown(&shell, Area::Tree).contains("첫 모임"));
}

#[test]
fn a_new_note_opens_beside_the_chosen_one_ready_to_type() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    command(&mut shell, NEW_NOTE);
    assert!(folder.0.join("회의/제목 없음.md").is_file());
    typed(&mut shell, "첫 글");
    command(&mut shell, CLOSE_TAB);
    assert_eq!(folder.read("회의/제목 없음.md"), "첫 글");
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
}

#[test]
fn links_open_notes_and_checkboxes_change_the_source() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    let task = spot(&shell, Area::Page, "장소 정하기");
    point(
        &mut shell,
        PointerKind::Down,
        task.x() - 18.0,
        task.y() - 4.0,
    );
    point(&mut shell, PointerKind::Up, task.x() - 18.0, task.y() - 4.0);
    wait(&mut shell, 1);
    assert_eq!(
        folder.read("회의/첫 모임.md"),
        MEETING.replace("[ ]", "[x]")
    );
    press_text(&mut shell, Area::Page, "자료");
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임|자료");
    assert_eq!(shown(&shell, Area::Page), "참고할 글");
}

#[test]
fn the_outline_lists_headings_and_moves_the_caret() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    assert_eq!(section(&shell, "개요"), "2|모임|다음");
    go(&mut shell, Motion::TextStart);
    typed(&mut shell, "머리말 가\n\n");
    go(&mut shell, Motion::TextEnd);
    for (heading, line) in [("모임", "# 모임"), ("다음", "## 다음"), ("다음", "## 다음")]
    {
        press_text(&mut shell, Area::Records, heading);
        let editor = &shell.note().unwrap().editor;
        assert!(editor.text()[editor.selection().start..].starts_with(line));
        go(&mut shell, Motion::TextEnd);
    }
    typed(&mut shell, "\n### 끝");
    wait(&mut shell, 1);
    assert!(folder.read("회의/첫 모임.md").ends_with("끝\n\n### 끝"));
    assert_eq!(section(&shell, "개요"), "3|모임|다음|끝");
    assert_eq!(shell.context.tree.selected(), Some(Id((2 << 20) + 1)));
    send(&mut shell, Event::Focus(false));
    folder.write("회의/첫 모임.md", "글만 있다\n");
    send(&mut shell, Event::Focus(true));
    assert_eq!(section(&shell, "개요"), "없음");
}

#[test]
fn a_long_note_is_counted_again_after_it_is_saved() {
    let folder = Folder::with_notes();
    folder.write("긴 글.md", &"가나다라마바사\n\n".repeat(4_000));
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "긴 글");
    look_around(&mut shell);
    assert!(shown(&shell, Area::Summary).contains("글자 28000자"));
    command(&mut shell, READ_OR_EDIT);
    typed(&mut shell, "# 새 제목 #새것\n\n");
    wait(&mut shell, 1);
    assert!(folder.read("긴 글.md").starts_with("# 새 제목"));
    look_around(&mut shell);
    assert_eq!(section(&shell, "개요"), "1|새 제목 #새것");
    assert_eq!(section(&shell, "태그"), "1|#새것");
    assert!(shown(&shell, Area::Summary).contains("글자 28007자"));
}

#[test]
fn each_tab_keeps_its_own_text() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    typed(&mut shell, "하나");
    press_text(&mut shell, Area::Tree, "자료");
    command(&mut shell, READ_OR_EDIT);
    typed(&mut shell, "둘 ");
    press_text(&mut shell, Area::Tabs, "첫 모임");
    assert!(shown(&shell, Area::Page).ends_with("하나"));
    wait(&mut shell, 1);
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임|자료");
    assert!(shown(&shell, Area::Summary).starts_with("첫 모임|"));
    assert_eq!(folder.read("자료.md"), "둘 참고할 글\n");
    assert!(folder.read("회의/첫 모임.md").ends_with("하나"));
}

#[test]
fn the_last_vault_opens_again_and_a_missing_one_is_reported() {
    let (home, folder) = (Folder::new(), Folder::with_notes());
    let start = || Shell::new(false).unwrap().at_home(home.0.clone()).unwrap();
    let mut shell = start();
    assert!(shell.notes.is_none());
    shell
        .folder(Binding::OPEN_FOLDER, folder.0.clone(), &Fixed)
        .unwrap();
    assert_eq!(start().notes.as_ref().unwrap().count(), 2);
    let own = fs::metadata(home.0.join(".kestrel/app")).unwrap();
    assert_eq!(own.permissions().mode() & 0o777, 0o700);
    drop(folder);
    let shell = start();
    assert!(shell.notes.is_none());
    assert!(show(&shell, 960.0, 600.0).contains("볼트 폴더를 열 수 없습니다"));
}

#[test]
fn each_vault_opens_the_way_it_was_left() {
    let (home, one, two) = (Folder::new(), Folder::with_notes(), Folder::with_notes());
    let start = || {
        let mut shell = Shell::new(false).unwrap().at_home(home.0.clone()).unwrap();
        show(&shell, 1440.0, 900.0);
        send(&mut shell, Event::Focus(true));
        shell
    };
    let place = |x: u32| Some(format!("{x} 77 1440 932 0 0 1728 1084 "));
    let mut shell = start();
    shell.placed(place(1));
    assert_eq!(shell.placement(), place(1));
    shell
        .folder(Binding::OPEN_FOLDER, one.0.clone(), &Fixed)
        .unwrap();
    assert_eq!(shell.placement(), None);
    shell.panes.sidebar.resize(40.0).unwrap();
    command(&mut shell, TOGGLE_CONTEXT);
    shell.placed(place(2));
    shell
        .folder(Binding::OPEN_FOLDER, two.0.clone(), &Fixed)
        .unwrap();
    assert_eq!(shell.placement(), None);
    assert_eq!(widths(&mut shell), [280.0, 0.0]);
    command(&mut shell, TOGGLE_CONTEXT);
    shell.placed(place(3));
    shell.placed(None);
    let mut shell = start();
    assert_eq!(shell.placement(), place(3));
    assert_eq!(widths(&mut shell), [280.0, 280.0]);
    shell
        .folder(Binding::OPEN_FOLDER, one.0.clone(), &Fixed)
        .unwrap();
    assert_eq!(shell.placement(), place(2));
    assert_eq!(widths(&mut shell), [280.0, 0.0]);
    command(&mut shell, TOGGLE_CONTEXT);
    assert_eq!(widths(&mut shell), [280.0, 280.0]);
}

#[test]
fn a_broken_layout_never_stops_a_vault_from_opening() {
    let (home, folder) = (Folder::new(), Folder::with_notes());
    let start = || Shell::new(false).unwrap().at_home(home.0.clone()).unwrap();
    let mut shell = start();
    shell
        .folder(Binding::OPEN_FOLDER, folder.0.clone(), &Fixed)
        .unwrap();
    shell.placed(None);
    let layouts = home.0.join(".kestrel/app/layouts");
    let kept = fs::read_dir(&layouts).unwrap().next().unwrap().unwrap();
    assert_eq!(kept.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    let long = format!("\n{} open 280 open", "9".repeat(400));
    let cases: [(&[u8], [f64; 2]); 7] = [
        (b"", [240.0, 280.0]),
        (b"\n", [240.0, 280.0]),
        (b"\xff\n200 open 300 open", [240.0, 280.0]),
        (b"\n200 open", [200.0, 280.0]),
        (b"\nNaN open -1 closed", [240.0, 280.0]),
        (b"\n1 open 9999 closed", [180.0, 0.0]),
        (long.as_bytes(), [240.0, 280.0]),
    ];
    for (bytes, expected) in cases {
        fs::write(kept.path(), bytes).unwrap();
        let mut shell = start();
        show(&shell, 1440.0, 900.0);
        assert_eq!(widths(&mut shell), expected, "{bytes:?}");
        assert_eq!(shell.notes.as_ref().unwrap().count(), 2);
    }
}

#[test]
fn the_demo_never_writes_and_cannot_open_a_folder() {
    let mut shell = opened(1440.0, 900.0);
    let open = shell
        .bindings()
        .into_iter()
        .find(|b| b.id == Binding::OPEN_FOLDER);
    assert!(!open.unwrap().enabled);
    press_text(&mut shell, Area::Tree, "검토 목록");
    command(&mut shell, READ_OR_EDIT);
    typed(&mut shell, "연습 ");
    command(&mut shell, SAVE_NOTE);
    assert!(shell.wake().is_none());
    assert!(shown(&shell, Area::Page).starts_with("연습 ---|상태: 초안"));
}

#[test]
fn unreadable_notes_say_why_and_open_nothing() {
    let folder = Folder::with_notes();
    fs::write(folder.0.join("그림.md"), b"\xff\xfe\x00").unwrap();
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "그림");
    assert!(shown(&shell, Area::Status).contains("UTF-8 글이 아니어서"));
    assert_eq!(shown(&shell, Area::Tabs), "시작");
    assert!(shell.at_home(Path::new("/missing").to_path_buf()).is_ok());
}

#[test]
fn an_open_note_that_became_unreadable_says_so_once() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    look_around(&mut shell);
    fs::write(folder.0.join("회의/첫 모임.md"), b"\xFF\xFE").unwrap();
    assert!(shell.tick(&Fixed).unwrap());
    assert!(show(&shell, 1440.0, 900.0).contains("UTF-8 글이 아니어서"));
    assert!(!shell.tick(&Fixed).unwrap());
    assert!(shown(&shell, Area::Page).contains("장소 정하기"));
}

#[test]
fn a_link_changes_color_once_its_note_exists() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    let color = |shell: &Shell| {
        let at = spot(shell, Area::Page, "빈 이름");
        let list = shell.frame(size(1440.0, 900.0), false, &Fixed).unwrap();
        let found = list.commands().iter().find_map(|command| match command {
            Command::Text { origin, color, .. } if *origin == at => Some(*color),
            _ => None,
        });
        found.unwrap()
    };
    let theme = Theme::new(Mode::Light);
    assert_eq!(color(&shell), theme.color(Role::Muted));
    folder.write("빈 이름.md", "");
    send(&mut shell, Event::Focus(true));
    assert_eq!(color(&shell), theme.color(Role::Focus));
}

const COLORFUL: &str = "---
상태: 진행
---
# 제목

##### 작은 제목

- [x] 끝난 [[자료]] `코드`

> [!warning] 주의 `코드`
> ==강조 [바깥](주소) [[자료]] [[없는 노트]] ~~지운 글~~ `코드`==

숨은 \u{202E} 글과 [바깥](주소), [[없는 노트]], #태그, ==\u{202E}==

| `머리` | [[자료]] |
|---|---|
| ==[바깥](주소)== | ~~지운 글~~ |

~~~rust
let 값 = \"\u{202E}\";
~~~
";

fn faint(shell: &Shell, dark: bool) -> Vec<String> {
    let window = Rect::new(0.0, 0.0, 1440.0, 900.0).unwrap();
    let list = shell.frame(window.size(), dark, &Fixed).unwrap();
    let (mut clips, mut fills, mut found) = (vec![Some(window)], Vec::new(), Vec::new());
    for command in list.commands() {
        let clip = clips.last().copied().flatten();
        match command {
            Command::PushClip(area) => clips.push(clip.and_then(|clip| clip.intersect(*area))),
            Command::PopClip => drop(clips.pop()),
            Command::Fill { rect, color, .. } => {
                let seen = clip.and_then(|clip| clip.intersect(*rect));
                fills.extend(seen.map(|rect| (rect, *color)));
            }
            Command::Text {
                origin,
                color,
                text,
                ..
            } => {
                let at = Point::new(origin.x() + 1.0, origin.y() - 4.0).unwrap();
                let beneath = fills.iter().filter(|(rect, _)| rect.contains(at));
                let back = beneath.fold(Rgba::rgb(0, 0, 0), |under, (_, over)| {
                    let share = f64::from(over.a) / 255.0;
                    let mix = |under: u8, over: u8| {
                        (f64::from(under) * (1.0 - share) + f64::from(over) * share).round() as u8
                    };
                    Rgba::rgb(
                        mix(under.r, over.r),
                        mix(under.g, over.g),
                        mix(under.b, over.b),
                    )
                });
                if clip.is_some_and(|clip| clip.contains(at)) && contrast(*color, back) < 4.5 {
                    found.push(format!("{text} {color} on {back}"));
                }
            }
            Command::Picture { .. } | Command::Line { .. } | Command::Polygon { .. } => {}
        }
    }
    found
}

#[test]
fn every_text_is_readable_on_what_lies_beneath() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", COLORFUL);
    let mut reading = meeting(&folder);
    press_text(&mut reading, Area::Page, "바깥");
    assert!(show(&reading, 1440.0, 900.0).contains("바깥 주소: 주소"));
    let mut editing = writing(&folder);
    send(&mut editing, Event::Edit(Edit::SelectAll));
    let mut palette = opened(1440.0, 900.0);
    command(&mut palette, OPEN_PALETTE);
    let first = Shell::new(false).unwrap();
    show(&first, 1440.0, 900.0);
    let screens = [
        reading,
        editing,
        opened(1440.0, 900.0),
        palette,
        first,
        vault(&folder),
    ];
    let both = |shell| [faint(shell, false), faint(shell, true)].concat();
    let found: Vec<_> = screens.iter().flat_map(both).collect();
    assert!(found.is_empty(), "{found:#?}");
}

pub(super) fn rewrite(shell: &mut Shell, text: &str, measure: &dyn Measure) {
    for edit in [
        Edit::SelectAll,
        Edit::Insert {
            text: text.to_owned(),
            replace: None,
        },
    ] {
        shell.event(Event::Edit(edit), measure).unwrap();
    }
}

pub(super) fn example(measure: &dyn Measure) -> Shell {
    let mut shell = Shell::new(true).unwrap();
    shell.frame(size(1440.0, 900.0), false, measure).unwrap();
    shell.event(Event::Focus(true), measure).unwrap();
    shell.present(View::Edit, measure).unwrap();
    shell
}

#[test]
fn notes_beyond_the_limits_of_one_picture_still_open() {
    let measure = CoreMeasure::new().unwrap();
    let mut shell = example(&measure);
    let row = |cell: &str| cell.repeat(40_000) + "|\n";
    for text in [
        [row("|a"), row("|-"), row("|b")].concat(),
        "*\u{200B}*\u{200B}".repeat(60_000),
        "# 제목\n".repeat(120_000),
        (1..60).map(|n| "> ".repeat(n) + "[!note]\n").collect(),
    ] {
        rewrite(&mut shell, &text, &measure);
        for _ in 0..2 {
            let shown = shell.frame(size(960.0, 600.0), false, &measure);
            let start: String = text.chars().take(12).collect();
            assert!(shown.is_ok(), "{start:?} {:?}", shown.err());
            shell.command(READ_OR_EDIT, &measure).unwrap();
        }
    }
}

#[test]
fn any_text_draws_while_reading_and_editing() {
    let parts = [
        "\n",
        "\n\n",
        "> ",
        ">",
        "- ",
        "    ",
        "1. ",
        "- [ ] ",
        "# ",
        "~~~\n",
        "|a|b|\n|-|:-:|\n",
        "|",
        "---\n",
        "> [!note]\n",
        "[[검토 목록]]",
        "[[글#곳|이름]]",
        "![[그림]]",
        "[글](주소)",
        "![그림](a.png)",
        "#태그 ",
        "==글==",
        "~~글~~",
        "**굵게**",
        "*기울임*",
        "`코드`",
        "`\u{200B}`",
        "&#0;",
        "가나다",
        "긴낱말이계속이어진다",
        "word ",
        "漢字",
        "\t",
        "\u{200B}",
        "\u{202E}",
        "\u{301}",
        "\u{FEFF}",
        "👩\u{200D}💻",
        "שלום ",
        "مرحبا ",
    ];
    let moves = [
        Motion::WordLeft,
        Motion::WordRight,
        Motion::LineStart,
        Motion::TextStart,
        Motion::TextEnd,
    ];
    let measure = CoreMeasure::new().unwrap();
    let mut shell = example(&measure);
    for seed in 0..200 {
        let mut rng = Rng::from_seed(seed);
        let count = 1 + rng.below(24);
        let text: String = (0..count).map(|_| *rng.pick(&parts).unwrap()).collect();
        let window = size(*rng.pick(&[200.0, 560.0, 960.0, 1440.0]).unwrap(), 600.0);
        rewrite(&mut shell, &text, &measure);
        for _ in 0..6 {
            let shift = rng.chance(1, 2);
            let to = *rng.pick(&moves).unwrap();
            for edit in [Edit::Move { to, shift }, Edit::Left { shift: true }] {
                shell.event(Event::Edit(edit), &measure).unwrap();
                let shown = shell.frame(window, false, &measure);
                assert!(shown.is_ok(), "{seed} {text:?} {:?}", shown.err());
            }
        }
        shell.command(READ_OR_EDIT, &measure).unwrap();
        for _ in 0..3 {
            let shown = shell.frame(window, false, &measure);
            assert!(shown.is_ok(), "{seed} {text:?} {:?}", shown.err());
            let (x, y) = (rng.below(1440) as f64, rng.below(600) as f64);
            let at = Point::new(x, y).unwrap();
            let left = Some(PointerButton::Left);
            let press = PointerEvent::new(PointerKind::Drag, at, left, 1).unwrap();
            shell.event(Event::Pointer(press), &measure).unwrap();
        }
        shell.command(READ_OR_EDIT, &measure).unwrap();
    }
}

#[test]
fn a_shortcut_leaves_the_palette_for_what_it_opened() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    command(&mut shell, OPEN_PALETTE);
    command(&mut shell, NEW_NOTE);
    assert!(shell.palette.is_none());
    typed(&mut shell, "첫 글");
    wait(&mut shell, 1);
    assert_eq!(folder.read("회의/제목 없음.md"), "첫 글");
    let other = Folder::new();
    other.write("하나.md", "글");
    command(&mut shell, SWITCH_NOTE);
    shell
        .folder(Binding::OPEN_FOLDER, other.0.clone(), &Fixed)
        .unwrap();
    assert!(shell.palette.is_none());
    assert!(shown(&shell, Area::Tree).contains("하나"));
}

#[test]
fn opening_a_vault_from_the_palette_asks_the_window_once() {
    let folder = Folder::with_notes();
    let mut shell = vault(&folder);
    command(&mut shell, OPEN_PALETTE);
    typed(&mut shell, "ㅂㅌㅇㄱ");
    assert_eq!(shell.requested(), None);
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert!(shell.palette.is_none());
    assert_eq!(shell.requested(), Some(Binding::OPEN_FOLDER));
    assert_eq!(shell.requested(), None);
}

#[test]
fn the_longest_names_open_and_save() {
    let folder = Folder::new();
    let names = ["가", "\u{1100}\u{1161}", "😀"].map(|unit| {
        let name = unit.repeat(252 / unit.encode_utf16().count());
        format!("{name}.md")
    });
    for name in &names {
        folder.write(name, "글");
    }
    let mut shell = vault(&folder);
    let rows = shell.notes.as_ref().unwrap().note_rows();
    assert_eq!(rows.len(), names.len());
    for row in rows {
        assert!(shell.open_note(row.id, &Fixed).unwrap());
        assert!(shell.note().is_some_and(|note| note.id == row.id));
        command(&mut shell, READ_OR_EDIT);
        go(&mut shell, Motion::TextEnd);
        typed(&mut shell, " 더");
    }
    wait(&mut shell, 1);
    for name in &names {
        assert_eq!(folder.read(name), "글 더");
    }
}

#[test]
fn a_link_reaches_a_heading_longer_than_its_row() {
    let folder = Folder::new();
    let heading = "긴 제목".repeat(60);
    let lines = "글\n\n".repeat(200);
    let text = format!("[[#{heading}|가기]]\n\n{lines}# {heading}\n\n{lines}");
    folder.write("하나.md", &text);
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "하나");
    press_text(&mut shell, Area::Page, "가기");
    show(&shell, 1440.0, 900.0);
    assert!(shown(&shell, Area::Page).contains("긴 제목긴 제목"));
}

#[test]
fn a_backlink_shows_its_line_and_opens_there() {
    let folder = Folder::with_notes();
    let lines = "글\n\n".repeat(100);
    let text = format!("{lines}여기서 [[자료]]를 본다\n\n{lines}[다시](../자료.md)\n\n{lines}");
    folder.write("회의/첫 모임.md", &text);
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "자료");
    look_around(&mut shell);
    let links = "1|회의|첫 모임|여기서 [[자료]]를 본다|[다시](../자료.md)";
    assert_eq!(section(&shell, "백링크"), links);
    press_text(&mut shell, Area::Records, "여기서 [[자료]]를 본다");
    assert_eq!(shown(&shell, Area::Tabs), "자료|첫 모임");
    assert!(at_top(&shell, "여기서 "));
    press_text(&mut shell, Area::Tabs, "자료");
    press_text(&mut shell, Area::Records, "[다시](../자료.md)");
    assert!(at_top(&shell, "다시"));
    command(&mut shell, READ_OR_EDIT);
    press_text(&mut shell, Area::Tabs, "자료");
    press_text(&mut shell, Area::Records, "여기서 [[자료]]를 본다");
    let editor = &shell.note().unwrap().editor;
    assert!(editor.text()[editor.selection().start..].starts_with("[[자료]]를"));
    press_text(&mut shell, Area::Tabs, "자료");
    press_text(&mut shell, Area::Records, "첫 모임");
    assert_eq!(
        shell.tabs.selected(),
        shell.notes.as_ref().unwrap().find("첫 모임")
    );
    fs::remove_file(folder.0.join("회의/첫 모임.md")).unwrap();
    press_text(&mut shell, Area::Tabs, "자료");
    look_around(&mut shell);
    assert_eq!(section(&shell, "백링크"), "없음");
}

#[test]
fn links_are_counted_as_soon_as_they_are_saved() {
    let folder = Folder::with_notes();
    let mut shell = vault(&folder);
    assert!(shown(&shell, Area::Status).contains("연결 찾는 중"));
    press_text(&mut shell, Area::Tree, "자료");
    assert!(section(&shell, "백링크").starts_with("찾는 중"));
    look_around(&mut shell);
    assert!(!shown(&shell, Area::Status).contains("연결 찾는 중"));
    assert!(section(&shell, "백링크").starts_with("1|회의|첫 모임"));
    command(&mut shell, NEW_NOTE);
    typed(&mut shell, "[[자료]] #새것");
    assert_eq!(section(&shell, "태그"), "없음");
    command(&mut shell, SAVE_NOTE);
    show(&shell, 1440.0, 900.0);
    assert_eq!(section(&shell, "태그"), "1|#새것");
    press_text(&mut shell, Area::Tabs, "자료");
    look_around(&mut shell);
    assert!(section(&shell, "백링크").contains("제목 없음|[[자료]] #새것"));
    folder.write("바깥.md", "[[자료]] 바깥에서");
    look_around(&mut shell);
    assert!(section(&shell, "백링크").contains("바깥|[[자료]] 바깥에서"));
    assert!(shown(&shell, Area::Tree).contains("바깥"));
}

#[test]
fn a_mention_that_is_not_a_link_is_listed_and_opens_there() {
    let folder = Folder::with_notes();
    let lines = "글\n\n".repeat(100);
    let text = format!("[[자료]]를 본다\n\n{lines}자료를 더 모은다\n\n{lines}");
    folder.write("회의/첫 모임.md", &text);
    folder.write("다른 자료.md", "제목에만 있다\n");
    folder.write("많은 글.md", &"자료\n\n".repeat(12));
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "자료");
    let mentions = |shell: &Shell| section(shell, "링크 안 된 언급");
    assert_eq!(mentions(&shell), "찾는 중");
    look_around(&mut shell);
    assert_eq!(mentions(&shell), "2");
    press_text(&mut shell, Area::Records, "백링크");
    press_text(&mut shell, Area::Records, "링크 안 된 언급");
    let many = "|자료".repeat(10);
    let found = format!("2|회의|첫 모임|자료를 더 모은다|많은 글{many}|외 2개");
    assert_eq!(mentions(&shell), found);
    press_text(&mut shell, Area::Records, "자료를 더 모은다");
    assert_eq!(shown(&shell, Area::Tabs), "자료|첫 모임");
    assert!(at_top(&shell, "자료를 더 모은다"));
    look_around(&mut shell);
    assert_eq!(mentions(&shell), "없음");
    press_text(&mut shell, Area::Tabs, "자료");
    assert_eq!(mentions(&shell), "찾는 중");
    fs::remove_file(folder.0.join("많은 글.md")).unwrap();
    look_around(&mut shell);
    assert_eq!(mentions(&shell), "1|회의|첫 모임|자료를 더 모은다");
}

#[test]
fn a_missing_link_makes_a_note_once() {
    let folder = Folder::with_notes();
    let text = "[[빈 이름]] [[회의/둘째.md|둘째 모임]] [[없는 곳/글]] [[가:나]] [[../밖]] [[/맨 위]] \
                [[.숨김]] [[지름길/글]] [[가려진]] [[그림.PNG]] [밖](없다.md)\n\n\
                [[큰 글자.MD]] [[/회의/앞 빗금]]";
    folder.write("회의/첫 모임.md", text);
    let outside = Folder::new();
    std::os::unix::fs::symlink(&outside.0, folder.0.join("지름길")).unwrap();
    std::os::unix::fs::symlink("없는 파일", folder.0.join("회의/가려진.md")).unwrap();
    let mut shell = meeting(&folder);
    let count = || fs::read_dir(folder.0.join("회의")).unwrap().count();
    for (link, why) in [
        ("없는 곳/글", "없는 폴더입니다: 없는 곳/글"),
        ("가:나", "쓸 수 없는 이름입니다"),
        ("../밖", "쓸 수 없는 이름입니다"),
        (".숨김", "쓸 수 없는 이름입니다"),
        ("지름길/글", "노트를 읽거나 쓰지 못했습니다"),
        ("가려진", "같은 이름의 파일이 이미 있습니다"),
        ("그림.PNG", "노트만 열 수 있습니다: 그림.PNG"),
        ("밖", "없는 노트입니다: 회의/없다.md"),
    ] {
        press_text(&mut shell, Area::Page, link);
        assert!(shown(&shell, Area::Status).contains(why), "{link}");
        assert_eq!(
            (count(), shown(&shell, Area::Tabs).as_str()),
            (2, "첫 모임")
        );
    }
    press_text(&mut shell, Area::Page, "빈 이름");
    let made = "새 노트를 만들었습니다: 회의/빈 이름.md";
    assert!(shown(&shell, Area::Status).contains(made));
    typed(&mut shell, "바로 쓴다");
    command(&mut shell, CLOSE_TAB);
    assert_eq!(folder.read("회의/빈 이름.md"), "바로 쓴다");
    press_text(&mut shell, Area::Page, "빈 이름");
    assert_eq!(shown(&shell, Area::Page), "바로 쓴다");
    folder.write("회의/둘째.md", "먼저 있던 글");
    press_text(&mut shell, Area::Tabs, "첫 모임");
    press_text(&mut shell, Area::Page, "둘째 모임");
    assert_eq!(shown(&shell, Area::Page), "먼저 있던 글");
    assert!(!shown(&shell, Area::Status).contains("새 노트"));
    assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 0);
    for (link, path) in [
        ("/맨 위", "맨 위.md"),
        ("큰 글자.MD", "회의/큰 글자.md"),
        ("/회의/앞 빗금", "회의/앞 빗금.md"),
    ] {
        for _ in 0..2 {
            press_text(&mut shell, Area::Tabs, "첫 모임");
            press_text(&mut shell, Area::Page, link);
            assert_eq!(shell.note().unwrap().path, path);
        }
    }
    assert_eq!(count(), 6);
}

#[test]
fn links_reach_headings_blocks_and_files() {
    let folder = Folder::with_notes();
    let lines = "글\n\n".repeat(100);
    let text = format!("{lines}## 둘째: 할 일\n\n{lines}마지막 줄 ^a1\n\n{lines}");
    folder.write("회의/긴 글.md", &text);
    let links = "[[긴 글#둘째 할 일|하나]] [[긴 글#^A1|둘]] [셋](긴%20글.md#둘째:%20할%20일) [[긴 글#없다|넷]] [[#모임|다섯]] [여섯](#모임)\n\n";
    folder.write(
        "회의/첫 모임.md",
        &format!("{links}{lines}# 모임\n\n{lines}"),
    );
    let mut shell = meeting(&folder);
    for (link, place) in [
        ("하나", "둘째: 할 일"),
        ("둘", "마지막 줄"),
        ("셋", "둘째: 할 일"),
        ("다섯", "모임"),
        ("여섯", "모임"),
    ] {
        press_text(&mut shell, Area::Tabs, "첫 모임");
        press(&mut shell, NamedKey::Tab, Modifiers::NONE);
        press(&mut shell, NamedKey::Home, Modifiers::NONE);
        press_text(&mut shell, Area::Page, link);
        assert!(at_top(&shell, place), "{link}");
    }
    press(&mut shell, NamedKey::Home, Modifiers::NONE);
    press_text(&mut shell, Area::Page, "넷");
    assert!(shown(&shell, Area::Status).contains("없는 제목입니다: 없다"));
}

#[test]
fn tags_and_properties_lead_to_notes_that_share_them() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", "---\n상태: 진행\ntags: [계획/올해]\n관련: \"[[자료]]\"\n참석: [가람, 나래]\n---\n#회의 글\n");
    folder.write("자료.md", "---\n상태: 진행\n---\n#계획 #회의\n");
    folder.write("셋.md", "---\n참석: 나래\nTags: 하나, 두/셋/\n---\n글\n");
    let mut shell = meeting(&folder);
    look_around(&mut shell);
    assert_eq!(section(&shell, "태그"), "2|#계획/올해|#회의");
    let properties = "3|진행|상태|[[자료]]|관련|2|참석|가람|나래";
    assert_eq!(section(&shell, "속성"), properties);
    press_text(&mut shell, Area::Records, "참석");
    assert!(section(&shell, "속성").ends_with("2|참석"));
    press_text(&mut shell, Area::Records, "참석");
    let finds = |shell: &Shell, found: &str| shown(shell, Area::Results).ends_with(found);
    let ways: [(Area, &str, &str, &str); 4] = [
        (Area::Page, "#회의", "#회의 · 노트 2개", "회의|첫 모임|자료"),
        (
            Area::Records,
            "#계획/올해",
            "#계획/올해 · 노트 1개",
            "회의|첫 모임",
        ),
        (
            Area::Records,
            "상태",
            "상태: 진행 · 노트 2개",
            "회의|첫 모임|자료",
        ),
        (
            Area::Records,
            "나래",
            "참석: 나래 · 노트 2개",
            "회의|첫 모임|셋",
        ),
    ];
    for (area, text, hint, found) in ways {
        press_text(&mut shell, area, text);
        assert!(shown(&shell, Area::Field).ends_with(hint), "{text}");
        assert!(finds(&shell, found), "{text}");
        press(&mut shell, NamedKey::Escape, Modifiers::NONE);
    }
    command(&mut shell, FIND_TAG);
    assert!(shown(&shell, Area::Field).ends_with("태그 찾기"));
    let tags = "2|#계획|1|#계획/올해|1|#두|1|#두/셋|1|#하나|2|#회의";
    assert!(finds(&shell, tags));
    typed(&mut shell, "ㅎㅇ");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert!(finds(&shell, "회의|첫 모임|자료"));
    typed(&mut shell, "자료");
    press(&mut shell, NamedKey::Enter, Modifiers::NONE);
    assert!(shell.palette.is_none());
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임|자료");
    press_text(&mut shell, Area::Tree, "셋");
    press_text(&mut shell, Area::Page, "#두/셋");
    assert!(shown(&shell, Area::Field).ends_with("#두/셋 · 노트 1개"));
    press(&mut shell, NamedKey::Escape, Modifiers::NONE);
    press_text(&mut shell, Area::Tabs, "첫 모임");
    command(&mut shell, CLOSE_TAB);
    press_text(&mut shell, Area::Tree, "첫 모임");
    press_text(&mut shell, Area::Records, "관련");
    assert_eq!(
        shell.tabs.selected(),
        shell.notes.as_ref().unwrap().find("자료")
    );
}

#[test]
fn folded_sections_stay_folded_in_other_notes() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", "# 하나\n\n#태그 [[자료]]\n");
    folder.write("자료.md", "# 둘\n\n#태그\n");
    folder.write("빈 글.md", "글\n");
    let mut shell = meeting(&folder);
    press_text(&mut shell, Area::Records, "개요");
    assert_eq!(section(&shell, "개요"), "1");
    assert_eq!(section(&shell, "태그"), "1|#태그");
    for (note, outline) in [("빈 글", "없음"), ("자료", "1")] {
        press_text(&mut shell, Area::Tree, note);
        assert_eq!(section(&shell, "개요"), outline, "{note}");
    }
    look_around(&mut shell);
    assert_eq!(section(&shell, "개요"), "1");
    press_text(&mut shell, Area::Records, "개요");
    assert_eq!(section(&shell, "개요"), "1|둘");
}

#[test]
fn a_crowded_context_says_how_much_is_left_out() {
    let folder = Folder::with_notes();
    let many = |unit: &str, count: usize| unit.repeat(count);
    folder.write("회의/첫 모임.md", &many("[[자료]]\n\n", 14));
    let items = many("  - 값\n", 700);
    folder.write(
        "자료.md",
        &format!("---\n목록:\n{items}---\n{}", many("# 제목\n", 5000)),
    );
    let mut shell = vault(&folder);
    press_text(&mut shell, Area::Tree, "자료");
    look_around(&mut shell);
    assert!(section(&shell, "백링크").ends_with("[[자료]]|외 4개"));
    press_text(&mut shell, Area::Records, "개요");
    assert_eq!(section(&shell, "개요"), "4000");
    folder.write(
        "자료.md",
        &many(&format!("# {}\n", many("\u{1}", 239)), 4000),
    );
    wait(&mut shell, 0);
    press_text(&mut shell, Area::Records, "개요");
    assert!(section(&shell, "개요").starts_with("4000|<U+0001>"));
}

#[test]
fn any_click_while_reading_is_safe() {
    let parts = [
        "[[글]] ",
        "[[글#곳]] ",
        "[[#^가]] ",
        "![[그림.png]] ",
        "[[폴더/글]] ",
        "[[가:나]] ",
        "[[\u{202E}]] ",
        "[[ ]] ",
        "[글](글.md) ",
        "[글](/) ",
        "[글](%) ",
        "[글](..%2F..%2F글.md#%23) ",
        "#태그 ",
        "#a/b ",
        "- [ ] 글\n",
        "|[[글]]|#표|\n|-|-|\n",
        "# 곳\n",
        "글 ^가\n",
        "\n\n",
        "> ",
    ];
    let front = [
        "tags: [가, 나]\n",
        "tag: 가 나\n",
        "관련: \"[[글]]\"\n",
        "목록:\n  - [[글]]\n  - 둘\n",
        "글\n",
        "빈:\n",
        "수: 1\n",
        ": 값\n",
    ];
    let measure = CoreMeasure::new().unwrap();
    for seed in 0..60 {
        let mut rng = Rng::from_seed(seed);
        let mut pick = |parts: &[&str], most: u64| -> String {
            let count = rng.below(most);
            (0..count).map(|_| *rng.pick(parts).unwrap()).collect()
        };
        let text = format!("---\n{}---\n{}", pick(&front, 6), pick(&parts, 30));
        let mut shell = example(&measure);
        rewrite(&mut shell, &text, &measure);
        let note = shell.tabs.selected().unwrap();
        shell.command(READ_OR_EDIT, &measure).unwrap();
        for _ in 0..30 {
            let x = 250.0 + rng.below(1190) as f64;
            let at = Point::new(x, 80.0 + rng.below(700) as f64).unwrap();
            for kind in [PointerKind::Down, PointerKind::Up] {
                let press = PointerEvent::new(kind, at, Some(PointerButton::Left), 1).unwrap();
                shell.event(Event::Pointer(press), &measure).unwrap();
                let shown = shell.frame(size(1440.0, 900.0), false, &measure);
                assert!(shown.is_ok(), "{seed} {text:?} {:?}", shown.err());
            }
            shell.show_palette(false, &measure).unwrap();
            shell.tabs.select(note).unwrap();
        }
    }
}

#[test]
fn mermaid_controls_fit_and_switch_independently() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md","~~~MeRmaId\ngraph;A-->B\n~~~\n\n~~~mermaid\nmindmap\n root\n~~~\n\n~~~mermaid\nunknown\n~~~");
    let mut shell = meeting(&folder);
    show(&shell, 960., 900.);
    let page = Area::Page;
    let text = shown(&shell, page);
    assert!(
        text.contains("A")
            && text.contains("root")
            && !text.contains("graph")
            && !text.contains("mindmap"),
        "{text}"
    );
    assert!(
        text.contains("unknown") && text.contains("그림으로") && text.contains("번째"),
        "{text}"
    );
    let size = shell.size.get().unwrap();
    let area = shell.regions(&shell.panes, size).unwrap().get(page);
    let list = shell.frame(size, false, &Fixed).unwrap();
    let mut buttons = vec![];
    for cmd in list.commands() {
        if let Command::Text {
            origin, text, font, ..
        } = cmd
            && matches!(text.as_str(), "원문" | "PNG" | "SVG")
        {
            assert!(
                area.contains(*origin)
                    && origin.x() + Fixed.metrics(*font, text).unwrap().width <= area.right()
            );
            buttons.push((text, origin));
        }
    }
    assert_eq!(buttons.len(), 6);
    let (_, at) = buttons.iter().filter(|(s, _)| *s == "원문").nth(1).unwrap();
    for kind in [PointerKind::Down, PointerKind::Up] {
        point(&mut shell, kind, at.x() + 2., at.y() - 2.);
    }
    let text = shown(&shell, page);
    assert!(
        text.contains("mindmap") && !text.contains("graph"),
        "{text}"
    );
    press_text(&mut shell, page, "그림");
    assert!(!shown(&shell, page).contains("mindmap"));
}
#[test]
fn mermaid_save_panel_results() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", "~~~mermaid\ngraph;A-->B\n~~~");
    let mut shell = meeting(&folder);
    for (label, path) in [
        ("SVG", None),
        ("SVG", Some("missing/a.svg")),
        ("SVG", Some("a.svg")),
        ("PNG", Some("b.png")),
    ] {
        press_text(&mut shell, Area::Page, label);
        let name = shell.save_name().unwrap();
        assert_eq!(name, format!("첫 모임 흐름도.{}", label.to_lowercase()));
        assert_eq!(shell.save_name(), None);
        let before = shell.notice.clone();
        shell.save_path(Ok(path.map(|p| folder.0.join(p))), true, &Fixed);
        match path {
            None => assert_eq!(before, shell.notice),
            Some("missing/a.svg") => assert_eq!(shell.notice.as_ref().unwrap().0, Role::Danger),
            Some(name) => assert_eq!(
                shell.notice.as_ref().unwrap().1,
                format!("내보냈습니다: {name}")
            ),
        }
    }
    assert!(folder.read("a.svg").contains("<svg"));
    let png = fs::read(folder.0.join("b.png")).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let size = kestrel_diagram::read("graph;A-->B")
        .unwrap()
        .lay_out(720., &Fixed)
        .unwrap()
        .size();
    assert_eq!(
        u32::from_be_bytes(png[16..20].try_into().unwrap()),
        2 * size.w().ceil() as u32
    );
    assert_eq!(
        u32::from_be_bytes(png[20..24].try_into().unwrap()),
        2 * size.h().ceil() as u32
    );
}

#[test]
fn mermaid_png_falls_back_then_refuses_before_writing() {
    let folder = Folder::with_notes();
    for count in [120, 300] {
        let text = format!("sequenceDiagram\n{}", "A->>B: hi\n".repeat(count));
        let size = kestrel_diagram::read(&text)
            .unwrap()
            .lay_out(720., &Fixed)
            .unwrap()
            .size();
        folder.write("회의/첫 모임.md", &format!("~~~mermaid\n{text}~~~"));
        let mut shell = meeting(&folder);
        press_text(&mut shell, Area::Page, "PNG");
        assert!(shell.save_name().is_some());
        let path = folder.0.join(format!("{count}.png"));
        shell.save_path(Ok(Some(path.clone())), false, &Fixed);
        if count == 120 {
            assert!(size.h() > 5000. && size.h() <= 10000., "{size:?}");
            let png = fs::read(path).unwrap();
            assert_eq!(
                u32::from_be_bytes(png[20..24].try_into().unwrap()),
                size.h().ceil() as u32
            );
        } else {
            assert!(size.h() > 10000.);
            assert!(!path.exists());
            assert!(shell.notice.unwrap().1.contains("SVG로 내보내세요"));
        }
    }
}
#[test]
fn mermaid_export_names_keep_the_kind_number_and_suffix() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", &"~~~mermaid\ngraph;A\n~~~\n".repeat(2));
    let mut shell = meeting(&folder);
    shell.note_mut().unwrap().title = format!("a/b:c\t{}", "가".repeat(140));
    press_text(&mut shell, Area::Page, "SVG");
    let name = shell.save_name().unwrap();
    assert_eq!(name.chars().count(), 100);
    assert!(name.starts_with("a-b-c-") && name.ends_with(" 흐름도 1.svg"));
}

#[test]
fn mermaid_write_failure_preserves_the_destination() {
    let folder = Folder::with_notes();
    folder.write("회의/첫 모임.md", "~~~mermaid\ngraph;A-->B\n~~~");
    folder.write("회의/기존.svg", "이전 그림");
    let mut shell = meeting(&folder);
    press_text(&mut shell, Area::Page, "SVG");
    assert!(shell.save_name().is_some());
    folder.allow("회의", 0o555);
    shell.save_path(Ok(Some(folder.0.join("회의/기존.svg"))), false, &Fixed);
    assert_eq!(folder.read("회의/기존.svg"), "이전 그림");
    assert!(shell.notice.unwrap().1.contains("내보내지 못했습니다"));
}
