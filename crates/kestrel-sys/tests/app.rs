use kestrel_sys::{
    Error,
    apple::{Application, Canvas, Delegate, Main, Rect, Size, View, Window, dispatch, pool},
};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    io::Read,
    mem::transmute,
    os::unix::process::ExitStatusExt,
    process::{Command, Stdio},
    ptr,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    thread,
    time::{Duration, Instant},
};
type Raw = *mut c_void;
type Dispatch = unsafe extern "C-unwind" fn();
unsafe extern "C-unwind" {
    fn objc_getClass(name: *const c_char) -> Raw;
    fn sel_registerName(name: *const c_char) -> Raw;
    fn objc_msgSend();
    fn object_getClass(object: Raw) -> Raw;
}
fn sel(name: &CStr) -> Raw {
    unsafe { sel_registerName(name.as_ptr()) }
}
fn get(receiver: Raw, name: &CStr) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, sel(name)) }
}
fn flag(receiver: Raw, name: &CStr) -> bool {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, sel(name)) }
}
fn style(receiver: Raw, name: &CStr) -> usize {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> usize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, sel(name)) }
}
fn minimum(receiver: Raw, name: &CStr) -> Size {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Size;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, sel(name)) }
}
fn policy(receiver: Raw, name: &CStr) -> isize {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> isize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, sel(name)) }
}
fn action(receiver: Raw, name: &CStr) {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, sel(name)) }
}
fn wake_and_stop(app: Raw) {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(app, sel(c"stop:"), ptr::null_mut()) }
    type Make = unsafe extern "C-unwind" fn(
        Raw,
        Raw,
        usize,
        kestrel_sys::apple::Point,
        usize,
        f64,
        isize,
        Raw,
        i16,
        isize,
        isize,
    ) -> Raw;
    let make = unsafe { transmute::<Dispatch, Make>(objc_msgSend) };
    let cls = unsafe { objc_getClass(c"NSEvent".as_ptr()) };
    let event = unsafe {
        make(cls,sel(c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:"),15,Default::default(),0,0.,0,ptr::null_mut(),0,0,0)
    };
    type Post = unsafe extern "C-unwind" fn(Raw, Raw, Raw, bool);
    let post = unsafe { transmute::<Dispatch, Post>(objc_msgSend) };
    unsafe { post(app, sel(c"postEvent:atStart:"), event, true) }
}
fn schedule(app: Raw, name: &CStr, delay: f64) {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw, Raw, f64);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            app,
            sel(c"performSelector:withObject:afterDelay:"),
            sel(name),
            ptr::null_mut(),
            delay,
        )
    }
}
const SIZE: Size = Size {
    width: 320.,
    height: 240.,
};
#[derive(Default)]
struct Probe {
    drops: Rc<Cell<usize>>,
    draws: Rc<Cell<usize>>,
    size: Cell<Size>,
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1)
    }
}
impl View for Probe {
    fn changed(&self, _: &Main, size: Size, scale: f64, _: bool) {
        assert!(scale.is_finite() && scale > 0.);
        self.size.set(size)
    }
    fn draw(&self, _: &Main, canvas: &mut Canvas<'_>, dirty: Rect) {
        let size = self.size.get();
        assert!(
            dirty.origin.x >= 0.
                && dirty.origin.y >= 0.
                && dirty.origin.x + dirty.size.width <= size.width
                && dirty.origin.y + dirty.size.height <= size.height
        );
        assert!(canvas.pop_clip().is_err());
        assert!(canvas.push_clip(dirty).is_ok());
        self.draws.set(self.draws.get() + 1)
    }
}
fn invalid_window_sizes(main: &Main) {
    for n in [0., -1., f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        for bad in [Size { width: n, ..SIZE }, Size { height: n, ..SIZE }] {
            for (a, b) in [(bad, SIZE), (SIZE, bad), (bad, bad)] {
                assert!(matches!(
                    Window::new(main, a, b, Rc::new(Probe::default())),
                    Err(Error::Invalid(_))
                ))
            }
        }
    }
    for small in [
        Size {
            width: 319.,
            ..SIZE
        },
        Size {
            height: 239.,
            ..SIZE
        },
    ] {
        assert!(matches!(
            Window::new(main, small, SIZE, Rc::new(Probe::default())),
            Err(Error::Invalid(_))
        ))
    }
}
struct Runner {
    mode: String,
    drops: Rc<Cell<usize>>,
    done: Rc<Cell<bool>>,
    queried: Cell<bool>,
    terminated: Cell<bool>,
}
impl Delegate for Runner {
    fn launched(&self, main: &Main) {
        if self.done.replace(true) {
            return;
        }
        let cls = unsafe { objc_getClass(c"NSApplication".as_ptr()) };
        let app = get(cls, c"sharedApplication");
        assert!(!app.is_null());
        if self.mode == "exception" {
            schedule(app, c"kestrelMissingAction:", 0.);
            schedule(app, c"terminate:", 0.1);
            eprintln!("exception_scheduled");
            return;
        }
        if self.mode == "panic" {
            eprintln!("panic_entered");
            assert_eq!(self.mode, "synthetic_panic_body")
        }
        let probe = Rc::new(Probe {
            drops: self.drops.clone(),
            draws: Default::default(),
            size: Default::default(),
        });
        let draws = probe.draws.clone();
        let Ok(window) = Window::new(main, SIZE, SIZE, probe) else {
            std::process::exit(3)
        };
        assert!(window.show(main).is_ok());
        let windows = get(app, c"windows");
        let iter = get(windows, c"objectEnumerator");
        let view_class = unsafe { objc_getClass(c"KestrelContentView".as_ptr()) };
        loop {
            let raw = get(iter, c"nextObject");
            assert!(!raw.is_null());
            let view = get(raw, c"contentView");

            if view.is_null() || unsafe { object_getClass(view) } != view_class {
                continue;
            }
            assert_eq!(get(raw, c"firstResponder"), view);
            assert_eq!(style(raw, c"styleMask"), 15);
            assert_eq!(minimum(raw, c"contentMinSize"), SIZE);
            assert!(!flag(raw, c"isReleasedWhenClosed"));
            assert!(flag(view, c"isFlipped"));
            assert!(flag(view, c"clipsToBounds"));
            assert!(flag(view, c"wantsLayer"));
            assert_eq!(policy(view, c"layerContentsRedrawPolicy"), 1);
            for _ in 0..2 {
                let layer = get(view, c"layer");
                assert!(!layer.is_null());
                action(layer, c"displayIfNeeded");
                assert!(!flag(layer, c"needsDisplay"));
                let area = Rect {
                    origin: kestrel_sys::apple::Point { x: 40.0, y: 20.0 },
                    size: Size {
                        width: 30.0,
                        height: 10.0,
                    },
                };
                window.redraw(main, area);
                assert!(flag(layer, c"needsDisplay"));
                action(view, c"display")
            }
            action(raw, c"close");
            break;
        }
        assert!(draws.get() >= 2);
        drop(window);

        let delegate = get(app, c"delegate");
        type Quit = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> bool;
        let quit = unsafe { transmute::<Dispatch, Quit>(objc_msgSend) };
        let answer = unsafe {
            quit(
                delegate,
                sel(c"applicationShouldTerminateAfterLastWindowClosed:"),
                app,
            )
        };
        assert!(!answer && self.queried.get());
        type Notify = unsafe extern "C-unwind" fn(Raw, Raw, Raw);
        let notify = unsafe { transmute::<Dispatch, Notify>(objc_msgSend) };
        unsafe { notify(delegate, sel(c"applicationWillTerminate:"), ptr::null_mut()) };
        assert!(self.terminated.get());
        assert!(get(app, c"delegate").is_null());
        wake_and_stop(app)
    }
    fn terminating(&self, _: &Main) {
        self.terminated.set(true);
        eprintln!("continued")
    }
    fn quit_on_close(&self, _: &Main) -> bool {
        self.queried.set(true);
        false
    }
}
const WIN_SIZE: Size = Size {
    width: 320.0,
    height: 240.0,
};
const MIN_SIZE: Size = Size {
    width: 200.0,
    height: 200.0,
};

