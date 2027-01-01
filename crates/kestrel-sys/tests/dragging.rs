use kestrel_sys::{
    Error,
    apple::{Canvas, Main, Point, Rect, Size, View, Window, pool},
};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    mem::transmute,
    path::PathBuf,
    ptr,
    rc::Rc,
};

type Raw = *mut c_void;
type Dispatch = unsafe extern "C-unwind" fn();

unsafe extern "C-unwind" {
    fn objc_getClass(name: *const c_char) -> Raw;
    fn sel_registerName(name: *const c_char) -> Raw;
    fn objc_msgSend();
    fn objc_allocateClassPair(parent: Raw, name: *const c_char, extra: usize) -> Raw;
    fn objc_registerClassPair(class: Raw);
    fn class_addMethod(class: Raw, name: Raw, body: *const (), types: *const c_char) -> bool;
}

const SIZE: Size = Size {
    width: 320.0,
    height: 200.0,
};
const LET_GO: Point = Point { x: 30.0, y: 150.0 };

thread_local! {
    static BOARD: Cell<Raw> = const { Cell::new(ptr::null_mut()) };
}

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
fn give(receiver: Raw, name: &CStr, object: Raw) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), object) }
}
fn copies(view: Raw, name: &CStr, info: Raw) -> usize {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> usize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(view, selector(name), info) }
}
fn agrees(view: Raw, name: &CStr, info: Raw) -> bool {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Raw) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(view, selector(name), info) }
}

extern "C" fn board(_: Raw, _: Raw) -> Raw {
    BOARD.get()
}
extern "C" fn place(_: Raw, _: Raw) -> Point {
    LET_GO
}

fn dragged() -> Raw {
    let parent = class(c"NSObject");
    let made = unsafe { objc_allocateClassPair(parent, c"KestrelTestDrag".as_ptr(), 0) };
    assert!(!made.is_null());
    for (name, body, types) in [
        (c"draggingPasteboard", board as *const (), c"@16@0:8"),
        (
            c"draggingLocation",
            place as *const (),
            c"{CGPoint=dd}16@0:8",
        ),
    ] {
        let name = selector(name);
        assert!(unsafe { class_addMethod(made, name, body, types.as_ptr()) });
    }
    unsafe { objc_registerClassPair(made) };
    get(made, c"new")
}

#[derive(Default)]
struct Shelf {
    open: Cell<bool>,
    got: RefCell<Vec<(Vec<PathBuf>, Point)>>,
}
impl View for Shelf {
    fn draw(&self, _: &Main, _: &mut Canvas<'_>, _: Rect) {}
    fn changed(&self, _: &Main, _: Size, _: f64, _: bool) {}
    fn takes_files(&self, _: &Main) -> bool {
        self.open.get()
    }
    fn files(&self, _: &Main, files: Vec<PathBuf>, at: Point) -> bool {
        self.got.borrow_mut().push((files, at));
        self.open.get()
    }
}

fn text(text: &CStr) -> Raw {
    let name = c"stringWithUTF8String:";
    give(class(c"NSString"), name, text.as_ptr().cast_mut().cast())
}

fn main() -> Result<(), Error> {
    if std::env::args_os().any(|arg| arg == "--ignored") {
        return Ok(());
    }
    pool(|_| {
        let main = Main::get()?;
        let shelf = Rc::new(Shelf::default());
        let _window = Window::new(&main, SIZE, SIZE, shelf.clone())?;
        let windows = get(
            get(class(c"NSApplication"), c"sharedApplication"),
            c"windows",
        );
        let view = get(get(windows, c"lastObject"), c"contentView");
        let kinds = get(get(view, c"registeredDraggedTypes"), c"firstObject");
        assert!(agrees(kinds, c"isEqualToString:", text(c"public.file-url")));

        let pasteboard = get(class(c"NSPasteboard"), c"pasteboardWithUniqueName");
        get(pasteboard, c"clearContents");
        let path = text(c"/tmp/a 1.png");
        let file = give(class(c"NSURL"), c"fileURLWithPath:", path);
        let one = give(class(c"NSArray"), c"arrayWithObject:", file);
        assert!(agrees(pasteboard, c"writeObjects:", one));
        BOARD.set(pasteboard);
        let info = dragged();

        for (open, expected) in [(false, 0), (true, 1)] {
            shelf.open.set(open);
            for name in [c"draggingEntered:", c"draggingUpdated:"] {
                assert_eq!(copies(view, name, info), expected);
            }
            assert_eq!(agrees(view, c"prepareForDragOperation:", info), open);
            assert_eq!(agrees(view, c"performDragOperation:", info), open);
        }
        let at = Point {
            x: LET_GO.x,
            y: SIZE.height - LET_GO.y,
        };
        let once = (vec![PathBuf::from("/tmp/a 1.png")], at);
        assert_eq!(shelf.got.take(), [once.clone(), once]);

        get(pasteboard, c"clearContents");
        assert!(agrees(view, c"performDragOperation:", info));
        assert_eq!(shelf.got.take(), [(Vec::new(), at)]);
        get(pasteboard, c"releaseGlobally");
        println!("dragging ok");
        Ok(())
    })
}
