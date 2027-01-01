use super::notes::{Folder, vault};
use super::projects::{Tied, overview, project, tied};
use super::*;
use crate::link::{Happening, Tie};
use crate::shell::commands::{
    ARCHIVE_SPACE, MAKE_SPACE, OPEN_TERMINAL, READ_OR_EDIT, RESTORE_SPACE, SEARCH_NOTES, SHOW_FLOW,
};
use kestrel_base::id::Id as Key;
use kestrel_proto::{Call, Project, Refusal, Reply, Source, Space};
use std::slice::from_ref;

fn grown(project: &Project, branch: &str, archived: bool) -> Project {
    let mut project = project.clone();
    project.spaces.push(Space {
        id: Key::new().unwrap(),
        name: branch.to_owned(),
        path: format!("/{branch}"),
        branch: Some(branch.to_owned()),
        missing: false,
        archived,
    });
    project
}

fn enter(tied: &mut Tied) {
    press(&mut tied.shell, NamedKey::Enter, Modifiers::NONE);
}

fn write(tied: &mut Tied, text: &str) {
    send(&mut tied.shell, Event::Edit(Edit::SelectAll));
    typed(&mut tied.shell, text);
}

fn answer(call: &Call, result: std::result::Result<Reply, Refusal>) -> Happening {
    Happening::Answer(call.clone(), result)
}

#[test]
fn a_workspace_starts_from_a_name_a_number_or_a_branch() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let project = hawk.id;
    let list = Call::Branches { project };
    command(&mut tied.shell, MAKE_SPACE);
    assert_eq!(tied.asks(), from_ref(&list));
    assert_eq!(tied.sees(Area::Results), "브랜치를 불러오는 중…");
    write(&mut tied, "feat");
    let fresh = "main에서|‘feat’ 새 브랜치로 만들기";
    assert_eq!(tied.sees(Area::Results), fresh);
    let names = ["feat/old", "고침"].map(str::to_owned).to_vec();
    tied.happen([answer(&list, Ok(Reply::Branches(names)))]);
    let both = format!("{fresh}|있는 브랜치|feat/old");
    assert_eq!(tied.sees(Area::Results), both);
    for (text, rows, source) in [
        (
            "feat/old",
            "있는 브랜치|feat/old",
            Some(Source::Branch("feat/old".to_owned())),
        ),
        ("#12", "PR #12 받아서 만들기", Some(Source::Pull(12))),
        (
            "feat/새것",
            "main에서|‘feat/새것’ 새 브랜치로 만들기",
            Some(Source::New("feat/새것".to_owned())),
        ),
        ("#0", "쓸 수 없는 브랜치 이름입니다", None),
        ("a b", "쓸 수 없는 브랜치 이름입니다", None),
        ("-f", "쓸 수 없는 브랜치 이름입니다", None),
    ] {
        if tied.shell.palette.is_none() {
            command(&mut tied.shell, MAKE_SPACE);
            let names = ["feat/old", "고침"].map(str::to_owned).to_vec();
            tied.happen([answer(&list, Ok(Reply::Branches(names)))]);
            tied.asks();
        }
        write(&mut tied, text);
        assert_eq!(tied.sees(Area::Results), rows, "{text}");
        enter(&mut tied);
        let made = source.map(|source| Call::Make { project, source });
        assert_eq!(tied.asks(), made.into_iter().collect::<Vec<_>>(), "{text}");
    }
    write(&mut tied, "");
    let listed = "있는 브랜치|feat/old|있는 브랜치|고침";
    assert_eq!(tied.sees(Area::Results), listed);
}

