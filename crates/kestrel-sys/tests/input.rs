use kestrel_sys::{Error, apple::*};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    mem::transmute,
    ptr::null_mut,
    rc::Rc,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

type Result<T> = std::result::Result<T, Error>;
type Raw = *mut c_void;
type Dispatch = unsafe extern "C-unwind" fn();

unsafe extern "C-unwind" {
    fn objc_msgSend();
    fn object_getClass(value: Raw) -> Raw;
    fn objc_getClass(name: *const c_char) -> Raw;
    fn objc_getProtocol(name: *const c_char) -> Raw;
    fn class_conformsToProtocol(cls: Raw, protocol: Raw) -> bool;
    fn sel_registerName(name: *const c_char) -> Raw;
    fn class_getInstanceMethod(cls: Raw, sel: Raw) -> Raw;
    fn method_setImplementation(method: Raw, imp: *const ()) -> *const ();
    fn CGEventCreateScrollWheelEvent2(
        source: Raw,
        units: u32,
        count: u32,
        y: i32,
        x: i32,
        z: i32,
    ) -> Raw;
    fn CGEventCreateMouseEvent(source: Raw, kind: u32, position: Point, button: u32) -> Raw;
    fn CGEventCreateKeyboardEvent(source: Raw, code: u16, down: bool) -> Raw;
    fn CGEventSetLocation(event: Raw, position: Point);
    fn CGEventSetFlags(event: Raw, flags: u64);
    fn CGEventSetIntegerValueField(event: Raw, field: u32, value: i64);
    fn CFRelease(value: Raw);
}

