use super::{
    Canvas, CfString, Id, Main, Owned, Point, Raw, Rect, Size,
    class::{Method, Registration, State, instance, state},
    message::*,
    pool,
    queue::callback,
};
use crate::{Error, Result};
use std::{ffi::CStr, marker::PhantomData, mem::transmute, ptr, rc::Rc, sync::OnceLock};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C-unwind" {
    static NSAppearanceNameAqua: Id;
    static NSAppearanceNameDarkAqua: Id;
}

pub(super) const WINDOW_STYLE: usize = 15;
pub(super) const BACKING_BUFFERED: usize = 2;
pub(super) const REDRAW_ON_DEMAND: isize = 1;

pub trait Delegate {
    fn launched(&self, main: &Main);
    fn terminating(&self, main: &Main);
    fn quit_on_close(&self, main: &Main) -> bool;
}
pub trait View {
    fn draw(&self, main: &Main, canvas: &mut Canvas<'_>, dirty: Rect);
    fn changed(&self, main: &Main, size: Size, scale: f64, dark: bool);
}

fn get(receiver: Id, name: &'static CStr) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn set(receiver: Id, name: &'static CStr, object: Raw) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Raw) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), object) }
}
fn flag(receiver: Id, name: &'static CStr, enabled: bool) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, bool) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), enabled) }
}
fn run_loop(receiver: Id) {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"run")) }
}
fn dictionary(receiver: Id, value: Id, key: Id) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            receiver,
            selector(c"dictionaryWithObject:forKey:"),
            value,
            key,
        )
    }
}
fn query(receiver: Id, name: &'static CStr, object: Id) -> bool {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), object) }
}
fn object_arg(receiver: Id, name: &'static CStr, object: Id) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), object) }
}
fn bounds(receiver: Id) -> Rect {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> Rect;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"bounds")) }
}
fn scale(receiver: Id) -> f64 {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> f64;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"backingScaleFactor")) }
}
fn minimum(receiver: Id, size: Size) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Size) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"setContentMinSize:"), size) }
}
fn policy(receiver: Id, redraw: isize) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, isize) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"setLayerContentsRedrawPolicy:"), redraw) }
}
fn number(receiver: Id, value: bool) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id, bool) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"numberWithBool:"), value) }
}
fn initialize(receiver: Id, rect: Rect, style: usize, backing: usize, defer: bool) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Rect, usize, usize, bool) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            receiver,
            selector(c"initWithContentRect:styleMask:backing:defer:"),
            rect,
            style,
            backing,
            defer,
        )
    }
}

fn required(raw: Raw) -> Result<Id> {
    Id::new(raw).ok_or(Error::Framework("AppKit object"))
}
fn main_thread() -> Main {
    Main::get().unwrap_or_else(|_| std::process::abort())
}

