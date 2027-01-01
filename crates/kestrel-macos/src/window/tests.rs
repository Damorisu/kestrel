use super::*;
use crate::png_decode::{DecodedPng, decode_png};
use crate::render::tests::{assert_rgba_near, draw_alone, font, pt, rect, size};
use kestrel_sys::apple::{Bitmap, ButtonAction, NS_NOT_FOUND, Range16};
use kestrel_ui::{Builder, Command, EditState, Face, Rgba};
use std::cell::Cell;

const LIGHT_BG: Rgba = Rgba::rgb(255, 255, 255);
const DARK_BG: Rgba = Rgba::rgb(11, 11, 11);
const GREEN: Rgba = Rgba::rgb(20, 180, 60);
const BLUE: Rgba = Rgba::rgb(30, 110, 230);
const RED: Rgba = Rgba::rgb(220, 40, 20);
const INK: Rgba = Rgba::rgb(15, 15, 15);
const ABSENT: Range16 = Range16 {
    location: NS_NOT_FOUND,
    length: 0,
};

fn solid_list(s: Size, bg: Rgba) -> DisplayList {
    let mut b = Builder::new(s).unwrap();
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, s.w(), s.h()),
        radius: 0.0,
        color: bg,
    })
    .unwrap();
    b.finish().unwrap()
}

#[derive(Default)]
struct Turning(Cell<u8>);

impl Turning {
    fn next(&self, s: Size) -> DisplayList {
        self.0.set(self.0.get().wrapping_add(1));
        solid_list(s, Rgba::rgb(self.0.get(), 0, 0))
    }
}

fn scene_list(s: Size, dark: bool, measure: &dyn Measure) -> Result<DisplayList> {
    let bg = if dark { DARK_BG } else { LIGHT_BG };
    let fg = if dark { LIGHT_BG } else { INK };
    let text_font = font(Face::System, 14.0);
    let _ = measure.metrics(text_font, "합성 화면")?;
    let mut b = Builder::new(s)?;
    b.push(Command::Fill {
        rect: rect(0.0, 0.0, s.w(), s.h()),
        radius: 0.0,
        color: bg,
    })?;
    b.push(Command::Line {
        from: pt(10.0, 40.0),
        to: pt(s.w() - 10.0, 40.0),
        width: 1.0,
        color: RED,
    })?;
    b.push(Command::Line {
        from: pt(60.0, 10.0),
        to: pt(60.0, s.h() - 10.0),
        width: 1.0,
        color: BLUE,
    })?;
    b.push(Command::Line {
        from: pt(10.0, 100.0),
        to: pt(120.0, 100.0),
        width: 2.0,
        color: GREEN,
    })?;
    b.push(Command::Text {
        origin: pt(16.0, 72.0),
        font: text_font,
        color: fg,
        text: "합성 화면".to_owned(),
    })?;
    Ok(b.finish()?)
}

fn draw_to_png(
    controller: &Rc<Controller<FakeHost>>,
    token: &FakeToken,
    w: u32,
    h: u32,
    scale: u8,
) -> DecodedPng {
    let _alone = draw_alone();
    let mut bitmap = Bitmap::new(w, h, scale).unwrap();
    {
        let whole = to_sys_rect(rect(0.0, 0.0, f64::from(w), f64::from(h)));
        controller.draw(token, &mut bitmap.canvas(), whole);
    }
    let bytes = bitmap.png().unwrap();
    decode_png(&bytes).unwrap()
}

mod ax;
mod command;
mod pace;
mod place;

fn pop_timer(host: &FakeHost) -> Option<TimerEntry> {
    let timers = &mut host.0.borrow_mut().timers;
    (!timers.is_empty()).then(|| timers.remove(0))
}

const SCREEN: &str = "0 0 1728 1084";

struct FakeToken;

struct FakeView {
    controller: Weak<Controller<FakeHost>>,
    drops: Rc<Cell<usize>>,
}

impl Drop for FakeView {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[derive(Clone)]
struct FakeWin(Rc<FakeView>);

type RunScript = Box<dyn Fn(&FakeToken, &Rc<Controller<FakeHost>>) -> Result<()>>;
type ShowHook = Box<dyn Fn(&FakeToken, &Rc<Controller<FakeHost>>) -> Result<()>>;
type FolderHook =
    Box<dyn FnMut(&FakeToken, &str, &Rc<Controller<FakeHost>>) -> Result<Option<PathBuf>>>;
type TimerEntry = (Duration, Box<dyn FnOnce(&FakeToken)>);

struct FakeState {
    events: Vec<String>,
    menu: Vec<String>,
    board: Option<String>,
    fail_board: bool,
    fail_later: bool,
    frame: Option<String>,
    timers: Vec<TimerEntry>,
    controller: Option<Weak<Controller<FakeHost>>>,
    folder_hook: Option<FolderHook>,
    chosen: Vec<PathBuf>,
    reader: bool,
    described: Vec<Vec<AxNode>>,
    heard: Vec<String>,

    initial_dark: bool,
    is_key: bool,
    fail_new_window: Option<&'static str>,
    fail_title: Option<&'static str>,
    fail_regular: bool,
    stop_calls: usize,
    redraw_calls: usize,
    areas: Vec<SysRect>,
    clock: Instant,
    view_drops: Rc<Cell<usize>>,
    script: Option<RunScript>,
    show_hook: Option<ShowHook>,
}

impl FakeState {
    fn new(script: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>) -> Result<()> + 'static) -> Self {
        Self {
            events: Vec::new(),
            menu: Vec::new(),
            board: None,
            fail_board: false,
            fail_later: false,
            frame: None,
            timers: Vec::new(),
            controller: None,
            folder_hook: None,
            chosen: Vec::new(),
            reader: false,
            described: Vec::new(),
            heard: Vec::new(),

            initial_dark: false,
            is_key: true,
            fail_new_window: None,
            fail_title: None,
            fail_regular: false,
            stop_calls: 0,
            redraw_calls: 0,
            areas: Vec::new(),
            clock: Instant::now(),
            view_drops: Rc::new(Cell::new(0)),
            script: Some(Box::new(script)),
            show_hook: None,
        }
    }
}

