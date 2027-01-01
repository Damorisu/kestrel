use super::{
    Borrowed, CfString, Id, Main, NS_NOT_FOUND, Point, Range16, Raw, Rect, Window,
    app::{Content, action, get, main_thread, object_arg, parent, query, required, scalar, set},
    cf::{CfRef, CfStringTag},
    class::state,
    message::*,
    pool,
    queue::callback,
};
use crate::{Error, Result};
use std::{
    cell::Cell,
    ffi::{CStr, c_char},
    marker::PhantomData,
    mem::transmute,
    ptr,
};

pub(super) const LEFT_MOUSE_DOWN: usize = 1;
pub(super) const LEFT_MOUSE_UP: usize = 2;
pub(super) const RIGHT_MOUSE_DOWN: usize = 3;
pub(super) const RIGHT_MOUSE_UP: usize = 4;
pub(super) const LEFT_MOUSE_DRAGGED: usize = 6;
pub(super) const RIGHT_MOUSE_DRAGGED: usize = 7;
pub(super) const KEY_DOWN: usize = 10;
pub(super) const KEY_UP: usize = 11;
pub(super) const FLAGS_CHANGED: usize = 12;
pub(super) const SCROLL_WHEEL: usize = 22;
pub(super) const OTHER_MOUSE_DOWN: usize = 25;
pub(super) const OTHER_MOUSE_UP: usize = 26;
pub(super) const OTHER_MOUSE_DRAGGED: usize = 27;

const LIMIT: usize = 64 * 1024;
const SOURCE_PROCESS: u32 = 41;
const MISSING: Range16 = Range16 {
    location: NS_NOT_FOUND,
    length: 0,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    Consume,
    Interpret,
    Forward,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Down,
    Drag,
    Up,
}
#[derive(Clone, PartialEq)]
pub enum NativeEvent {
    Focus(bool),
    Key {
        down: bool,
        code: u16,
        characters: String,
        unmodified: String,
        repeat: bool,
        modifiers: usize,
    },
    FlagsChanged {
        code: u16,
        modifiers: usize,
    },
    Button {
        action: ButtonAction,
        position: Point,
        button: isize,
        clicks: isize,
        modifiers: usize,
    },
    Scroll {
        position: Point,
        dx: f64,
        dy: f64,
        precise: bool,
        phase: usize,
        momentum: usize,
        modifiers: usize,
    },
}
#[derive(Clone, PartialEq)]
pub enum InputRequest {
    Insert {
        text: String,
        replacement: Range16,
    },
    Command {
        name: String,
        by_hand: bool,
    },
    SetMarked {
        text: String,
        selected: Range16,
        replacement: Range16,
    },
    Unmark,
    SelectedRange,
    MarkedRange,
    HasMarkedText,
    Substring(Range16),
    ValidAttributes,
    FirstRect(Range16),
    CharacterIndex(Point),
}
#[derive(Clone, PartialEq)]
pub enum InputReply {
    None,
    SelectedRange(Range16),
    MarkedRange(Range16),
    HasMarkedText(bool),
    Substring { text: String, actual: Range16 },
    FirstRect { screen: Rect, actual: Range16 },
    CharacterIndex(usize),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Route {
    Key,
    Menu,
}

thread_local! {
    static PRESSED: Cell<Option<Route>> = const { Cell::new(None) };
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventGetIntegerValueField(event: Raw, field: u32) -> i64;
}
unsafe extern "C-unwind" {
    fn objc_autorelease(object: Id) -> Id;
    fn sel_getName(sel: Id) -> *const c_char;
}
pub(super) fn unsigned(receiver: Id, name: &'static CStr) -> usize {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> usize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
pub(super) fn integer(receiver: Id, name: &'static CStr) -> isize {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> isize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
pub(super) fn boolean(receiver: Id, name: &'static CStr) -> bool {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn key_code(event: Id) -> u16 {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> u16;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(event, selector(c"keyCode")) }
}
pub(super) fn location(receiver: Id, name: &'static CStr) -> Point {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> Point;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
pub(super) fn view_point(view: Id, p: Point) -> Result<Point> {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Point, Raw) -> Point;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let p = point(p)?;
    point(unsafe {
        send(
            view,
            selector(c"convertPoint:fromView:"),
            p,
            ptr::null_mut(),
        )
    })
}
fn window_point(window: Id, p: Point) -> Point {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Point) -> Point;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(window, selector(c"convertPointFromScreen:"), p) }
}
fn window_rect(view: Id, r: Rect) -> Rect {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Rect, Raw) -> Rect;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(view, selector(c"convertRect:toView:"), r, ptr::null_mut()) }
}
fn screen_rect(window: Id, r: Rect) -> Rect {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Rect) -> Rect;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(window, selector(c"convertRectToScreen:"), r) }
}

