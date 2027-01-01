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
pub(super) const NEW_AGENT: u16 = 10;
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
pub(super) const SEND: u16 = 30;
pub(super) const HALT: u16 = 31;
pub(super) const SHELVE: u16 = 32;
pub(super) const UNSHELVE: u16 = 33;
pub(super) const SHOW_ASK: u16 = 34;
pub(super) const CHOOSE: u16 = 35;
pub(super) const CAP: u16 = 36;
pub(super) const MANNER: u16 = 37;
pub(super) const KEEP_PROFILE: u16 = 38;
pub(super) const ADD_PLAIN: u16 = 39;
pub(super) const FORGET_PROFILE: u16 = 40;
pub(super) const ERASE: u16 = 41;
pub(super) const SHOW_TASKS: u16 = 42;
pub(super) const CITE: u16 = 43;
pub(super) const JOURNAL: u16 = 44;
pub(super) const SESSION_NOTE: u16 = 45;
pub(super) const NEAR_NOTES: u16 = 46;
pub(super) const SHOW_ORGANIZED: u16 = 47;
pub(super) const CONFIRM: u16 = 48;
pub(super) const ORGANIZE: u16 = 49;
pub(super) const HELPERS: u16 = 50;
pub(super) const ADVISE: u16 = 51;
pub(super) const COMMITTEE: u16 = 52;
pub(super) const HAND_OVER: u16 = 53;
pub(super) const TAKE_ANSWER: u16 = 54;
pub(super) const REOPEN: u16 = 55;
pub(super) const ADOPT: u16 = 56;
pub(super) const JUDGE: u16 = 57;
pub(super) const SCRIPTS: u16 = 58;
pub(super) const GATHER_IN: u16 = 59;

pub(super) const SCHEDULE: u16 = 73;
pub(super) const HEARTBEAT: u16 = 74;
pub(super) const SCHEDULES: u16 = 75;

const OWN_IDS: u16 = 1000;

const APP: &str = "Kestrel";
const FILE: &str = "파일";
const EDIT: &str = "편집";
const VIEW: &str = "보기";
const SPACE: &str = "작업 공간";
const AGENT: &str = "에이전트";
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

const fn keyless(id: u16, menu: &'static str, title: &'static str) -> Binding {
    Binding {
        modifiers: Modifiers::NONE,
        ..key(id, menu, title, "")
    }
}

const BINDINGS: [Binding; 74] = [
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
    key(SAVE_NOTE, FILE, "저장", "s"),
    keyless(Binding::ATTACH, FILE, "파일 첨부…"),
    keyless(CONFIRM, FILE, "정리 노트 확정…"),
    keyless(JUDGE, FILE, "원장 항목 판정…"),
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
    key(SHOW_TASKS, VIEW, "할 일 모아 보기", "5"),
    key(SHOW_ORGANIZED, VIEW, "정리 노트 모아 보기", "6"),
    keyless(NEAR_NOTES, VIEW, "관련 노트 찾기"),
    keyless(GO_BODY, VIEW, "본문으로 이동"),
    keyless(GO_TOOLBAR, VIEW, "도구 막대로 이동"),
    shifted(MAKE_SPACE, SPACE, "작업 공간 만들기…", "n"),
    keyless(ARCHIVE_SPACE, SPACE, "작업 공간 보관"),
    keyless(RESTORE_SPACE, SPACE, "보관한 작업 공간 되살리기…"),
    keyless(SCRIPTS, SPACE, "스크립트…"),
    key(NEW_AGENT, AGENT, "새 에이전트", "t"),
    keyless(CHOOSE, AGENT, "도구와 모델 고르기…"),
    keyless(MANNER, AGENT, "방식…"),
    keyless(CAP, AGENT, "토큰 상한…"),
    keyless(HELPERS, AGENT, "하위 에이전트 허용…"),
    keyless(ADVISE, AGENT, "조언 구하기…"),
    keyless(COMMITTEE, AGENT, "위원회에 묻기…"),
    keyless(TAKE_ANSWER, AGENT, "답을 지시 칸에 붙이기"),
    keyless(HAND_OVER, AGENT, "인계하기…"),
    keyless(REOPEN, AGENT, "Ghostty에서 이어 열기…"),
    keyless(ADOPT, AGENT, "claude 세션 가져오기…"),
    key(CITE, AGENT, "노트 붙이기…", "l"),
    shifted(ORGANIZE, AGENT, "정리 맡기기…", "l"),
    keyless(GATHER_IN, AGENT, "정리 폴더 바꾸기…"),
    key(SEND, AGENT, "지시 보내기", "\r"),
    key(HALT, AGENT, "멈추기", "."),
    key(SHOW_ASK, AGENT, "허용 요청 보기", "4"),
    keyless(SHELVE, AGENT, "에이전트 보관"),
    keyless(UNSHELVE, AGENT, "보관한 에이전트 되살리기…"),
    keyless(ERASE, AGENT, "보관한 에이전트 지우기…"),
    keyless(SESSION_NOTE, AGENT, "세션 노트 열기"),
    keyless(JOURNAL, AGENT, "세션 노트 남기기…"),
    keyless(SCHEDULE, AGENT, "일정 만들기…"),
    keyless(HEARTBEAT, AGENT, "하트비트 켜기…"),
    keyless(SCHEDULES, AGENT, "일정과 하트비트…"),
    keyless(KEEP_PROFILE, AGENT, "프로필로 저장…"),
    keyless(ADD_PLAIN, AGENT, "승인 없는 명령 추가…"),
    keyless(FORGET_PROFILE, AGENT, "프로필 지우기…"),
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
    pub(super) talk: bool,
    pub(super) fresh: bool,
    pub(super) agent: bool,
    pub(super) asks: bool,
    pub(super) profiles: bool,
    pub(super) busy: bool,
    pub(super) shelved: bool,
    pub(super) ask: bool,
    pub(super) noted: bool,
    pub(super) near: bool,
    pub(super) confirm: bool,
    pub(super) attach: bool,
    pub(super) organize: bool,
    pub(super) shelf: bool,
    pub(super) helpers: bool,
    pub(super) consult: bool,
    pub(super) counsel: bool,
    pub(super) reopen: bool,
    pub(super) ledger: bool,
}

