use super::agents::{agent, overview};
use super::gather::shelf;
use super::notes::{Folder, look_around};
use super::projects::{Tied, project};
use super::*;
use crate::link::Happening;
use crate::shell::commands::{
    ADD_PLAIN, CAP, CHOOSE, ERASE, FORGET_PROFILE, GATHER_IN, JOURNAL, KEEP_PROFILE, MANNER,
    NEW_AGENT, OPEN_PALETTE, SEND, TOGGLE_SIDEBAR,
};
use kestrel_proto::{Ask, Call, Checkup, Condition, Deed, Overview, Profile, Provider, Setup};
use kestrel_ui::ax::{self, Action as AxAction, Key, Node, Role as AxRole};
use std::slice::from_ref;
use std::time::Duration;

const DIRECT: &str = "직접 눌러야 합니다";

fn count_nodes(node: &Node) -> usize {
    1 + node.children.iter().map(count_nodes).sum::<usize>()
}

fn find_by<'a>(node: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(node) {
        return Some(node);
    }
    node.children.iter().find_map(|child| find_by(child, pred))
}

fn demo_tree(view: View) -> (Shell, ax::Tree) {
    let mut shell = Shell::new(true).unwrap();
    shell.present(view, &Fixed).unwrap();
    let tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    (shell, tree)
}

