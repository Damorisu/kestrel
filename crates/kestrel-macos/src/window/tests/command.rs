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
    by_hand: bool,
    host: FakeHost,
    frames: Turning,
}
impl Desk {
    fn log(&self, line: String) {
        self.host.0.borrow_mut().events.push(line);
    }
}
impl Client for Desk {
    fn frame(&self, s: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        Ok(self.frames.next(s))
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
    fn touched(&mut self, by_hand: bool) {
        if std::mem::replace(&mut self.by_hand, by_hand) != by_hand {
            self.log(format!("by hand {by_hand}"));
        }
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
        by_hand: false,
        host: host.clone(),
        frames: Turning::default(),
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
fn select(m: &FakeToken, c: &Rc<Controller<FakeHost>>, name: &str) {
    c.input(m, super::command(name, false));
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
            assert_eq!(seen(c, || c.command(m, id, false)), log);
        }
        c.terminating(m);
        assert!(!c.enabled(RUN));
        assert!(seen(c, || c.command(m, RUN, false)).is_empty());
    })
    .unwrap();
}

#[test]
fn a_command_tells_whether_a_person_pressed_it() {
    desk(Some(""), bindings(), |m, c| {
        let log = seen(c, || c.command(m, RUN, true));
        let expected = ["by hand true", "command 1", "by hand false"];
        assert_eq!(log[..3], expected);
        let log = seen(c, || c.command(m, FAIL, true));
        let expected = ["by hand true", "command 2", "by hand false"];
        assert_eq!(log[..3], expected);
        assert_eq!(seen(c, || c.command(m, RUN, false))[0], "command 1");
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
            seen(c, || c.command(m, RUN, false)),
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
            assert!(seen(c, || c.command(m, id, false)).is_empty());
        }
        assert_eq!(c.host.0.borrow().board.as_deref(), Some("전"));
        select(m, c, "moveLeftAndModifySelection:");
        c.host.0.borrow_mut().fail_board = true;
        for id in [Binding::COPY, Binding::CUT] {
            let log = seen(c, || c.command(m, id, false));
            assert_eq!(log, ["rejected clipboard write failed", "redraw"]);
        }
        c.host.0.borrow_mut().fail_board = false;
        assert!(seen(c, || c.command(m, Binding::COPY, false)).is_empty());
        assert_eq!(c.host.0.borrow().board.as_deref(), Some("다"));
        board(c, None);
        let log = seen(c, || c.command(m, Binding::CUT, false));
        assert_eq!(log, ["가나 6..6", "redraw"]);
        assert_eq!(c.host.0.borrow().board.as_deref(), Some("다"));
        let log = seen(c, || c.command(m, Binding::SELECT_ALL, false));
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
            let log = seen(c, || c.command(m, Binding::PASTE, false));
            assert_eq!(log, [&format!("rejected {reason}"), "redraw"]);
        }
        for text in [None, Some(""), Some("\r\n\n")] {
            board(c, text);
            assert!(seen(c, || c.command(m, Binding::PASTE, false)).is_empty());
        }
        c.host.0.borrow_mut().fail_board = true;
        let log = seen(c, || c.command(m, Binding::PASTE, false));
        assert_eq!(log, ["rejected clipboard read failed", "redraw"]);
        c.host.0.borrow_mut().fail_board = false;
        board(c, Some("가\r\n나\t다\n"));
        let log = seen(c, || c.command(m, Binding::PASTE, false));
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

struct NoteClient {
    wake_delay: Option<Duration>,
    tick_results: Vec<Result<bool>>,
    multiline: bool,
    state: EditState,
    fail_folder: bool,
    closed: bool,
    reveal: Option<PathBuf>,
    save: Option<String>,
    request: Option<u16>,
    log: Rc<RefCell<Vec<String>>>,
    frames: Turning,
}

impl NoteClient {
    fn new(log: Rc<RefCell<Vec<String>>>) -> Self {
        Self {
            wake_delay: None,
            tick_results: Vec::new(),
            multiline: false,
            state: EditState::new("시작").unwrap(),
            fail_folder: false,
            closed: false,
            reveal: None,
            save: None,
            request: None,
            log,
            frames: Turning::default(),
        }
    }

    fn record(&self, entry: String) {
        self.log.borrow_mut().push(entry);
    }
}

impl Drop for NoteClient {
    fn drop(&mut self) {
        self.record("drop".to_owned());
    }
}

impl Client for NoteClient {
    fn frame(&self, s: Size, dark: bool, _: &dyn Measure) -> Result<DisplayList> {
        self.record(format!("frame {dark}"));
        Ok(self.frames.next(s))
    }

    fn editor(&self) -> Option<EditorSnapshot> {
        let snap = EditorSnapshot::new(
            &self.state,
            font(Face::System, 13.0),
            rect(8.0, 0.0, 120.0, 30.0),
            20.0,
            0.0,
        )
        .ok()?;
        Some(if self.multiline { snap.lines() } else { snap })
    }

    fn bindings(&self) -> Vec<Binding> {
        vec![
            binding(Binding::PASTE, "편집", "붙여넣기", "v"),
            binding(Binding::OPEN_FOLDER, "파일", "볼트 열기", "o"),
            binding(Binding::OPEN_PROJECT, "파일", "프로젝트 열기", "p"),
            binding(Binding::CLONE_INTO, "파일", "저장소 복제", "l"),
            binding(Binding::ATTACH, "파일", "첨부", "j"),
            binding(RUN, "보기", "실행", "k"),
        ]
    }

    fn event(&mut self, event: Event, _: &dyn Measure) -> Result<bool> {
        match event {
            Event::Edit(Edit::Insert { text, .. }) => {
                self.record(format!("insert:{text:?}"));
                if !self.multiline {
                    self.state.apply(Edit::Insert {
                        text,
                        replace: None,
                    })?;
                }
            }
            Event::Edit(Edit::Unmark) => {
                self.state.apply(Edit::Unmark)?;
                self.record("unmark".to_owned());
            }
            Event::Focus(_) => {
                self.wake_delay = Some(Duration::from_millis(25));
                self.record("event".to_owned());
            }
            _ => {}
        }
        Ok(false)
    }

    fn takes_files(&self) -> bool {
        !self.closed
    }
    fn files(&mut self, files: Vec<PathBuf>, at: Option<Point>, _: &dyn Measure) -> Result<()> {
        let at = at.map(|at| (at.x(), at.y()));
        self.record(format!("files:{files:?} {at:?}"));
        if self.fail_folder {
            return Err(Error::Invalid("vault"));
        }
        Ok(())
    }
    fn reveal(&mut self) -> Option<PathBuf> {
        self.reveal.take()
    }

    fn save_name(&mut self) -> Option<String> {
        self.save.take()
    }
    fn save_path(&mut self, path: Result<Option<PathBuf>>, _: bool, _: &dyn Measure) {
        self.record(format!("saved {path:?}"));
    }
    fn requested(&mut self) -> Option<u16> {
        self.request.take()
    }

    fn command(&mut self, id: u16, _: &dyn Measure) -> Result<()> {
        self.wake_delay = Some(Duration::from_millis(30));
        self.record(format!("command:{id}"));
        Ok(())
    }

    fn wake(&self) -> Option<Duration> {
        self.wake_delay
    }

    fn tick(&mut self, _: &dyn Measure) -> Result<bool> {
        let result = self.tick_results.pop().unwrap_or(Ok(false));
        self.record(format!("tick:{result:?}"));
        result
    }

    fn folder(&mut self, id: u16, path: PathBuf, _: &dyn Measure) -> Result<()> {
        let what = match id {
            Binding::OPEN_PROJECT => "project",
            Binding::CLONE_INTO => "clone",
            _ => "folder",
        };
        self.record(format!("{what}:{}", path.display()));
        if self.fail_folder {
            return Err(Error::Invalid("vault"));
        }
        self.wake_delay = Some(Duration::from_millis(45));
        Ok(())
    }

    fn rejected(&mut self, error: &Error) {
        self.record(format!("rejected:{error}"));
    }

    fn closing(&mut self) {
        self.record("closing".to_owned());
    }
}

#[test]
fn the_earliest_wake_wins_redraws_by_tick_result_and_stops_after_terminate() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut client = NoteClient::new(Rc::clone(&log));
    client.wake_delay = Some(Duration::from_secs(60));
    client.tick_results = vec![Err(Error::Invalid("save")), Ok(true), Ok(false)];

    let log_check = Rc::clone(&log);
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        c.event(m, NativeEvent::Focus(true), false);
        c.command(m, RUN, false);
        let timers = c.host.0.borrow();
        let delays: Vec<u128> = timers.timers.iter().map(|t| t.0.as_millis()).collect();
        drop(timers);
        assert_eq!(delays, [60_000, 25]);
        let (_, overtaken) = pop_timer(&c.host).unwrap();
        overtaken(m);
        assert!(!log_check.borrow().iter().any(|s| s.starts_with("tick")));
        assert_eq!(c.host.0.borrow().timers.len(), 1);

        let before = c.host.0.borrow().redraw_calls;
        let (_, fire) = pop_timer(&c.host).unwrap();
        fire(m);
        assert_eq!(c.host.0.borrow().redraw_calls, before);
        assert_eq!(c.host.0.borrow().timers.len(), 1);

        let (_, fire) = pop_timer(&c.host).unwrap();
        fire(m);
        assert_eq!(c.host.0.borrow().redraw_calls, before + 1);
        assert_eq!(c.host.0.borrow().timers.len(), 1);
        c.host.0.borrow_mut().clock += Duration::from_secs(1);

        let (_, fire) = pop_timer(&c.host).unwrap();
        fire(m);
        assert_eq!(c.host.0.borrow().redraw_calls, before + 2);
        assert_eq!(c.host.0.borrow().timers.len(), 1);

        let (_, pending) = pop_timer(&c.host).unwrap();
        c.terminating(m);
        let count_before_stale = log_check.borrow().len();
        pending(m);
        assert_eq!(log_check.borrow().len(), count_before_stale);
        assert!(c.host.0.borrow().timers.is_empty());
        c.event(m, NativeEvent::Focus(false), false);
        c.command(m, RUN, false);
        assert!(c.host.0.borrow().timers.is_empty());
        Ok(())
    });

    run_with(
        host,
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        Box::new(client),
    )
    .unwrap();

    let recorded = log.borrow();
    assert!(recorded.iter().any(|s| s == "tick:Ok(false)"));
    assert!(recorded.iter().any(|s| s == "tick:Ok(true)"));
    assert!(recorded.iter().any(|s| s.starts_with("tick:Err(")));
}