#[derive(Clone)]
struct FakeHost(Rc<RefCell<FakeState>>);

impl FakeHost {
    fn new(script: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>) -> Result<()> + 'static) -> Self {
        Self(Rc::new(RefCell::new(FakeState::new(script))))
    }
}

impl Host for FakeHost {
    type Token = FakeToken;
    type App = ();
    type Win = FakeWin;

    fn main(&self) -> Result<Self::Token> {
        self.0.borrow_mut().events.push("main".to_owned());
        Ok(FakeToken)
    }

    fn pool<R>(&self, f: impl FnOnce() -> R) -> R {
        self.0.borrow_mut().events.push("pool_enter".to_owned());
        let out = f();
        self.0.borrow_mut().events.push("pool_exit".to_owned());
        out
    }

    fn new_app(&self, _main: &Self::Token) -> Result<Self::App> {
        self.0.borrow_mut().events.push("new_app".to_owned());
        Ok(())
    }

    fn regular(&self, _app: &Self::App, _main: &Self::Token) -> Result<()> {
        let mut st = self.0.borrow_mut();
        st.events.push("regular".to_owned());
        if st.fail_regular {
            return Err(Error::Sys(kestrel_sys::Error::Framework(
                "setActivationPolicy",
            )));
        }
        Ok(())
    }

    fn badge(&self, _main: &Self::Token, count: usize) {
        self.0.borrow_mut().events.push(format!("badge:{count}"));
    }

    fn activate(&self, _app: &Self::App, _main: &Self::Token) {
        self.0.borrow_mut().events.push("activate".to_owned());
    }

    fn appearance(&self, _app: &Self::App, _main: &Self::Token, dark: Option<bool>) -> Result<()> {
        let mut st = self.0.borrow_mut();
        st.events.push(format!("appearance:{dark:?}"));
        if let Some(forced) = dark {
            st.initial_dark = forced;
        }
        Ok(())
    }

