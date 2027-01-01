use kestrel_sys::{
    Error,
    apple::{
        AxAct, AxKey, AxNews, AxNode, AxValue, Canvas, Main, OUTLINE, Point, Range16, Rect, Size,
        View, Window, pool,
    },
};
use std::{
    cell::{Cell, RefCell},
    ffi::{CStr, c_char, c_void},
    mem::transmute,
    rc::Rc,
};

type Raw = *mut c_void;
type Dispatch = unsafe extern "C-unwind" fn();

unsafe extern "C-unwind" {
    fn objc_getClass(name: *const c_char) -> Raw;
    fn sel_registerName(name: *const c_char) -> Raw;
    fn objc_msgSend();
}

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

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
fn is(receiver: Raw, name: &CStr) -> bool {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name)) }
}
fn turn(receiver: Raw, name: &CStr, on: bool) {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, bool);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), on) }
}
fn nth(receiver: Raw, name: &CStr, at: usize) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, usize) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(name), at) }
}
fn line(receiver: Raw, at: isize) -> isize {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, isize) -> isize;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"accessibilityLineForIndex:"), at) }
}
fn lines(receiver: Raw, line: isize) -> Range16 {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, isize) -> Range16;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"accessibilityRangeForLine:"), line) }
}
fn part(receiver: Raw, range: Range16) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Range16) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"accessibilityStringForRange:"), range) }
}
fn chosen(receiver: Raw) -> Range16 {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Range16;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"accessibilitySelectedTextRange")) }
}
fn frame(receiver: Raw) -> Rect {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw) -> Rect;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"accessibilityFrame")) }
}
fn hit(receiver: Raw, at: Point) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Raw, Raw, Point) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(receiver, selector(c"accessibilityHitTest:"), at) }
}
fn text(string: Raw) -> Option<String> {
    let utf8 = (!string.is_null()).then(|| get(string, c"UTF8String"))?;
    let text = unsafe { CStr::from_ptr(utf8.cast()) };
    Some(text.to_string_lossy().into_owned())
}
fn said(element: Raw, name: &CStr) -> Option<String> {
    text(get(element, name))
}
fn child(of: Raw, at: usize) -> Raw {
    nth(get(of, c"accessibilityChildren"), c"objectAtIndex:", at)
}
fn range(location: usize, length: usize) -> Range16 {
    Range16 { location, length }
}