#[test]
fn the_window_goes_to_a_workspace_once_it_is_made() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, MAKE_SPACE);
    write(&mut tied, "try");
    enter(&mut tied);
    let make = tied.asks().pop().unwrap();
    let told = "작업 공간 만드는 중|작업 공간을 만드는 중…";
    assert_eq!(tied.sees(Area::Status), told);
    let grown = grown(&hawk, "try", false);
    let id = grown.spaces[1].id;
    tied.happen([
        overview(from_ref(&grown)),
        answer(&make, Ok(Reply::Added(id))),
    ]);
    let told = "데몬 연결됨|작업 공간을 열었습니다: try";
    assert_eq!(tied.sees(Area::Status), told);
    let rows = tied.sees(Area::Tree);
    assert!(
        rows.starts_with("프로젝트|main|매|main|기본|try|"),
        "{rows}"
    );
    assert_eq!(tied.sees(Area::Title), "매|try");
    assert!(tied.sees(Area::Page).contains("작업 공간|"));
    tied.asks();
    command(&mut tied.shell, OPEN_TERMINAL);
    let open = Call::Open {
        space: id,
        command: None,
    };
    assert_eq!(tied.asks(), [open]);
    for (refusal, told) in [
        (Refusal::Exists, "이미 있습니다"),
        (Refusal::Unsafe, "다른 프로그램을 실행"),
        (Refusal::Unseen, "권한이 없습니다"),
        (Refusal::Offline, "GitHub에 연결"),
        (Refusal::Gitless, "xcode-select"),
        (Refusal::Unusable, "작업 공간으로 쓸 수 없는"),
        (Refusal::Failed, "끝내지 못했습니다"),
    ] {
        tied.happen([answer(&make, Err(refusal))]);
        let (role, text) = tied.shell.notice.clone().unwrap();
        assert!(role == Role::Danger && text.contains(told), "{text}");
    }
}

#[test]
fn a_workspace_is_archived_and_restored_but_never_the_first() {
    let hawk = grown(&project("매", Some("main")), "try", false);
    let id = hawk.spaces[1].id;
    let mut tied = Tied::new(from_ref(&hawk));
    command(&mut tied.shell, SHOW_FLOW);
    assert!(!tied.can(ARCHIVE_SPACE) && !tied.can(RESTORE_SPACE));
    press_text(&mut tied.shell, Area::Tree, "기본");
    assert!(!tied.can(ARCHIVE_SPACE));
    press_text(&mut tied.shell, Area::Tree, "try");
    assert!(tied.can(ARCHIVE_SPACE));
    command(&mut tied.shell, ARCHIVE_SPACE);
    let archive = Call::Archive { id, archived: true };
    let scripts = Call::Scripts { space: id };
    assert_eq!(tied.asks(), from_ref(&scripts));
    tied.happen([answer(&scripts, Ok(Reply::Scripts(None)))]);
    assert_eq!(tied.asks(), from_ref(&archive));
    let mut hidden = hawk.clone();
    hidden.spaces[1].archived = true;
    tied.happen([
        overview(from_ref(&hidden)),
        answer(&archive, Ok(Reply::Done)),
    ]);
    assert!(tied.sees(Area::Status).contains("폴더와 브랜치는 그대로"));
    let rows = tied.sees(Area::Tree);
    assert!(
        rows.starts_with("프로젝트|main|매|") && !rows.contains("try"),
        "{rows}"
    );
    assert!(!tied.sees(Area::Page).contains("try"));
    assert_eq!(tied.sees(Area::Title), "매|main");
    assert!(!tied.can(ARCHIVE_SPACE) && tied.can(RESTORE_SPACE));
    command(&mut tied.shell, RESTORE_SPACE);
    assert_eq!(tied.sees(Area::Results), "try");
    enter(&mut tied);
    let restore = Call::Archive {
        id,
        archived: false,
    };
    assert_eq!(tied.asks(), from_ref(&restore));
    tied.happen([overview(from_ref(&hawk)), answer(&restore, Ok(Reply::Done))]);
    assert_eq!(tied.sees(Area::Title), "매|try");
    assert!(tied.sees(Area::Status).contains("되살렸습니다: try"));
}

