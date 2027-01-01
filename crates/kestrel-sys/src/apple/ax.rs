use super::{
    Borrowed, CfString, Id, Main, NS_NOT_FOUND, Owned, Point, Range16, Raw, Rect, Window,
    app::{Content, bounds, flag, get, query, required, set},
    cf::{CfRef, CfStringTag},
    class::{Method, Registration, State, instance, state},
    input::{boolean, content, return_object, unsigned},
    message::*,
    panel::object_at,
    pool,
    queue::callback,
};
use crate::{Error, Result};
use std::{
    collections::HashMap,
    ffi::CStr,
    marker::PhantomData,
    mem::transmute,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

const MAX_DEPTH: usize = 20;
const MAX_TEXT: usize = 2 << 20;
pub(super) const MEDIUM: isize = 50;
pub(super) const FOCUS: &str = "AXFocusedUIElementChanged";
pub(super) const LAYOUT: &str = "AXLayoutChanged";
pub(super) const VALUE: &str = "AXValueChanged";
pub(super) const CHOSEN: &str = "AXSelectedTextChanged";
pub(super) const SAID: [&str; 3] = [
    "AXAnnouncementRequested",
    "AXAnnouncementKey",
    "AXPriorityKey",
];
pub const OUTLINE: &str = "AXOutline";

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C-unwind" {
    fn NSAccessibilityPostNotification(element: Id, name: Id);
    fn NSAccessibilityPostNotificationWithUserInfo(element: Id, name: Id, info: Id);
}