fn point(p: Point) -> Result<Point> {
    if p.x.is_finite() && p.y.is_finite() {
        Ok(p)
    } else {
        Err(Error::Invalid("point"))
    }
}
fn rect(r: Rect) -> Result<Rect> {
    point(r.origin)?;
    if r.size.width.is_finite() && r.size.height.is_finite() {
        Ok(r)
    } else {
        Err(Error::Invalid("rect"))
    }
}
fn range(r: Range16) -> Result<Range16> {
    r.location
        .checked_add(r.length)
        .ok_or(Error::Invalid("range"))?;
    Ok(r)
}
fn sync(view: Id, discard: bool) -> Result<()> {
    let context = required(get(view, c"inputContext"))?;
    action(
        context,
        if discard {
            c"discardMarkedText"
        } else {
            c"invalidateCharacterCoordinates"
        },
    );
    Ok(())
}
impl Window {
    pub fn to_screen(&self, _: &Main, r: Rect) -> Result<Rect> {
        pool(|_| {
            let local = rect(window_rect(self.view.0, rect(r)?))?;
            rect(screen_rect(self.window.0, local))
        })
    }
    pub fn from_screen(&self, _: &Main, p: Point) -> Result<Point> {
        pool(|_| view_point(self.view.0, window_point(self.window.0, point(p)?)))
    }
    pub fn sync_input(&self, _: &Main, discard: bool) -> Result<()> {
        pool(|_| sync(self.view.0, discard))
    }
}
pub(super) extern "C" fn closing(this: Id, _: Id, _: Raw) {
    callback(|| {
        let _main = main_thread();
        if let Some(window) = Id::new(get(this, c"window")) {
            set(window, c"setDelegate:", ptr::null_mut());
        }
    })
}
fn focus(this: Id, active: bool) {
    callback(|| {
        let main = main_thread();
        let _owner = Borrowed::<Content>(this, PhantomData).retain();
        if let Some(view) = content(this, &main) {
            view.event(&main, NativeEvent::Focus(active), false);
        }
    })
}
pub(super) extern "C" fn became_key(this: Id, _: Id, _: Raw) {
    focus(this, true)
}
pub(super) extern "C" fn resigned_key(this: Id, _: Id, _: Raw) {
    focus(this, false)
}
pub(super) extern "C" fn moved(this: Id, _: Id, _: Raw) {
    callback(|| {
        let _main = main_thread();
        let _ = sync(this, false);
    })
}

