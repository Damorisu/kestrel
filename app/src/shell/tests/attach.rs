use super::notes::{Folder, meeting, rewrite, shown, vault, writing};
use super::*;
use crate::shell::attach::Copying;
use crate::shell::commands::{CLOSE_TAB, OPEN_PALETTE, READ_OR_EDIT, UNDO};
use kestrel_macos::CoreMeasure;
use kestrel_vault::Error;
use std::fs;

const NOTE: &str = "회의/첫 모임.md";

fn outside(names: &[&str]) -> (Folder, Vec<PathBuf>) {
    let folder = Folder::new();
    let made = names.iter().map(|name| {
        folder.write(name, "내용");
        folder.0.join(name)
    });
    let made = made.collect();
    (folder, made)
}

fn give(shell: &mut Shell, files: Vec<PathBuf>, at: Option<Point>) {
    shell.files(files, at, &Fixed).unwrap();
    copied(shell);
}

fn copied(shell: &mut Shell) {
    let clock = Instant::now();
    while shell.copying.is_some() {
        assert!(clock.elapsed() < Duration::from_secs(20));
        shell.on_tick(Instant::now()).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn text(shell: &Shell) -> &str {
    shell.note().unwrap().editor.text()
}

fn notice(shell: &Shell) -> (Role, &str) {
    let (role, text) = shell.notice.as_ref().unwrap();
    (*role, text.as_str())
}

#[test]
fn a_file_dropped_while_reading_is_linked_at_the_end_and_saved() {
    let folder = Folder::with_notes();
    let (_away, files) = outside(&["그림 1.png", "문서.pdf"]);
    let mut shell = meeting(&folder);
    assert!(shell.takes_files());
    let before = text(&shell).to_owned();
    give(&mut shell, files[..1].to_vec(), None);
    assert_eq!(text(&shell), format!("{before}\n![[첨부/그림 1.png]]\n"));
    assert_eq!(notice(&shell), (Role::Focus, "첨부했습니다: 그림 1.png"));
    give(&mut shell, files, None);
    let twice = "![[첨부/그림 1 2.png]]\n[[첨부/문서.pdf]]\n";
    assert!(text(&shell).ends_with(&format!("1.png]]\n\n{twice}")));
    assert_eq!(notice(&shell), (Role::Focus, "파일 2개를 첨부했습니다"));
    assert!(shell.save_now().is_ok());
    assert_eq!(folder.read(NOTE), text(&shell));
    assert_eq!(folder.read("첨부/문서.pdf"), "내용");
}

#[test]
fn a_file_dropped_while_editing_goes_where_it_was_let_go() {
    let folder = Folder::with_notes();
    let (_away, files) = outside(&["a.zip"]);
    let mut shell = writing(&folder);
    rewrite(&mut shell, "첫 줄\n둘째 줄\n", &Fixed);
    let at = spot(&shell, Area::Page, "둘째 줄");
    give(&mut shell, files.clone(), Some(at));
    assert_eq!(text(&shell), "첫 줄\n[[첨부/a.zip]]둘째 줄\n");
    command(&mut shell, UNDO);
    assert_eq!(text(&shell), "첫 줄\n둘째 줄\n");
    let side = spot(&shell, Area::Tree, "자료");
    give(&mut shell, files.clone(), Some(side));
    assert_eq!(text(&shell), "첫 줄\n[[첨부/a 2.zip]]둘째 줄\n");
    assert_eq!(shown(&shell, Area::Tabs), "첫 모임");
    command(&mut shell, OPEN_PALETTE);
    give(&mut shell, files, None);
    assert!(shell.palette.is_none() && text(&shell).contains("[[첨부/a 3.zip]]"));
}

#[test]
fn a_file_of_the_vault_is_linked_without_a_copy() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    folder.write("회의/사진.jpg", "x");
    folder.write("회의/이상한[1].jpg", "x");
    let inside = |name: &str| vec![folder.0.join("회의").join(name)];
    give(&mut shell, inside("사진.jpg"), None);
    assert!(text(&shell).ends_with("![[회의/사진.jpg]]\n"));
    assert!(!folder.0.join("첨부").exists());
    give(&mut shell, inside("이상한[1].jpg"), None);
    assert!(text(&shell).ends_with("![[첨부/이상한 1.jpg]]\n"));
}

#[test]
fn names_that_came_apart_are_put_together() {
    let apart = "\u{1100}\u{1173}\u{1105}\u{1175}\u{11B7}.png";
    let folder = Folder::with_notes();
    let (_away, files) = outside(&[apart]);
    let mut shell = meeting(&folder);
    give(&mut shell, files, None);
    assert!(text(&shell).ends_with("![[첨부/그림.png]]\n"));
    give(&mut shell, vec![folder.0.join("첨부").join(apart)], None);
    assert!(text(&shell).ends_with("![[첨부/그림.png]]\n\n![[첨부/그림.png]]\n"));
}

#[test]
fn what_cannot_be_attached_says_why_and_the_rest_goes_in() {
    let folder = Folder::with_notes();
    let (away, mut files) = outside(&["좋은 것.pdf"]);
    fs::create_dir(away.0.join("폴더")).unwrap();
    files.insert(0, away.0.join("폴더"));
    let mut shell = meeting(&folder);
    give(&mut shell, files, None);
    let why = "폴더나 링크는 첨부할 수 없습니다: 폴더";
    assert_eq!(notice(&shell), (Role::Danger, why));
    assert!(text(&shell).ends_with("[[첨부/좋은 것.pdf]]\n"));
    let before = text(&shell).to_owned();
    give(&mut shell, vec![away.0.join("없음.pdf")], None);
    let why = "첨부할 파일을 찾을 수 없습니다: 없음.pdf";
    assert_eq!(notice(&shell), (Role::Danger, why));
    assert_eq!(text(&shell), before);
}

#[test]
fn only_an_open_note_of_a_real_vault_takes_files() {
    let folder = Folder::with_notes();
    let (_away, files) = outside(&["a.pdf"]);
    let mut shell = vault(&folder);
    let can = |shell: &Shell| {
        let bindings = shell.bindings();
        let attach = bindings.iter().find(|one| one.id == Binding::ATTACH);
        (shell.takes_files(), attach.unwrap().enabled)
    };
    assert_eq!(can(&shell), (false, false));
    give(&mut shell, files.clone(), None);
    assert!(!folder.0.join("첨부").exists());
    let mut shell = meeting(&folder);
    assert_eq!(can(&shell), (true, true));
    command(&mut shell, Binding::ATTACH);
    assert_eq!(shell.requested(), Some(Binding::ATTACH));
    let demo = notes::example(&Fixed);
    assert_eq!(can(&demo), (false, false));
}

#[test]
fn a_link_to_an_attached_file_shows_it_in_finder() {
    let folder = Folder::with_notes();
    let (_away, files) = outside(&["문서.pdf"]);
    let mut shell = writing(&folder);
    give(&mut shell, files, None);
    let more = "[[첨부/문서.pdf]] [[문서.pdf]] [표](../첨부/문서.pdf) [[없는 것.pdf]]\n";
    rewrite(&mut shell, more, &Fixed);
    command(&mut shell, READ_OR_EDIT);
    let shown = Some(folder.0.join("첨부/문서.pdf"));
    for link in ["첨부/문서.pdf", "문서.pdf", "표"] {
        press_text(&mut shell, Area::Page, link);
        assert_eq!(shell.reveal(), shown, "{link}");
    }
    press_text(&mut shell, Area::Page, "없는 것.pdf");
    assert_eq!(shell.reveal(), None);
    assert_eq!(
        notice(&shell),
        (Role::Danger, "없는 파일입니다: 없는 것.pdf")
    );
    assert!(!folder.0.join("없는 것.pdf.md").exists());
}

#[test]
fn a_linked_file_without_an_ending_is_shown_too() {
    let folder = Folder::with_notes();
    let (_away, files) = outside(&["LICENSE"]);
    let mut shell = meeting(&folder);
    give(&mut shell, files, None);
    assert!(text(&shell).ends_with("[[첨부/LICENSE]]\n"));
    press_text(&mut shell, Area::Page, "첨부/LICENSE");
    assert_eq!(shell.reveal(), Some(folder.0.join("첨부/LICENSE")));
    assert!(!folder.0.join("첨부/LICENSE.md").exists());
}

#[test]
fn a_link_that_does_not_fit_is_not_called_attached() {
    let folder = Folder::with_notes();
    folder.write(NOTE, &"ab\n\n".repeat((4 << 20) / 4));
    let (_away, files) = outside(&["문서.pdf"]);
    let mut shell = meeting(&folder);
    give(&mut shell, files, None);
    let (role, told) = notice(&shell);
    assert!(
        role == Role::Danger && told.contains("링크를 적지 못했습니다 · 4 MiB"),
        "{told}"
    );
    assert_eq!(text(&shell).len(), 4 << 20);
    assert!(folder.0.join("첨부/문서.pdf").is_file());
}

#[test]
fn writing_goes_on_while_files_are_copied() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    rewrite(&mut shell, "글", &Fixed);
    let (tell, told) = std::sync::mpsc::channel();
    let files = ["a.pdf", "b.pdf", "c.pdf"].map(PathBuf::from).to_vec();
    let note = shell.note().unwrap().id;
    shell.copying = Some(Copying {
        note,
        files: files.clone(),
        done: 0,
        links: Vec::new(),
        failed: None,
        told,
    });
    assert!(!shell.takes_files());
    tell.send(Ok("첨부/a.pdf".to_owned())).unwrap();
    assert!(shell.on_tick(Instant::now()).unwrap());
    assert_eq!(notice(&shell), (Role::Focus, "첨부하는 중… 1/3"));
    typed(&mut shell, " 더");
    assert_eq!(text(&shell), "글 더");
    tell.send(Err(Error::Limit("attachment"))).unwrap();
    press_text(&mut shell, Area::Tree, "자료");
    shell.on_tick(Instant::now()).unwrap();
    assert!(shell.copying.is_some());
    drop(tell);
    copied(&mut shell);
    let why = "200 MB를 넘는 파일은 첨부할 수 없습니다: b.pdf";
    assert_eq!(notice(&shell), (Role::Danger, why));
    press_text(&mut shell, Area::Tabs, "첫 모임");
    assert_eq!(text(&shell), "글 더[[첨부/a.pdf]]");
    assert!(shell.takes_files());
}