#[test]
fn wake_is_queried_after_event_command_and_folder_and_recovers_from_later_error() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let client = NoteClient::new(Rc::clone(&log));
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        assert!(c.host.0.borrow().timers.is_empty());

        c.host.0.borrow_mut().fail_later = true;
        c.event(m, NativeEvent::Focus(true), false);
        assert!(c.host.0.borrow().timers.is_empty());

        c.host.0.borrow_mut().fail_later = false;
        c.event(m, NativeEvent::Focus(true), false);
        assert_eq!(c.host.0.borrow().timers.len(), 1);
        assert_eq!(c.host.0.borrow().timers[0].0, Duration::from_millis(25));
        let _ = pop_timer(&c.host);
        c.state.borrow_mut().due = None;

        c.command(m, RUN, false);
        assert_eq!(c.host.0.borrow().timers.len(), 1);
        assert_eq!(c.host.0.borrow().timers[0].0, Duration::from_millis(30));
        let _ = pop_timer(&c.host);
        c.state.borrow_mut().due = None;

        c.host.0.borrow_mut().folder_hook =
            Some(Box::new(|_, _, _| Ok(Some(PathBuf::from("/tmp/vault")))));
        c.command(m, Binding::OPEN_FOLDER, false);
        assert_eq!(c.host.0.borrow().timers.len(), 1);
        assert_eq!(c.host.0.borrow().timers[0].0, Duration::from_millis(45));
        Ok(())
    });

    run_with(
        host,
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        Box::new(client),
    )
    .unwrap();
}