fn class(name: &CStr) -> Raw {
    let cls = unsafe { objc_getClass(name.as_ptr()) };
    assert!(!cls.is_null());
    cls
}
fn selector(name: &CStr) -> Raw {
    unsafe { sel_registerName(name.as_ptr()) }
}
fn get(receiver: Raw, name: &CStr) -> Raw {
    assert!(!receiver.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn object(receiver: Raw, name: &CStr, a0: Raw) -> Raw {
    assert!(!receiver.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), a0) }
}
fn send_ptr(receiver: Raw, name: &CStr, a0: Raw) {
    assert!(!receiver.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), a0) }
}
fn action(receiver: Raw, name: &CStr) {
    assert!(!receiver.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn unsigned(receiver: Raw, name: &CStr) -> usize {
    assert!(!receiver.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> usize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn range(receiver: Raw, name: &CStr) -> Range16 {
    assert!(!receiver.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Range16;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn has_marked_text(view: Raw) -> bool {
    assert!(!view.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(view, selector(c"hasMarkedText")) }
}
fn insert(view: Raw, value: Raw, replacement: Range16) {
    assert!(!view.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw, Range16) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            view,
            selector(c"insertText:replacementRange:"),
            value,
            replacement,
        )
    }
}
fn mark(view: Raw, value: Raw, selected: Range16, replacement: Range16) {
    assert!(!view.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw, Range16, Range16) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            view,
            selector(c"setMarkedText:selectedRange:replacementRange:"),
            value,
            selected,
            replacement,
        )
    }
}
fn index(view: Raw, screen: Point) -> usize {
    assert!(!view.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Point) -> usize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(view, selector(c"characterIndexForPoint:"), screen) }
}
fn substring(view: Raw, proposed: Range16, actual: *mut Range16) -> Raw {
    assert!(!view.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Range16, *mut Range16) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            view,
            selector(c"attributedSubstringForProposedRange:actualRange:"),
            proposed,
            actual,
        )
    }
}
fn first_rect(view: Raw, proposed: Range16, actual: *mut Range16) -> Rect {
    assert!(!view.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Range16, *mut Range16) -> Rect;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe {
        send(
            view,
            selector(c"firstRectForCharacterRange:actualRange:"),
            proposed,
            actual,
        )
    }
}
fn move_to(window: Raw, origin: Point) {
    assert!(!window.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Point) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(window, selector(c"setFrameOrigin:"), origin) }
}
fn location(event: Raw) -> Point {
    assert!(!event.is_null());
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Point;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(event, selector(c"locationInWindow")) }
}
fn string(units: &[u16]) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, *const u16, usize) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let value = unsafe {
        send(
            class(c"NSString"),
            selector(c"stringWithCharacters:length:"),
            units.as_ptr(),
            units.len(),
        )
    };
    assert!(!value.is_null());
    value
}
fn text(s: &str) -> Raw {
    string(&s.encode_utf16().collect::<Vec<_>>())
}
fn key(kind: usize, characters: &str, repeat: bool) -> Raw {
    type Send = unsafe extern "C-unwind" fn(
        Raw,
        Raw,
        usize,
        Point,
        usize,
        f64,
        isize,
        Raw,
        Raw,
        Raw,
        bool,
        u16,
    ) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let event = unsafe {
        send(
            class(c"NSEvent"),
            selector(
                c"keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:charactersIgnoringModifiers:isARepeat:keyCode:",
            ),
            kind,
            AT,
            SHIFT,
            0.,
            0,
            null_mut(),
            text(characters),
            text("a"),
            repeat,
            7,
        )
    };
    assert!(!event.is_null());
    event
}
fn mouse(kind: usize) -> Raw {
    type Send = unsafe extern "C-unwind" fn(
        Raw,
        Raw,
        usize,
        Point,
        usize,
        f64,
        isize,
        Raw,
        isize,
        isize,
        f32,
    ) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let event = unsafe {
        send(
            class(c"NSEvent"),
            selector(
                c"mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:clickCount:pressure:",
            ),
            kind,
            AT,
            SHIFT,
            0.,
            0,
            null_mut(),
            1,
            2,
            0.,
        )
    };
    assert!(!event.is_null());
    event
}
fn from_graphics(source: Raw) -> Raw {
    assert!(!source.is_null());
    unsafe { CGEventSetLocation(source, AT) };
    unsafe { CGEventSetFlags(source, SHIFT as u64) };
    let event = object(class(c"NSEvent"), c"eventWithCGEvent:", source);
    unsafe { CFRelease(source) };
    assert!(!event.is_null());
    event
}
fn observe(cls: Raw, name: &CStr, imp: *const (), run: impl FnOnce()) {
    let method = unsafe { class_getInstanceMethod(cls, selector(name)) };
    assert!(!method.is_null());
    let previous = unsafe { method_setImplementation(method, imp) };
    run();
    unsafe { method_setImplementation(method, previous) };
}

const CONTENT: Size = Size {
    width: 400.,
    height: 300.,
};
const AT: Point = Point { x: 10., y: 20. };
const SHIFT: usize = 1 << 17;
const SCROLL_PHASE: u32 = 99;
const SOURCE_PROCESS: u32 = 41;
const AUTOREPEAT: u32 = 8;
const LETTER: u16 = 0;
const RETURN: u16 = 36;
const MOMENTUM_PHASE: u32 = 123;
const ZERO: Range16 = Range16 {
    location: 0,
    length: 0,
};
const NONE: Range16 = Range16 {
    location: NS_NOT_FOUND,
    length: 0,
};
const ONE: Range16 = Range16 {
    location: 0,
    length: 1,
};
const OVERFLOW: Range16 = Range16 {
    location: usize::MAX,
    length: 1,
};