    fn menu(&self, _: &(), _: &FakeToken, items: &[MenuItem<'_>]) -> Result<()> {
        let items = items.iter().map(|item| {
            let MenuItem {
                group,
                title,
                action,
                key,
                modifiers,
            } = item;
            format!("{group} {title} {action:?} {key} {modifiers:x}")
        });
        self.0.borrow_mut().menu = items.collect();
        Ok(())
    }

    fn read_board(&self, _: &FakeToken) -> Result<Option<String>> {
        let st = self.0.borrow();
        if st.fail_board {
            return Err(Error::Clipboard("read"));
        }
        Ok(st.board.clone())
    }

    fn write_board(&self, _: &FakeToken, text: &str) -> Result<()> {
        let mut st = self.0.borrow_mut();
        if st.fail_board {
            return Err(Error::Clipboard("write"));
        }
        st.board = Some(text.to_owned());
        Ok(())
    }

    fn later(
        &self,
        _: &FakeToken,
        delay: Duration,
        f: impl FnOnce(&FakeToken) + 'static,
    ) -> Result<()> {
        let mut st = self.0.borrow_mut();
        if st.fail_later {
            return Err(Error::Sys(kestrel_sys::Error::Limit("main queue")));
        }
        st.timers.push((delay, Box::new(f)));
        Ok(())
    }

    fn save_file(&self, main: &FakeToken, name: &str) -> Result<Option<PathBuf>> {
        self.choose_folder(main, name)
    }
    fn has_reader(&self, _: &FakeToken) -> bool {
        self.0.borrow().reader
    }
    fn describe(&self, _: &FakeWin, _: &FakeToken, nodes: &[AxNode]) -> Result<()> {
        self.0.borrow_mut().described.push(nodes.to_vec());
        Ok(())
    }
    fn tell(&self, _: &FakeWin, _: &FakeToken, news: AxNews) -> Result<()> {
        self.0.borrow_mut().heard.push(format!("{news:?}"));
        Ok(())
    }
    fn announce(&self, _: &FakeWin, _: &FakeToken, text: &str) -> Result<()> {
        self.0.borrow_mut().heard.push(text.to_owned());
        Ok(())
    }
    fn choose_files(&self, _: &FakeToken, prompt: &str) -> Result<Vec<PathBuf>> {
        let mut st = self.0.borrow_mut();
        st.events.push(format!("files:{prompt}"));
        Ok(st.chosen.clone())
    }
    fn reveal(&self, _: &FakeToken, path: &Path) -> Result<()> {
        let mut st = self.0.borrow_mut();
        st.events.push(format!("reveal:{}", path.display()));
        Ok(())
    }
    fn choose_folder(&self, main: &FakeToken, prompt: &str) -> Result<Option<PathBuf>> {
        let (hook, ctrl) = {
            let mut st = self.0.borrow_mut();
            (st.folder_hook.take(), st.controller.clone())
        };
        let Some(mut hook) = hook else {
            return Ok(None);
        };
        let result = match ctrl.and_then(|c| c.upgrade()) {
            Some(ctrl) => hook(main, prompt, &ctrl),
            None => Ok(None),
        };
        self.0.borrow_mut().folder_hook = Some(hook);
        result
    }

    fn stop(&self, _app: &Self::App, _main: &Self::Token) -> Result<()> {
        let mut st = self.0.borrow_mut();
        st.stop_calls += 1;
        st.events.push("stop".to_owned());
        Ok(())
    }

    fn run_app(
        &self,
        _app: &Self::App,
        main: &Self::Token,
        controller: Rc<Controller<Self>>,
    ) -> Result<()> {
        let script = {
            let mut st = self.0.borrow_mut();
            st.events.push("run_app".to_owned());
            st.controller = Some(Rc::downgrade(&controller));
            st.script.take()
        };
        if let Some(run_script) = script {
            run_script(main, &controller)
        } else {
            Ok(())
        }
    }

    fn new_window(
        &self,
        main: &Self::Token,
        initial: SysSize,
        _min: SysSize,
        controller: Weak<Controller<Self>>,
    ) -> Result<Self::Win> {
        let (fail, dark, drops) = {
            let mut st = self.0.borrow_mut();
            st.events.push("new_window".to_owned());
            (
                st.fail_new_window,
                st.initial_dark,
                Rc::clone(&st.view_drops),
            )
        };
        if let Some(call) = fail {
            return Err(Error::Sys(kestrel_sys::Error::Framework(call)));
        }
        let view = Rc::new(FakeView { controller, drops });
        if let Some(ctrl) = view.controller.upgrade() {
            ctrl.changed(main, initial, 1.0, dark);
        }
        Ok(FakeWin(view))
    }

    fn set_title(&self, _win: &Self::Win, _main: &Self::Token, title: &str) -> Result<()> {
        let mut st = self.0.borrow_mut();
        st.events.push(format!("title:{title}"));
        if let Some(call) = st.fail_title {
            return Err(Error::Sys(kestrel_sys::Error::Framework(call)));
        }
        Ok(())
    }

    fn show_window(&self, win: &Self::Win, main: &Self::Token) -> Result<()> {
        let hook = {
            let mut st = self.0.borrow_mut();
            st.events.push("show".to_owned());
            st.show_hook.take()
        };
        if let Some(hook) = hook
            && let Some(ctrl) = win.0.controller.upgrade()
        {
            hook(main, &ctrl)?;
        }
        Ok(())
    }

    fn is_key(&self, _win: &Self::Win, _main: &Self::Token) -> bool {
        let mut st = self.0.borrow_mut();
        st.events.push("is_key".to_owned());
        st.is_key
    }

    fn center(&self, _: &FakeWin, _: &FakeToken) {
        self.0.borrow_mut().events.push("center".to_owned());
    }

    fn saved_frame(&self, _: &FakeWin, _: &FakeToken) -> Result<Option<String>> {
        Ok(self.0.borrow().frame.clone())
    }

    fn restore_frame(&self, _: &FakeWin, _: &FakeToken, frame: &str) -> Result<()> {
        let mut st = self.0.borrow_mut();
        st.events.push(format!("restore {frame}"));
        let window: Vec<_> = frame.split(' ').take(4).collect();
        st.frame = Some(format!("{} {SCREEN} ", window.join(" ")));
        Ok(())
    }

    fn to_screen(&self, _: &FakeWin, _: &FakeToken, mut r: SysRect) -> Result<SysRect> {
        r.origin.x -= 1200.;
        r.origin.y = -300. - r.origin.y - r.size.height;
        Ok(r)
    }
    fn to_view(&self, _: &FakeWin, _: &FakeToken, p: SysPoint) -> Result<SysPoint> {
        Ok(SysPoint {
            x: p.x + 1200.,
            y: -300. - p.y,
        })
    }
    fn sync_input(&self, w: &FakeWin, m: &FakeToken, discard: bool) -> Result<()> {
        if let Some(c) = w.0.controller.upgrade() {
            assert!(matches!(
                c.input(m, InputRequest::HasMarkedText),
                InputReply::HasMarkedText(false)
            ));
        }
        self.0.borrow_mut().events.push(format!("sync {discard}"));
        Ok(())
    }
    fn now(&self) -> Instant {
        self.0.borrow().clock
    }
    fn redraw(&self, _win: &Self::Win, _main: &Self::Token, area: SysRect) {
        let mut st = self.0.borrow_mut();
        st.areas.push(area);
        st.redraw_calls += 1;
        st.events.push("redraw".to_owned());
    }
}

struct RecordingClient {
    calls: Rc<RefCell<Vec<(Size, bool)>>>,
    snapshots: Rc<RefCell<Vec<String>>>,
    drops: Rc<Cell<usize>>,
}

impl Client for RecordingClient {
    fn frame(&self, size: Size, dark: bool, measure: &dyn Measure) -> Result<DisplayList> {
        self.calls.borrow_mut().push((size, dark));
        let list = scene_list(size, dark, measure)?;
        self.snapshots.borrow_mut().push(list.snapshot());
        Ok(list)
    }
}

impl Drop for RecordingClient {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn fake_delegate_handles_launch_and_terminate_once_and_ignores_draw_after_terminate() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let snapshots = Rc::new(RefCell::new(Vec::new()));
    let client_drops = Rc::new(Cell::new(0));
    let client = Box::new(RecordingClient {
        calls: Rc::clone(&calls),
        snapshots: Rc::clone(&snapshots),
        drops: Rc::clone(&client_drops),
    });

    let calls_script = Rc::clone(&calls);
    let host = FakeHost::new(move |token, ctrl| {
        let _ = draw_to_png(ctrl, token, 320, 240, 1);
        assert!(calls_script.borrow().is_empty());

        ctrl.launched(token);
        ctrl.launched(token);
        assert!(ctrl.quit_on_close());

        let _ = draw_to_png(ctrl, token, 320, 240, 1);
        assert_eq!(calls_script.borrow().len(), 1);

        ctrl.terminating(token);
        ctrl.terminating(token);
        ctrl.launched(token);
        ctrl.changed(
            token,
            SysSize {
                width: 400.0,
                height: 300.0,
            },
            2.0,
            true,
        );
        let _ = draw_to_png(ctrl, token, 320, 240, 1);
        assert_eq!(calls_script.borrow().len(), 1);
        Ok(())
    });

    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: Some(false),
    };
    run_with(host.clone(), options, client).unwrap();