#[test]
fn demo_views_expose_sidebar_buttons_body_composer_and_asks() {
    let (mut shell, tree) = demo_tree(View::Shell);
    let snap = tree.snapshot();
    assert_eq!(
        snap,
        shell
            .access(size(1440.0, 900.0), &Fixed)
            .unwrap()
            .snapshot()
    );
    for needle in [
        "toolbar \"도구 막대\"",
        "button \"사이드바\" value=\"열림\"",
        "button \"명령 팔레트\"",
        "button \"맥락\" value=\"열림\"",
        "\"솔개 · 연습 공간 · sample\"",
        "group \"사이드바\"",
        "row \"프로젝트\"",
        "row \"솔개\"",
        "row \"연습 공간\"",
        "row \"설계 담당\"",
        "row \"구현 담당\"",
        "row \"조사 담당\"",
        "row \"시험 터미널\"",
        "row \"서버 터미널\"",
        "row \"볼트 · 연습장\"",
        "row \"노트\"",
        "row \"자료\"",
        "row \"검토 목록\"",
        "row \"입력 사건 순서\"",
        "row \"조합 글자 표시\"",
        "row \"용어\"",
        "row \"표기 모음\"",
        "row \"템플릿\"",
        "row \"데일리\"",
        "row \"회의\"",
        "row \"다이어그램\"",
        "row \"시작\"",
        "tabs \"열린 탭\"",
        "tab \"흐름\"",
        "tab \"시작\"",
        "group \"흐름\"",
        "button \"구현 담당\"",
        "row \"구현 담당 → 시험 터미널\" value=\"명령 3\"",
        "group \"요약\"",
        "\"모든 명령\"",
        "\"명령 기록 17건\"",
        "list \"명령 기록\"",
        "group \"상태 막대\"",
        "\"데모\"",
        "\"데몬 연결 안 됨\"",
        "\"노트 11개\"",
    ] {
        assert!(snap.contains(needle), "missing {needle:?} in:\n{snap}");
    }

    let (mut note_shell, note_tree) = demo_tree(View::Note);
    let note_snap = note_tree.snapshot();
    for needle in [
        "heading(1) \"입력 사건 순서\"",
        "heading(2) \"확인한 순서\"",
        "heading(2) \"입력기마다 다른 점\"",
        "heading(2) \"남은 일\"",
        "한글을 입력할 때",
        "image \"steps.png\"",
        "table \"표\"",
        "cell \"입력기\"",
        "cell \"두벌식\"",
        "check \"두벌식 순서 기록\" [checked 10/12]",
        "check \"한자 바꾸기 확인\" [unchecked]",
        "link \"조합 글자 표시\"",
        "link \"용어의 뜻\"",
        "link \"#입력기/한글\"",
        "list \"맥락 목록\"",
        "row \"백링크\"",
        "row \"개요\"",
        "row \"태그\"",
        "row \"속성\"",
    ] {
        assert!(
            note_snap.contains(needle),
            "missing {needle:?} in:\n{note_snap}"
        );
    }

    let diagram_id = note_shell
        .notes
        .as_ref()
        .unwrap()
        .find("다이어그램")
        .unwrap();
    note_shell.open_note(diagram_id, &Fixed).unwrap();
    let diagram_snap = note_shell
        .access(size(1440.0, 900.0), &Fixed)
        .unwrap()
        .snapshot();
    for needle in [
        "image \"흐름도 그림\"",
        "image \"시퀀스 그림\"",
        "image \"마인드맵 그림\"",
        "image \"연표 그림\"",
        "button \"원문\"",
        "button \"PNG\"",
        "button \"SVG\"",
    ] {
        assert!(
            diagram_snap.contains(needle),
            "missing {needle:?} in:\n{diagram_snap}"
        );
    }

    let (_, edit_tree) = demo_tree(View::Edit);
    let edit_snap = edit_tree.snapshot();
    assert!(
        edit_snap.contains("editor \"입력 사건 순서 편집\" written=")
            && edit_snap.contains("# 입력 사건 순서"),
        "{edit_snap}"
    );

    let (_, agent_tree) = demo_tree(View::Agent);
    let agent_snap = agent_tree.snapshot();
    for needle in [
        "\"에이전트 1 · 허용 대기 1\"",
        "list \"대화 기록\"",
        "표의 빈 칸이 사라지는 문제를 고쳐 줘",
        "찾기 · split_cells",
        "실행 · cargo test table",
        "변경 · src/table.rs",
        "editor \"지시 칸\" value=\"시킬 일을 적으세요\" written=\"\" sel=0..0",
        "button \"보내기  ⌘↩\"",
        "button \"멈추기  ⌘.\"",
        "group \"허용 요청 1\"",
        "\"표의 빈 칸이 사라지는 문제 고치기\"",
        "\"명령 실행 · 솔개\"",
        "group \"요청 원문\"",
        "\"git push origin fix/table-cells\"",
        "button \"허용\" [guarded]",
        "button \"거부\" [guarded]",
    ] {
        assert!(
            agent_snap.contains(needle),
            "missing {needle:?} in:\n{agent_snap}"
        );
    }

    let (_, search_tree) = demo_tree(View::Search);
    let search_snap = search_tree.snapshot();
    assert!(
        search_snap.contains("written=\"조합\"")
            && search_snap.contains("list \"검색 결과\"")
            && search_snap.contains("row \"조합 글자 표시\""),
        "{search_snap}"
    );

    let (_, tasks_tree) = demo_tree(View::Tasks);
    let tasks_snap = tasks_tree.snapshot();
    assert!(
        tasks_snap.contains("field \"할 일 거르기\"")
            && tasks_snap.contains("list \"할 일 목록\"")
            && tasks_snap.contains("row \"할 일\"")
            && tasks_snap.contains("row \"끝낸 일\""),
        "{tasks_snap}"
    );

    let (_, pal_tree) = demo_tree(View::Palette);
    let pal_snap = pal_tree.snapshot();
    assert!(
        pal_snap.contains("group \"명령 팔레트\" [modal]"),
        "{pal_snap}"
    );
    assert!(
        pal_snap.contains("field \"명령 찾기\" written=\"\" sel=0..0 [focused]"),
        "{pal_snap}"
    );
    assert!(pal_snap.contains("list \"검색 결과\""), "{pal_snap}");
    assert!(!pal_snap.contains("toolbar \"도구 막대\""), "{pal_snap}");
    assert!(!pal_snap.contains("group \"사이드바\""), "{pal_snap}");
    assert!(!pal_snap.contains("group \"상태 막대\""), "{pal_snap}");
}

#[test]
fn ask_card_exposes_hidden_and_invisible_characters() {
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    let mut worker = agent(&hawk, "검토");
    worker.asks = vec![Ask {
        id: 7,
        at: 1,
        deed: Deed::Run,
        what: "echo \u{202E}abc\u{200B}def".to_owned(),
        detail: "line1\r\u{001B}[31mred".to_owned(),
        cut: false,
    }];
    tied.happen([overview(&hawk, from_ref(&worker))]);
    let snap = tied
        .shell
        .access(size(1440.0, 900.0), &Fixed)
        .unwrap()
        .snapshot();
    for mark in ["<U+202E>", "<U+200B>", "<U+000D>", "<U+001B>"] {
        assert!(snap.contains(mark), "missing {mark} in:\n{snap}");
    }
}