pub type AxKey = (u64, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxAct {
    Press,
    Focus,
    Open(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxNews {
    Layout,
    Focus(AxKey),
    Value(AxKey),
    Chosen(AxKey),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum AxValue {
    #[default]
    Nothing,
    Number(isize),
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AxNode {
    pub key: AxKey,
    pub role: &'static str,
    pub subrole: Option<&'static str>,
    pub label: String,
    pub help: Option<&'static str>,
    pub value: AxValue,
    pub frame: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub modal: bool,
    pub open: bool,
    pub level: usize,
    pub index: usize,
    pub chosen: Option<Range16>,
    pub children: Vec<AxNode>,
}

pub(super) struct Element {
    key: AxKey,
    focused: AtomicBool,
    open: AtomicBool,
}
type Shown = Arc<Element>;
pub(super) type Elements = HashMap<AxKey, Owned<Shown>>;

impl State for Shown {
    const MAIN_ONLY: bool = false;
    const NAME: &'static CStr = c"KestrelAccessibilityElement";
    const PARENT: &'static CStr = c"NSAccessibilityElement";
    const METHODS: &'static [Method] = &[
        Method(c"accessibilityPerformPress", press as *const (), c"B16@0:8"),
        Method(c"isAccessibilityFocused", focused as *const (), c"B16@0:8"),
        Method(
            c"setAccessibilityFocused:",
            focus as *const (),
            c"v20@0:8B16",
        ),
        Method(
            c"isAccessibilityDisclosed",
            is_open as *const (),
            c"B16@0:8",
        ),
        Method(
            c"setAccessibilityDisclosed:",
            open as *const (),
            c"v20@0:8B16",
        ),
        Method(
            c"accessibilityStringForRange:",
            part as *const (),
            c"@32@0:8{_NSRange=QQ}16",
        ),
        Method(
            c"accessibilityLineForIndex:",
            line as *const (),
            c"q24@0:8q16",
        ),
        Method(
            c"accessibilityRangeForLine:",
            lines as *const (),
            c"{_NSRange=QQ}24@0:8q16",
        ),
    ];
    fn cache() -> &'static OnceLock<Registration> {
        static CACHE: OnceLock<Registration> = OnceLock::new();
        &CACHE
    }
}

fn element(this: Id) -> Option<Shown> {
    unsafe { state::<Shown>(this) }
}

fn act(this: Id, act: AxAct) -> bool {
    let view = || {
        let (main, kind) = (Main::get().ok()?, class(Content::NAME).ok()?);
        let mut at = this;
        for _ in 0..MAX_DEPTH {
            at = Id::new(get(at, c"accessibilityParent"))?;
            if query(at, c"isKindOfClass:", kind) {
                return Some((content(at, &main)?, main));
            }
        }
        None
    };
    let found = view().zip(element(this));
    found.is_some_and(|((view, main), element)| view.act(&main, element.key, act))
}

extern "C" fn press(this: Id, _: Id) -> bool {
    callback(|| act(this, AxAct::Press))
}
extern "C" fn focused(this: Id, _: Id) -> bool {
    callback(|| element(this).is_some_and(|one| one.focused.load(Relaxed)))
}
extern "C" fn focus(this: Id, _: Id, wanted: bool) {
    callback(|| {
        if wanted {
            act(this, AxAct::Focus);
        }
    })
}
extern "C" fn is_open(this: Id, _: Id) -> bool {
    callback(|| element(this).is_some_and(|one| one.open.load(Relaxed)))
}
extern "C" fn open(this: Id, _: Id, wanted: bool) {
    callback(|| {
        act(this, AxAct::Open(wanted));
    })
}

fn written(this: Id) -> Option<String> {
    let value = Id::new(get(this, c"accessibilityValue"))?;
    let is_text = query(value, c"isKindOfClass:", class(c"NSString").ok()?);
    let value = value.as_ptr();
    let text = is_text.then(|| unsafe { CfRef::<CfStringTag>::from_get(value, "value") });
    text?.ok()?.to_utf8(MAX_TEXT).ok()
}

fn byte(text: &str, at: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units >= at {
            return (units == at).then_some(byte);
        }
        units += ch.len_utf16();
    }
    (units == at).then_some(text.len())
}

fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn cut(text: &str, range: Range16) -> Option<&str> {
    let end = range.location.checked_add(range.length)?;
    text.get(byte(text, range.location)?..byte(text, end)?)
}

fn line_of(text: &str, at: usize) -> Option<usize> {
    let before = text.get(..byte(text, at)?)?;
    Some(before.matches('\n').count())
}

fn range_of(text: &str, line: usize) -> Option<Range16> {
    let mut lines = text.split_inclusive('\n');
    let ends = text.is_empty() || text.ends_with('\n');
    let before: usize = lines.by_ref().take(line).map(units).sum();
    let found = lines.next().map(units);
    let is_last = ends && line == text.matches('\n').count();
    let length = found.or(is_last.then_some(0))?;
    Some(Range16 {
        location: before,
        length,
    })
}

fn keep(object: Id) -> Raw {
    let owned = Borrowed::<()>(object, PhantomData).retain();
    let raw = owned.0.as_ptr();
    std::mem::forget(owned);
    raw
}

extern "C" fn part(this: Id, _: Id, range: Range16) -> Raw {
    return_object(callback(|| {
        let text = written(this);
        let part = text.as_deref().and_then(|text| cut(text, range));
        let part = part.and_then(|part| CfString::new(part).ok());
        part.map_or(std::ptr::null_mut(), |part| keep(part.as_ptr()))
    }))
}
extern "C" fn line(this: Id, _: Id, at: isize) -> isize {
    callback(|| {
        let at = usize::try_from(at).ok();
        let line = written(this).and_then(|text| line_of(&text, at?));
        line.and_then(|line| line.try_into().ok()).unwrap_or(0)
    })
}
extern "C" fn lines(this: Id, _: Id, line: isize) -> Range16 {
    callback(|| {
        let line = usize::try_from(line).ok();
        let range = written(this).and_then(|text| range_of(&text, line?));
        range.unwrap_or(Range16 {
            location: NS_NOT_FOUND,
            length: 0,
        })
    })
}

fn above(this: Id, name: &'static CStr) -> Option<Id> {
    type Send = unsafe extern "C-unwind" fn(*mut Super, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSendSuper) };
    let mut target = Super {
        receiver: this,
        super_class: class(Content::PARENT).ok()?,
    };
    Id::new(unsafe { send(&mut target, selector(name)) })
}

fn frame(element: Id) -> Rect {
    type Send = unsafe extern "C-unwind" fn(Id, Id) -> Rect;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(element, selector(c"accessibilityFrame")) }
}

fn inside(rect: Rect, at: Point) -> bool {
    let (x, y) = (at.x - rect.origin.x, at.y - rect.origin.y);
    (0.0..rect.size.width).contains(&x) && (0.0..rect.size.height).contains(&y)
}

fn each(all: Option<Id>) -> impl DoubleEndedIterator<Item = Id> {
    let count = all.map_or(0, |all| unsigned(all, c"count"));
    (0..count).filter_map(move |at| Id::new(object_at(all?, at)))
}

