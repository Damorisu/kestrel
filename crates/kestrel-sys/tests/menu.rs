use kestrel_sys::{
    Error,
    apple::{
        Application, Delegate, Main,
        MenuAction::{self, *},
        MenuItem, pool,
    },
};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    mem::transmute,
    ptr,
    rc::Rc,
};

type Raw = *mut c_void;
type Dispatch = unsafe extern "C-unwind" fn();

unsafe extern "C-unwind" {
    fn objc_getClass(name: *const c_char) -> Raw;
    fn sel_registerName(name: *const c_char) -> Raw;
    fn sel_getName(selector: Raw) -> *const c_char;
    fn objc_msgSend();
    fn CGEventCreateKeyboardEvent(source: Raw, key: u16, down: bool) -> Raw;
    fn CGEventSetFlags(event: Raw, flags: u64);
    fn CFRelease(object: Raw);
}

const COMMAND: usize = 1 << 20;
const SHIFT: usize = 1 << 17;
const CAPS_LOCK: usize = 1 << 16;
const RESERVED: u16 = 40;

fn selector(name: &CStr) -> Raw {
    unsafe { sel_registerName(name.as_ptr()) }
}
fn class(name: &CStr) -> Raw {
    unsafe { objc_getClass(name.as_ptr()) }
}
fn get(receiver: Raw, name: &CStr) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn number(receiver: Raw, name: &CStr) -> usize {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> usize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn at(menu: Raw, index: usize) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, usize) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(menu, selector(c"itemAtIndex:"), index) }
}
fn text(receiver: Raw, name: &CStr) -> String {
    let utf8 = get(get(receiver, name), c"UTF8String");
    assert!(!utf8.is_null());
    let text = unsafe { CStr::from_ptr(utf8.cast()) };
    text.to_string_lossy().into_owned()
}
fn action(item: Raw) -> String {
    let name = unsafe { sel_getName(get(item, c"action")) };
    let name = unsafe { CStr::from_ptr(name) };
    name.to_string_lossy().into_owned()
}
fn act(app: Raw, name: &CStr, sender: Raw) -> bool {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw, Raw, Raw) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let (send_action, name) = (selector(c"sendAction:to:from:"), selector(name));
    unsafe { send(app, send_action, name, ptr::null_mut(), sender) }
}
fn press(bar: Raw, key: u16, modifiers: usize) -> bool {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> Raw;
    type Press = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> bool;
    let source = unsafe { CGEventCreateKeyboardEvent(ptr::null_mut(), key, true) };
    assert!(!source.is_null());
    unsafe { CGEventSetFlags(source, modifiers as u64) };
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let event = unsafe { send(class(c"NSEvent"), selector(c"eventWithCGEvent:"), source) };
    unsafe { CFRelease(source) };
    let send = unsafe { transmute::<Dispatch, Press>(objc_msgSend) };
    unsafe { send(bar, selector(c"performKeyEquivalent:"), event) }
}

const fn item<'a>(
    group: &'a str,
    title: &'a str,
    action: MenuAction,
    key: &'a str,
    modifiers: usize,
) -> MenuItem<'a> {
    MenuItem {
        group,
        title,
        action,
        key,
        modifiers,
    }
}

const ITEMS: [MenuItem<'_>; 12] = [
    item("Kestrel", "숨기기", Hide, "h", COMMAND),
    item("편집", "전체 선택", SelectAll(1), "a", COMMAND),
    item("편집", "복사", Copy(2), "c", COMMAND),
    item("편집", "잘라내기", Cut(3), "x", COMMAND),
    item("편집", "붙여넣기", Paste(4), "v", COMMAND),
    item("보기", "찾기", Command(5), "f", COMMAND),
    item("보기", "모두 찾기", Command(6), "f", COMMAND | SHIFT),
    item("보기", "예약", Command(RESERVED), "p", COMMAND),
    item("보기", "키 없음", Command(7), "", 0),
    item("Kestrel", "종료", Quit, "q", COMMAND),
    item("Kestrel", "창 닫기", Close, "w", COMMAND),
    item("Kestrel", "최소화", Minimize, "m", COMMAND),
];

