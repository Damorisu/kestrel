use super::{
    CfString, Id, Main, Owned, Raw,
    app::{get, required, set},
    cf::{CfRef, CfStringTag, MAX_STRING_BYTES},
    message::*,
    pool,
};
use crate::{Error, Result};
use std::{marker::PhantomData, mem::transmute, ptr};

pub(super) const ALERTS_AND_BADGES: usize = 5;
const GLOBAL_WITH_SIGNATURE: i32 = 1 << 28 | 1 << 30;

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C-unwind" {
    static _NSConcreteGlobalBlock: Raw;
}

#[repr(C)]
struct Shape {
    reserved: usize,
    size: usize,
    signature: &'static [u8; 12],
}

#[repr(C)]
pub(super) struct Block {
    isa: *const Raw,
    flags: i32,
    reserved: i32,
    invoke: extern "C" fn(*const Block, bool, Raw),
    shape: &'static Shape,
}
unsafe impl Sync for Block {}

static SHAPE: Shape = Shape {
    reserved: 0,
    size: size_of::<Block>(),
    signature: b"v20@?0B8@12\0",
};
pub(super) static ANSWERED: Block = Block {
    isa: &raw const _NSConcreteGlobalBlock,
    flags: GLOBAL_WITH_SIGNATURE,
    reserved: 0,
    invoke: answered,
    shape: &SHAPE,
};

extern "C" fn answered(_: *const Block, _: bool, _: Raw) {}

fn center() -> Result<Id> {
    let bundle = required(get(class(c"NSBundle")?, c"mainBundle"))?;
    let path = get(bundle, c"bundlePath");
    let path = unsafe { CfRef::<CfStringTag>::from_get(path, "bundlePath") }?;
    let is_app = path.to_utf8(MAX_STRING_BYTES)?.ends_with(".app");
    if !is_app || get(bundle, c"bundleIdentifier").is_null() {
        return Err(Error::Unsupported("notices outside an app bundle"));
    }
    let center = class(c"UNUserNotificationCenter")?;
    required(get(center, c"currentNotificationCenter"))
}

fn ask(center: Id, options: usize, answered: *const Block) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, usize, *const Block) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let name = selector(c"requestAuthorizationWithOptions:completionHandler:");
    unsafe { send(center, name, options, answered) }
}

fn request(id: Id, content: Id) -> Result<Id> {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, Id, Raw) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let name = selector(c"requestWithIdentifier:content:trigger:");
    let kind = class(c"UNNotificationRequest")?;
    required(unsafe { send(kind, name, id, content, ptr::null_mut()) })
}

fn add(center: Id, request: Id) {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, *const Block) -> ();
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let name = selector(c"addNotificationRequest:withCompletionHandler:");
    unsafe { send(center, name, request, ptr::null()) }
}

pub fn ask_for_notices() -> Result<()> {
    pool(|_| {
        ask(center()?, ALERTS_AND_BADGES, &raw const ANSWERED);
        Ok(())
    })
}

pub fn notify(id: &str, title: &str, text: &str) -> Result<()> {
    pool(|_| {
        let center = center()?;
        let (id, title, text) = (
            CfString::new(id)?,
            CfString::new(title)?,
            CfString::new(text)?,
        );
        let content = get(class(c"UNMutableNotificationContent")?, c"new");
        let content = Owned::<()>(required(content)?, PhantomData);
        set(content.0, c"setTitle:", title.as_ptr().as_ptr());
        set(content.0, c"setBody:", text.as_ptr().as_ptr());
        add(center, request(id.as_ptr(), content.0)?);
        Ok(())
    })
}

pub fn badge(_: &Main, count: usize) -> Result<()> {
    pool(|_| {
        let app = required(get(class(c"NSApplication")?, c"sharedApplication"))?;
        let tile = required(get(app, c"dockTile"))?;
        let label = CfString::new(&count.to_string())?;
        let label = match count {
            0 => ptr::null_mut(),
            _ => label.as_ptr().as_ptr(),
        };
        set(tile, c"setBadgeLabel:", label);
        Ok(())
    })
}

#[cfg(test)]
mod tests;