struct Probe {
    events: RefCell<Vec<NativeEvent>>,
    requests: RefCell<Vec<InputRequest>>,
    route: Cell<Disposition>,
    by_hand: Cell<bool>,
    nested: Cell<Raw>,
    state: RefCell<usize>,
    reply: Cell<Option<InputReply>>,
}
impl View for Probe {
    fn draw(&self, _: &Main, _: &mut Canvas<'_>, _: Rect) {}
    fn changed(&self, _: &Main, _: Size, _: f64, _: bool) {}
    fn event(&self, _: &Main, event: NativeEvent, by_hand: bool) -> Disposition {
        *self.state.borrow_mut() += 1;
        self.by_hand.set(by_hand);
        self.events.borrow_mut().push(event);
        self.route.get()
    }
    fn input(&self, _: &Main, r: InputRequest) -> Result<InputReply> {
        *self.state.borrow_mut() += 1;
        self.requests.borrow_mut().push(r.clone());
        if matches!(r, InputRequest::Command { .. }) {
            let nested = self.nested.replace(null_mut());
            if !nested.is_null() {
                send_ptr(nested, c"doCommandBySelector:", selector(c"insertNewline:"));
            }
        }
        if let Some(reply) = self.reply.take() {
            return Ok(reply);
        }
        match r {
            InputRequest::Substring(ONE) => Ok(InputReply::Substring {
                text: "가".into(),
                actual: ONE,
            }),
            InputRequest::FirstRect(ONE) => Ok(InputReply::FirstRect {
                screen: Rect {
                    origin: Point { x: 1., y: 2. },
                    size: Size::default(),
                },
                actual: ONE,
            }),
            _ => Err(Error::Invalid("probe")),
        }
    }
}

fn protocol_and_context(view: Raw) {
    let proto = unsafe { objc_getProtocol(c"NSTextInputClient".as_ptr()) };
    assert!(!proto.is_null());
    for name in [c"NSTextView", c"KestrelContentView"] {
        assert!(unsafe { class_conformsToProtocol(class(name), proto) });
    }
    assert!(!get(view, c"inputContext").is_null());
}
fn marked_and_queries(view: Raw, p: &Probe) {
    p.requests.borrow_mut().clear();
    mark(view, text("한"), ONE, NONE);
    mark(view, text("한"), OVERFLOW, NONE);
    action(view, c"unmarkText");
    assert_eq!(range(view, c"selectedRange"), NONE);
    assert_eq!(range(view, c"markedRange"), NONE);
    assert!(!has_marked_text(view));
    assert_eq!(index(view, Point::default()), NS_NOT_FOUND);
    assert_eq!(index(view, Point { x: f64::NAN, y: 0. }), NS_NOT_FOUND);
    assert!(
        *p.requests.borrow()
            == vec![
                InputRequest::SetMarked {
                    text: "한".into(),
                    selected: ONE,
                    replacement: NONE
                },
                InputRequest::Unmark,
                InputRequest::SelectedRange,
                InputRequest::MarkedRange,
                InputRequest::HasMarkedText,
                InputRequest::CharacterIndex(Point::default())
            ]
    );
}
fn plain_and_attributed(view: Raw, p: &Probe) {
    let input = text("한글");
    let attributed = object(
        get(class(c"NSAttributedString"), c"alloc"),
        c"initWithString:",
        input,
    );
    p.requests.borrow_mut().clear();
    for value in [input, attributed] {
        insert(view, value, NONE);
    }
    action(attributed, c"release");
    assert!(
        *p.requests.borrow()
            == vec![
                InputRequest::Insert {
                    text: "한글".into(),
                    replacement: NONE
                };
                2
            ]
    );
}
fn limits_and_actual_range(view: Raw, p: &Probe) {
    p.requests.borrow_mut().clear();
    insert(view, text(&"a".repeat(65536)), NONE);
    assert_eq!(p.requests.borrow().len(), 1);
    for invalid in [
        text(&"a".repeat(65537)),
        text(&"가".repeat(21846)),
        get(class(c"NSArray"), c"array"),
        string(&[0xd800]),
    ] {
        assert!(!invalid.is_null());
        insert(view, invalid, NONE);
    }
    insert(view, text("a"), OVERFLOW);
    assert_eq!(p.requests.borrow().len(), 1);
    let mut out = ZERO;
    for slot in [null_mut(), &mut out as *mut Range16] {
        let result = substring(view, ONE, slot);
        assert_eq!(unsigned(get(result, c"string"), c"length"), 1);
        if !slot.is_null() {
            assert_eq!(out, ONE);
        }
        assert!(substring(view, ZERO, slot).is_null());
        if !slot.is_null() {
            assert_eq!(out, NONE);
        }
        assert_eq!(first_rect(view, ONE, slot).origin.x, 1.);
        if !slot.is_null() {
            assert_eq!(out, ONE);
        }
        assert_eq!(first_rect(view, ZERO, slot), Rect::default());
        if !slot.is_null() {
            assert_eq!(out, NONE);
        }
    }
    assert_eq!(
        unsigned(get(view, c"validAttributesForMarkedText"), c"count"),
        0
    );
}
fn reply_checks(view: Raw, p: &Probe) {
    let reply = |r| p.reply.set(Some(r));
    reply(InputReply::SelectedRange(ONE));
    assert_eq!(range(view, c"selectedRange"), ONE);
    reply(InputReply::MarkedRange(ONE));
    assert_eq!(range(view, c"markedRange"), ONE);
    reply(InputReply::MarkedRange(ONE));
    assert_eq!(range(view, c"selectedRange"), NONE);
    reply(InputReply::SelectedRange(OVERFLOW));
    assert_eq!(range(view, c"selectedRange"), NONE);
    reply(InputReply::MarkedRange(OVERFLOW));
    assert_eq!(range(view, c"markedRange"), NONE);
    reply(InputReply::HasMarkedText(true));
    assert!(has_marked_text(view));
    reply(InputReply::CharacterIndex(7));
    assert_eq!(index(view, Point::default()), 7);
    for (len, actual, valid) in [
        (65536, ONE, true),
        (65537, ONE, false),
        (1, OVERFLOW, false),
    ] {
        let mut out = ZERO;
        reply(InputReply::Substring {
            text: "a".repeat(len),
            actual,
        });
        let value = substring(view, ONE, &mut out);
        assert_eq!(!value.is_null(), valid);
        assert_eq!(out, if valid { ONE } else { NONE });
        if valid {
            assert_eq!(unsigned(get(value, c"string"), c"length"), len);
        }
    }
    for (height, actual) in [(f64::NAN, ONE), (1., OVERFLOW)] {
        let mut out = ZERO;
        let screen = Rect {
            origin: Point::default(),
            size: Size { width: 1., height },
        };
        reply(InputReply::FirstRect { screen, actual });
        assert_eq!(first_rect(view, ONE, &mut out), Rect::default());
        assert_eq!(out, NONE);
    }
}
fn selector_limit(view: Raw, p: &Probe) {
    p.requests.borrow_mut().clear();
    for len in [256, 257] {
        let name =
            std::ffi::CString::new("a".repeat(len)).unwrap_or_else(|_| std::process::abort());
        send_ptr(view, c"doCommandBySelector:", selector(&name));
    }
    let name = "a".repeat(256);
    let by_hand = false;
    assert!(*p.requests.borrow() == vec![InputRequest::Command { name, by_hand }]);
}
fn round_trip(w: &Window, m: &Main) -> Result<()> {
    let r = Rect {
        origin: Point { x: 23., y: 34. },
        size: Size::default(),
    };
    assert_eq!(w.from_screen(m, w.to_screen(m, r)?.origin)?, r.origin);
    let bad = Point {
        x: f64::INFINITY,
        y: 0.,
    };
    assert!(matches!(w.from_screen(m, bad), Err(Error::Invalid(_))));
    assert!(matches!(
        w.to_screen(m, Rect { origin: bad, ..r }),
        Err(Error::Invalid(_))
    ));
    w.sync_input(m, true)?;
    w.sync_input(m, false)
}

static MOVES: AtomicUsize = AtomicUsize::new(0);
static FORWARDS: AtomicUsize = AtomicUsize::new(0);
extern "C" fn invalidated(_: Raw, _: Raw) {
    MOVES.fetch_add(1, Relaxed);
}
extern "C" fn forwarded(_: Raw, _: Raw, _: Raw) {
    FORWARDS.fetch_add(1, Relaxed);
}

fn synthetic_events(view: Raw, p: &Probe) {
    let copied = |name: &CStr, event: Raw| {
        send_ptr(view, name, event);
        p.events.borrow_mut().pop()
    };
    for (kind, name) in [(10, c"keyDown:"), (11, c"keyUp:"), (12, c"flagsChanged:")] {
        let expected = if kind == 12 {
            NativeEvent::FlagsChanged {
                code: 7,
                modifiers: SHIFT,
            }
        } else {
            NativeEvent::Key {
                down: kind == 10,
                code: 7,
                characters: "A".into(),
                unmodified: "a".into(),
                repeat: kind == 10,
                modifiers: SHIFT,
            }
        };
        assert!(copied(name, key(kind, "A", kind == 10)) == Some(expected));
    }
    for (kind, name, action) in [
        (1, c"mouseDown:", ButtonAction::Down),
        (7, c"rightMouseDragged:", ButtonAction::Drag),
        (26, c"otherMouseUp:", ButtonAction::Up),
    ] {
        let expected = NativeEvent::Button {
            action,
            position: Point {
                x: AT.x,
                y: CONTENT.height - AT.y,
            },
            button: 0,
            clicks: 2,
            modifiers: SHIFT,
        };
        assert!(copied(name, mouse(kind)) == Some(expected));
    }
    for (name, kind, process, by_hand) in [
        (c"mouseDown:", 1, 0, true),
        (c"mouseUp:", 2, 0, true),
        (c"mouseDown:", 1, 1, false),
        (c"mouseUp:", 2, 4321, false),
        (c"mouseDragged:", 6, 0, false),
        (c"rightMouseDown:", 3, 0, false),
    ] {
        let source = unsafe { CGEventCreateMouseEvent(null_mut(), kind, AT, 0) };
        assert!(!source.is_null());
        unsafe { CGEventSetIntegerValueField(source, SOURCE_PROCESS, process) };
        assert!(copied(name, from_graphics(source)).is_some());
        assert_eq!(p.by_hand.replace(!by_hand), by_hand, "{name:?} {process}");
    }
    let other = from_graphics(unsafe { CGEventCreateMouseEvent(null_mut(), 25, AT, 3) });
    assert!(matches!(
        copied(c"otherMouseDown:", other),
        Some(NativeEvent::Button {
            action: ButtonAction::Down,
            button: 3,
            ..
        })
    ));
    let source = unsafe { CGEventCreateScrollWheelEvent2(null_mut(), 0, 2, 5, -3, 0) };
    assert!(!source.is_null());
    for (field, value) in [(SCROLL_PHASE, 2), (MOMENTUM_PHASE, 3)] {
        unsafe { CGEventSetIntegerValueField(source, field, value) };
    }
    let wheel = from_graphics(source);
    let expected = NativeEvent::Scroll {
        position: Point {
            x: AT.x,
            y: CONTENT.height - location(wheel).y,
        },
        dx: -3.,
        dy: 5.,
        precise: true,
        phase: 4,
        momentum: 8,
        modifiers: SHIFT,
    };
    assert!(copied(c"scrollWheel:", wheel) == Some(expected));
    observe(class(c"NSView"), c"keyUp:", forwarded as *const (), || {
        for (route, n) in [
            (Disposition::Consume, 0),
            (Disposition::Interpret, 1),
            (Disposition::Forward, 2),
        ] {
            p.route.set(route);
            send_ptr(view, c"keyUp:", key(11, "A", false));
            assert_eq!(FORWARDS.load(Relaxed), n);
        }
    });
}
fn reentrant_interpret(view: Raw, p: &Probe) {
    p.requests.borrow_mut().clear();
    p.route.set(Disposition::Interpret);
    let before = *p.state.borrow();
    send_ptr(view, c"keyDown:", key(10, "a", false));
    assert!(*p.state.borrow() > before + 1);
    assert!(!p.requests.borrow().is_empty());
}
fn interpreted_return(view: Raw, p: &Probe) {
    let commands = |code: u16, process: i64, held: bool, nested: Raw| {
        let source = unsafe { CGEventCreateKeyboardEvent(null_mut(), code, true) };
        assert!(!source.is_null());
        for (field, value) in [(SOURCE_PROCESS, process), (AUTOREPEAT, i64::from(held))] {
            unsafe { CGEventSetIntegerValueField(source, field, value) };
        }
        p.requests.borrow_mut().clear();
        p.nested.set(nested);
        send_ptr(view, c"keyDown:", from_graphics(source));
        send_ptr(view, c"doCommandBySelector:", selector(c"insertNewline:"));
        let sent = p.requests.borrow();
        let commands = sent.iter().filter_map(|request| match request {
            InputRequest::Command { by_hand, .. } => Some(*by_hand),
            _ => None,
        });
        commands.collect::<Vec<_>>()
    };
    action(get(view, c"inputContext"), c"activate");
    assert_eq!(commands(RETURN, 0, false, null_mut()), [true, false]);
    assert_eq!(commands(RETURN, 0, true, null_mut()), [false, false]);
    assert_eq!(commands(RETURN, 4321, false, null_mut()), [false, false]);
    assert_eq!(commands(RETURN, 0, false, view), [true, false, false]);
    assert_eq!(commands(LETTER, 0, false, null_mut()), [false]);
}
fn key_window_changes(window: Raw, p: &Probe) {
    p.events.borrow_mut().clear();
    action(window, c"becomeKeyWindow");
    action(window, c"resignKeyWindow");
    let expected = [true, false].map(NativeEvent::Focus);
    assert!(p.events.borrow()[..] == expected);
}
fn move_and_close(window: Raw, view: Raw) {
    assert_eq!(get(window, c"delegate"), view);
    observe(
        class(c"NSTextInputContext"),
        c"invalidateCharacterCoordinates",
        invalidated as *const (),
        || {
            move_to(window, Point { x: 77., y: 89. });
            assert!(MOVES.load(Relaxed) > 0);
        },
    );
    action(window, c"close");
    assert!(get(window, c"delegate").is_null());
}

fn main() -> Result<()> {
    pool(|_| {
        let m = Main::get()?;
        let p = Rc::new(Probe {
            events: RefCell::new(vec![]),
            requests: RefCell::new(vec![]),
            route: Cell::new(Disposition::Consume),
            by_hand: Cell::new(false),
            nested: Cell::new(null_mut()),
            state: RefCell::new(0),
            reply: Cell::new(None),
        });
        let w = Window::new(&m, CONTENT, CONTENT, p.clone())?;
        let windows = get(
            get(class(c"NSApplication"), c"sharedApplication"),
            c"windows",
        );
        let enumerator = get(windows, c"objectEnumerator");
        let window = loop {
            let candidate = get(enumerator, c"nextObject");
            assert!(!candidate.is_null());
            let view = get(candidate, c"contentView");
            if !view.is_null() && unsafe { object_getClass(view) } == class(c"KestrelContentView") {
                break candidate;
            }
        };
        let view = get(window, c"contentView");
        protocol_and_context(view);
        marked_and_queries(view, &p);
        plain_and_attributed(view, &p);
        limits_and_actual_range(view, &p);
        reply_checks(view, &p);
        selector_limit(view, &p);
        round_trip(&w, &m)?;
        synthetic_events(view, &p);
        reentrant_interpret(view, &p);
        interpreted_return(view, &p);
        key_window_changes(window, &p);
        move_and_close(window, view);
        Ok(())
    })
}
