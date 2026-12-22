use kestrel_sys::{
    Error,
    apple::{Application, Canvas, Delegate, Main, Rect, Size, View, Window, pool},
};
use std::{
    cell::Cell,
    ffi::{CStr, c_char, c_void},
    io::Read,
    mem::transmute,
    os::unix::process::ExitStatusExt,
    process::{Command, Stdio},
    ptr,
    rc::Rc,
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
                window.redraw(main);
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
fn child(mode: String) -> Result<(), Error> {
    let main = Main::get()?;
    invalid_window_sizes(&main);
    let drops = Rc::new(Cell::new(0));
    let done = Rc::new(Cell::new(false));
    let application = Application::new(&main)?;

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
    if mode == "window" {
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
        for mode in ["window", "exception", "panic"] {
            isolated(mode)?;
            println!("{mode} ok");
        }
    }
    Ok(())
}