fn while_pressed<R>(route: Route, by_hand: bool, answer: impl FnOnce() -> R) -> R {
    PRESSED.set(by_hand.then_some(route));
    let answered = answer();
    PRESSED.set(None);
    answered
}
pub(super) fn take_press(route: Route) -> bool {
    let pressed = PRESSED.get() == Some(route);
    if pressed {
        PRESSED.set(None);
    }
    pressed
}
fn is_by_hand(event: Id, kind: usize) -> bool {
    let pressed = match kind {
        KEY_DOWN => !boolean(event, c"isARepeat"),
        LEFT_MOUSE_DOWN | LEFT_MOUSE_UP => true,
        _ => false,
    };
    let source = Id::new(if pressed {
        get(event, c"CGEvent")
    } else {
        ptr::null_mut()
    });
    let process =
        |source: Id| unsafe { CGEventGetIntegerValueField(source.as_ptr(), SOURCE_PROCESS) };
    source.map(process) == Some(0)
}
fn plain(raw: Raw) -> Result<String> {
    let mut object = required(raw)?;
    if query(object, c"isKindOfClass:", class(c"NSAttributedString")?) {
        object = required(get(object, c"string"))?;
    }
    if !query(object, c"isKindOfClass:", class(c"NSString")?) {
        return Err(Error::Invalid("input type"));
    }
    let string = unsafe { CfRef::<CfStringTag>::from_get(object.as_ptr(), "NSString") }?;
    string.to_utf8(LIMIT)
}
fn copy_event(view: Id, e: Id, kind: usize) -> Result<Option<NativeEvent>> {
    let modifiers = unsigned(e, c"modifierFlags");
    let button = |action| {
        Ok::<_, Error>(NativeEvent::Button {
            action,
            position: view_point(view, location(e, c"locationInWindow"))?,
            button: integer(e, c"buttonNumber"),
            clicks: integer(e, c"clickCount"),
            modifiers,
        })
    };
    Ok(Some(match kind {
        KEY_DOWN | KEY_UP => NativeEvent::Key {
            down: kind == KEY_DOWN,
            code: key_code(e),
            characters: plain(get(e, c"characters"))?,
            unmodified: plain(get(e, c"charactersIgnoringModifiers"))?,
            repeat: boolean(e, c"isARepeat"),
            modifiers,
        },
        FLAGS_CHANGED => NativeEvent::FlagsChanged {
            code: key_code(e),
            modifiers,
        },
        LEFT_MOUSE_DOWN | RIGHT_MOUSE_DOWN | OTHER_MOUSE_DOWN => button(ButtonAction::Down)?,
        LEFT_MOUSE_UP | RIGHT_MOUSE_UP | OTHER_MOUSE_UP => button(ButtonAction::Up)?,
        LEFT_MOUSE_DRAGGED | RIGHT_MOUSE_DRAGGED | OTHER_MOUSE_DRAGGED => {
            button(ButtonAction::Drag)?
        }
        SCROLL_WHEEL => {
            let dx = scalar(e, c"scrollingDeltaX");
            let dy = scalar(e, c"scrollingDeltaY");
            point(Point { x: dx, y: dy })?;
            NativeEvent::Scroll {
                position: view_point(view, location(e, c"locationInWindow"))?,
                dx,
                dy,
                precise: boolean(e, c"hasPreciseScrollingDeltas"),
                phase: unsigned(e, c"phase"),
                momentum: unsigned(e, c"momentumPhase"),
                modifiers,
            }
        }
        _ => return Ok(None),
    }))
}
pub(super) fn content(this: Id, _: &Main) -> Option<Content> {
    unsafe { state::<Content>(this) }
}
pub(super) extern "C" fn event(this: Id, sel: Id, raw: Raw) {
    callback(|| {
        let main = main_thread();
        let Some(e) = Id::new(raw) else { return };
        let _owner = Borrowed::<Content>(this, PhantomData).retain();
        let kind = unsigned(e, c"type");
        let by_hand = is_by_hand(e, kind);
        if let Some(view) = content(this, &main) {
            match copy_event(this, e, kind) {
                Err(_) => return,
                Ok(Some(value)) => match view.event(&main, value, by_hand) {
                    Disposition::Consume => return,
                    Disposition::Interpret if kind == KEY_DOWN && sel == selector(c"keyDown:") => {
                        if let Ok(array) = class(c"NSArray")
                            .and_then(|cls| required(object_arg(cls, c"arrayWithObject:", e)))
                        {
                            let interpret = || set(this, c"interpretKeyEvents:", array.as_ptr());
                            return while_pressed(Route::Key, by_hand, interpret);
                        }
                    }
                    _ => {}
                },
                Ok(None) => {}
            }
        }
        type Send = unsafe extern "C-unwind" fn(*mut Super, Id, Id);
        let send = unsafe { transmute::<Dispatch, Send>(objc_msgSendSuper) };
        unsafe { send(&mut parent(this), sel, e) }
    })
}

pub(super) extern "C" fn equivalent(_: Id, _: Id, raw: Raw) -> bool {
    callback(|| {
        let _main = main_thread();
        let app = class(c"NSApplication").map(|cls| get(cls, c"sharedApplication"));
        let app = app.ok().and_then(Id::new);
        let menu = app.and_then(|app| Id::new(get(app, c"mainMenu")));
        let Some((menu, e)) = menu.zip(Id::new(raw)) else {
            return false;
        };
        let by_hand = is_by_hand(e, unsigned(e, c"type"));
        while_pressed(Route::Menu, by_hand, || {
            query(menu, c"performKeyEquivalent:", e)
        })
    })
}