#[test]
fn open_folder_allows_reentry_and_handles_cancel_failure_and_termination() {
    assert_eq!(Binding::OPEN_FOLDER, u16::MAX - 8);
    let log = Rc::new(RefCell::new(Vec::new()));
    let client = NoteClient::new(Rc::clone(&log));
    let log_check = Rc::clone(&log);

    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        let log_hook = Rc::clone(&log_check);
        c.host.0.borrow_mut().folder_hook = Some(Box::new(move |m, prompt, ctrl| {
            assert_eq!(prompt, "볼트 열기");
            assert!(ctrl.enabled(Binding::OPEN_FOLDER));
            let _ = draw_to_png(ctrl, m, 320, 240, 1);
            ctrl.changed(
                m,
                SysSize {
                    width: 340.0,
                    height: 240.0,
                },
                2.0,
                true,
            );
            log_hook.borrow_mut().push("reentered".to_owned());
            Ok(Some(PathBuf::from("/tmp/vault")))
        }));
        let redraws = c.host.0.borrow().redraw_calls;
        c.command(m, Binding::OPEN_FOLDER, false);
        assert!(c.host.0.borrow().redraw_calls > redraws);
        assert!(log_check.borrow().iter().any(|s| s == "frame false"));
        assert!(log_check.borrow().iter().any(|s| s == "reentered"));
        assert!(log_check.borrow().iter().any(|s| s == "folder:/tmp/vault"));

        log_check.borrow_mut().clear();
        let redraws = c.host.0.borrow().redraw_calls;
        c.host.0.borrow_mut().folder_hook = Some(Box::new(|_, _, _| Ok(None)));
        c.command(m, Binding::OPEN_FOLDER, false);
        assert!(log_check.borrow().is_empty());
        assert_eq!(c.host.0.borrow().redraw_calls, redraws);

        c.host.0.borrow_mut().folder_hook = Some(Box::new(|_, _, _| {
            Err(Error::Sys(kestrel_sys::Error::Invalid("folder")))
        }));
        c.command(m, Binding::OPEN_FOLDER, false);
        assert_eq!(
            *log_check.borrow(),
            ["rejected:invalid folder", "frame true"]
        );
        assert_eq!(c.host.0.borrow().redraw_calls, redraws + 1);
        Ok(())
    });

    run_with(
        host.clone(),
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: Some(false),
        },
        Box::new(client),
    )
    .unwrap();
    assert!(
        host.0
            .borrow()
            .menu
            .iter()
            .any(|line| line
                == &format!("파일 볼트 열기 Command({}) o 100000", Binding::OPEN_FOLDER))
    );

    let fail_log = Rc::new(RefCell::new(Vec::new()));
    let mut fail_client = NoteClient::new(Rc::clone(&fail_log));
    fail_client.fail_folder = true;
    let fail_host = FakeHost::new(|m, c| {
        c.launched(m);
        c.host.0.borrow_mut().folder_hook =
            Some(Box::new(|_, _, _| Ok(Some(PathBuf::from("/tmp/bad")))));
        c.command(m, Binding::OPEN_FOLDER, false);
        Ok(())
    });
    run_with(
        fail_host,
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        Box::new(fail_client),
    )
    .unwrap();
    assert_eq!(
        *fail_log.borrow(),
        [
            "folder:/tmp/bad",
            "rejected:invalid vault",
            "frame false",
            "closing",
            "drop"
        ]
    );

    for outcome in [
        Ok(Some(PathBuf::from("/tmp/after"))),
        Err(Error::Sys(kestrel_sys::Error::Invalid("folder"))),
    ] {
        let term_log = Rc::new(RefCell::new(Vec::new()));
        let term_client = NoteClient::new(Rc::clone(&term_log));
        let outcome = RefCell::new(Some(outcome));
        let term_host = FakeHost::new(move |m, c| {
            c.launched(m);
            let next = outcome.borrow_mut().take().unwrap();
            let next = RefCell::new(Some(next));
            c.host.0.borrow_mut().folder_hook = Some(Box::new(move |m, _, ctrl| {
                ctrl.terminating(m);
                next.borrow_mut().take().unwrap()
            }));
            c.command(m, Binding::OPEN_FOLDER, false);
            assert!(c.host.0.borrow().timers.is_empty());
            Ok(())
        });
        run_with(
            term_host,
            WindowOptions {
                initial: size(320.0, 240.0),
                min: size(200.0, 200.0),
                dark: None,
            },
            Box::new(term_client),
        )
        .unwrap();
        assert_eq!(*term_log.borrow(), ["closing", "drop"]);
    }
}