type Handler = Rc<dyn Delegate>;
type Content = Rc<dyn View>;
impl State for Handler {
    const NAME: &'static CStr = c"KestrelApplicationDelegate";
    const PARENT: &'static CStr = c"NSObject";
    const METHODS: &'static [Method] = &[
        Method(
            c"applicationDidFinishLaunching:",
            launched as *const (),
            c"v24@0:8@16",
        ),
        Method(
            c"applicationWillTerminate:",
            terminating as *const (),
            c"v24@0:8@16",
        ),
        Method(
            c"applicationShouldTerminateAfterLastWindowClosed:",
            quit as *const (),
            c"B24@0:8@16",
        ),
    ];
    fn cache() -> &'static OnceLock<Registration> {
        static CACHE: OnceLock<Registration> = OnceLock::new();
        &CACHE
    }
}
extern "C" fn launched(this: Id, _: Id, _: Raw) {
    callback(|| {
        let main = main_thread();
        if let Some(handler) = unsafe { state::<Handler>(this) } {
            handler.launched(&main)
        }
    })
}
extern "C" fn terminating(this: Id, _: Id, _: Raw) {
    callback(|| {
        let main = main_thread();
        if let Some(handler) = unsafe { state::<Handler>(this) } {
            if let Ok(cls) = class(c"NSApplication")
                && let Some(app) = Id::new(get(cls, c"sharedApplication"))
                && get(app, c"delegate") == this.as_ptr()
            {
                set(app, c"setDelegate:", ptr::null_mut());
            }
            handler.terminating(&main)
        }
    })
}
extern "C" fn quit(this: Id, _: Id, _: Raw) -> bool {
    callback(|| {
        let main = main_thread();
        unsafe { state::<Handler>(this) }.is_some_and(|handler| handler.quit_on_close(&main))
    })
}
pub struct Application(Owned<()>);
impl Application {
    pub fn new(_: &Main) -> Result<Self> {
        pool(|_| {
            let key = CfString::new("NSApplicationCrashOnExceptions")?;
            let yes = required(number(class(c"NSNumber")?, true))?;
            let values = required(dictionary(class(c"NSDictionary")?, yes, key.as_ptr()))?;
            let defaults = required(get(class(c"NSUserDefaults")?, c"standardUserDefaults"))?;
            set(defaults, c"registerDefaults:", values.as_ptr());
            let app = required(get(class(c"NSApplication")?, c"sharedApplication"))?;
            Ok(Self(super::Borrowed(app, PhantomData).retain()))
        })
    }
    pub fn run(&self, _: &Main, delegate: Rc<dyn Delegate>) -> Result<()> {
        pool(|_| {
            let app = self.0.0;
            if !get(app, c"delegate").is_null() {
                return Err(Error::Invalid("application delegate"));
            }
            let owner = instance(delegate)?;
            set(app, c"setDelegate:", owner.0.as_ptr());
            run_loop(app);
            set(app, c"setDelegate:", ptr::null_mut());
            Ok(())
        })
    }
}

impl State for Content {
    const NAME: &'static CStr = c"KestrelContentView";
    const PARENT: &'static CStr = c"NSView";
    const METHODS: &'static [Method] = &[
        Method(c"isFlipped", yes as *const (), c"B16@0:8"),
        Method(c"acceptsFirstResponder", yes as *const (), c"B16@0:8"),
        Method(
            c"drawRect:",
            draw as *const (),
            c"v48@0:8{CGRect={CGPoint=dd}{CGSize=dd}}16",
        ),
        Method(
            c"setFrameSize:",
            resize as *const (),
            c"v32@0:8{CGSize=dd}16",
        ),
        Method(
            c"viewDidChangeBackingProperties",
            properties as *const (),
            c"v16@0:8",
        ),
        Method(
            c"viewDidChangeEffectiveAppearance",
            properties as *const (),
            c"v16@0:8",
        ),
    ];
    fn cache() -> &'static OnceLock<Registration> {
        static CACHE: OnceLock<Registration> = OnceLock::new();
        &CACHE
    }
}
extern "C" fn yes(_: Id, _: Id) -> bool {
    callback(|| true)
}
fn parent(receiver: Id) -> Super {
    Super {
        receiver,
        super_class: class(Content::PARENT).unwrap_or_else(|_| std::process::abort()),
    }
}
extern "C" fn resize(this: Id, sel: Id, size: Size) {
    callback(|| {
        let main = main_thread();
        type Send = unsafe extern "C-unwind" fn(*mut Super, Id, Size);
        let send = unsafe { transmute::<Dispatch, Send>(objc_msgSendSuper) };
        unsafe { send(&mut parent(this), sel, size) };
        changed(this, &main)
    })
}
extern "C" fn properties(this: Id, sel: Id) {
    callback(|| {
        let main = main_thread();
        type Send = unsafe extern "C-unwind" fn(*mut Super, Id);
        let send = unsafe { transmute::<Dispatch, Send>(objc_msgSendSuper) };
        unsafe { send(&mut parent(this), sel) };
        changed(this, &main)
    })
}
fn dark(this: Id) -> Result<bool> {
    let light = unsafe { NSAppearanceNameAqua };
    let dark = unsafe { NSAppearanceNameDarkAqua };
    let first = required(object_arg(class(c"NSArray")?, c"arrayWithObject:", light))?;
    let names = required(object_arg(first, c"arrayByAddingObject:", dark))?;
    let appearance = required(get(this, c"effectiveAppearance"))?;
    let found = required(object_arg(
        appearance,
        c"bestMatchFromAppearancesWithNames:",
        names,
    ))?;
    Ok(query(found, c"isEqual:", dark))
}
fn changed(this: Id, main: &Main) {
    let Some(view) = (unsafe { state::<Content>(this) }) else {
        return;
    };
    let Some(window) = Id::new(get(this, c"window")) else {
        return;
    };
    let size = bounds(this).size;
    let factor = scale(window);
    if valid(size)
        && factor.is_finite()
        && factor > 0.0
        && let Ok(dark) = dark(this)
    {
        flag(this, c"setNeedsDisplay:", true);
        view.changed(main, size, factor, dark)
    }
}
fn valid(size: Size) -> bool {
    [size.width, size.height]
        .into_iter()
        .all(|n| n.is_finite() && n > 0.0)
}
fn intersection(a: Rect, b: Rect) -> Option<Rect> {
    for rect in [a, b] {
        if !valid(rect.size) || !rect.origin.x.is_finite() || !rect.origin.y.is_finite() {
            return None;
        }
    }
    let x = a.origin.x.max(b.origin.x);
    let y = a.origin.y.max(b.origin.y);
    let width = (a.origin.x + a.size.width).min(b.origin.x + b.size.width) - x;
    let height = (a.origin.y + a.size.height).min(b.origin.y + b.size.height) - y;
    let size = Size { width, height };
    valid(size).then_some(Rect {
        origin: Point { x, y },
        size,
    })
}
extern "C" fn draw(this: Id, _: Id, dirty: Rect) {
    callback(|| {
        let main = main_thread();
        let Some(view) = (unsafe { state::<Content>(this) }) else {
            return;
        };
        let frame = bounds(this);
        let Some(area) = intersection(frame, dirty) else {
            return;
        };
        let Ok(graphics) = class(c"NSGraphicsContext") else {
            return;
        };
        let Some(current) = Id::new(get(graphics, c"currentContext")) else {
            return;
        };
        let Some(ctx) = Id::new(get(current, c"CGContext")) else {
            return;
        };
        unsafe { Canvas::with_context(ctx, frame, |canvas| view.draw(&main, canvas, area)) }
    })
}