#[test]
fn guarded_buttons_and_palette_items_block_calls_and_keep_state() {
    let folder = Folder::new();
    let hawk = project("매", Some("main"));
    let mut tied = Tied::new(from_ref(&hawk));
    tied.shell.open_vault(&folder.0).unwrap();

    let mut worker = agent(&hawk, "작업자");
    worker.asks = vec![Ask {
        id: 1,
        at: 1,
        deed: Deed::Run,
        what: "git push".to_owned(),
        detail: String::new(),
        cut: false,
    }];
    let mut archived = agent(&hawk, "보관됨");
    archived.condition = Condition::Stopped;
    archived.archived = true;

    let plain_setup = Setup {
        command: Some("/usr/bin/true".to_owned()),
        ..Setup::usual(Provider::Plain)
    };
    let profiles = vec![Profile {
        name: "빠른 실행".to_owned(),
        note: "테스트".to_owned(),
        setup: plain_setup.clone(),
    }];
    let checkups = vec![
        Checkup {
            provider: Provider::Claude,
            path: Some("/usr/bin/claude".to_owned()),
            version: Some("1.0".to_owned()),
            models: Vec::new(),
            trouble: None,
            signed_out: false,
        },
        Checkup {
            provider: Provider::Codex,
            path: Some("/usr/bin/codex".to_owned()),
            version: Some("1.0".to_owned()),
            models: Vec::new(),
            trouble: None,
            signed_out: true,
        },
    ];
    tied.happen([Happening::Overview(Overview {
        projects: vec![hawk.clone()],
        agents: vec![worker.clone(), archived.clone()],
        checkups,
        profiles,
        ..Overview::default()
    })]);
    command(&mut tied.shell, NEW_AGENT);
    tied.asks();
    std::thread::sleep(Duration::from_millis(520));

    let tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    for area in [
        Area::Allow,
        Area::Refuse,
        Area::Manner,
        Area::Scope,
        Area::Cap,
    ] {
        let key = Key::area(area.id());
        let node = tree.find(key).unwrap();
        assert!(node.state.guarded, "{area:?} must be guarded");
        let before_notice = tied.shell.notice.clone();
        let before_focus = tied.shell.focus;
        tied.shell.touched(true);
        let reply = tied.shell.act(key, AxAction::Press, &Fixed).unwrap();
        assert_eq!(reply, Some(DIRECT), "{area:?}");
        assert!(!tied.shell.is_pressed());
        assert_eq!(tied.asks(), [], "{area:?}");
        assert_eq!(tied.shell.notice, before_notice, "{area:?}");
        assert_eq!(tied.shell.focus, before_focus, "{area:?}");
        assert!(tied.shell.palette.is_none(), "{area:?}");
    }

    tied.shell.projects.picked = Some(plain_setup);
    typed(&mut tied.shell, "실행해 줘");
    tied.asks();
    let plain_tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let send_key = Key::area(Area::Send.id());
    assert!(plain_tree.find(send_key).unwrap().state.guarded);
    tied.shell.touched(true);
    assert_eq!(
        tied.shell.act(send_key, AxAction::Press, &Fixed).unwrap(),
        Some(DIRECT)
    );
    assert!(!tied.shell.is_pressed());
    assert_eq!(tied.asks(), []);
    assert_eq!(tied.shell.talk().unwrap().composer.text(), "실행해 줘");

    tied.shell.projects.picked = Some(Setup {
        notes: Some(kestrel_proto::Notes {
            vault: folder.0.to_string_lossy().into_owned(),
            folder: String::new(),
            adds: false,
        }),
        ..Setup::usual(Provider::Claude)
    });
    let scoped_tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    assert!(scoped_tree.find(send_key).unwrap().state.guarded);
    assert_eq!(
        tied.shell.act(send_key, AxAction::Press, &Fixed).unwrap(),
        Some(DIRECT)
    );
    assert_eq!(tied.asks(), []);

    command(&mut tied.shell, OPEN_PALETTE);
    let pal_tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    for cmd in [
        MANNER,
        CAP,
        KEEP_PROFILE,
        ADD_PLAIN,
        FORGET_PROFILE,
        JOURNAL,
        ERASE,
        SEND,
    ] {
        let key = Key::new(Area::Results.id(), u64::from(cmd) + 1);
        let node = pal_tree.find(key).unwrap();
        assert!(node.state.guarded, "cmd {cmd} must be guarded");
        assert_eq!(
            tied.shell.act(key, AxAction::Press, &Fixed).unwrap(),
            Some(DIRECT)
        );
        assert!(tied.shell.palette.is_some());
        assert_eq!(tied.asks(), []);
    }

    command(&mut tied.shell, CHOOSE);
    let choice_tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let profile_node = find_by(choice_tree.root(), &|n| n.label == "빠른 실행").unwrap();
    assert!(profile_node.state.guarded);
    assert_eq!(
        tied.shell
            .act(profile_node.key, AxAction::Press, &Fixed)
            .unwrap(),
        Some(DIRECT)
    );
    let codex_node = find_by(choice_tree.root(), &|n| {
        n.label.starts_with("codex") && n.role == AxRole::Row
    })
    .unwrap();
    assert!(codex_node.state.guarded);
    assert_eq!(
        tied.shell
            .act(codex_node.key, AxAction::Press, &Fixed)
            .unwrap(),
        Some(DIRECT)
    );
    assert_eq!(tied.asks(), []);

    tied.shell.show_palette(false, &Fixed).unwrap();
    tied.shell
        .ask_sure(tied.shell.projects.id(archived.id).unwrap(), &Fixed)
        .unwrap();
    let erase_tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let erase_node = find_by(erase_tree.root(), &|n| n.label.contains("지우기")).unwrap();
    assert!(erase_node.state.guarded);
    assert_eq!(
        tied.shell
            .act(erase_node.key, AxAction::Press, &Fixed)
            .unwrap(),
        Some(DIRECT)
    );
    assert_eq!(tied.asks(), []);
}