#[test]
fn each_kind_of_folder_is_asked_for_by_its_own_name() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let client = NoteClient::new(Rc::clone(&log));
    let asked = Rc::clone(&log);
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        for id in [
            Binding::OPEN_PROJECT,
            Binding::OPEN_FOLDER,
            Binding::CLONE_INTO,
        ] {
            let asked = Rc::clone(&asked);
            c.host.0.borrow_mut().folder_hook = Some(Box::new(move |_, prompt, _| {
                asked.borrow_mut().push(prompt.to_owned());
                Ok(Some(PathBuf::from("/tmp/a")))
            }));
            c.command(m, id, false);
        }
        Ok(())
    });
    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: None,
    };
    run_with(host, options, Box::new(client)).unwrap();
    let log = log.borrow();
    let log: Vec<_> = log
        .iter()
        .filter(|line| !line.starts_with("frame"))
        .collect();
    assert_eq!(
        log,
        [
            "프로젝트 열기",
            "project:/tmp/a",
            "볼트 열기",
            "folder:/tmp/a",
            "여기에 복제",
            "clone:/tmp/a",
            "closing",
            "drop"
        ]
    );
}

fn with_client(
    client: NoteClient,
    run: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>) + 'static,
) -> Vec<String> {
    let log = Rc::clone(&client.log);
    let host = FakeHost::new(move |m, c| {
        c.launched(m);
        run(m, c);
        Ok(())
    });
    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: None,
    };
    run_with(host, options, Box::new(client)).unwrap();
    let kept = |line: &&String| !line.starts_with("frame");
    log.borrow().iter().filter(kept).cloned().collect()
}