    assert_eq!(snapshots.borrow().len(), 1);
    let st = host.0.borrow();
    assert_eq!(
        st.events,
        [
            "main",
            "pool_enter",
            "new_app",
            "regular",
            "appearance:Some(false)",
            "run_app",
            "new_window",
            "title:Kestrel",
            "center",
            "show",
            "is_key",
            "activate",
            "pool_exit",
        ]
    );
    assert_eq!(st.redraw_calls, 0);
    assert_eq!(st.stop_calls, 0);
    assert_eq!(client_drops.get(), 1);
    assert_eq!(st.view_drops.get(), 1);
}

struct NoFrame;
impl Client for NoFrame {
    fn frame(&self, _: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        unreachable!()
    }
}
#[test]
fn foreground_startup_order_calls_regular_and_activate_and_reshows_when_not_key() {
    for is_key in [true, false] {
        let client = Box::new(NoFrame);
        let host = FakeHost::new(|token, ctrl| {
            ctrl.launched(token);
            ctrl.terminating(token);
            Ok(())
        });
        host.0.borrow_mut().is_key = is_key;

        let options = WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        };
        run_with(host.clone(), options, client).unwrap();

        let mut expected = vec![
            "main",
            "pool_enter",
            "new_app",
            "regular",
            "appearance:None",
            "run_app",
            "new_window",
            "title:Kestrel",
            "center",
            "show",
            "is_key",
            "activate",
        ];
        if !is_key {
            expected.push("show");
        }
        expected.push("pool_exit");
        assert_eq!(host.0.borrow().events, expected, "is_key={is_key}");
    }

    let host_fail = FakeHost::new(|_, _| Ok(()));
    host_fail.0.borrow_mut().fail_regular = true;
    let client = Box::new(NoFrame);
    let err = run_with(
        host_fail,
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        client,
    );
    assert_eq!(
        err,
        Err(Error::Sys(kestrel_sys::Error::Framework(
            "setActivationPolicy"
        )))
    );
}

#[test]
fn repeated_draw_composes_once_and_produces_identical_pixels() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let snapshots = Rc::new(RefCell::new(Vec::new()));
    let client_drops = Rc::new(Cell::new(0));
    let client = Box::new(RecordingClient {
        calls: Rc::clone(&calls),
        snapshots: Rc::clone(&snapshots),
        drops: Rc::clone(&client_drops),
    });

    let first_png = Rc::new(RefCell::new(None));
    let second_png = Rc::new(RefCell::new(None));
    let first_slot = Rc::clone(&first_png);
    let second_slot = Rc::clone(&second_png);

    let host = FakeHost::new(move |token, ctrl| {
        ctrl.launched(token);
        *first_slot.borrow_mut() = Some(draw_to_png(ctrl, token, 320, 240, 1));
        *second_slot.borrow_mut() = Some(draw_to_png(ctrl, token, 320, 240, 1));
        ctrl.terminating(token);
        Ok(())
    });

    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: Some(true),
    };
    run_with(host, options, client).unwrap();

    assert_eq!(client_drops.get(), 1);
    let recorded = calls.borrow();
    assert_eq!(*recorded, [(size(320.0, 240.0), true)]);
    assert_eq!(snapshots.borrow().len(), 1);

    let a = first_png.borrow();
    let b = second_png.borrow();
    let a = a.as_ref().unwrap();
    let b = b.as_ref().unwrap();
    assert_eq!((a.width, a.height), (320, 240));
    assert_eq!((a.width, a.height), (b.width, b.height));
    assert_eq!(a.rgba, b.rgba);
}

#[test]
fn scale_change_preserves_pt_layout_and_updates_one_pixel_line_width() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let snapshots = Rc::new(RefCell::new(Vec::new()));
    let client_drops = Rc::new(Cell::new(0));
    let client = Box::new(RecordingClient {
        calls: Rc::clone(&calls),
        snapshots: Rc::clone(&snapshots),
        drops: Rc::clone(&client_drops),
    });

    let png_1x = Rc::new(RefCell::new(None));
    let png_2x = Rc::new(RefCell::new(None));
    let slot_1x = Rc::clone(&png_1x);
    let slot_2x = Rc::clone(&png_2x);

    let host = FakeHost::new(move |token, ctrl| {
        ctrl.launched(token);
        *slot_1x.borrow_mut() = Some(draw_to_png(ctrl, token, 320, 240, 1));
        assert!(ctrl.renderer.borrow().cached_lines() > 0);
        assert!(ctrl.measure.cached_lines() > 0);

        ctrl.changed(
            token,
            SysSize {
                width: 320.0,
                height: 240.0,
            },
            1.0,
            false,
        );
        ctrl.changed(
            token,
            SysSize {
                width: 0.0,
                height: 240.0,
            },
            2.0,
            false,
        );
        ctrl.changed(
            token,
            SysSize {
                width: 320.0,
                height: 240.0,
            },
            0.0,
            false,
        );
        ctrl.changed(
            token,
            SysSize {
                width: 320.0,
                height: 240.0,
            },
            2.0,
            false,
        );
        assert_eq!(ctrl.renderer.borrow().cached_lines(), 0);
        assert_eq!(ctrl.measure.cached_lines(), 0);
        *slot_2x.borrow_mut() = Some(draw_to_png(ctrl, token, 320, 240, 2));

        ctrl.changed(
            token,
            SysSize {
                width: 320.0,
                height: 240.0,
            },
            2.0,
            true,
        );
        let dark_png = draw_to_png(ctrl, token, 320, 240, 2);
        assert_rgba_near(dark_png.pixel(10, 10).unwrap(), DARK_BG, "dark-bg");

        ctrl.changed(
            token,
            SysSize {
                width: 360.0,
                height: 260.0,
            },
            2.0,
            true,
        );
        let resized = draw_to_png(ctrl, token, 360, 260, 2);
        assert_eq!((resized.width, resized.height), (720, 520));

        ctrl.terminating(token);
        Ok(())
    });

    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: Some(false),
    };
    run_with(host.clone(), options, client).unwrap();

    assert_eq!(client_drops.get(), 1);
    assert_eq!(host.0.borrow().redraw_calls, 3);
    assert_eq!(calls.borrow()[0], (size(320.0, 240.0), false));
    assert_eq!(calls.borrow()[1], (size(320.0, 240.0), false));
    assert_eq!(calls.borrow()[2], (size(320.0, 240.0), true));
    assert_eq!(calls.borrow()[3], (size(360.0, 260.0), true));
    assert_eq!(snapshots.borrow()[0], snapshots.borrow()[1]);

    let d1 = png_1x.borrow();
    let d1 = d1.as_ref().unwrap();
    assert_eq!((d1.width, d1.height), (320, 240));
    assert_rgba_near(d1.pixel(100, 39).unwrap(), LIGHT_BG, "1x above hline");
    assert_rgba_near(d1.pixel(100, 40).unwrap(), RED, "1x on hline");
    assert_rgba_near(d1.pixel(100, 41).unwrap(), LIGHT_BG, "1x below hline");
    assert_rgba_near(d1.pixel(59, 150).unwrap(), LIGHT_BG, "1x left vline");
    assert_rgba_near(d1.pixel(60, 150).unwrap(), BLUE, "1x on vline");
    assert_rgba_near(d1.pixel(61, 150).unwrap(), LIGHT_BG, "1x right vline");

    let d2 = png_2x.borrow();
    let d2 = d2.as_ref().unwrap();
    assert_eq!((d2.width, d2.height), (640, 480));
    assert_rgba_near(d2.pixel(200, 79).unwrap(), LIGHT_BG, "2x above hline");
    assert_rgba_near(d2.pixel(200, 80).unwrap(), RED, "2x on hline (1px)");
    assert_rgba_near(d2.pixel(200, 81).unwrap(), LIGHT_BG, "2x below hline");
    assert_rgba_near(d2.pixel(119, 300).unwrap(), LIGHT_BG, "2x left vline");
    assert_rgba_near(d2.pixel(120, 300).unwrap(), BLUE, "2x on vline (1px)");
    assert_rgba_near(d2.pixel(121, 300).unwrap(), LIGHT_BG, "2x right vline");
    assert_rgba_near(d2.pixel(100, 198).unwrap(), GREEN, "2x thick line top");
    assert_rgba_near(d2.pixel(100, 201).unwrap(), GREEN, "2x thick line bottom");
}