fn deepest(all: Option<Id>, wanted: &dyn Fn(Id) -> bool) -> Option<Id> {
    let one = each(all).rev().find(|one| wanted(*one))?;
    let below = Id::new(get(one, c"accessibilityChildren"));
    Some(deepest(below, wanted).unwrap_or(one))
}

fn focused_in(all: Option<Id>) -> Option<Id> {
    each(all).find_map(|one| {
        let below = focused_in(Id::new(get(one, c"accessibilityChildren")));
        below.or_else(|| boolean(one, c"isAccessibilityFocused").then_some(one))
    })
}

fn asked(this: Id) -> Option<Id> {
    if let Ok(main) = Main::get()
        && let Some(view) = content(this, &main)
    {
        view.asked(&main);
    }
    above(this, c"accessibilityChildren")
}

pub(super) extern "C" fn children(this: Id, _: Id) -> Raw {
    return_object(callback(|| asked(this).map_or(std::ptr::null_mut(), keep)))
}
pub(super) extern "C" fn hit(this: Id, _: Id, at: Point) -> Raw {
    return_object(callback(|| {
        let found = deepest(asked(this), &|one| inside(frame(one), at));
        keep(found.unwrap_or(this))
    }))
}
pub(super) extern "C" fn focused_element(this: Id, _: Id) -> Raw {
    return_object(callback(|| keep(focused_in(asked(this)).unwrap_or(this))))
}

fn place(element: Id, rect: Rect) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Rect);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let name = selector(c"setAccessibilityFrameInParentSpace:");
    unsafe { send(element, name, rect) }
}
fn count(element: Id, name: &'static CStr, value: usize) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, isize);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let value = isize::try_from(value).unwrap_or(isize::MAX);
    unsafe { send(element, selector(name), value) }
}
fn number_of(value: isize) -> Result<Id> {
    type Send = unsafe extern "C-unwind" fn(Id, Id, isize) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let (kind, name) = (class(c"NSNumber")?, selector(c"numberWithInteger:"));
    required(unsafe { send(kind, name, value) })
}
fn choose(element: Id, range: Range16) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Range16);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let name = selector(c"setAccessibilitySelectedTextRange:");
    unsafe { send(element, name, range) }
}
fn write(element: Id, name: &'static CStr, text: Option<&str>) -> Result<()> {
    let text = text.filter(|text| !text.is_empty()).map(CfString::new);
    let text = text.transpose()?;
    let raw = text.as_ref().map(|text| text.as_ptr().as_ptr());
    set(element, name, raw.unwrap_or_default());
    Ok(())
}

fn dress(element: Id, parent: Id, outer: Rect, node: &AxNode) -> Result<()> {
    let bottom = outer.origin.y + outer.size.height;
    let origin = Point {
        x: node.frame.origin.x - outer.origin.x,
        y: bottom - node.frame.origin.y - node.frame.size.height,
    };
    set(element, c"setAccessibilityParent:", parent.as_ptr());
    place(
        element,
        Rect {
            origin,
            size: node.frame.size,
        },
    );
    write(element, c"setAccessibilityRole:", Some(node.role))?;
    write(element, c"setAccessibilitySubrole:", node.subrole)?;
    write(element, c"setAccessibilityLabel:", Some(&node.label))?;
    write(element, c"setAccessibilityHelp:", node.help)?;
    let value = match &node.value {
        AxValue::Nothing => std::ptr::null_mut(),
        AxValue::Number(number) => number_of(*number)?.as_ptr(),
        AxValue::Text(text) => return_object(keep(CfString::new(text)?.as_ptr())),
    };
    set(element, c"setAccessibilityValue:", value);
    flag(element, c"setAccessibilityEnabled:", node.enabled);
    flag(element, c"setAccessibilitySelected:", node.selected);
    flag(element, c"setAccessibilityModal:", node.modal);
    count(element, c"setAccessibilityDisclosureLevel:", node.level);
    count(element, c"setAccessibilityIndex:", node.index);
    if let (Some(range), AxValue::Text(text)) = (node.chosen, &node.value) {
        let chosen = cut(text, range).ok_or(Error::Invalid("selected range"))?;
        count(element, c"setAccessibilityNumberOfCharacters:", units(text));
        choose(element, range);
        write(element, c"setAccessibilitySelectedText:", Some(chosen))?;
    }
    Ok(())
}