pub(super) fn pressed(shell: &mut Shell, area: Area, label: &str) {
    let tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let named = |n: &Node| n.key.area == area.id() && n.label.starts_with(label);
    let found = find_by(tree.root(), &named).unwrap();
    let answer = shell.act(found.key, AxAction::Press, &Fixed).unwrap();
    assert_eq!(answer, None);
}

#[test]
fn normal_controls_work_through_act_without_pressed_flag() {
    let mut shell = opened(1440.0, 900.0);
    let _ = shell.access(size(1440.0, 900.0), &Fixed).unwrap();

    let sidebar_btn = Key::area(Area::SidebarButton.id());
    assert_eq!(
        shell.act(sidebar_btn, AxAction::Press, &Fixed).unwrap(),
        None
    );
    assert!(!shell.is_pressed());
    assert_eq!(widths(&mut shell)[0], 0.0);
    assert_eq!(
        shell
            .act(sidebar_btn, AxAction::Open(true), &Fixed)
            .unwrap(),
        None
    );
    assert_eq!(widths(&mut shell)[0], 240.0);

    let ctx_btn = Key::area(Area::ContextButton.id());
    assert_eq!(shell.act(ctx_btn, AxAction::Press, &Fixed).unwrap(), None);
    assert_eq!(widths(&mut shell)[1], 0.0);
    assert_eq!(shell.act(ctx_btn, AxAction::Press, &Fixed).unwrap(), None);
    assert_eq!(widths(&mut shell)[1], 280.0);

    let tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let start_tab = find_by(tree.root(), &|n| n.role == AxRole::Tab && n.label == "시작").unwrap();
    assert_eq!(
        shell.act(start_tab.key, AxAction::Press, &Fixed).unwrap(),
        None
    );
    assert_eq!(shell.tabs.selected(), Some(START_TAB));

    let folder_row = find_by(tree.root(), &|n| n.role == AxRole::Row && n.label == "노트").unwrap();
    assert_eq!(folder_row.state.open, Some(true));
    assert_eq!(
        shell
            .act(folder_row.key, AxAction::Open(false), &Fixed)
            .unwrap(),
        None
    );
    let closed_tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    assert_eq!(
        closed_tree.find(folder_row.key).unwrap().state.open,
        Some(false)
    );
    assert_eq!(
        shell
            .act(folder_row.key, AxAction::Open(true), &Fixed)
            .unwrap(),
        None
    );

    let open_tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let note_row = find_by(open_tree.root(), &|n| {
        n.role == AxRole::Row && n.label == "입력 사건 순서"
    })
    .unwrap();
    assert_eq!(
        shell.act(note_row.key, AxAction::Press, &Fixed).unwrap(),
        None
    );
    assert_eq!(shell.note().unwrap().title, "입력 사건 순서");

    let note_tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let check = find_by(note_tree.root(), &|n| {
        n.role == AxRole::Check && n.label == "한자 바꾸기 확인"
    })
    .unwrap();
    assert_eq!(check.state.checked, Some(false));
    assert_eq!(shell.act(check.key, AxAction::Press, &Fixed).unwrap(), None);
    let checked_tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let after_check = find_by(checked_tree.root(), &|n| {
        n.role == AxRole::Check && n.label == "한자 바꾸기 확인"
    })
    .unwrap();
    assert_eq!(after_check.state.checked, Some(true));

    let link = find_by(checked_tree.root(), &|n| {
        n.role == AxRole::Link && n.label == "조합 글자 표시"
    })
    .unwrap();
    assert_eq!(shell.act(link.key, AxAction::Press, &Fixed).unwrap(), None);
    assert_eq!(shell.note().unwrap().title, "조합 글자 표시");

    let pal_btn = Key::area(Area::PaletteButton.id());
    assert_eq!(shell.act(pal_btn, AxAction::Press, &Fixed).unwrap(), None);
    assert!(shell.palette.is_some());
    let pal_tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let toggle_key = Key::new(Area::Results.id(), u64::from(TOGGLE_SIDEBAR) + 1);
    assert!(!pal_tree.find(toggle_key).unwrap().state.guarded);
    assert_eq!(
        shell.act(toggle_key, AxAction::Press, &Fixed).unwrap(),
        None
    );
    assert!(shell.palette.is_none());
    assert_eq!(widths(&mut shell)[0], 0.0);
}