enum ScriptStep {
    Ok(Rgba),
    WrongSize,
    InvalidBackground,
    Err(Error),
}

struct ScriptedClient {
    steps: RefCell<Vec<ScriptStep>>,
    drops: Rc<Cell<usize>>,
}

impl ScriptedClient {
    fn new(steps: Vec<ScriptStep>, drops: Rc<Cell<usize>>) -> Box<Self> {
        let mut reversed = steps;
        reversed.reverse();
        Box::new(Self {
            steps: RefCell::new(reversed),
            drops,
        })
    }
}

impl Client for ScriptedClient {
    fn frame(&self, s: Size, _dark: bool, _measure: &dyn Measure) -> Result<DisplayList> {
        let step = self
            .steps
            .borrow_mut()
            .pop()
            .unwrap_or(ScriptStep::Err(Error::Invalid("exhausted")));
        match step {
            ScriptStep::Ok(bg) => Ok(solid_list(s, bg)),
            ScriptStep::WrongSize => Ok(solid_list(size(s.w() + 10.0, s.h()), RED)),
            ScriptStep::InvalidBackground => Ok(Builder::new(s)?.finish()?),
            ScriptStep::Err(err) => Err(err),
        }
    }
}

impl Drop for ScriptedClient {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

#[test]
fn startup_failures_stop_loop_and_return_error() {
    for (initial, min) in [
        (size(200.0, 200.0), size(200.0, 0.0)),
        (size(199.0, 200.0), size(200.0, 200.0)),
        (size(200.0, 199.0), size(200.0, 200.0)),
        (size(0.0, 200.0), size(0.0, 200.0)),
        (size(200.0, 200.0), size(0.0, 200.0)),
    ] {
        let drops = Rc::new(Cell::new(0));
        let host = FakeHost::new(|token, ctrl| {
            ctrl.launched(token);
            Ok(())
        });
        let err = run_with(
            host.clone(),
            WindowOptions {
                initial,
                min,
                dark: None,
            },
            ScriptedClient::new(vec![], Rc::clone(&drops)),
        );
        assert_eq!(err, Err(Error::Invalid("window size")));
        assert_eq!(host.0.borrow().stop_calls, 1);
        assert_eq!(drops.get(), 1);
        assert_eq!(host.0.borrow().view_drops.get(), 0);
    }

    let drops = Rc::new(Cell::new(0));
    let host_win = FakeHost::new(|token, ctrl| {
        ctrl.launched(token);
        Ok(())
    });
    host_win.0.borrow_mut().fail_new_window = Some("makeFirstResponder");
    let err = run_with(
        host_win.clone(),
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        ScriptedClient::new(vec![], Rc::clone(&drops)),
    );
    assert_eq!(
        err,
        Err(Error::Sys(kestrel_sys::Error::Framework(
            "makeFirstResponder"
        )))
    );
    assert_eq!(host_win.0.borrow().stop_calls, 1);
    assert_eq!(drops.get(), 1);

    let drops = Rc::new(Cell::new(0));
    let host_title = FakeHost::new(|token, ctrl| {
        ctrl.launched(token);
        Ok(())
    });
    host_title.0.borrow_mut().fail_title = Some("setTitle");
    let err = run_with(
        host_title.clone(),
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        ScriptedClient::new(vec![], Rc::clone(&drops)),
    );
    assert_eq!(
        err,
        Err(Error::Sys(kestrel_sys::Error::Framework("setTitle")))
    );
    assert_eq!(host_title.0.borrow().stop_calls, 1);
    assert_eq!(drops.get(), 1);
    assert_eq!(host_title.0.borrow().view_drops.get(), 1);

    for (step, expected) in [
        (
            ScriptStep::Err(Error::Invalid("first frame")),
            Error::Invalid("first frame"),
        ),
        (ScriptStep::WrongSize, Error::Invalid("display list size")),
        (ScriptStep::InvalidBackground, Error::Invalid("background")),
    ] {
        let drops = Rc::new(Cell::new(0));
        let host = FakeHost::new(|token, ctrl| {
            ctrl.launched(token);
            let _ = draw_to_png(ctrl, token, 320, 240, 1);
            Ok(())
        });
        let err = run_with(
            host.clone(),
            WindowOptions {
                initial: size(320.0, 240.0),
                min: size(200.0, 200.0),
                dark: None,
            },
            ScriptedClient::new(vec![step], Rc::clone(&drops)),
        );
        assert_eq!(err, Err(expected));
        assert_eq!(host.0.borrow().stop_calls, 1);
        assert_eq!(drops.get(), 1);
        assert_eq!(host.0.borrow().view_drops.get(), 1);
    }

    let drops = Rc::new(Cell::new(0));
    let host_sync = FakeHost::new(|token, ctrl| {
        ctrl.launched(token);
        Ok(())
    });
    host_sync.0.borrow_mut().show_hook = Some(Box::new(|token, ctrl| {
        let _ = draw_to_png(ctrl, token, 320, 240, 1);
        Err(Error::Sys(kestrel_sys::Error::Framework("show")))
    }));
    let err = run_with(
        host_sync.clone(),
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        ScriptedClient::new(
            vec![ScriptStep::Err(Error::Invalid("sync first draw"))],
            Rc::clone(&drops),
        ),
    );
    assert_eq!(err, Err(Error::Invalid("sync first draw")));
    assert_eq!(host_sync.0.borrow().stop_calls, 1);
    assert!(!host_sync.0.borrow().events.iter().any(|e| e == "activate"));
    assert_eq!(drops.get(), 1);
    assert_eq!(host_sync.0.borrow().view_drops.get(), 1);
}

#[test]
fn subsequent_frame_and_draw_failures_redraw_last_successful_list() {
    let drops = Rc::new(Cell::new(0));
    let client = ScriptedClient::new(
        vec![
            ScriptStep::Ok(GREEN),
            ScriptStep::Err(Error::Invalid("transient")),
            ScriptStep::WrongSize,
            ScriptStep::InvalidBackground,
            ScriptStep::Ok(BLUE),
        ],
        Rc::clone(&drops),
    );

    let frames = Rc::new(RefCell::new(Vec::new()));
    let frames_script = Rc::clone(&frames);
    let host = FakeHost::new(move |token, ctrl| {
        ctrl.launched(token);
        for _ in 0..5 {
            frames_script
                .borrow_mut()
                .push(draw_to_png(ctrl, token, 320, 240, 1));
            let (win, _) = ctrl.active().unwrap();
            ctrl.respond(&win, token);
        }
        ctrl.terminating(token);
        Ok(())
    });

    let options = WindowOptions {
        initial: size(320.0, 240.0),
        min: size(200.0, 200.0),
        dark: None,
    };
    run_with(host.clone(), options, client).unwrap();

    assert_eq!(host.0.borrow().stop_calls, 0);
    assert_eq!(drops.get(), 1);
    let frames = frames.borrow();
    assert_eq!(frames.len(), 5);
    assert_rgba_near(frames[0].pixel(160, 120).unwrap(), GREEN, "initial green");
    assert_rgba_near(frames[1].pixel(160, 120).unwrap(), GREEN, "after frame err");
    assert_rgba_near(frames[2].pixel(160, 120).unwrap(), GREEN, "after size err");
    assert_rgba_near(frames[3].pixel(160, 120).unwrap(), GREEN, "after draw err");
    assert_rgba_near(frames[4].pixel(160, 120).unwrap(), BLUE, "recovered blue");
    assert_eq!(frames[0].rgba, frames[1].rgba);
    assert_eq!(frames[0].rgba, frames[2].rgba);
    assert_eq!(frames[0].rgba, frames[3].rgba);
}

#[test]
fn client_and_view_drop_exactly_once_without_reference_cycles() {
    let client_drops = Rc::new(Cell::new(0));
    let client_drops_check = Rc::clone(&client_drops);
    let view_drops_in_script = Rc::new(RefCell::new(None::<Rc<Cell<usize>>>));
    let view_drops_slot = Rc::clone(&view_drops_in_script);

    let host = FakeHost::new(move |token, ctrl| {
        ctrl.launched(token);
        let _ = draw_to_png(ctrl, token, 320, 240, 1);
        assert_eq!(client_drops_check.get(), 0);
        let view_drops = view_drops_slot.borrow().as_ref().unwrap().clone();
        assert_eq!(view_drops.get(), 0);

        ctrl.terminating(token);
        assert_eq!(client_drops_check.get(), 1);
        assert_eq!(view_drops.get(), 1);
        Ok(())
    });
    *view_drops_in_script.borrow_mut() = Some(Rc::clone(&host.0.borrow().view_drops));

    let client = ScriptedClient::new(vec![ScriptStep::Ok(GREEN)], Rc::clone(&client_drops));
    run_with(
        host.clone(),
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        client,
    )
    .unwrap();

    assert_eq!(client_drops.get(), 1);
    assert_eq!(host.0.borrow().view_drops.get(), 1);

    struct ReentrantTerminateClient {
        controller: Rc<RefCell<Option<Weak<Controller<FakeHost>>>>>,
        drops: Rc<Cell<usize>>,
    }

    impl Client for ReentrantTerminateClient {
        fn frame(&self, s: Size, _dark: bool, _measure: &dyn Measure) -> Result<DisplayList> {
            if let Some(ctrl) = self.controller.borrow().as_ref().and_then(Weak::upgrade) {
                ctrl.terminating(&FakeToken);
            }
            Ok(solid_list(s, RED))
        }
    }

    impl Drop for ReentrantTerminateClient {
        fn drop(&mut self) {
            self.drops.set(self.drops.get() + 1);
        }
    }

    let reentrant_drops = Rc::new(Cell::new(0));
    let ctrl_slot = Rc::new(RefCell::new(None));
    let ctrl_slot_script = Rc::clone(&ctrl_slot);
    let host_reentrant = FakeHost::new(move |token, ctrl| {
        *ctrl_slot_script.borrow_mut() = Some(Rc::downgrade(ctrl));
        ctrl.launched(token);
        let decoded = draw_to_png(ctrl, token, 320, 240, 1);
        assert_eq!(decoded.pixel(160, 120), Some([0, 0, 0, 0]));
        Ok(())
    });
    run_with(
        host_reentrant.clone(),
        WindowOptions {
            initial: size(320.0, 240.0),
            min: size(200.0, 200.0),
            dark: None,
        },
        Box::new(ReentrantTerminateClient {
            controller: ctrl_slot,
            drops: Rc::clone(&reentrant_drops),
        }),
    )
    .unwrap();
    assert_eq!(reentrant_drops.get(), 1);
    assert_eq!(host_reentrant.0.borrow().view_drops.get(), 1);
}

#[test]
fn equal_minimum_reaches_show_and_propagates_failure() {
    let host = FakeHost::new(|token, ctrl| {
        ctrl.launched(token);
        Ok(())
    });
    host.0.borrow_mut().show_hook = Some(Box::new(|_, _| Err(Error::Invalid("show"))));
    let min = size(200.0, 200.0);
    let result = run_with(
        host.clone(),
        WindowOptions {
            initial: min,
            min,
            dark: None,
        },
        Box::new(NoFrame),
    );
    assert_eq!(result, Err(Error::Invalid("show")));
    assert_eq!(host.0.borrow().stop_calls, 1);
    assert_eq!(host.0.borrow().view_drops.get(), 1);
}

struct Editing {
    state: EditState,
    host: FakeHost,
    frames: Turning,
}
impl Client for Editing {
    fn frame(&self, s: Size, _: bool, _: &dyn Measure) -> Result<DisplayList> {
        Ok(self.frames.next(s))
    }
    fn editor(&self) -> Option<EditorSnapshot> {
        EditorSnapshot::new(
            &self.state,
            font(Face::System, 16.),
            rect(10., 5., 250., 60.),
            32.,
            3.,
        )
        .ok()
    }
    fn touched(&mut self, by_hand: bool) {
        if by_hand {
            self.host.0.borrow_mut().events.push("by hand".into());
        }
    }
    fn event(&mut self, event: Event, _: &dyn Measure) -> Result<bool> {
        let name = match event {
            Event::Edit(Edit::Insert { ref text, .. }) if text == "synthetic-line" => {
                return Err(Error::Invalid("edit rejected"));
            }
            Event::Edit(edit) => {
                self.state.apply(edit)?;
                "edit"
            }
            Event::Pointer(_) => {
                assert!(self.state.marked().is_none());
                "pointer"
            }
            Event::Wheel(_) => "wheel",
            Event::Focus(active) => {
                self.state.apply(Edit::Unmark)?;
                if active { "focus" } else { "blur" }
            }
            _ => "other",
        };
        self.host.0.borrow_mut().events.push(name.into());
        Ok(false)
    }
    fn rejected(&mut self, error: &Error) {
        let line = format!("rejected {error}");
        self.host.0.borrow_mut().events.push(line);
    }
}
fn command(name: &str, by_hand: bool) -> InputRequest {
    let name = name.to_owned();
    InputRequest::Command { name, by_hand }
}
fn editing(
    script: impl Fn(&FakeToken, &Rc<Controller<FakeHost>>) -> Result<()> + 'static,
) -> Result<()> {
    let host = FakeHost::new(move |m, c| {
        assert!(c.input(m, InputRequest::SelectedRange) == InputReply::None);
        c.launched(m);
        script(m, c)
    });
    let client = Editing {
        state: EditState::new("𐐀한")?,
        host: host.clone(),
        frames: Turning::default(),
    };
    run_with(
        host,
        WindowOptions {
            initial: size(320., 240.),
            min: size(200., 200.),
            dark: None,
        },
        Box::new(client),
    )
}
#[test]
fn negative_screen_round_trip() -> Result<()> {
    editing(|m, c| {
        let r = Range16 {
            location: 2,
            length: 0,
        };
        let InputReply::FirstRect { screen, actual } = c.input(m, InputRequest::FirstRect(r))
        else {
            return Err(Error::Invalid("rect"));
        };
        assert_eq!(actual, r);
        assert!(screen.origin.x < 0. && screen.origin.y < 0.);
        assert_eq!(screen.size.width, 1.);
        let point = SysPoint {
            x: screen.origin.x,
            y: screen.origin.y + screen.size.height / 2.,
        };
        assert!(c.input(m, InputRequest::CharacterIndex(point)) == InputReply::CharacterIndex(2));
        Ok(())
    })
}
#[test]
fn click_commits_before_reentrant_sync() -> Result<()> {
    editing(|m, c| {
        let key = |down| NativeEvent::Key {
            down,
            code: 0,
            characters: "a".into(),
            unmodified: "a".into(),
            repeat: false,
            modifiers: 0,
        };
        assert_eq!(c.event(m, key(true), false), Disposition::Interpret);
        assert_eq!(c.event(m, key(false), false), Disposition::Consume);
        c.input(
            m,
            InputRequest::SetMarked {
                text: "한".into(),
                selected: ABSENT,
                replacement: ABSENT,
            },
        );
        assert!(c.input(m, InputRequest::HasMarkedText) == InputReply::HasMarkedText(true));
        c.event(
            m,
            NativeEvent::Button {
                action: ButtonAction::Down,
                position: SysPoint::default(),
                button: 0,
                clicks: 1,
                modifiers: 0,
            },
            false,
        );
        c.event(
            m,
            NativeEvent::Scroll {
                position: SysPoint::default(),
                dx: 0.,
                dy: 1.,
                precise: false,
                phase: 0,
                momentum: 0,
                modifiers: 0,
            },
            false,
        );
        let events = c.host.0.borrow().events.clone();
        assert_eq!(
            &events[events.len() - 6..],
            [
                "edit",
                "edit",
                "sync true",
                "pointer",
                "wheel",
                "sync false"
            ]
        );
        let (_, client) = c.active().unwrap();
        let _busy = client.borrow_mut();
        assert!(c.input(m, InputRequest::SelectedRange) == InputReply::None);
        assert_eq!(c.event(m, key(true), false), Disposition::Consume);
        Ok(())
    })
}
#[test]
fn client_error_redraws_without_stop() -> Result<()> {
    editing(|m, c| {
        let count = c.host.0.borrow().redraw_calls;
        c.input(
            m,
            InputRequest::Insert {
                text: "synthetic-line".into(),
                replacement: ABSENT,
            },
        );
        assert_eq!(c.host.0.borrow().redraw_calls, count + 1);
        assert!(
            c.input(m, InputRequest::SelectedRange)
                == InputReply::SelectedRange(Range16 {
                    location: 3,
                    length: 0
                })
        );
        let flags = NativeEvent::FlagsChanged {
            code: 0,
            modifiers: 0,
        };
        assert_eq!(c.event(m, flags.clone(), false), Disposition::Consume);
        assert!(!c.state.borrow().terminated);
        c.terminating(m);
        assert!(c.input(m, InputRequest::SelectedRange) == InputReply::None);
        assert_eq!(c.event(m, flags, false), Disposition::Consume);
        Ok(())
    })
}

#[test]
fn only_the_press_itself_counts_as_made_by_hand() -> Result<()> {
    editing(|m, c| {
        let press = |action| NativeEvent::Button {
            action,
            position: SysPoint::default(),
            button: 0,
            clicks: 1,
            modifiers: 0,
        };
        c.input(
            m,
            InputRequest::SetMarked {
                text: "한".into(),
                selected: ABSENT,
                replacement: ABSENT,
            },
        );
        c.host.0.borrow_mut().events.clear();
        c.event(m, press(ButtonAction::Down), true);
        c.event(m, press(ButtonAction::Up), false);
        c.input(m, command("deleteBackward:", false));
        c.input(m, command("deleteBackward:", true));
        let events = c.host.0.borrow().events.clone();
        let sent = events.iter().map(String::as_str);
        let kinds = ["by hand", "pointer", "edit"];
        let sent: Vec<_> = sent.filter(|name| kinds.contains(name)).collect();
        let pressed = ["by hand", "edit"];
        assert_eq!(sent[..5], ["edit", "by hand", "pointer", "pointer", "edit"]);
        assert_eq!(sent[5..], pressed);
        Ok(())
    })
}
#[test]
fn noneditor_routes_keys_and_forwards_unknown() -> Result<()> {
    let host = FakeHost::new(|m, c| {
        c.launched(m);
        let key = |down, modifiers, text: &str| NativeEvent::Key {
            down,
            code: 0,
            characters: text.into(),
            unmodified: text.into(),
            repeat: false,
            modifiers,
        };
        assert_eq!(
            c.event(m, key(true, 1 << 20, "a"), false),
            Disposition::Forward
        );
        assert_eq!(c.event(m, key(true, 0, ""), false), Disposition::Forward);
        assert_eq!(c.event(m, key(true, 0, "a"), false), Disposition::Consume);
        assert_eq!(c.event(m, key(false, 0, "a"), false), Disposition::Consume);
        assert!(c.input(m, InputRequest::SelectedRange) == InputReply::None);
        Ok(())
    });
    run_with(
        host,
        WindowOptions {
            initial: size(320., 240.),
            min: size(200., 200.),
            dark: None,
        },
        Box::new(NoFrame),
    )
}

#[test]
fn input_commit_enter_and_focus() -> Result<()> {
    editing(|m, c| {
        let mark = || InputRequest::SetMarked {
            text: "ㄱ".into(),
            selected: ABSENT,
            replacement: ABSENT,
        };
        c.input(m, mark());
        c.input(
            m,
            InputRequest::Insert {
                text: "가".into(),
                replacement: ABSENT,
            },
        );
        let n = c.host.0.borrow().events.len();
        c.input(m, command("insertNewline:", false));
        assert_eq!(&c.host.0.borrow().events[n..], ["other"]);
        c.input(m, mark());
        let n = c.host.0.borrow().events.len();
        c.input(m, command("insertBacktab:", false));
        assert_eq!(
            &c.host.0.borrow().events[n..],
            ["edit", "sync true", "other"]
        );
        assert!(c.input(m, InputRequest::MarkedRange) == InputReply::MarkedRange(ABSENT));
        c.input(m, mark());
        let n = c.host.0.borrow().events.len();
        c.event(m, NativeEvent::Focus(false), false);
        c.event(m, NativeEvent::Focus(true), false);
        assert_eq!(
            &c.host.0.borrow().events[n..],
            ["blur", "sync true", "focus"]
        );
        Ok(())
    })
}

#[test]
fn rejected_edits_reach_the_client_and_queries_stay_quiet() -> Result<()> {
    editing(|m, c| {
        let recorded = c.host.0.borrow().events.len();
        for request in [
            InputRequest::Insert {
                text: "synthetic\nline".into(),
                replacement: ABSENT,
            },
            InputRequest::SetMarked {
                text: "x".repeat(65536),
                selected: ABSENT,
                replacement: ABSENT,
            },
            InputRequest::FirstRect(Range16 {
                location: 1,
                length: 0,
            }),
        ] {
            assert!(c.input(m, request) == InputReply::None);
        }
        let host = c.host.0.borrow();
        assert_eq!(
            &host.events[recorded..],
            [
                "rejected invalid edit text",
                "redraw",
                "rejected edit bytes limit exceeded",
                "redraw"
            ]
        );
        Ok(())
    })
}
