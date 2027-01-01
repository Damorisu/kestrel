use std::{ffi::c_void, marker::PhantomData, ptr::NonNull};

pub type BOOL = bool;
pub type Boolean = u8;
pub type CGFloat = f64;
pub type NSInteger = isize;
pub type NSUInteger = usize;
pub type CFIndex = isize;
pub const NS_NOT_FOUND: NSUInteger = isize::MAX as usize;
pub const CF_NOT_FOUND: CFIndex = -1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: CGFloat,
    pub y: CGFloat,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: CGFloat,
    pub height: CGFloat,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Range16 {
    pub location: NSUInteger,
    pub length: NSUInteger,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CFRange {
    pub location: CFIndex,
    pub length: CFIndex,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AffineTransform {
    pub a: CGFloat,
    pub b: CGFloat,
    pub c: CGFloat,
    pub d: CGFloat,
    pub tx: CGFloat,
    pub ty: CGFloat,
}

type Id = NonNull<c_void>;
type Raw = *mut c_void;

#[link(name = "objc")]
unsafe extern "C-unwind" {
    fn objc_autoreleasePoolPush() -> Raw;
    fn objc_autoreleasePoolPop(token: Raw);
    fn objc_retain(object: Id) -> Id;
    fn objc_release(object: Id);
}

pub struct Pool(Raw);

impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}

pub fn pool<R>(f: impl for<'p> FnOnce(&'p Pool) -> R) -> R {
    let guard = Pool(unsafe { objc_autoreleasePoolPush() });
    f(&guard)
}

pub struct Owned<T>(Id, PhantomData<T>);
pub struct Borrowed<'a, T>(Id, PhantomData<&'a T>);

impl<T> Owned<T> {
    pub fn borrow(&self) -> Borrowed<'_, T> {
        Borrowed(self.0, PhantomData)
    }
}

impl<T> Borrowed<'_, T> {
    pub fn retain(&self) -> Owned<T> {
        let object = unsafe { objc_retain(self.0) };
        Owned(object, PhantomData)
    }
}
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        unsafe { objc_release(self.0) }
    }
}

mod cf;
pub use cf::CfString;

mod code;
pub(crate) use code::code_of;
pub use code::{Code, own_code};

mod draw;
pub use draw::{Bitmap, Canvas, Rgba};
pub mod picture;
mod png;

mod message;
#[cfg(test)]
mod tests;

mod queue;
pub use queue::{Main, dispatch, later};
mod app;
mod class;
pub use app::{
    Application, Delegate, View, Window,
    menu::{MenuAction, MenuItem},
};
mod ax;
pub use ax::{AxAct, AxKey, AxNews, AxNode, AxValue, OUTLINE, has_reader};
mod board;
pub use board::{copy, paste};
mod dragging;
mod panel;
pub use panel::{choose_files, choose_folder, reveal, save_file};
mod notice;
pub use notice::{ask_for_notices, badge, notify};

mod text;
pub use text::{Face, Font, Line, Metrics};

mod input;
pub use input::{ButtonAction, Disposition, InputReply, InputRequest, NativeEvent};