#[derive(Default)]
struct Reader {
    asked: Cell<usize>,
    acts: RefCell<Vec<(AxKey, AxAct)>>,
}
impl View for Reader {
    fn draw(&self, _: &Main, _: &mut Canvas<'_>, _: Rect) {}
    fn changed(&self, _: &Main, _: Size, _: f64, _: bool) {}
    fn asked(&self, _: &Main) {
        self.asked.set(self.asked.get() + 1);
    }
    fn act(&self, _: &Main, key: AxKey, act: AxAct) -> bool {
        self.acts.borrow_mut().push((key, act));
        key != (9, 9)
    }
}

fn node(key: AxKey, role: &'static str, label: &str, place: [f64; 4]) -> AxNode {
    let [x, y, width, height] = place;
    AxNode {
        key,
        role,
        label: label.to_owned(),
        frame: Rect {
            origin: Point { x, y },
            size: Size { width, height },
        },
        enabled: true,
        ..AxNode::default()
    }
}

fn screen() -> Vec<AxNode> {
    let words = AxNode {
        value: AxValue::Text("첫 공간".to_owned()),
        ..node((2, 11), "AXStaticText", "", [20.0, 60.0, 80.0, 20.0])
    };
    let row = AxNode {
        subrole: Some("AXOutlineRow"),
        selected: true,
        open: true,
        level: 2,
        index: 5,
        children: vec![words],
        ..node((2, 1), "AXRow", "첫 공간", [10.0, 50.0, 100.0, 40.0])
    };
    let other = node((2, 2), "AXRow", "둘째", [10.0, 90.0, 100.0, 40.0]);
    let list = AxNode {
        children: vec![row, other],
        ..node((2, 0), OUTLINE, "목록", [10.0, 50.0, 100.0, 200.0])
    };
    let editor = AxNode {
        value: AxValue::Text("가나\n🦅b".to_owned()),
        chosen: Some(range(1, 1)),
        focused: true,
        ..node((3, 0), "AXTextArea", "노트", [200.0, 50.0, 150.0, 100.0])
    };
    let button = AxNode {
        enabled: false,
        help: Some("도움말"),
        value: AxValue::Number(1),
        ..node((1, 0), "AXButton", "열기", [10.0, 10.0, 60.0, 30.0])
    };
    vec![button, list, editor]
}

fn main() -> Result<(), Error> {
    if std::env::args_os().any(|arg| arg == "--ignored") {
        return Ok(());
    }
    let left = pool(|_| -> Result<[Raw; 2], Error> {
        let main = Main::get()?;
        let reader = Rc::new(Reader::default());
        let window = Window::new(&main, SIZE, SIZE, reader.clone())?;
        let app = get(class(c"NSApplication"), c"sharedApplication");
        let view = get(get(get(app, c"windows"), c"lastObject"), c"contentView");
        assert_eq!(number(get(view, c"accessibilityChildren"), c"count"), 0);
        assert_eq!(reader.asked.get(), 1);
        window.describe(&main, &screen())?;
        assert_eq!(number(get(view, c"accessibilityChildren"), c"count"), 3);
        assert!(reader.asked.get() > 1);

        let (button, list, editor) = (child(view, 0), child(view, 1), child(view, 2));
        let (row, words) = (child(list, 0), child(child(list, 0), 0));
        for (element, role, label) in [
            (button, "AXButton", Some("열기")),
            (list, "AXOutline", Some("목록")),
            (row, "AXRow", Some("첫 공간")),
            (words, "AXStaticText", None),
            (editor, "AXTextArea", Some("노트")),
        ] {
            assert_eq!(said(element, c"accessibilityRole").as_deref(), Some(role));
            assert_eq!(said(element, c"accessibilityLabel").as_deref(), label);
            assert!(is(element, c"isAccessibilityElement"));
        }
        assert!(!is(button, c"isAccessibilityEnabled") && is(row, c"isAccessibilityEnabled"));
        assert_eq!(
            said(button, c"accessibilityHelp").as_deref(),
            Some("도움말")
        );
        assert_eq!(
            number(get(button, c"accessibilityValue"), c"integerValue"),
            1
        );
        assert_eq!(
            said(words, c"accessibilityValue").as_deref(),
            Some("첫 공간")
        );
        assert!(is(row, c"isAccessibilitySelected") && is(row, c"isAccessibilityDisclosed"));
        assert_eq!(number(row, c"accessibilityDisclosureLevel"), 2);
        assert_eq!(number(row, c"accessibilityIndex"), 5);
        assert_eq!(number(get(list, c"accessibilityRows"), c"count"), 2);
        let picked = get(list, c"accessibilitySelectedRows");
        assert_eq!(nth(picked, c"objectAtIndex:", 0), row);
        assert_eq!(get(words, c"accessibilityParent"), row);
        assert_eq!(get(list, c"accessibilityParent"), view);

        for (element, [x, y, width, height]) in [
            (button, [10.0, 10.0, 60.0, 30.0]),
            (words, [20.0, 60.0, 80.0, 20.0]),
            (editor, [200.0, 50.0, 150.0, 100.0]),
        ] {
            let wanted = Rect {
                origin: Point { x, y },
                size: Size { width, height },
            };
            assert_eq!(frame(element), window.to_screen(&main, wanted)?);
        }
        let at = |x: f64, y: f64| -> Result<Raw, Error> {
            let spot = Rect {
                origin: Point { x, y },
                size: Size {
                    width: 1.0,
                    height: 1.0,
                },
            };
            Ok(hit(view, window.to_screen(&main, spot)?.origin))
        };
        assert_eq!(at(30.0, 70.0)?, words);
        assert_eq!(at(12.0, 52.0)?, row);
        assert_eq!(at(210.0, 60.0)?, editor);
        assert_eq!(at(390.0, 290.0)?, view);
        assert_eq!(get(view, c"accessibilityFocusedUIElement"), editor);

        assert_eq!(number(editor, c"accessibilityNumberOfCharacters"), 6);
        assert_eq!(chosen(editor), range(1, 1));
        let picked = said(editor, c"accessibilitySelectedText");
        assert_eq!(picked.as_deref(), Some("나"));
        assert_eq!(text(part(editor, range(3, 2))).as_deref(), Some("🦅"));
        assert_eq!(text(part(editor, range(4, 1))), None);
        assert_eq!(text(part(editor, range(usize::MAX, usize::MAX))), None);
        assert_eq!(text(part(button, range(0, 1))), None);
        assert_eq!(
            (line(editor, 2), line(editor, 5), line(editor, -1)),
            (0, 1, 0)
        );
        assert_eq!(
            (lines(editor, 0), lines(editor, 1)),
            (range(0, 3), range(3, 3))
        );
        assert_eq!(lines(editor, 9).length, 0);

        assert!(is(row, c"accessibilityPerformPress"));
        turn(editor, c"setAccessibilityFocused:", true);
        turn(editor, c"setAccessibilityFocused:", false);
        turn(row, c"setAccessibilityDisclosed:", false);
        let acts = reader.acts.take();
        assert_eq!(
            acts,
            [
                ((2, 1), AxAct::Press),
                ((3, 0), AxAct::Focus),
                ((2, 1), AxAct::Open(false)),
            ]
        );
        assert!(is(row, c"isAccessibilityDisclosed"));

        for news in [AxNews::Layout, AxNews::Focus((3, 0)), AxNews::Value((3, 0))] {
            window.tell(&main, news)?;
        }
        assert!(window.tell(&main, AxNews::Chosen((8, 8))).is_err());
        window.announce(&main, "저장했습니다")?;

        let mut next = screen();
        next.remove(0);
        next.push(node((9, 9), "AXButton", "새것", [0.0, 0.0, 9.0, 9.0]));
        let kept = get(button, c"retain");
        window.describe(&main, &next)?;
        assert_eq!((child(view, 0), child(view, 1)), (list, editor));
        assert!(!is(child(view, 2), c"accessibilityPerformPress"));
        assert_eq!(reader.acts.take(), [((9, 9), AxAct::Press)]);
        assert!(!is(kept, c"accessibilityPerformPress") && reader.acts.take().is_empty());

        next.extend(screen());
        assert!(window.describe(&main, &next).is_err());
        window.describe(&main, &[])?;
        assert_eq!(number(get(view, c"accessibilityChildren"), c"count"), 0);
        window.describe(&main, &screen())?;
        Ok([kept, get(child(view, 1), c"retain")])
    })?;
    for object in left {
        pool(|_| {
            assert!(!is(object, c"accessibilityPerformPress"));
            get(object, c"release")
        });
    }
    println!("ax ok");
    Ok(())
}