#[test]
fn files_reach_the_client_once_by_drag_and_by_panel() {
    let client = NoteClient::new(Rc::default());
    let log = with_client(client, |m, c| {
        let file = || vec![PathBuf::from("/tmp/a.png")];
        assert!(c.files(m, file(), Point::new(3.0, 4.0).ok()));
        assert!(!c.files(m, Vec::new(), None));
        c.command(m, Binding::ATTACH, false);
        c.host.0.borrow_mut().chosen = file();
        c.command(m, Binding::ATTACH, false);
        let asked = c.host.0.borrow().events.clone();
        let asked = asked.iter().filter(|one| *one == "files:첨부").count();
        assert_eq!(asked, 2);
    });
    let files = |at: &str| format!("files:[\"/tmp/a.png\"] {at}");
    let told = [
        &*files("Some((3.0, 4.0))"),
        &files("None"),
        "closing",
        "drop",
    ];
    assert_eq!(log, told);
}

#[test]
fn a_client_that_takes_no_files_is_not_given_any() {
    let mut client = NoteClient::new(Rc::default());
    client.closed = true;
    let log = with_client(client, |m, c| {
        assert!(!c.takes_files());
        assert!(!c.files(m, vec![PathBuf::from("/tmp/a")], None));
    });
    assert_eq!(log, ["closing", "drop"]);
}

#[test]
fn files_that_fail_say_why_and_wait_for_composed_text() {
    let mut client = NoteClient::new(Rc::default());
    client.fail_folder = true;
    let marked = Edit::Mark {
        text: "하".to_owned(),
        selected: 3..3,
        replace: None,
    };
    client.state.apply(marked).unwrap();
    let log = with_client(client, |m, c| {
        assert!(!c.files(m, vec![PathBuf::from("/tmp/a")], None));
    });
    let told = [
        "unmark",
        "files:[\"/tmp/a\"] None",
        "rejected:invalid vault",
        "closing",
        "drop",
    ];
    assert_eq!(log, told);
}

#[test]
fn a_file_to_show_is_handed_to_finder_once() {
    let mut client = NoteClient::new(Rc::default());
    client.reveal = Some(PathBuf::from("/tmp/a b.pdf"));
    with_client(client, |m, c| {
        for _ in 0..2 {
            c.event(m, NativeEvent::Focus(true), false);
        }
        let events = c.host.0.borrow().events.clone();
        let shown = events.iter().filter(|one| one.starts_with("reveal"));
        assert_eq!(shown.collect::<Vec<_>>(), ["reveal:/tmp/a b.pdf"]);
    });
}