#[test]
fn ten_thousand_row_list_and_long_note_stay_under_ax_limits() {
    let mut shell = opened(1440.0, 900.0);
    let rows: Vec<Row> = (1..=10_000u64)
        .map(|i| Row {
            id: Id(i),
            depth: 0,
            title: format!("항목 {i}"),
            detail: format!("상태 {i}"),
            enabled: true,
        })
        .collect();
    shell.tree = Tree::new(&rows).unwrap();
    let tree = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let total = count_nodes(tree.root());
    assert!(total <= ax::MAX_NODES, "too many nodes: {total}");
    assert!(total < 200, "list should be virtualized: {total}");
    let first_row = tree.find(Key::new(Area::Tree.id(), 2)).unwrap();
    assert_eq!(first_row.state.place, Some((1, 10_000)));
    assert!(tree.find(Key::new(Area::Tree.id(), 5_001)).is_none());

    assert_eq!(
        shell
            .act(Key::new(Area::Tree.id(), 5_001), AxAction::Show, &Fixed)
            .unwrap(),
        None
    );
    let scrolled = shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    assert!(count_nodes(scrolled.root()) < 200);
    let mid = scrolled.find(Key::new(Area::Tree.id(), 5_001)).unwrap();
    assert_eq!(mid.state.place, Some((5_000, 10_000)));

    let mut long_shell = Shell::new(true).unwrap();
    long_shell.present(View::Edit, &Fixed).unwrap();
    let long_text = (1..=10_000)
        .map(|n| format!("줄 번호 {n} 내용"))
        .collect::<Vec<_>>()
        .join("\n");
    long_shell
        .note_mut()
        .unwrap()
        .editor
        .reload(&long_text)
        .unwrap();
    let edit_tree = long_shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    assert!(count_nodes(edit_tree.root()) <= ax::MAX_NODES);
    let editor_node = edit_tree.find(Key::area(Area::Page.id())).unwrap();
    assert_eq!(editor_node.state.place, Some((1, 10_000)));
    let written = editor_node.written.as_ref().unwrap();
    assert!(written.text.contains("줄 번호 1 내용"));
    assert!(!written.text.contains("줄 번호 5000 내용"));

    long_shell.note_mut().unwrap().read_or_edit().unwrap();
    let read_tree = long_shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    assert!(count_nodes(read_tree.root()) <= ax::MAX_NODES);
}

#[test]
fn the_folder_for_organized_notes_is_not_chosen_by_assistance() {
    let folder = Folder::with_notes();
    let mut tied = Tied::new(from_ref(&project("매", None)));
    tied.shell.open_vault(&folder.0).unwrap();
    look_around(&mut tied.shell);
    let vault = folder.0.to_str().unwrap().to_owned();
    let told = Ok(shelf("정리", &[]));
    tied.happen([Happening::Answer(Call::Organized { vault }, told)]);
    tied.asks();
    command(&mut tied.shell, GATHER_IN);
    let tree = tied.shell.access(size(1440.0, 900.0), &Fixed).unwrap();
    let results = find_by(tree.root(), &|n| n.key == Key::area(Area::Results.id())).unwrap();
    let node = find_by(results, &|n| n.label == "회의").unwrap();
    assert!(node.state.guarded);
    let pressed = tied.shell.act(node.key, AxAction::Press, &Fixed).unwrap();
    assert_eq!(pressed, Some(DIRECT));
    assert_eq!(tied.asks(), []);
}