fn list() -> Result<Id> {
    required(get(class(c"NSMutableArray")?, c"array"))
}

struct Drawing {
    old: Elements,
    new: Elements,
}

impl Drawing {
    fn family(&mut self, parent: Id, outer: Rect, nodes: &[AxNode], depth: usize) -> Result<Id> {
        if depth > MAX_DEPTH {
            return Err(Error::Limit("accessibility depth"));
        }
        let (all, chosen) = (list()?, list()?);
        for node in nodes {
            if self.new.contains_key(&node.key) {
                return Err(Error::Invalid("accessibility key"));
            }
            let element = match self.old.remove(&node.key) {
                Some(element) => element,
                None => instance::<Shown>(Arc::new(Element {
                    key: node.key,
                    focused: AtomicBool::new(false),
                    open: AtomicBool::new(false),
                }))?,
            };
            if let Some(element) = self::element(element.0) {
                element.focused.store(node.focused, Relaxed);
                element.open.store(node.open, Relaxed);
            }
            dress(element.0, parent, outer, node)?;
            let inner = self.family(element.0, node.frame, &node.children, depth + 1)?;
            set(element.0, c"setAccessibilityChildren:", inner.as_ptr());
            set(all, c"addObject:", element.0.as_ptr());
            if node.selected {
                set(chosen, c"addObject:", element.0.as_ptr());
            }
            self.new.insert(node.key, element);
        }
        if query(parent, c"isKindOfClass:", class(<Shown as State>::NAME)?) {
            set(parent, c"setAccessibilityRows:", all.as_ptr());
            set(parent, c"setAccessibilitySelectedRows:", chosen.as_ptr());
        }
        Ok(all)
    }
}

pub fn has_reader(_: &Main) -> bool {
    pool(|_| {
        let workspace = class(c"NSWorkspace").ok();
        let shared = workspace.and_then(|one| Id::new(get(one, c"sharedWorkspace")));
        shared.is_some_and(|shared| boolean(shared, c"isVoiceOverEnabled"))
    })
}

impl Window {
    pub fn describe(&self, _: &Main, nodes: &[AxNode]) -> Result<()> {
        pool(|_| {
            let mut drawing = Drawing {
                old: self.elements.take(),
                new: Elements::new(),
            };
            let view = self.view.0;
            let top = drawing.family(view, bounds(view), nodes, 0)?;
            set(view, c"setAccessibilityChildren:", top.as_ptr());
            for gone in drawing.old.into_values() {
                set(gone.0, c"setAccessibilityParent:", std::ptr::null_mut());
            }
            self.elements.replace(drawing.new);
            Ok(())
        })
    }

    pub fn tell(&self, _: &Main, news: AxNews) -> Result<()> {
        let (key, name) = match news {
            AxNews::Layout => (None, LAYOUT),
            AxNews::Focus(key) => (Some(key), FOCUS),
            AxNews::Value(key) => (Some(key), VALUE),
            AxNews::Chosen(key) => (Some(key), CHOSEN),
        };
        let about = key.map(|key| {
            let elements = self.elements.borrow();
            elements.get(&key).map(|element| element.borrow().retain())
        });
        pool(|_| {
            let name = CfString::new(name)?;
            let about = match &about {
                None => self.view.0,
                Some(element) => {
                    element
                        .as_ref()
                        .ok_or(Error::Invalid("accessibility key"))?
                        .0
                }
            };
            unsafe { NSAccessibilityPostNotification(about, name.as_ptr()) };
            Ok(())
        })
    }

    pub fn announce(&self, _: &Main, text: &str) -> Result<()> {
        pool(|_| {
            let [name, words, weight] = SAID.map(CfString::new);
            let (name, words, weight) = (name?, words?, weight?);
            let text = CfString::new(text)?;
            let info = required(get(class(c"NSMutableDictionary")?, c"dictionary"))?;
            put(info, text.as_ptr(), words.as_ptr());
            put(info, number_of(MEDIUM)?, weight.as_ptr());
            unsafe {
                NSAccessibilityPostNotificationWithUserInfo(self.window.0, name.as_ptr(), info)
            };
            Ok(())
        })
    }
}

fn put(info: Id, value: Id, key: Id) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, Id);
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(info, selector(c"setObject:forKey:"), value, key) }
}

#[cfg(test)]
mod tests;