struct ProbeView {
    changed_count: Cell<usize>,
    last_dark: Cell<Option<bool>>,
    last_size: Cell<Option<Size>>,
    drops: Rc<Cell<usize>>,
}

impl ProbeView {
    fn new(drops: Rc<Cell<usize>>) -> Rc<Self> {
        Rc::new(Self {
            changed_count: Cell::new(0),
            last_dark: Cell::new(None),
            last_size: Cell::new(None),
            drops,
        })
    }
}

impl Drop for ProbeView {
    fn drop(&mut self) {
        self.drops.set(self.drops.get() + 1);
    }
}

impl View for ProbeView {
    fn draw(&self, _main: &Main, _canvas: &mut Canvas<'_>, _dirty: Rect) {}
    fn changed(&self, _main: &Main, size: Size, scale: f64, dark: bool) {
        assert!(size.width > 0.0 && size.height > 0.0);
        assert!(scale.is_finite() && scale > 0.0);
        self.changed_count.set(self.changed_count.get() + 1);
        self.last_size.set(Some(size));
        self.last_dark.set(Some(dark));
    }
}

struct StopDelegate {
    app: Rc<Application>,
    use_dispatch: bool,
    launched: Rc<Cell<usize>>,
    window: RefCell<Option<Window>>,
    view_drops: Rc<Cell<usize>>,
    delegate_drops: Rc<Cell<usize>>,
}

static DISPATCH_STOPPED: AtomicBool = AtomicBool::new(false);

impl Drop for StopDelegate {
    fn drop(&mut self) {
        self.delegate_drops.set(self.delegate_drops.get() + 1);
    }
}

impl Delegate for StopDelegate {
    fn launched(&self, main: &Main) {
        if self.launched.replace(1) != 0 {
            return;
        }
        let view = ProbeView::new(Rc::clone(&self.view_drops));
        let Ok(window) = Window::new(main, WIN_SIZE, MIN_SIZE, view) else {
            std::process::exit(11);
        };
        if window.title(main, "Kestrel").is_err() {
            std::process::exit(12);
        }
        if self.use_dispatch {
            if window.show(main).is_err() {
                std::process::exit(13);
            }
            let _ = window.is_key(main);
            *self.window.borrow_mut() = Some(window);
            let queued = dispatch(|main| {
                let Ok(app) = Application::new(main) else {
                    std::process::exit(14);
                };
                DISPATCH_STOPPED.store(true, SeqCst);
                if app.stop(main).is_err() {
                    std::process::exit(15);
                }
            });
            if queued.is_err() {
                std::process::exit(16);
            }
        } else {
            let _ = window.is_key(main);
            *self.window.borrow_mut() = Some(window);
            if self.app.stop(main).is_err() {
                std::process::exit(17);
            }
        }
    }

