#[cfg(test)]
use super::{Borrowed, Range16, Rect, pool};
use super::{Id, Raw};
use crate::{Error, Result};
use std::ffi::{CStr, c_char};
#[cfg(test)]
use std::{marker::PhantomData, mem::transmute};

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C-unwind" {
    pub(super) fn objc_msgSend();
    pub(super) fn objc_msgSendSuper();
    fn objc_getClass(name: *const c_char) -> Raw;
    fn sel_registerName(name: *const c_char) -> Id;
}

pub(super) type Dispatch = unsafe extern "C-unwind" fn();

#[repr(C)]
pub(super) struct Super {
    pub(super) receiver: Id,
    pub(super) super_class: Id,
}

pub(super) fn selector(name: &'static CStr) -> Id {
    unsafe { sel_registerName(name.as_ptr()) }
}

pub(super) fn class(name: &'static CStr) -> Result<Id> {
    let raw = unsafe { objc_getClass(name.as_ptr()) };
    Id::new(raw).ok_or(Error::Unsupported("Objective-C class"))
}

#[cfg(test)]
pub(super) enum RectValue {}
#[cfg(test)]
pub(super) enum RangeValue {}

#[cfg(test)]
fn with_value<T, R>(raw: Raw, f: impl for<'a> FnOnce(Borrowed<'a, T>) -> R) -> Result<R> {
    let receiver = Id::new(raw).ok_or(Error::Invalid("nil receiver"))?;
    Ok(f(Borrowed(receiver, PhantomData)))
}

#[cfg(test)]
pub(super) fn with_rect<R>(
    rect: Rect,
    f: impl for<'a> FnOnce(Borrowed<'a, RectValue>) -> R,
) -> Result<R> {
    pool(|_| {
        let receiver = class(c"NSValue")?;
        let sel = selector(c"valueWithRect:");
        type SendRect = unsafe extern "C-unwind" fn(Id, Id, Rect) -> Raw;
        let send = unsafe { transmute::<Dispatch, SendRect>(objc_msgSend) };
        let raw = unsafe { send(receiver, sel, rect) };
        with_value(raw, f)
    })
}

#[cfg(test)]
pub(super) fn with_range<R>(
    range: Range16,
    f: impl for<'a> FnOnce(Borrowed<'a, RangeValue>) -> R,
) -> Result<R> {
    range
        .location
        .checked_add(range.length)
        .ok_or(Error::Invalid("range"))?;
    pool(|_| {
        let receiver = class(c"NSValue")?;
        let sel = selector(c"valueWithRange:");
        type SendRange = unsafe extern "C-unwind" fn(Id, Id, Range16) -> Raw;
        let send = unsafe { transmute::<Dispatch, SendRange>(objc_msgSend) };
        let raw = unsafe { send(receiver, sel, range) };
        with_value(raw, f)
    })
}

#[cfg(test)]
impl Borrowed<'_, RectValue> {
    pub(super) fn rect(&self) -> Rect {
        let sel = selector(c"rectValue");
        type GetRect = unsafe extern "C-unwind" fn(Id, Id) -> Rect;
        let send = unsafe { transmute::<Dispatch, GetRect>(objc_msgSend) };
        unsafe { send(self.0, sel) }
    }

    pub(super) fn super_identity(&self) -> Result<bool> {
        let mut target = Super {
            receiver: self.0,
            super_class: class(c"NSObject")?,
        };
        let sel = selector(c"self");
        type GetSelf = unsafe extern "C-unwind" fn(*mut Super, Id) -> Raw;
        let send = unsafe { transmute::<Dispatch, GetSelf>(objc_msgSendSuper) };
        let identity = unsafe { send(&mut target, sel) };
        Ok(identity == self.0.as_ptr())
    }
}

#[cfg(test)]
impl Borrowed<'_, RangeValue> {
    pub(super) fn range(&self) -> Range16 {
        let sel = selector(c"rangeValue");
        type GetRange = unsafe extern "C-unwind" fn(Id, Id) -> Range16;
        let send = unsafe { transmute::<Dispatch, GetRange>(objc_msgSend) };
        unsafe { send(self.0, sel) }
    }
}

#[test]
fn nil_skips_dispatch() {
    let calls = std::cell::Cell::new(0);
    let read = |value: Borrowed<'_, RectValue>| {
        calls.set(calls.get() + 1);
        value.rect()
    };
    assert_eq!(
        with_value(std::ptr::null_mut(), read),
        Err(Error::Invalid("nil receiver"))
    );
    assert_eq!(calls.get(), 0);
    with_rect(Rect::default(), |value| with_value(value.0.as_ptr(), read))
        .unwrap()
        .unwrap();
    assert_eq!(calls.get(), 1);
}
