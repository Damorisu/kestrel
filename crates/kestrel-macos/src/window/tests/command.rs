use super::*;
use kestrel_ui::Modifiers;

const RUN: u16 = 1;
const FAIL: u16 = 2;
const OFF: u16 = 3;
const UNKNOWN: u16 = 4;

fn binding(id: u16, menu: &'static str, title: &'static str, key: &'static str) -> Binding {
    Binding {
        id,
        menu,
        title,
        key,
        modifiers: Modifiers::COMMAND,
        enabled: id != OFF,
    }
}

fn bindings() -> Vec<Binding> {
    let mut wide = binding(FAIL, "보기", "실패", "k");
    wide.modifiers |= Modifiers::SHIFT;
    let mut plain = binding(OFF, "보기", "예약", "");
    plain.modifiers = Modifiers::NONE;
    vec![
        binding(Binding::QUIT, "Kestrel", "종료", "q"),
        binding(Binding::HIDE, "Kestrel", "숨기기", "h"),
        binding(Binding::MINIMIZE, "Kestrel", "최소화", "m"),
        binding(Binding::CLOSE, "Kestrel", "닫기", "w"),
        binding(Binding::SELECT_ALL, "편집", "전체 선택", "a"),
        binding(Binding::COPY, "편집", "복사", "c"),
        binding(Binding::CUT, "편집", "잘라내기", "x"),
        binding(Binding::PASTE, "편집", "붙여넣기", "v"),
        binding(RUN, "보기", "실행", "k"),
        wide,
        plain,
    ]
}

struct Desk {
    state: Option<EditState>,
    bindings: Vec<Binding>,
    host: FakeHost,
}
impl Desk {
    fn log(&self, line: String) {
        self.host.0.borrow_mut().events.push(line);
    }
}
impl Client for Desk {
    fn frame(&self, s: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        Ok(solid_list(s, LIGHT_BG))
    }
    fn editor(&self) -> Option<EditorSnapshot> {
        let (font, area) = (font(Face::System, 13.), rect(8., 0., 80., 30.));
        EditorSnapshot::new(self.state.as_ref()?, font, area, 20., 0.).ok()
    }
    fn event(&mut self, event: Event, _: &dyn Measure) -> Result<bool> {
        let (Event::Edit(edit), Some(state)) = (event, &mut self.state) else {
            return Ok(false);
        };
        state.apply(edit)?;
        let (text, selection) = (state.text().to_owned(), state.selection());
        self.log(format!("{text} {selection:?}"));
        Ok(true)
    }
    fn rejected(&mut self, error: &Error) {
        self.log(format!("rejected {error}"));
    }
    fn bindings(&self) -> Vec<Binding> {
        self.bindings.clone()
    }
    fn command(&mut self, id: u16, _: &dyn Measure) -> Result<()> {
        self.log(format!("command {id}"));
        if id == FAIL {
            return Err(Error::Invalid("command"));
        }
        Ok(())
    }
}

fn desk(
    text: Option<&str>,
    bindings: Vec<Binding>,
    script: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>) + 'static,
) -> Result<FakeHost> {
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        script(m, c);
        Ok(())
    });
    let client = Desk {
        state: text.map(EditState::new).transpose()?,
        bindings,
        host: host.clone(),
    };
    let options = WindowOptions {
        initial: size(320., 240.),
        min: size(200., 200.),
        dark: None,
    };
    run_with(host.clone(), options, Box::new(client))?;
    Ok(host)
}
fn seen(c: &Controller<FakeHost>, act: impl FnOnce()) -> Vec<String> {
    c.host.0.borrow_mut().events.clear();
    act();
    c.host.0.borrow().events.clone()
}
fn board(c: &Controller<FakeHost>, text: Option<&str>) {
    c.host.0.borrow_mut().board = text.map(str::to_owned);
}
fn select(m: &FakeToken, c: &Controller<FakeHost>, name: &str) {
    c.input(m, InputRequest::Command(name.into()));
}

#[test]
fn the_menu_lists_every_binding_with_its_key() {
    let host = desk(None, bindings(), |_, _| {}).unwrap();
    let id = |id: u16| id.to_string();
    let (all, copy) = (id(Binding::SELECT_ALL), id(Binding::COPY));
    let (cut, paste) = (id(Binding::CUT), id(Binding::PASTE));
    assert_eq!(
        host.0.borrow().menu,
        [
            "Kestrel 종료 Quit q 100000",
            "Kestrel 숨기기 Hide h 100000",
            "Kestrel 최소화 Minimize m 100000",
            "Kestrel 닫기 Close w 100000",
            &format!("편집 전체 선택 SelectAll({all}) a 100000"),
            &format!("편집 복사 Copy({copy}) c 100000"),
            &format!("편집 잘라내기 Cut({cut}) x 100000"),
            &format!("편집 붙여넣기 Paste({paste}) v 100000"),
            "보기 실행 Command(1) k 100000",
            "보기 실패 Command(2) k 120000",
            "보기 예약 Command(3)  0",
        ]
    );
}

