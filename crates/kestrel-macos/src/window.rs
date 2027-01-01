mod ax;
mod screen;

use crate::{
    Binding, CoreMeasure, EditorSnapshot, Error, Ime, Renderer, Result, command::menu_items,
    event::modifiers, ime::MISSING, render::to_sys_rect, translate,
};
use ax::Ear;
use kestrel_sys::apple::{
    self, Application, AxAct, AxKey, AxNews, AxNode, Canvas, Delegate, Disposition, InputReply,
    InputRequest, Main, MenuItem, NativeEvent, Point as SysPoint, Rect as SysRect, Size as SysSize,
    View, Window, pool,
};
use kestrel_ui::{
    DisplayList, Edit, Event, Key, Measure, NamedKey, Point, PointerKind, Rect, Size,
    ax::{Action, Key as Place, Tree},
    single_line,
};
use screen::Screen;
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

const WINDOW_TITLE: &str = "Kestrel";
const SAME_TIME: Duration = Duration::from_millis(1);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowOptions {
    pub initial: Size,
    pub min: Size,
    pub dark: Option<bool>,
}

pub trait Client {
    fn touched(&mut self, _by_hand: bool) {}
    fn event(&mut self, _: Event, _: &dyn Measure) -> Result<bool> {
        Ok(false)
    }
    fn rejected(&mut self, _: &Error) {}
    fn editor(&self) -> Option<EditorSnapshot> {
        None
    }
    fn bindings(&self) -> Vec<Binding> {
        Vec::new()
    }
    fn command(&mut self, _: u16, _: &dyn Measure) -> Result<()> {
        Ok(())
    }
    fn save_name(&mut self) -> Option<String> {
        None
    }
    fn save_path(&mut self, _: Result<Option<PathBuf>>, _: bool, _: &dyn Measure) {}
    fn requested(&mut self) -> Option<u16> {
        None
    }
    fn copied(&self) -> Option<String> {
        self.editor()?.selected()
    }
    fn wake(&self) -> Option<Duration> {
        None
    }
    fn tick(&mut self, _: &dyn Measure) -> Result<bool> {
        Ok(false)
    }
    fn folder(&mut self, _: u16, _: PathBuf, _: &dyn Measure) -> Result<()> {
        Ok(())
    }
    fn takes_files(&self) -> bool {
        false
    }
    fn files(&mut self, _: Vec<PathBuf>, _: Option<Point>, _: &dyn Measure) -> Result<()> {
        Ok(())
    }
    fn reveal(&mut self) -> Option<PathBuf> {
        None
    }
    fn access(&mut self, _: Size, _: &dyn Measure) -> Result<Option<Tree>> {
        Ok(None)
    }
    fn act(&mut self, _: Place, _: Action, _: &dyn Measure) -> Result<Option<&'static str>> {
        Ok(None)
    }
    fn told(&self) -> Option<String> {
        None
    }
    fn placement(&self) -> Option<String> {
        None
    }
    fn placed(&mut self, _: Option<String>) {}
    fn badge(&self) -> usize {
        0
    }
    fn closing(&mut self) {}
    fn frame(&self, size: Size, dark: bool, measure: &dyn Measure) -> Result<DisplayList>;
}

