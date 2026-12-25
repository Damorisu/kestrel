use kestrel_macos::Binding;
use kestrel_ui::{Id, Modifiers, Row};

pub(super) const OPEN_PALETTE: u16 = 1;
pub(super) const TOGGLE_SIDEBAR: u16 = 2;
pub(super) const TOGGLE_CONTEXT: u16 = 3;
pub(super) const GO_BODY: u16 = 4;
pub(super) const GO_TOOLBAR: u16 = 5;
pub(super) const SHOW_FLOW: u16 = 6;
pub(super) const NEW_NOTE: u16 = 7;
pub(super) const SWITCH_NOTE: u16 = 8;
pub(super) const SEARCH_NOTES: u16 = 9;
const NEW_AGENT: u16 = 10;
pub(super) const CLOSE_TAB: u16 = 11;
pub(super) const SAVE_NOTE: u16 = 12;
pub(super) const READ_OR_EDIT: u16 = 13;
pub(super) const UNDO: u16 = 14;
pub(super) const REDO: u16 = 15;
pub(super) const FIND_TAG: u16 = 16;
pub(super) const RENAME: u16 = 17;
pub(super) const RELOCATE: u16 = 18;
pub(super) const DISCARD: u16 = 19;
pub(super) const RESTORE: u16 = 20;
pub(super) const TODAY: u16 = 21;
pub(super) const TEMPLATE: u16 = 22;
pub(super) const DROP_PROJECT: u16 = 23;
pub(super) const OPEN_TERMINAL: u16 = 24;
pub(super) const RUN_COMMAND: u16 = 25;
pub(super) const SHOW_TERMINAL: u16 = 26;
pub(super) const MAKE_SPACE: u16 = 27;
pub(super) const ARCHIVE_SPACE: u16 = 28;
pub(super) const RESTORE_SPACE: u16 = 29;

const OWN_IDS: u16 = 1000;

const APP: &str = "Kestrel";
const FILE: &str = "파일";
const EDIT: &str = "편집";
const VIEW: &str = "보기";
const SPACE: &str = "작업 공간";
const TERMINAL: &str = "터미널";
const WINDOW: &str = "윈도우";

const fn key(id: u16, menu: &'static str, title: &'static str, key: &'static str) -> Binding {
    Binding {
        id,
        menu,
        title,
        key,
        modifiers: Modifiers::COMMAND,
        enabled: true,
    }
}

const fn shifted(
    id: u16,
    menu: &'static str,
    title: &'static str,
    letter: &'static str,
) -> Binding {
    Binding {
        modifiers: Modifiers::COMMAND.union(Modifiers::SHIFT),
        ..key(id, menu, title, letter)
    }
}

const fn later(id: u16, menu: &'static str, title: &'static str, letter: &'static str) -> Binding {
    Binding {
        enabled: false,
        ..key(id, menu, title, letter)
    }
}

const fn keyless(id: u16, menu: &'static str, title: &'static str) -> Binding {
    Binding {
        modifiers: Modifiers::NONE,
        ..key(id, menu, title, "")
    }
}

