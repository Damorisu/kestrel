use super::{
    CfString, Id, Main,
    app::{get, object_arg, required},
    cf::{CfRef, CfStringTag, MAX_STRING_BYTES},
    input::integer,
    message::*,
    pool,
};
use crate::{Error, Result};
use std::mem::transmute;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C-unwind" {
    static NSPasteboardTypeString: Id;
}

fn put(board: Id, text: Id, kind: Id) -> bool {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, Id) -> bool;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    unsafe { send(board, selector(c"setString:forType:"), text, kind) }
}
fn general() -> Result<Id> {
    required(get(class(c"NSPasteboard")?, c"generalPasteboard"))
}
fn read(board: Id) -> Result<Option<String>> {
    let text = object_arg(board, c"stringForType:", unsafe { NSPasteboardTypeString });
    if text.is_null() {
        return Ok(None);
    }
    let text = unsafe { CfRef::<CfStringTag>::from_get(text, "stringForType:") }?;
    text.to_utf8(MAX_STRING_BYTES).map(Some)
}
fn write(board: Id, text: &str) -> Result<()> {
    let text = CfString::new(text)?;
    integer(board, c"clearContents");
    if put(board, text.as_ptr(), unsafe { NSPasteboardTypeString }) {
        Ok(())
    } else {
        Err(Error::Framework("setString:forType:"))
    }
}

pub fn paste(_: &Main) -> Result<Option<String>> {
    pool(|_| read(general()?))
}
pub fn copy(_: &Main, text: &str) -> Result<()> {
    pool(|_| write(general()?, text))
}

#[cfg(test)]
mod tests;