    fn terminating(&self, _main: &Main) {
        let dropped = self.window.borrow_mut().take();
        drop(dropped);
    }

    fn quit_on_close(&self, _main: &Main) -> bool {
        true
    }
}

fn run_controls() -> Result<(), Error> {
    let main = Main::get()?;
    pool(|_| {
        let app = Application::new(&main)?;

        app.appearance(&main, Some(true))?;
        let dark_drops = Rc::new(Cell::new(0));
        pool(|_| {
            let view = ProbeView::new(Rc::clone(&dark_drops));
            let window = Window::new(&main, WIN_SIZE, MIN_SIZE, Rc::clone(&view) as Rc<dyn View>)?;
            assert!(view.changed_count.get() >= 1);
            assert_eq!(view.last_dark.get(), Some(true));
            assert_eq!(view.last_size.get(), Some(WIN_SIZE));

            window.title(&main, "")?;
            window.title(&main, "Kestrel")?;
            let ascii_256 = "a".repeat(256);
            let ascii_257 = "a".repeat(257);
            window.title(&main, &ascii_256)?;
            assert!(matches!(
                window.title(&main, &ascii_257),
                Err(Error::Limit(_))
            ));
            let utf8_256 = format!("{}a", "가".repeat(85));
            let utf8_257 = format!("{}ab", "가".repeat(85));
            assert_eq!(utf8_256.len(), 256);
            assert_eq!(utf8_257.len(), 257);
            window.title(&main, &utf8_256)?;
            assert!(matches!(
                window.title(&main, &utf8_257),
                Err(Error::Limit(_))
            ));

            let _ = window.is_key(&main);
            window.center(&main);
            let centred = window.saved_frame(&main)?.unwrap_or_default();
            let mut words = centred.split_whitespace().map(str::to_owned);
            let x: f64 = words.next().unwrap_or_default().parse().unwrap_or(f64::NAN);
            let rest: Vec<_> = words.collect();
            let moved = format!("{} {} ", x + 10.0, rest.join(" "));
            window.restore_frame(&main, &moved)?;
            assert_eq!(window.saved_frame(&main)?, Some(moved));
            window.restore_frame(&main, &centred)?;
            window.restore_frame(&main, "읽을 수 없는 자리")?;
            assert_eq!(window.saved_frame(&main)?, Some(centred));
            assert!(matches!(
                window.restore_frame(&main, &"1".repeat(257)),
                Err(Error::Limit(_))
            ));
            drop(view);
            drop(window);
            Ok::<_, Error>(())
        })?;
        assert_eq!(dark_drops.get(), 1);

        app.appearance(&main, Some(false))?;
        let light_drops = Rc::new(Cell::new(0));
        pool(|_| {
            let view = ProbeView::new(Rc::clone(&light_drops));
            let window = Window::new(&main, WIN_SIZE, MIN_SIZE, Rc::clone(&view) as Rc<dyn View>)?;
            assert_eq!(view.last_dark.get(), Some(false));
            drop(view);
            drop(window);
            Ok::<_, Error>(())
        })?;
        assert_eq!(light_drops.get(), 1);

        app.appearance(&main, None)?;

        Ok(())
    })
}

fn run_stop_loop(use_dispatch: bool) -> Result<(), Error> {
    let main = Main::get()?;
    let launched = Rc::new(Cell::new(0));
    let view_drops = Rc::new(Cell::new(0));
    let delegate_drops = Rc::new(Cell::new(0));

    pool(|_| {
        let app = Rc::new(Application::new(&main)?);
        app.appearance(&main, Some(false))?;
        let delegate = Rc::new(StopDelegate {
            app: Rc::clone(&app),
            use_dispatch,
            launched: Rc::clone(&launched),
            window: RefCell::new(None),
            view_drops: Rc::clone(&view_drops),
            delegate_drops: Rc::clone(&delegate_drops),
        });
        app.run(&main, delegate)?;
        drop(app);
        Ok::<_, Error>(())
    })?;

    assert_eq!(launched.get(), 1);
    assert_eq!(delegate_drops.get(), 1);
    if use_dispatch {
        assert!(DISPATCH_STOPPED.load(SeqCst));
    } else {
        assert_eq!(view_drops.get(), 1);
    }
    Ok(())
}

fn child(mode: String) -> Result<(), Error> {
    let main = Main::get()?;
    if mode == "controls" {
        return run_controls();
    }
    kestrel_sys::apple::dispatch(|_| {
        let cls = unsafe { objc_getClass(c"NSApplication".as_ptr()) };
        let app = get(cls, c"sharedApplication");
        let delegate = get(app, c"delegate");
        type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw);
        let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
        unsafe {
            send(
                delegate,
                sel(c"applicationDidFinishLaunching:"),
                ptr::null_mut(),
            )
        }
    })?;
    match mode.as_str() {
        "stop_on_launch" => return run_stop_loop(false),
        "stop_from_dispatch" => return run_stop_loop(true),
        _ => {}
    }
    invalid_window_sizes(&main);
    let drops = Rc::new(Cell::new(0));
    let done = Rc::new(Cell::new(false));
    let application = Application::new(&main)?;

