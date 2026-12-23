use super::*;
use crate::apple::{
    Raw,
    app::{action, query},
    class::{Method, Registration, State, instance, state},
    queue::callback,
};
use std::{cell::Cell, ffi::CStr, rc::Rc, sync::OnceLock};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C-unwind" {
    static NSPasteboardNameGeneral: Id;
}

fn private_board(run: impl FnOnce(Id)) {
    pool(|_| {
        let class = class(c"NSPasteboard").unwrap();
        let board = required(get(class, c"pasteboardWithUniqueName")).unwrap();
        run(board);
        action(board, c"releaseGlobally")
    })
}

#[derive(Default)]
struct Refusing {
    cleared: Cell<usize>,
    offered: Cell<usize>,
}
impl State for Rc<Refusing> {
    const MAIN_ONLY: bool = false;
    const NAME: &'static CStr = c"KestrelRefusingPasteboard";
    const PARENT: &'static CStr = c"NSObject";
    const METHODS: &'static [Method] = &[
        Method(c"clearContents", clear as *const (), c"q16@0:8"),
        Method(c"setString:forType:", offer as *const (), c"B32@0:8@16@24"),
    ];
    fn cache() -> &'static OnceLock<Registration> {
        static CACHE: OnceLock<Registration> = OnceLock::new();
        &CACHE
    }
}
fn count(this: Id, counter: fn(&Refusing) -> &Cell<usize>) {
    let refusing = unsafe { state::<Rc<Refusing>>(this) }.unwrap();
    let counter = counter(&refusing);
    counter.set(counter.get() + 1)
}
extern "C" fn clear(this: Id, _: Id) -> isize {
    callback(|| count(this, |refusing| &refusing.cleared));
    1
}
extern "C" fn offer(this: Id, _: Id, _: Raw, _: Raw) -> bool {
    callback(|| count(this, |refusing| &refusing.offered));
    false
}

#[test]
fn missing_text_differs_from_empty_text() {
    private_board(|board| {
        assert_eq!(read(board), Ok(None));
        write(board, "").unwrap();
        assert_eq!(read(board), Ok(Some(String::new())));
        write(board, "가나 다\n🪶").unwrap();
        assert_eq!(read(board).unwrap().as_deref(), Some("가나 다\n🪶"));
        integer(board, c"clearContents");
        assert_eq!(read(board), Ok(None));
    })
}

#[test]
fn both_directions_stop_past_four_mebibytes() {
    private_board(|board| {
        let fits = "a".repeat(MAX_STRING_BYTES);
        write(board, &fits).unwrap();
        let long = fits.clone() + "a";
        assert!(matches!(write(board, &long), Err(Error::Limit(_))));
        assert!(read(board).unwrap().is_some_and(|text| text == fits));

        let (body, end) = (CfString::new(&fits).unwrap(), CfString::new("a").unwrap());
        let long = object_arg(body.as_ptr(), c"stringByAppendingString:", end.as_ptr());
        integer(board, c"clearContents");
        let kind = unsafe { NSPasteboardTypeString };
        assert!(put(board, required(long).unwrap(), kind));
        assert!(matches!(read(board), Err(Error::Limit(_))));
    })
}

#[test]
fn a_refused_write_is_an_error_and_a_long_text_never_clears() {
    pool(|_| {
        let refusing = Rc::new(Refusing::default());
        let board = instance(refusing.clone()).unwrap();
        let long = "a".repeat(MAX_STRING_BYTES + 1);
        assert!(matches!(write(board.0, &long), Err(Error::Limit(_))));
        assert_eq!((refusing.cleared.get(), refusing.offered.get()), (0, 0));
        assert_eq!(
            write(board.0, "a"),
            Err(Error::Framework("setString:forType:"))
        );
        assert_eq!((refusing.cleared.get(), refusing.offered.get()), (1, 1));
    })
}

#[test]
fn public_functions_use_the_general_board() {
    pool(|_| {
        let name = required(get(general().unwrap(), c"name")).unwrap();
        let general = unsafe { NSPasteboardNameGeneral };
        assert!(query(name, c"isEqualToString:", general));
    })
}