#[test]
fn a_command_the_client_requests_runs_once_after_the_event() {
    for fail in [false, true] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut client = NoteClient::new(Rc::clone(&log));
        client.request = Some(Binding::OPEN_FOLDER);
        let host = FakeHost::new(move |m, c| {
            c.launched(m);
            log.borrow_mut().clear();
            c.host.0.borrow_mut().folder_hook =
                Some(Box::new(|_, _, _| Ok(Some(PathBuf::from("/tmp/vault")))));
            c.host.0.borrow_mut().fail_later = fail;
            c.event(m, NativeEvent::Focus(true), false);
            if fail {
                assert_eq!(
                    *log.borrow(),
                    [
                        "event",
                        "rejected:limit exceeded for main queue",
                        "frame false"
                    ]
                );
                return Ok(());
            }
            assert_eq!(*log.borrow(), ["event"]);
            let (delay, fire) = pop_timer(&c.host).unwrap();
            assert_eq!(delay, Duration::ZERO);
            fire(m);
            assert_eq!(*log.borrow(), ["event", "folder:/tmp/vault", "frame false"]);
            c.event(m, NativeEvent::Focus(true), false);
            let timers = &c.host.0.borrow().timers;
            assert!(timers.iter().all(|(delay, _)| !delay.is_zero()));
            Ok(())
        });
        let options = WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        };
        run_with(host, options, Box::new(client)).unwrap();
    }
}

#[test]
fn closing_runs_exactly_once_before_client_drop() {
    for explicit_terminate in [true, false] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let client = NoteClient::new(Rc::clone(&log));
        let host = FakeHost::new(move |m, c| {
            c.launched(m);
            if explicit_terminate {
                c.terminating(m);
                c.terminating(m);
            }
            Ok(())
        });
        run_with(
            host,
            WindowOptions {
                initial: size(320.0, 240.0),
                min: size(200.0, 200.0),
                dark: None,
            },
            Box::new(client),
        )
        .unwrap();
        assert_eq!(
            *log.borrow(),
            ["closing", "drop"],
            "explicit_terminate={explicit_terminate}"
        );
    }
}

#[test]
fn multiline_paste_preserves_newlines_unlike_single_line() {
    for multiline in [false, true] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut client = NoteClient::new(Rc::clone(&log));
        client.multiline = multiline;
        let host = FakeHost::new(|m, c| {
            c.launched(m);
            for clip in [None, Some(""), Some("\r\n\n"), Some("가\r\n나\t다\n")] {
                board(c, clip);
                c.command(m, Binding::PASTE, false);
            }
            Ok(())
        });
        run_with(
            host,
            WindowOptions {
                initial: size(320.0, 240.0),
                min: size(200.0, 200.0),
                dark: None,
            },
            Box::new(client),
        )
        .unwrap();
        let expected: Vec<&str> = if multiline {
            vec![
                "insert:\"\\r\\n\\n\"",
                "insert:\"가\\r\\n나\\t다\\n\"",
                "closing",
                "drop",
            ]
        } else {
            vec!["insert:\"가 나 다\"", "closing", "drop"]
        };
        assert_eq!(*log.borrow(), expected, "multiline={multiline}");
    }
}

#[test]
fn save_panel_runs_after_the_event_and_allows_reentry() {
    for path in [None, Some(PathBuf::from("/tmp/test.svg"))] {
        let log = Rc::new(RefCell::new(Vec::new()));
        let mut client = NoteClient::new(Rc::clone(&log));
        client.save = Some("연표.svg".to_owned());
        let host = FakeHost::new(move |m, c| {
            c.launched(m);
            log.borrow_mut().clear();
            let expected = format!("saved Ok({path:?})");
            let path = path.clone();
            c.host.0.borrow_mut().folder_hook = Some(Box::new(move |_, name, ctrl| {
                assert_eq!(name, "연표.svg");
                assert!(ctrl.enabled(Binding::OPEN_FOLDER));
                Ok(path.clone())
            }));
            c.event(m, NativeEvent::Focus(true), false);
            assert_eq!(*log.borrow(), ["event"]);
            let (delay, fire) = pop_timer(&c.host).unwrap();
            assert_eq!(delay, Duration::ZERO);
            fire(m);
            assert!(log.borrow().contains(&expected));
            Ok(())
        });
        let options = WindowOptions {
            initial: size(320., 240.),
            min: size(200., 200.),
            dark: None,
        };
        run_with(host, options, Box::new(client)).unwrap();
    }
}