pub(super) fn bindings(usable: Usable) -> Vec<Binding> {
    let mut bindings = BINDINGS.to_vec();
    for binding in &mut bindings {
        binding.enabled &= match binding.id {
            UNDO => usable.undo,
            REDO => usable.redo,
            SHOW_FLOW => usable.flow,
            Binding::OPEN_FOLDER => usable.folder,
            Binding::ATTACH => usable.attach,
            NEW_NOTE | TODAY | SWITCH_NOTE | FIND_TAG | SEARCH_NOTES | SHOW_TASKS
            | SHOW_ORGANIZED | RESTORE => usable.vault,
            CONFIRM => usable.confirm,
            ORGANIZE => usable.organize,
            GATHER_IN => usable.shelf,
            HELPERS => usable.helpers,
            ADVISE | COMMITTEE | HAND_OVER => usable.consult,
            TAKE_ANSWER => usable.counsel,
            REOPEN => usable.reopen,
            JUDGE => usable.ledger,
            ADOPT | SCRIPTS => usable.space && usable.link,
            RENAME => usable.name,
            RELOCATE | DISCARD => usable.entry,
            Binding::OPEN_PROJECT | Binding::CLONE_INTO | ADD_PLAIN => usable.link,
            DROP_PROJECT => usable.project,
            OPEN_TERMINAL | RUN_COMMAND | NEW_AGENT => usable.space,
            SEND => usable.talk,
            CITE => usable.vault && (usable.talk || usable.note && usable.space),
            CHOOSE => usable.fresh,
            CAP | MANNER => usable.asks,
            SCHEDULE => usable.space,
            HEARTBEAT => usable.agent,
            SCHEDULES => usable.link,
            KEEP_PROFILE => usable.fresh || usable.agent,
            FORGET_PROFILE => usable.profiles,
            HALT => usable.busy,
            JOURNAL => usable.vault && usable.link,
            SESSION_NOTE => usable.noted,
            NEAR_NOTES => usable.near,
            SHOW_ASK => usable.ask,
            SHELVE => usable.agent,
            UNSHELVE | ERASE => usable.shelved,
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
    let key = binding.key.replace('\r', "↩").to_uppercase();
    held.map(|(_, mark)| *mark).chain(key.chars()).collect()
}

pub(super) fn hint(id: u16) -> Option<(String, &'static str)> {
    let binding = BINDINGS.iter().find(|binding| binding.id == id)?;
    Some((shortcut(binding), binding.title))
}

pub(super) fn palette_rows(usable: Usable) -> Vec<Row> {
    let listed = |b: &&Binding| match b.id {
        UNDO | REDO | OPEN_PALETTE => false,
        Binding::OPEN_FOLDER | Binding::OPEN_PROJECT | Binding::CLONE_INTO | Binding::ATTACH => {
            true
        }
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