#[test]
fn what_is_selected_when_the_copy_ends_stays() {
    let folder = Folder::with_notes();
    let mut shell = writing(&folder);
    rewrite(&mut shell, "하나 둘", &Fixed);
    let (tell, told) = std::sync::mpsc::channel();
    let note = shell.note().unwrap().id;
    shell.copying = Some(Copying {
        note,
        files: vec![PathBuf::from("a.pdf")],
        done: 0,
        links: Vec::new(),
        failed: None,
        told,
    });
    send(&mut shell, Event::Edit(Edit::SelectAll));
    tell.send(Ok("첨부/a.pdf".to_owned())).unwrap();
    drop(tell);
    copied(&mut shell);
    assert_eq!(text(&shell), "하나 둘[[첨부/a.pdf]]");
}

#[test]
fn files_for_a_closed_note_or_another_vault_are_linked_nowhere() {
    let folder = Folder::with_notes();
    let mut shell = meeting(&folder);
    let start = |shell: &mut Shell| {
        let (tell, told) = std::sync::mpsc::channel();
        let note = shell.note().unwrap().id;
        shell.copying = Some(Copying {
            note,
            files: vec![PathBuf::from("a.pdf")],
            done: 0,
            links: Vec::new(),
            failed: None,
            told,
        });
        tell.send(Ok("첨부/a.pdf".to_owned())).unwrap();
    };
    start(&mut shell);
    command(&mut shell, CLOSE_TAB);
    copied(&mut shell);
    assert!(notice(&shell).1.contains("노트가 닫혔습니다"));
    press_text(&mut shell, Area::Tree, "첫 모임");
    let before = text(&shell).to_owned();
    start(&mut shell);
    command(&mut shell, CLOSE_TAB);
    press_text(&mut shell, Area::Tree, "첫 모임");
    copied(&mut shell);
    assert_eq!(text(&shell), format!("{before}\n[[첨부/a.pdf]]\n"));
    assert!(shell.save_now().is_ok());
    let before = text(&shell).to_owned();
    start(&mut shell);
    let other = Folder::with_notes();
    shell.open_vault(&other.0).unwrap();
    assert!(shell.copying.is_none());
    assert_eq!(folder.read(NOTE), before);
    assert!(!other.read(NOTE).contains("첨부"));
}

#[test]
fn a_dropped_picture_is_drawn_in_the_note() {
    let folder = Folder::with_notes();
    let away = Folder::new();
    let picture = include_bytes!("../../note/demo/steps.png");
    fs::write(away.0.join("단계.png"), picture).unwrap();
    let mut shell = meeting(&folder);
    let measure = CoreMeasure::new().unwrap();
    let drawn = |shell: &Shell| {
        let size = shell.size.get().unwrap();
        let list = shell.frame(size, false, &measure).unwrap();
        let mut commands = list.commands().iter();
        commands.any(|one| matches!(one, Command::Picture { .. }))
    };
    shell
        .files(vec![away.0.join("단계.png")], None, &measure)
        .unwrap();
    let clock = Instant::now();
    while !drawn(&shell) {
        assert!(clock.elapsed() < Duration::from_secs(20));
        shell.on_tick(Instant::now()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}