    pool(|_| {
        application.run(
            &main,
            Rc::new(Runner {
                mode,
                queried: Cell::new(false),
                terminated: Cell::new(false),
                drops: drops.clone(),
                done: done.clone(),
            }),
        )
    })?;
    eprintln!("continued");
    assert!(done.get());
    assert_eq!(drops.get(), 1);
    Ok(())
}
fn isolated(mode: &str) -> std::io::Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .env("KESTREL_APP_CHILD", mode)
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            let count = stderr.read(&mut buffer)?;
            if count == 0 {
                return Ok::<_, std::io::Error>(bytes);
            }
            bytes.extend(buffer.iter().take(count).take(65536 - bytes.len()));
        }
    });
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(15) {
            child.kill()?;
            child.wait()?;
            let _ = reader.join();
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(10))
    }
    let status = child.wait()?;
    let bytes = reader.join().map_err(|_| std::io::ErrorKind::Other)??;
    let log = String::from_utf8_lossy(&bytes);
    if matches!(
        mode,
        "window" | "controls" | "stop_on_launch" | "stop_from_dispatch"
    ) {
        assert!(status.success(), "{:?} {log}", status)
    } else {
        assert!(
            status.signal().is_some() && !log.contains("continued"),
            "{log}"
        );
        if mode == "panic" {
            assert!(
                log.contains("panic_entered")
                    && log.contains("apple_callback_abort")
                    && !log.contains("synthetic_panic_body"),
                "{log}"
            )
        } else {
            assert!(
                log.contains("exception_scheduled") && !log.contains("apple_callback_abort"),
                "{log}"
            )
        }
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().any(|arg| arg == "--ignored") {
        return Ok(());
    }
    if let Ok(mode) = std::env::var("KESTREL_APP_CHILD") {
        child(mode)?
    } else {
        for mode in [
            "window",
            "exception",
            "panic",
            "controls",
            "stop_on_launch",
            "stop_from_dispatch",
        ] {
            isolated(mode)?;
            println!("{mode} ok");
        }
    }
    Ok(())
}
