use super::notes::{Folder, meeting, rewrite, shown, vault, writing};
use super::*;
use crate::shell::commands::{OPEN_PALETTE, READ_OR_EDIT, UNDO};
use kestrel_macos::CoreMeasure;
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