#[derive(Default)]
struct Recorder {
    items: RefCell<Vec<String>>,
    presses: RefCell<Vec<bool>>,
    strangers: Cell<[bool; 2]>,
    commands: RefCell<Vec<u16>>,
}
impl Delegate for Recorder {
    fn launched(&self, main: &Main) {
        let app = get(class(c"NSApplication"), c"sharedApplication");
        let bar = get(app, c"mainMenu");
        self.items.replace(installed(bar));
        self.presses.replace(pressed(bar));
        self.strangers
            .replace([ptr::null_mut(), app].map(|sender| act(app, c"copy:", sender)));
        let stopped = Application::new(main).and_then(|app| app.stop(main));
        assert_eq!(stopped, Ok(()))
    }
    fn terminating(&self, _: &Main) {}
    fn quit_on_close(&self, _: &Main) -> bool {
        false
    }
    fn command(&self, _: &Main, number: u16) {
        self.commands.borrow_mut().push(number)
    }
    fn enabled(&self, _: &Main, number: u16) -> bool {
        number != RESERVED
    }
}

fn installed(bar: Raw) -> Vec<String> {
    let mut seen = Vec::new();
    for group in 0..number(bar, c"numberOfItems") {
        let menu = get(at(bar, group), c"submenu");
        for index in 0..number(menu, c"numberOfItems") {
            let item = at(menu, index);
            let title = text(item, c"title");
            if !ITEMS.iter().any(|own| own.title == title) {
                continue;
            }
            seen.push(format!(
                "{} {title} {} {:x} {} {:?}",
                text(menu, c"title"),
                text(item, c"keyEquivalent"),
                number(item, c"keyEquivalentModifierMask"),
                action(item),
                get(item, c"target")
            ))
        }
    }
    seen
}
fn pressed(bar: Raw) -> Vec<bool> {
    let [a, f, x, c, v, p, k] = [0, 3, 7, 8, 9, 35, 40];
    let seen = [
        (a, COMMAND),
        (c, COMMAND),
        (x, COMMAND),
        (v, COMMAND),
        (f, COMMAND),
        (f, COMMAND | SHIFT),
        (f, COMMAND | CAPS_LOCK),
        (f, 0),
        (k, COMMAND),
    ]
    .map(|(key, modifiers)| press(bar, key, modifiers))
    .to_vec();
    press(bar, p, COMMAND);
    seen
}

fn main() -> Result<(), Error> {
    if std::env::args_os().any(|arg| arg == "--ignored") {
        return Ok(());
    }
    let main = Main::get()?;
    let recorder = Rc::new(Recorder::default());
    pool(|_| {
        let app = Application::new(&main)?;
        app.menu(
            &main,
            &[item("옛 메뉴", "팔레트", Command(9), "k", COMMAND)],
        )?;
        app.menu(&main, &ITEMS)?;
        app.run(&main, recorder.clone())
    })?;
    assert_eq!(
        *recorder.items.borrow(),
        [
            "Kestrel 숨기기 h 100000 hide: 0x0",
            "Kestrel 종료 q 100000 terminate: 0x0",
            "Kestrel 창 닫기 w 100000 performClose: 0x0",
            "Kestrel 최소화 m 100000 performMiniaturize: 0x0",
            "편집 전체 선택 a 100000 selectAll: 0x0",
            "편집 복사 c 100000 copy: 0x0",
            "편집 잘라내기 x 100000 cut: 0x0",
            "편집 붙여넣기 v 100000 paste: 0x0",
            "보기 찾기 f 100000 kestrelCommand: 0x0",
            "보기 모두 찾기 f 120000 kestrelCommand: 0x0",
            "보기 예약 p 100000 kestrelCommand: 0x0",
            "보기 키 없음  0 kestrelCommand: 0x0",
        ]
    );
    assert_eq!(
        *recorder.presses.borrow(),
        [true, true, true, true, true, true, true, false, false]
    );
    assert_eq!(recorder.strangers.get(), [true, true]);
    assert_eq!(*recorder.commands.borrow(), [1, 2, 3, 4, 5, 6, 5]);
    Ok(())
}