#[test]
fn a_repository_is_cloned_into_a_chosen_folder() {
    let mut tied = Tied::new(&[]);
    assert!(!tied.can(MAKE_SPACE) && tied.can(Binding::CLONE_INTO));
    command(&mut tied.shell, Binding::CLONE_INTO);
    assert_eq!(tied.shell.requested(), Some(Binding::CLONE_INTO));
    let folder = PathBuf::from("/작업");
    let chosen = tied.shell.folder(Binding::CLONE_INTO, folder, &Fixed);
    chosen.unwrap();
    show(&tied.shell, 1440.0, 900.0);
    assert_eq!(tied.sees(Area::Results), "복제할 저장소를 적으세요");
    write(&mut tied, "https://example.com/o/r");
    assert_eq!(tied.sees(Area::Results), "GitHub 저장소의 주소가 아닙니다");
    enter(&mut tied);
    assert_eq!(tied.asks(), []);
    write(&mut tied, "o/r");
    assert_eq!(tied.sees(Area::Results), "/작업|‘o/r’ 복제");
    enter(&mut tied);
    let clone = Call::Clone {
        repository: "https://github.com/o/r.git".to_owned(),
        path: "/작업".to_owned(),
    };
    assert_eq!(tied.asks(), from_ref(&clone));
    let told = "저장소 복제 중|저장소를 복제하는 중…";
    assert_eq!(tied.sees(Area::Status), told);
    let cloned = project("r", Some("main"));
    let added = Ok(Reply::Added(cloned.id));
    tied.happen([overview(from_ref(&cloned)), answer(&clone, added)]);
    assert_eq!(tied.sees(Area::Title), "r|main");
    let told = "데몬 연결됨|저장소를 복제했습니다: r";
    assert_eq!(tied.sees(Area::Status), told);
    tied.shell
        .clone_repository("https://github.com/o/r.git".to_owned(), "/작업".to_owned());
    let lost = tied.asks().remove(0);
    tied.happen([
        Happening::Tie(Tie::Apart),
        Happening::Unsent(lost),
        Happening::Tie(Tie::Joined),
    ]);
    assert!(tied.sees(Area::Status).starts_with("데몬 연결됨|"));
}

#[test]
fn what_takes_long_does_not_take_the_note_away() {
    let folder = Folder::with_notes();
    let hawk = project("매", Some("main"));
    let mut tied = tied(vault(&folder));
    tied.happen([Happening::Tie(Tie::Joined), overview(from_ref(&hawk))]);
    press_text(&mut tied.shell, Area::Tree, "자료");
    command(&mut tied.shell, READ_OR_EDIT);
    let make = Call::Make {
        project: hawk.id,
        source: Source::New("try".to_owned()),
    };
    let grown = grown(&hawk, "try", false);
    let made = answer(&make, Ok(Reply::Added(grown.spaces[1].id)));
    tied.happen([overview(from_ref(&grown)), made]);
    assert_eq!(tied.sees(Area::Title), "매|try");
    assert!(
        tied.sees(Area::Status)
            .ends_with("|작업 공간을 열었습니다: try")
    );
    typed(&mut tied.shell, "이어서 ");
    assert!(tied.sees(Area::Page).contains("이어서 참고할 글"));
    command(&mut tied.shell, SEARCH_NOTES);
    tied.happen([answer(&make, Ok(Reply::Added(hawk.id)))]);
    assert!(tied.sees(Area::Tabs).contains("검색"));
    assert!(tied.shell.finder().is_some());
}

#[test]
fn branches_that_come_late_are_not_shown_elsewhere() {
    let hawk = project("매", Some("main"));
    let kite = project("솔개", Some("main"));
    let mut tied = Tied::new(&[hawk.clone(), kite.clone()]);
    let list = |project: &Project| Call::Branches {
        project: project.id,
    };
    let names = || Ok(Reply::Branches(vec!["feat/old".to_owned()]));
    command(&mut tied.shell, MAKE_SPACE);
    tied.happen([answer(&list(&kite), names())]);
    assert_eq!(tied.sees(Area::Results), "브랜치를 불러오는 중…");
    write(&mut tied, "try");
    tied.asks();
    tied.happen([overview(from_ref(&kite))]);
    enter(&mut tied);
    let make = Call::Make {
        project: hawk.id,
        source: Source::New("try".to_owned()),
    };
    assert_eq!(tied.asks(), [make]);
    tied.happen([overview(from_ref(&hawk))]);
    command(&mut tied.shell, MAKE_SPACE);
    press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    tied.happen([answer(&list(&hawk), names())]);
    assert!(tied.shell.palette.is_none());
    command(&mut tied.shell, MAKE_SPACE);
    tied.happen([answer(&list(&hawk), Err(Refusal::Unversioned))]);
    assert_eq!(
        tied.sees(Area::Results),
        "새 브랜치 이름이나 #PR 번호를 적으세요"
    );
    assert!(
        tied.shell
            .notice
            .clone()
            .unwrap()
            .1
            .contains("맨 위 폴더가 아닙니다")
    );
    let plain = project("그냥", None);
    tied.happen([overview(from_ref(&plain))]);
    press(&mut tied.shell, NamedKey::Escape, Modifiers::NONE);
    assert!(!tied.can(MAKE_SPACE));
}