pub struct Window {
    window: Owned<()>,
    view: Owned<Content>,
}
impl Window {
    pub fn new(main: &Main, initial: Size, min: Size, view: Rc<dyn View>) -> Result<Self> {
        if !valid(initial)
            || !valid(min)
            || initial.width < min.width
            || initial.height < min.height
        {
            return Err(Error::Invalid("window size"));
        }
        pool(|_| {
            let _app = Application::new(main)?;
            let view = instance(view)?;
            let allocated = required(get(class(c"NSWindow")?, c"alloc"))?;
            let rect = Rect {
                origin: Point::default(),
                size: initial,
            };
            let id = required(initialize(
                allocated,
                rect,
                WINDOW_STYLE,
                BACKING_BUFFERED,
                true,
            ))?;
            let window = Owned(id, PhantomData);
            flag(id, c"setReleasedWhenClosed:", false);
            minimum(id, min);
            flag(view.0, c"setClipsToBounds:", true);
            flag(view.0, c"setWantsLayer:", true);
            policy(view.0, REDRAW_ON_DEMAND);
            set(id, c"setContentView:", view.0.as_ptr());
            if !query(id, c"makeFirstResponder:", view.0) {
                return Err(Error::Framework("makeFirstResponder"));
            }
            callback(|| changed(view.0, main));
            Ok(Self { window, view })
        })
    }
    pub fn show(&self, _: &Main) -> Result<()> {
        pool(|_| set(self.window.0, c"makeKeyAndOrderFront:", ptr::null_mut()));
        Ok(())
    }
    pub fn redraw(&self, _: &Main) {
        pool(|_| flag(self.view.0, c"setNeedsDisplay:", true))
    }
}
pub(super) mod control;
#[cfg(test)]
mod tests;