const BINDINGS: [Binding; 40] = [
    key(Binding::HIDE, APP, "Kestrel 숨기기", "h"),
    key(Binding::QUIT, APP, "Kestrel 종료", "q"),
    key(NEW_NOTE, FILE, "새 노트", "n"),
    key(TODAY, FILE, "오늘 노트", "d"),
    key(Binding::OPEN_FOLDER, FILE, "볼트 열기…", "o"),
    shifted(Binding::OPEN_PROJECT, FILE, "프로젝트 열기…", "o"),
    keyless(Binding::CLONE_INTO, FILE, "저장소 복제…"),
    keyless(DROP_PROJECT, FILE, "프로젝트 빼기"),
    key(SWITCH_NOTE, FILE, "빠른 전환", "p"),
    keyless(FIND_TAG, FILE, "태그로 찾기"),
    later(NEW_AGENT, FILE, "새 에이전트", "t"),
    key(SAVE_NOTE, FILE, "저장", "s"),
    keyless(RENAME, FILE, "이름 바꾸기…"),
    keyless(RELOCATE, FILE, "폴더로 옮기기…"),
    keyless(DISCARD, FILE, "휴지통으로 옮기기"),
    keyless(RESTORE, FILE, "휴지통에서 되살리기…"),
    key(CLOSE_TAB, FILE, "탭 닫기", "w"),
    shifted(Binding::CLOSE, FILE, "창 닫기", "w"),
    key(UNDO, EDIT, "실행 취소", "z"),
    shifted(REDO, EDIT, "실행 복귀", "z"),
    key(Binding::SELECT_ALL, EDIT, "전체 선택", "a"),
    key(Binding::COPY, EDIT, "복사", "c"),
    key(Binding::CUT, EDIT, "잘라내기", "x"),
    key(Binding::PASTE, EDIT, "붙여넣기", "v"),
    keyless(TEMPLATE, EDIT, "템플릿 넣기…"),
    shifted(SEARCH_NOTES, EDIT, "검색", "f"),
    key(OPEN_PALETTE, VIEW, "명령 팔레트", "k"),
    key(READ_OR_EDIT, VIEW, "읽기·편집 전환", "e"),
    key(TOGGLE_SIDEBAR, VIEW, "사이드바 전환", "1"),
    key(TOGGLE_CONTEXT, VIEW, "맥락 전환", "2"),
    key(SHOW_FLOW, VIEW, "흐름 보기", "3"),
    keyless(GO_BODY, VIEW, "본문으로 이동"),
    keyless(GO_TOOLBAR, VIEW, "도구 막대로 이동"),
    shifted(MAKE_SPACE, SPACE, "작업 공간 만들기…", "n"),
    keyless(ARCHIVE_SPACE, SPACE, "작업 공간 보관"),
    keyless(RESTORE_SPACE, SPACE, "보관한 작업 공간 되살리기…"),
    shifted(OPEN_TERMINAL, TERMINAL, "터미널 열기", "t"),
    key(RUN_COMMAND, TERMINAL, "명령 실행…", "r"),
    keyless(SHOW_TERMINAL, TERMINAL, "Ghostty에서 보기"),
    key(Binding::MINIMIZE, WINDOW, "최소화", "m"),
];

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Usable {
    pub(super) text: bool,
    pub(super) undo: bool,
    pub(super) redo: bool,
    pub(super) flow: bool,
    pub(super) folder: bool,
    pub(super) vault: bool,
    pub(super) note: bool,
    pub(super) tab: bool,
    pub(super) edit: bool,
    pub(super) entry: bool,
    pub(super) name: bool,
    pub(super) link: bool,
    pub(super) project: bool,
    pub(super) space: bool,
    pub(super) terminal: bool,
    pub(super) versioned: bool,
    pub(super) extra: bool,
    pub(super) archived: bool,
}

pub(super) fn bindings(usable: Usable) -> Vec<Binding> {
    let mut bindings = BINDINGS.to_vec();
    for binding in &mut bindings {
        binding.enabled &= match binding.id {
            UNDO => usable.undo,
            REDO => usable.redo,
            SHOW_FLOW => usable.flow,
            Binding::OPEN_FOLDER => usable.folder,
            NEW_NOTE | TODAY | SWITCH_NOTE | FIND_TAG | SEARCH_NOTES | RESTORE => usable.vault,
            RENAME => usable.name,
            RELOCATE | DISCARD => usable.entry,
            Binding::OPEN_PROJECT | Binding::CLONE_INTO => usable.link,
            DROP_PROJECT => usable.project,
            OPEN_TERMINAL | RUN_COMMAND => usable.space,
            SHOW_TERMINAL => usable.terminal,
            MAKE_SPACE => usable.versioned,
            ARCHIVE_SPACE => usable.extra,
            RESTORE_SPACE => usable.archived,
            SAVE_NOTE | READ_OR_EDIT => usable.note,
            CLOSE_TAB => usable.tab,
            TEMPLATE => usable.edit,
            _ => usable.text || binding.menu != EDIT,
        };
    }
    bindings
}

fn shortcut(binding: &Binding) -> String {
    let marks = [
        (Modifiers::CONTROL, '⌃'),
        (Modifiers::OPTION, '⌥'),
        (Modifiers::SHIFT, '⇧'),
        (Modifiers::COMMAND, '⌘'),
    ];
    let held = marks.iter();
    let held = held.filter(|(one, _)| binding.modifiers.contains(*one));
    held.map(|(_, mark)| *mark)
        .chain(binding.key.to_uppercase().chars())
        .collect()
}

pub(super) fn hint(id: u16) -> Option<(String, &'static str)> {
    let binding = BINDINGS.iter().find(|binding| binding.id == id)?;
    Some((shortcut(binding), binding.title))
}

pub(super) fn palette_rows(usable: Usable) -> Vec<Row> {
    let listed = |b: &&Binding| match b.id {
        UNDO | REDO | OPEN_PALETTE => false,
        Binding::OPEN_FOLDER | Binding::OPEN_PROJECT | Binding::CLONE_INTO => true,
        id => id < OWN_IDS,
    };
    let row = |b: &Binding| Row {
        id: Id(u64::from(b.id)),
        depth: 0,
        title: b.title.to_owned(),
        detail: shortcut(b),
        enabled: b.enabled,
    };
    let bindings = bindings(usable);
    bindings.iter().filter(listed).map(row).collect()
}