#[test]
fn a_shortcut_belongs_to_one_binding() {
    let mut twice = bindings();
    twice.push(binding(9, "편집", "또 복사", "c"));
    let refused = desk(None, twice, |_, _| panic!("launched")).err();
    assert_eq!(refused, Some(Error::Invalid("duplicate shortcut")));
    let mut keyless = bindings();
    keyless.push(binding(9, "편집", "키 없음", ""));
    keyless.push(binding(10, "편집", "키 없음", ""));
    assert!(desk(None, keyless, |_, _| {}).is_ok());
}

#[test]
fn a_command_runs_once_and_only_while_enabled() {
    desk(Some(""), bindings(), |m, c| {
        for (id, enabled, log) in [
            (RUN, true, vec!["command 1", "redraw", "sync false"]),
            (
                FAIL,
                true,
                vec!["command 2", "rejected invalid command", "redraw"],
            ),
            (OFF, false, vec![]),
            (UNKNOWN, false, vec![]),
        ] {
            assert_eq!(c.enabled(id), enabled);
            assert_eq!(seen(c, || c.command(m, id)), log);
        }
        c.terminating();
        assert!(!c.enabled(RUN));
        assert!(seen(c, || c.command(m, RUN)).is_empty());
    })
    .unwrap();
}

#[test]
fn a_command_commits_the_composition_first() {
    desk(Some("가"), bindings(), |m, c| {
        let compose = InputRequest::SetMarked {
            text: "ㄴ".into(),
            selected: ABSENT,
            replacement: ABSENT,
        };
        c.input(m, compose);
        assert_eq!(
            seen(c, || c.command(m, RUN)),
            [
                "가ㄴ 6..6",
                "redraw",
                "sync true",
                "command 1",
                "redraw",
                "sync false"
            ]
        );
        assert!(c.input(m, InputRequest::HasMarkedText) == InputReply::HasMarkedText(false));
    })
    .unwrap();
}

#[test]
fn copy_and_cut_write_the_selected_text_before_anything_is_deleted() {
    desk(Some("가나다"), bindings(), |m, c| {
        board(c, Some("전"));
        for id in [Binding::COPY, Binding::CUT] {
            assert!(seen(c, || c.command(m, id)).is_empty());
        }
        assert_eq!(c.host.0.borrow().board.as_deref(), Some("전"));
        select(m, c, "moveLeftAndModifySelection:");
        c.host.0.borrow_mut().fail_board = true;
        for id in [Binding::COPY, Binding::CUT] {
            let log = seen(c, || c.command(m, id));
            assert_eq!(log, ["rejected clipboard write failed", "redraw"]);
        }
        c.host.0.borrow_mut().fail_board = false;
        assert!(seen(c, || c.command(m, Binding::COPY)).is_empty());
        assert_eq!(c.host.0.borrow().board.as_deref(), Some("다"));
        board(c, None);
        let log = seen(c, || c.command(m, Binding::CUT));
        assert_eq!(log, ["가나 6..6", "redraw"]);
        assert_eq!(c.host.0.borrow().board.as_deref(), Some("다"));
        let log = seen(c, || c.command(m, Binding::SELECT_ALL));
        assert_eq!(log, ["가나 0..6", "redraw"]);
    })
    .unwrap();
}

#[test]
fn paste_replaces_the_selection_with_one_line() {
    desk(Some("시작 끝"), bindings(), |m, c| {
        select(m, c, "moveLeftAndModifySelection:");
        for (text, reason) in [
            (Some("a\u{202e}b".to_owned()), "invalid edit text"),
            (Some("a\0".to_owned()), "invalid edit text"),
            (Some("a".repeat(65_536)), "edit bytes limit exceeded"),
            (Some("a".repeat(4_194_305)), "paste bytes limit exceeded"),
        ] {
            board(c, text.as_deref());
            let log = seen(c, || c.command(m, Binding::PASTE));
            assert_eq!(log, [&format!("rejected {reason}"), "redraw"]);
        }
        for text in [None, Some(""), Some("\r\n\n")] {
            board(c, text);
            assert!(seen(c, || c.command(m, Binding::PASTE)).is_empty());
        }
        c.host.0.borrow_mut().fail_board = true;
        let log = seen(c, || c.command(m, Binding::PASTE));
        assert_eq!(log, ["rejected clipboard read failed", "redraw"]);
        c.host.0.borrow_mut().fail_board = false;
        board(c, Some("가\r\n나\t다\n"));
        let log = seen(c, || c.command(m, Binding::PASTE));
        assert_eq!(log, ["시작 가 나 다 18..18", "redraw"]);
    })
    .unwrap();
}

#[test]
fn clipboard_failures_name_the_step_and_the_limit() {
    let limit = kestrel_sys::Error::Limit("string bytes");
    let failed = kestrel_sys::Error::Framework("setString:forType:");
    assert_eq!(board_error(&limit, "read"), Error::Limit("clipboard text"));
    assert_eq!(board_error(&failed, "write"), Error::Clipboard("write"));
}