fn request(this: Id, build: impl FnOnce() -> Result<InputRequest>) -> InputReply {
    let main = main_thread();
    let Some(view) = content(this, &main) else {
        return InputReply::None;
    };
    build()
        .and_then(|r| view.input(&main, r))
        .unwrap_or(InputReply::None)
}
pub(super) extern "C" fn insert(this: Id, _: Id, text: Raw, replacement: Range16) {
    callback(|| {
        request(this, || {
            Ok(InputRequest::Insert {
                text: plain(text)?,
                replacement: range(replacement)?,
            })
        });
    })
}
pub(super) extern "C" fn mark(this: Id, _: Id, text: Raw, selected: Range16, replacement: Range16) {
    callback(|| {
        request(this, || {
            Ok(InputRequest::SetMarked {
                text: plain(text)?,
                selected: range(selected)?,
                replacement: range(replacement)?,
            })
        });
    })
}
pub(super) extern "C" fn command(this: Id, _: Id, sel: Raw) {
    callback(|| {
        let by_hand = take_press(Route::Key);
        request(this, || {
            let name = unsafe { sel_getName(required(sel)?) };
            if name.is_null() {
                return Err(Error::Invalid("selector"));
            }
            let bytes = unsafe { CStr::from_ptr(name) }.to_bytes();
            if bytes.len() > 256 {
                return Err(Error::Limit("selector"));
            }
            let name = std::str::from_utf8(bytes).map_err(|_| Error::Invalid("selector"))?;
            Ok(InputRequest::Command {
                name: name.to_owned(),
                by_hand,
            })
        });
    })
}
pub(super) extern "C" fn unmark(this: Id, _: Id) {
    callback(|| {
        request(this, || Ok(InputRequest::Unmark));
    })
}
pub(super) extern "C" fn selected(this: Id, _: Id) -> Range16 {
    callback(|| match request(this, || Ok(InputRequest::SelectedRange)) {
        InputReply::SelectedRange(r) => range(r).unwrap_or(MISSING),
        _ => MISSING,
    })
}
pub(super) extern "C" fn marked(this: Id, _: Id) -> Range16 {
    callback(|| match request(this, || Ok(InputRequest::MarkedRange)) {
        InputReply::MarkedRange(r) => range(r).unwrap_or(MISSING),
        _ => MISSING,
    })
}
pub(super) extern "C" fn has_marked(this: Id, _: Id) -> bool {
    callback(|| {
        matches!(
            request(this, || Ok(InputRequest::HasMarkedText)),
            InputReply::HasMarkedText(true)
        )
    })
}
pub(super) extern "C" fn attributes(this: Id, _: Id) -> Raw {
    return_object(callback(|| {
        request(this, || Ok(InputRequest::ValidAttributes));
        class(c"NSArray")
            .map(|cls| get(cls, c"new"))
            .unwrap_or(ptr::null_mut())
    }))
}
pub(super) fn return_object(raw: Raw) -> Raw {
    let Some(object) = Id::new(raw) else {
        return ptr::null_mut();
    };
    unsafe { objc_autorelease(object) }.as_ptr()
}
pub(super) extern "C" fn index(this: Id, _: Id, p: Point) -> usize {
    callback(
        || match request(this, || Ok(InputRequest::CharacterIndex(point(p)?))) {
            InputReply::CharacterIndex(i) => i,
            _ => NS_NOT_FOUND,
        },
    )
}
fn attributed(text: &str) -> Result<Id> {
    if text.len() > LIMIT {
        return Err(Error::Limit("substring"));
    }
    let string = CfString::new(text)?;
    let allocated = required(get(class(c"NSAttributedString")?, c"alloc"))?;
    let value = required(object_arg(allocated, c"initWithString:", string.as_ptr()))?;
    Ok(value)
}
fn output<T: Default>(out: *mut Range16, result: Option<(T, Range16)>) -> T {
    let (value, actual) = result.unwrap_or_else(|| (T::default(), MISSING));
    if !out.is_null() {
        unsafe { out.write(actual) }
    }
    value
}
pub(super) extern "C" fn substring(this: Id, _: Id, r: Range16, out: *mut Range16) -> Raw {
    return_object(callback(|| {
        let result = match request(this, || Ok(InputRequest::Substring(range(r)?))) {
            InputReply::Substring { text, actual } if range(actual).is_ok() => {
                attributed(&text).ok().map(|v| (v.as_ptr(), actual))
            }
            _ => None,
        };
        output(out, result)
    }))
}
pub(super) extern "C" fn first_rect(this: Id, _: Id, r: Range16, out: *mut Range16) -> Rect {
    callback(|| {
        let result = match request(this, || Ok(InputRequest::FirstRect(range(r)?))) {
            InputReply::FirstRect { screen, actual }
                if range(actual).is_ok() && rect(screen).is_ok() =>
            {
                Some((screen, actual))
            }
            _ => None,
        };
        output(out, result)
    })
}
#[test]
fn invalid_geometry_and_range() {
    assert!(matches!(
        point(Point { x: f64::NAN, y: 0. }),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        range(Range16 {
            location: usize::MAX,
            length: 1
        }),
        Err(Error::Invalid(_))
    ));
}

#[test]
fn a_press_serves_one_command_on_its_own_route() {
    let taken = while_pressed(Route::Key, true, || {
        [Route::Menu, Route::Key, Route::Key].map(take_press)
    });
    assert_eq!(taken, [false, true, false]);
    let after_another = while_pressed(Route::Menu, true, || {
        while_pressed(Route::Key, false, || ());
        take_press(Route::Menu)
    });
    assert!(!after_another);
    while_pressed(Route::Key, true, || ());
    assert!(!take_press(Route::Key));
}