pub fn run(options: WindowOptions, client: Box<dyn Client>) -> Result<()> {
    run_with(SystemHost, options, client)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct ViewMetrics {
    size: Size,
    scale: f64,
    dark: bool,
}

trait Host: Clone + Sized + 'static {
    type Token;
    type App: Clone;
    type Win: Clone;

    fn main(&self) -> Result<Self::Token>;
    fn pool<R>(&self, f: impl FnOnce() -> R) -> R;
    fn new_app(&self, main: &Self::Token) -> Result<Self::App>;
    fn regular(&self, app: &Self::App, main: &Self::Token) -> Result<()>;
    fn activate(&self, app: &Self::App, main: &Self::Token);
    fn appearance(&self, app: &Self::App, main: &Self::Token, dark: Option<bool>) -> Result<()>;
    fn menu(&self, app: &Self::App, main: &Self::Token, items: &[MenuItem<'_>]) -> Result<()>;
    fn badge(&self, main: &Self::Token, count: usize);
    fn read_board(&self, main: &Self::Token) -> Result<Option<String>>;
    fn write_board(&self, main: &Self::Token, text: &str) -> Result<()>;
    fn later(
        &self,
        main: &Self::Token,
        delay: Duration,
        f: impl FnOnce(&Self::Token) + 'static,
    ) -> Result<()>;
    fn save_file(&self, main: &Self::Token, name: &str) -> Result<Option<PathBuf>>;
    fn choose_folder(&self, main: &Self::Token, prompt: &str) -> Result<Option<PathBuf>>;
    fn choose_files(&self, main: &Self::Token, prompt: &str) -> Result<Vec<PathBuf>>;
    fn reveal(&self, main: &Self::Token, path: &Path) -> Result<()>;
    fn has_reader(&self, main: &Self::Token) -> bool;
    fn describe(&self, win: &Self::Win, main: &Self::Token, nodes: &[AxNode]) -> Result<()>;
    fn tell(&self, win: &Self::Win, main: &Self::Token, news: AxNews) -> Result<()>;
    fn announce(&self, win: &Self::Win, main: &Self::Token, text: &str) -> Result<()>;
    fn stop(&self, app: &Self::App, main: &Self::Token) -> Result<()>;
    fn run_app(
        &self,
        app: &Self::App,
        main: &Self::Token,
        controller: Rc<Controller<Self>>,
    ) -> Result<()>;
    fn new_window(
        &self,
        main: &Self::Token,
        initial: SysSize,
        min: SysSize,
        controller: Weak<Controller<Self>>,
    ) -> Result<Self::Win>;
    fn set_title(&self, win: &Self::Win, main: &Self::Token, title: &str) -> Result<()>;
    fn show_window(&self, win: &Self::Win, main: &Self::Token) -> Result<()>;
    fn is_key(&self, win: &Self::Win, main: &Self::Token) -> bool;
    fn center(&self, win: &Self::Win, main: &Self::Token);
    fn saved_frame(&self, win: &Self::Win, main: &Self::Token) -> Result<Option<String>>;
    fn restore_frame(&self, win: &Self::Win, main: &Self::Token, frame: &str) -> Result<()>;
    fn now(&self) -> Instant;
    fn redraw(&self, win: &Self::Win, main: &Self::Token, area: SysRect);
    fn to_screen(&self, win: &Self::Win, main: &Self::Token, rect: SysRect) -> Result<SysRect>;
    fn to_view(&self, win: &Self::Win, main: &Self::Token, point: SysPoint) -> Result<SysPoint>;
    fn sync_input(&self, win: &Self::Win, main: &Self::Token, discard: bool) -> Result<()>;
}

#[derive(Clone, Copy)]
struct SystemHost;

impl Host for SystemHost {
    type Token = Main;
    type App = Rc<Application>;
    type Win = Rc<Window>;

    fn main(&self) -> Result<Self::Token> {
        Main::get().map_err(Error::Sys)
    }

    fn pool<R>(&self, f: impl FnOnce() -> R) -> R {
        pool(|_| f())
    }

    fn new_app(&self, main: &Self::Token) -> Result<Self::App> {
        Application::new(main).map(Rc::new).map_err(Error::Sys)
    }

    fn regular(&self, app: &Self::App, main: &Self::Token) -> Result<()> {
        app.regular(main).map_err(Error::Sys)
    }

    fn activate(&self, app: &Self::App, main: &Self::Token) {
        app.activate(main)
    }

    fn appearance(&self, app: &Self::App, main: &Self::Token, dark: Option<bool>) -> Result<()> {
        app.appearance(main, dark).map_err(Error::Sys)
    }

    fn menu(&self, app: &Self::App, main: &Self::Token, items: &[MenuItem<'_>]) -> Result<()> {
        app.menu(main, items).map_err(Error::Sys)
    }

    fn badge(&self, main: &Self::Token, count: usize) {
        let _ = apple::badge(main, count);
    }

    fn read_board(&self, main: &Self::Token) -> Result<Option<String>> {
        apple::paste(main).map_err(|error| board_error(&error, "read"))
    }

    fn write_board(&self, main: &Self::Token, text: &str) -> Result<()> {
        apple::copy(main, text).map_err(|error| board_error(&error, "write"))
    }

    fn later(
        &self,
        main: &Self::Token,
        delay: Duration,
        f: impl FnOnce(&Self::Token) + 'static,
    ) -> Result<()> {
        apple::later(main, delay, f).map_err(Error::Sys)
    }

    fn choose_folder(&self, main: &Self::Token, prompt: &str) -> Result<Option<PathBuf>> {
        apple::choose_folder(main, prompt).map_err(Error::Sys)
    }
    fn choose_files(&self, main: &Self::Token, prompt: &str) -> Result<Vec<PathBuf>> {
        apple::choose_files(main, prompt).map_err(Error::Sys)
    }
    fn reveal(&self, main: &Self::Token, path: &Path) -> Result<()> {
        apple::reveal(main, path).map_err(Error::Sys)
    }
    fn has_reader(&self, main: &Self::Token) -> bool {
        apple::has_reader(main)
    }
    fn describe(&self, win: &Self::Win, main: &Self::Token, nodes: &[AxNode]) -> Result<()> {
        win.describe(main, nodes).map_err(Error::Sys)
    }
    fn tell(&self, win: &Self::Win, main: &Self::Token, news: AxNews) -> Result<()> {
        win.tell(main, news).map_err(Error::Sys)
    }
    fn announce(&self, win: &Self::Win, main: &Self::Token, text: &str) -> Result<()> {
        win.announce(main, text).map_err(Error::Sys)
    }
    fn save_file(&self, main: &Self::Token, name: &str) -> Result<Option<PathBuf>> {
        apple::save_file(main, "저장", name).map_err(Error::Sys)
    }

    fn stop(&self, app: &Self::App, main: &Self::Token) -> Result<()> {
        app.stop(main).map_err(Error::Sys)
    }

    fn run_app(
        &self,
        app: &Self::App,
        main: &Self::Token,
        controller: Rc<Controller<Self>>,
    ) -> Result<()> {
        app.run(main, Rc::new(AppDelegate(controller)))
            .map_err(Error::Sys)
    }

    fn new_window(
        &self,
        main: &Self::Token,
        initial: SysSize,
        min: SysSize,
        controller: Weak<Controller<Self>>,
    ) -> Result<Self::Win> {
        Window::new(main, initial, min, Rc::new(ContentView(controller)))
            .map(Rc::new)
            .map_err(Error::Sys)
    }

    fn set_title(&self, win: &Self::Win, main: &Self::Token, title: &str) -> Result<()> {
        win.title(main, title).map_err(Error::Sys)
    }

    fn show_window(&self, win: &Self::Win, main: &Self::Token) -> Result<()> {
        win.show(main).map_err(Error::Sys)
    }

    fn is_key(&self, win: &Self::Win, main: &Self::Token) -> bool {
        win.is_key(main)
    }

    fn center(&self, win: &Self::Win, main: &Self::Token) {
        win.center(main)
    }

    fn saved_frame(&self, win: &Self::Win, main: &Self::Token) -> Result<Option<String>> {
        win.saved_frame(main).map_err(Error::Sys)
    }

    fn restore_frame(&self, win: &Self::Win, main: &Self::Token, frame: &str) -> Result<()> {
        win.restore_frame(main, frame).map_err(Error::Sys)
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn redraw(&self, win: &Self::Win, main: &Self::Token, area: SysRect) {
        win.redraw(main, area)
    }

    fn to_screen(&self, win: &Self::Win, main: &Self::Token, rect: SysRect) -> Result<SysRect> {
        win.to_screen(main, rect).map_err(Error::Sys)
    }

    fn to_view(&self, win: &Self::Win, main: &Self::Token, point: SysPoint) -> Result<SysPoint> {
        win.from_screen(main, point).map_err(Error::Sys)
    }

    fn sync_input(&self, win: &Self::Win, main: &Self::Token, discard: bool) -> Result<()> {
        win.sync_input(main, discard).map_err(Error::Sys)
    }
}

fn frame_numbers(frame: &str) -> Option<[f64; 8]> {
    let mut words = frame.split_ascii_whitespace();
    let mut numbers = [0.0; 8];
    for number in &mut numbers {
        *number = words.next()?.parse().ok().filter(|n: &f64| n.is_finite())?;
    }
    words.next().is_none().then_some(numbers)
}

fn brought_inside(saved: &str, restored: &str) -> Option<String> {
    let [_, _, _, _, saved_screen @ ..] = frame_numbers(saved)?;
    let [x, y, w, h, screen @ ..] = frame_numbers(restored)?;
    if screen == saved_screen {
        return None;
    }
    let [left, bottom, width, height] = screen;
    let x = x.min(left + width - w).max(left);
    let y = y.max(bottom).min(bottom + height - h);
    Some(format!("{x} {y} {w} {h} {left} {bottom} {width} {height}"))
}

const fn board_error(error: &kestrel_sys::Error, step: &'static str) -> Error {
    match error {
        kestrel_sys::Error::Limit(_) => Error::Limit("clipboard text"),
        _ => Error::Clipboard(step),
    }
}

struct AppDelegate(Rc<Controller<SystemHost>>);

impl Delegate for AppDelegate {
    fn launched(&self, main: &Main) {
        self.0.launched(main);
    }

    fn terminating(&self, main: &Main) {
        self.0.terminating(main);
    }

    fn quit_on_close(&self, _main: &Main) -> bool {
        self.0.quit_on_close()
    }

    fn command(&self, main: &Main, id: u16, by_hand: bool) {
        self.0.command(main, id, by_hand);
    }

    fn enabled(&self, _main: &Main, id: u16) -> bool {
        self.0.enabled(id)
    }
}

struct ContentView(Weak<Controller<SystemHost>>);

impl View for ContentView {
    fn event(&self, main: &Main, event: NativeEvent, by_hand: bool) -> Disposition {
        self.0
            .upgrade()
            .map_or(Disposition::Consume, |c| c.event(main, event, by_hand))
    }
    fn input(
        &self,
        main: &Main,
        request: InputRequest,
    ) -> std::result::Result<InputReply, kestrel_sys::Error> {
        Ok(self
            .0
            .upgrade()
            .map_or(InputReply::None, |c| c.input(main, request)))
    }
    fn asked(&self, main: &Main) {
        if let Some(controller) = self.0.upgrade() {
            controller.asked(main);
        }
    }
    fn act(&self, main: &Main, key: AxKey, act: AxAct) -> bool {
        self.0.upgrade().is_some_and(|c| c.act(main, key, act))
    }
    fn takes_files(&self, _: &Main) -> bool {
        self.0.upgrade().is_some_and(|c| c.takes_files())
    }
    fn files(&self, main: &Main, files: Vec<PathBuf>, at: SysPoint) -> bool {
        let at = Point::new(at.x, at.y).ok();
        self.0.upgrade().is_some_and(|c| c.files(main, files, at))
    }
    fn draw(&self, main: &Main, canvas: &mut Canvas<'_>, dirty: SysRect) {
        if let Some(controller) = self.0.upgrade() {
            controller.draw(main, canvas, dirty);
        }
    }

    fn changed(&self, main: &Main, size: SysSize, scale: f64, dark: bool) {
        if let Some(controller) = self.0.upgrade() {
            controller.changed(main, size, scale, dark);
        }
    }
}

type SharedClient = Rc<RefCell<Box<dyn Client>>>;

struct Wishes {
    command: Option<u16>,
    save: Option<String>,
    reveal: Option<PathBuf>,
}

impl Wishes {
    fn of(client: &mut dyn Client) -> Self {
        Self {
            command: client.requested(),
            save: client.save_name(),
            reveal: client.reveal(),
        }
    }
}

struct State<W> {
    launched: bool,
    terminated: bool,
    due: Option<Instant>,
    window: Option<W>,
    metrics: Option<ViewMetrics>,
    screen: Screen,
    client: Option<SharedClient>,
    ear: Ear,
    badge: usize,
    startup_error: Option<Error>,
}

struct Controller<H: Host> {
    host: H,
    app: H::App,
    options: WindowOptions,
    measure: CoreMeasure,
    renderer: RefCell<Renderer>,
    state: RefCell<State<H::Win>>,
}

impl<H: Host> Controller<H> {
    fn active(&self) -> Option<(H::Win, SharedClient)> {
        let state = self.state.borrow();
        if state.terminated {
            return None;
        }
        Some((state.window.clone()?, state.client.clone()?))
    }
    fn editor(&self) -> Option<Option<EditorSnapshot>> {
        let (_, client) = self.active()?;
        Some(client.try_borrow().ok()?.editor())
    }
    fn arm(self: &Rc<Self>, main: &H::Token) {
        let Some((_, client)) = self.active() else {
            return;
        };
        if let Ok(client) = client.try_borrow() {
            let count = client.badge();
            let shown = std::mem::replace(&mut self.state.borrow_mut().badge, count);
            if shown != count {
                self.host.badge(main, count);
            }
        }
        let now = self.host.now();
        let wake = client.try_borrow().ok().and_then(|c| c.wake());
        let owed = self.state.borrow().screen.wait(now);
        let Some(delay) = wake.into_iter().chain(owed).min() else {
            return;
        };
        let due = now + delay;
        let set = self.state.borrow().due;
        if set.is_some_and(|set| set <= due + SAME_TIME) {
            return;
        }
        self.state.borrow_mut().due = Some(due);
        let weak = Rc::downgrade(self);
        let queued = self.host.later(main, delay, move |main| {
            if let Some(controller) = weak.upgrade() {
                controller.tick(main, due);
            }
        });
        if queued.is_err() {
            self.state.borrow_mut().due = None;
        }
    }
    fn tick(self: &Rc<Self>, main: &H::Token, due: Instant) {
        if self.state.borrow().due != Some(due) {
            return;
        }
        self.state.borrow_mut().due = None;
        let Some((win, client)) = self.active() else {
            return;
        };
        let result = {
            let Ok(mut client) = client.try_borrow_mut() else {
                return;
            };
            client.tick(&self.measure)
        };
        let (changed, now) = (!matches!(result, Ok(false)), self.host.now());
        let is_due = self.state.borrow_mut().screen.is_due(changed, now);
        if is_due {
            self.refresh(&win, main);
        }
        self.arm(main);
    }
    fn send(self: &Rc<Self>, main: &H::Token, event: Event, by_hand: bool) -> bool {
        let Some((win, client)) = self.active() else {
            return false;
        };
        let (result, wishes) = {
            let Ok(mut client) = client.try_borrow_mut() else {
                return false;
            };
            client.touched(by_hand);
            let result = client.event(event, &self.measure);
            client.touched(false);
            (result, Wishes::of(&mut **client))
        };
        if !matches!(result, Ok(false)) {
            self.respond(&win, main);
        }
        self.grant(main, wishes);
        result.is_ok()
    }
    fn grant(self: &Rc<Self>, main: &H::Token, wishes: Wishes) {
        if let Some(path) = wishes.reveal
            && let Err(error) = self.host.reveal(main, &path)
        {
            self.reject(main, &error);
        }
        if let Some(name) = wishes.save {
            let weak = Rc::downgrade(self);
            let queued = self.host.later(main, Duration::ZERO, move |main| {
                let Some(controller) = weak.upgrade() else {
                    return;
                };
                if controller.active().is_none() {
                    return;
                }
                let path = controller.host.save_file(main, &name);
                controller.finish_save(main, path);
            });
            if let Err(error) = queued {
                self.finish_save(main, Err(error))
            }
        }
        if let Some(id) = wishes.command {
            self.command_soon(main, id);
        }
        self.arm(main);
    }
    fn takes_files(&self) -> bool {
        let (_, client) = match self.active() {
            Some(active) => active,
            None => return false,
        };
        client.try_borrow().is_ok_and(|client| client.takes_files())
    }
    fn files(self: &Rc<Self>, main: &H::Token, files: Vec<PathBuf>, at: Option<Point>) -> bool {
        if files.is_empty() || !self.takes_files() || !self.settle(main) {
            return false;
        }
        let Some((win, client)) = self.active() else {
            return false;
        };
        let taken = {
            let Ok(mut client) = client.try_borrow_mut() else {
                return false;
            };
            client.files(files, at, &self.measure)
        };
        match &taken {
            Ok(()) => self.respond(&win, main),
            Err(error) => self.reject(main, error),
        }
        self.arm(main);
        taken.is_ok()
    }
    fn settle(self: &Rc<Self>, main: &H::Token) -> bool {
        !self.editor().flatten().is_some_and(|e| e.marked()) || self.commit(main)
    }
    fn finish_save(&self, main: &H::Token, path: Result<Option<PathBuf>>) {
        let Some((win, client)) = self.active() else {
            return;
        };
        let dark = self.state.borrow().metrics.is_some_and(|m| m.dark);
        if let Ok(mut client) = client.try_borrow_mut() {
            client.save_path(path, dark, &self.measure);
        }
        self.respond(&win, main);
    }
    fn command_soon(self: &Rc<Self>, main: &H::Token, id: u16) {
        let weak = Rc::downgrade(self);
        let queued = self.host.later(main, Duration::ZERO, move |main| {
            if let Some(controller) = weak.upgrade() {
                controller.command(main, id, false);
            }
        });
        if let Err(error) = queued {
            self.reject(main, &error);
        }
    }
    fn event(self: &Rc<Self>, main: &H::Token, native: NativeEvent, by_hand: bool) -> Disposition {
        let Some(editor) = self.editor() else {
            return Disposition::Consume;
        };
        if let NativeEvent::Key {
            down,
            modifiers: flags,
            ..
        } = &native
        {
            if editor.is_some() {
                return if *down {
                    Disposition::Interpret
                } else {
                    Disposition::Consume
                };
            }
            if *down && modifiers(*flags).command() {
                return Disposition::Forward;
            }
        }
        let event = match translate(native) {
            Ok(Some(event)) => event,
            Ok(None) => return Disposition::Forward,
            Err(_) => return Disposition::Consume,
        };
        let marked = editor.is_some_and(|e| e.marked());
        let click = marked && matches!(&event, Event::Pointer(p) if p.kind() == PointerKind::Down);
        if click && !self.commit(main) {
            return Disposition::Consume;
        }
        let scroll = matches!(event, Event::Wheel(_));
        self.send(main, event, by_hand);
        if marked && !click && self.editor().is_some_and(|e| e.is_none_or(|s| !s.marked())) {
            self.sync(main, true);
        }
        if scroll {
            self.sync(main, false)
        }
        Disposition::Consume
    }
    fn commit(self: &Rc<Self>, main: &H::Token) -> bool {
        let committed = self.send(main, Event::Edit(Edit::Unmark), false);
        if committed {
            self.sync(main, true);
        }
        committed
    }
    fn reject(&self, main: &H::Token, error: &Error) {
        let Some((win, client)) = self.active() else {
            return;
        };
        if let Ok(mut client) = client.try_borrow_mut() {
            client.rejected(error);
        }
        self.respond(&win, main);
    }
    fn sync(&self, main: &H::Token, discard: bool) {
        if let Some((w, _)) = self.active() {
            let _ = self.host.sync_input(&w, main, discard);
        }
    }
    fn input(self: &Rc<Self>, main: &H::Token, mut request: InputRequest) -> InputReply {
        let (Some((win, _)), Some(Some(editor))) = (self.active(), self.editor()) else {
            return InputReply::None;
        };
        if let InputRequest::CharacterIndex(p) = &mut request {
            let Ok(point) = self.host.to_view(&win, main, *p) else {
                return InputReply::None;
            };
            *p = point;
        }
        let edits = matches!(
            request,
            InputRequest::Insert { .. }
                | InputRequest::SetMarked { .. }
                | InputRequest::Command { .. }
        );
        let by_hand = matches!(request, InputRequest::Command { by_hand: true, .. });
        let (reply, event) = match Ime::handle(&editor, request, &self.measure) {
            Ok(handled) => handled,
            Err(error) => {
                if edits {
                    self.reject(main, &error);
                }
                return InputReply::None;
            }
        };
        if let Some(event) = event {
            let tab = matches!(&event, Event::Key(k) if k.key() == Key::Named(NamedKey::Tab));
            if tab && editor.marked() && !self.commit(main) {
                return InputReply::None;
            }
            self.send(main, event, by_hand);
        }
        if let InputReply::FirstRect { screen, actual } = reply {
            return self
                .host
                .to_screen(&win, main, screen)
                .map_or(InputReply::None, |screen| InputReply::FirstRect {
                    screen,
                    actual,
                });
        }
        reply
    }
    fn enabled(&self, id: u16) -> bool {
        self.active().is_some_and(|(_, client)| {
            client.try_borrow().is_ok_and(|client| {
                let mut bindings = client.bindings().into_iter();
                bindings.any(|binding| binding.id == id && binding.enabled)
            })
        })
    }
    fn command(self: &Rc<Self>, main: &H::Token, id: u16, by_hand: bool) {
        if !self.enabled(id) {
            return;
        }
        if !self.settle(main) {
            return;
        }
        if let Err(error) = self.perform(main, id, by_hand) {
            self.reject(main, &error);
        }
        self.arm(main);
    }
    fn perform(self: &Rc<Self>, main: &H::Token, id: u16, by_hand: bool) -> Result<()> {
        if id == Binding::ATTACH {
            let files = self.host.choose_files(main, "첨부")?;
            self.files(main, files, None);
            return Ok(());
        }
        let panel = match id {
            Binding::OPEN_FOLDER => Some("볼트 열기"),
            Binding::OPEN_PROJECT => Some("프로젝트 열기"),
            Binding::CLONE_INTO => Some("여기에 복제"),
            _ => None,
        };
        if let Some(prompt) = panel {
            if self.active().is_none() {
                return Ok(());
            }
            let Some(path) = self.host.choose_folder(main, prompt)? else {
                return Ok(());
            };
            let Some((win, client)) = self.active() else {
                return Ok(());
            };
            self.remember_place(main);
            let result = {
                let Ok(mut client) = client.try_borrow_mut() else {
                    return Ok(());
                };
                client.folder(id, path, &self.measure)
            };
            result?;
            self.return_to_place(main);
            self.respond(&win, main);
            return Ok(());
        }
        let Some((win, client)) = self.active() else {
            return Ok(());
        };
        let native = |name: &str| {
            let (name, by_hand) = (name.to_owned(), false);
            self.input(main, InputRequest::Command { name, by_hand })
        };
        match id {
            Binding::SELECT_ALL => {
                native("selectAll:");
            }
            Binding::COPY | Binding::CUT => {
                let text = client.try_borrow().ok().and_then(|c| c.copied());
                if let Some(text) = text {
                    self.host.write_board(main, &text)?;
                    if id == Binding::CUT {
                        native("deleteBackward:");
                    }
                }
            }
            Binding::PASTE => {
                let raw = self.host.read_board(main)?.unwrap_or_default();
                let text = if self.editor().flatten().is_some_and(|e| e.multiline()) {
                    raw
                } else {
                    single_line(&raw)?
                };
                if !text.is_empty() {
                    let replacement = MISSING;
                    self.input(main, InputRequest::Insert { text, replacement });
                }
            }
            id => {
                if let Ok(mut client) = client.try_borrow_mut() {
                    client.touched(by_hand);
                    let done = client.command(id, &self.measure);
                    client.touched(false);
                    done?;
                }
                self.respond(&win, main);
                self.sync(main, false);
            }
        }
        Ok(())
    }
    fn remember_place(&self, main: &H::Token) {
        let Some((win, client)) = self.active() else {
            return;
        };
        let frame = self.host.saved_frame(&win, main).ok().flatten();
        if let Ok(mut client) = client.try_borrow_mut() {
            client.placed(frame);
        }
    }
    fn return_to_place(&self, main: &H::Token) {
        let Some((win, client)) = self.active() else {
            return;
        };
        let saved = client.try_borrow().ok().and_then(|c| c.placement());
        let Some(saved) = saved.filter(|saved| frame_numbers(saved).is_some()) else {
            return;
        };
        let restored = self.host.restore_frame(&win, main, &saved);
        let restored = restored.and_then(|()| self.host.saved_frame(&win, main));
        if let Ok(Some(restored)) = restored
            && let Some(inside) = brought_inside(&saved, &restored)
        {
            let _ = self.host.restore_frame(&win, main, &inside);
        }
    }
    fn launched(self: &Rc<Self>, main: &H::Token) {
        let should_start = {
            let mut state = self.state.borrow_mut();
            if state.launched || state.terminated {
                false
            } else {
                state.launched = true;
                true
            }
        };
        if !should_start {
            return;
        }
        if let Err(err) = self.open_window(main) {
            self.fail_startup(main, err);
        } else {
            self.arm(main);
        }
    }

    fn open_window(self: &Rc<Self>, main: &H::Token) -> Result<()> {
        let (initial, min) = validate_window_sizes(self.options.initial, self.options.min)?;
        let window = self
            .host
            .new_window(main, initial, min, Rc::downgrade(self))?;
        if self.state.borrow().terminated {
            return Ok(());
        }
        self.host.set_title(&window, main, WINDOW_TITLE)?;
        if self.state.borrow().terminated {
            return Ok(());
        }
        self.state.borrow_mut().window = Some(window.clone());
        self.host.center(&window, main);
        self.return_to_place(main);
        self.host.show_window(&window, main)?;
        if self.state.borrow().terminated {
            return Ok(());
        }
        let key = self.host.is_key(&window, main);
        if !self.state.borrow().terminated {
            self.host.activate(&self.app, main);
            if !key && !self.state.borrow().terminated {
                self.host.show_window(&window, main)?;
            }
        }
        Ok(())
    }

    fn terminating(&self, main: &H::Token) {
        if self.state.borrow().terminated {
            return;
        }
        self.remember_place(main);
        let _ = self.finish();
    }

    fn quit_on_close(&self) -> bool {
        true
    }

    fn changed(self: &Rc<Self>, main: &H::Token, size: SysSize, scale: f64, dark: bool) {
        let Some(metrics) = validated_metrics(size, scale, dark) else {
            return;
        };
        let window = {
            let mut state = self.state.borrow_mut();
            if state.terminated || state.metrics == Some(metrics) {
                return;
            }
            state.metrics = Some(metrics);
            state.screen.forget();
            state.window.clone()
        };
        self.renderer.borrow_mut().clear_cache();
        self.measure.clear_cache();
        if let Some(window) = window {
            self.ask(&window, main, metrics.size.rect());
        }
        if self.state.borrow().ear.is_open() {
            let weak = Rc::downgrade(self);
            let _ = self.host.later(main, Duration::ZERO, move |main| {
                if let Some(controller) = weak.upgrade() {
                    controller.describe(main);
                }
            });
        }
    }

    fn ask(&self, win: &H::Win, main: &H::Token, area: Rect) {
        self.state.borrow_mut().screen.ask(area);
        self.host.redraw(win, main, to_sys_rect(area));
    }

    fn respond(&self, win: &H::Win, main: &H::Token) {
        self.state.borrow_mut().screen.hurry();
        self.refresh(win, main);
    }

    fn refresh(&self, win: &H::Win, main: &H::Token) {
        if let Ok(Some(list)) = self.compose() {
            let areas = self.state.borrow_mut().screen.show(list);
            for area in areas.list() {
                self.ask(win, main, *area);
            }
        }
        self.describe(main);
    }

    fn compose(&self) -> Result<Option<DisplayList>> {
        let (metrics, client) = {
            let state = self.state.borrow();
            let (Some(metrics), Some(client)) = (state.metrics, state.client.clone()) else {
                return Ok(None);
            };
            (metrics, client)
        };
        let Ok(client) = client.try_borrow() else {
            return Ok(None);
        };
        let list = client.frame(metrics.size, metrics.dark, &self.measure)?;
        if list.size() != metrics.size {
            return Err(Error::Invalid("display list size"));
        }
        let terminated = self.state.borrow().terminated;
        Ok((!terminated).then_some(list))
    }

    fn draw(self: &Rc<Self>, main: &H::Token, canvas: &mut Canvas<'_>, dirty: SysRect) {
        let (metrics, shown, areas) = {
            let mut state = self.state.borrow_mut();
            let Some(metrics) = state.metrics.filter(|_| !state.terminated) else {
                return;
            };
            let whole = metrics.size.rect();
            let dirty = to_ui_rect(dirty).unwrap_or(whole);
            let areas = state.screen.answer(dirty, whole);
            (metrics, state.screen.shown(), areas)
        };
        let list = match shown {
            Some(list) => Ok(Some(list)),
            None => self.compose().map(|list| list.map(Rc::new)),
        };
        let mut paint = |list: &DisplayList| {
            let mut renderer = self.renderer.borrow_mut();
            let mut areas = areas.list().iter();
            areas.try_for_each(|area| renderer.draw(canvas, list, metrics.scale, *area))
        };
        let drawn = list.and_then(|list| match list {
            Some(list) => paint(&list).map(|()| Some(list)),
            None => Ok(None),
        });
        match drawn {
            Ok(Some(list)) => self.state.borrow_mut().screen.settle(list),
            Ok(None) => {}
            Err(err) => {
                let earlier = self.state.borrow_mut().screen.fall_back();
                match earlier {
                    Some(earlier) => {
                        let _ = paint(&earlier);
                    }
                    None => self.fail_startup(main, err),
                }
            }
        }
        self.arm(main);
    }

    fn fail_startup(&self, main: &H::Token, err: Error) {
        let should_stop = {
            let mut state = self.state.borrow_mut();
            if state.terminated {
                false
            } else {
                state.terminated = true;
                state.startup_error = Some(err);
                true
            }
        };
        if should_stop {
            let _ = self.host.stop(&self.app, main);
        }
    }

    fn finish(&self) -> Option<Error> {
        let (window, client, error) = {
            let mut state = self.state.borrow_mut();
            state.terminated = true;
            state.due = None;
            state.screen = Screen::default();
            (
                state.window.take(),
                state.client.take(),
                state.startup_error.take(),
            )
        };
        if let Some(client) = &client
            && let Ok(mut client) = client.try_borrow_mut()
        {
            client.closing();
        }
        self.renderer.borrow_mut().clear_cache();
        self.measure.clear_cache();
        drop(window);
        drop(client);
        error
    }
}

fn run_with<H: Host>(host: H, options: WindowOptions, client: Box<dyn Client>) -> Result<()> {
    let main = host.main()?;
    let pool_host = host.clone();
    pool_host.pool(move || {
        let app = host.new_app(&main)?;
        host.regular(&app, &main)?;
        host.appearance(&app, &main, options.dark)?;
        host.menu(&app, &main, &menu_items(&client.bindings())?)?;
        let measure = CoreMeasure::new()?;
        let renderer = Renderer::new()?;
        let controller = Rc::new(Controller {
            host,
            app: app.clone(),
            options,
            measure,
            renderer: RefCell::new(renderer),
            state: RefCell::new(State {
                launched: false,
                terminated: false,
                due: None,
                window: None,
                metrics: None,
                screen: Screen::default(),
                client: Some(Rc::new(RefCell::new(client))),
                ear: Ear::default(),
                badge: 0,
                startup_error: None,
            }),
        });
        let run_result = controller.host.run_app(&app, &main, Rc::clone(&controller));
        let startup_error = controller.finish();
        drop(controller);
        drop(app);
        match startup_error {
            Some(err) => Err(err),
            None => run_result,
        }
    })
}

fn validate_window_sizes(initial: Size, min: Size) -> Result<(SysSize, SysSize)> {
    if initial.w() <= 0.0
        || initial.h() <= 0.0
        || min.w() <= 0.0
        || min.h() <= 0.0
        || initial.w() < min.w()
        || initial.h() < min.h()
    {
        return Err(Error::Invalid("window size"));
    }
    Ok((
        SysSize {
            width: initial.w(),
            height: initial.h(),
        },
        SysSize {
            width: min.w(),
            height: min.h(),
        },
    ))
}

fn validated_metrics(size: SysSize, scale: f64, dark: bool) -> Option<ViewMetrics> {
    let size = Size::new(size.width, size.height)
        .ok()
        .filter(|s| s.w() > 0.0 && s.h() > 0.0)?;
    if !scale.is_finite() || scale <= 0.0 || !(1.0 / scale).is_finite() {
        return None;
    }
    Some(ViewMetrics { size, scale, dark })
}

fn to_ui_rect(rect: SysRect) -> Option<Rect> {
    let (origin, size) = (rect.origin, rect.size);
    Rect::new(origin.x, origin.y, size.width, size.height).ok()
}

#[cfg(test)]
mod tests;
