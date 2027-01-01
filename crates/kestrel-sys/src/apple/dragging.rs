use super::{
    Borrowed, Id, Main, Point, Raw,
    app::{Content, dictionary, get, main_thread, number, object_arg, required, set},
    input::{content, location, view_point},
    message::*,
    panel::paths,
    queue::callback,
};
use crate::Result;
use std::{marker::PhantomData, mem::transmute, path::PathBuf};

pub(super) const COPY: usize = 1;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C-unwind" {
    static NSPasteboardTypeFileURL: Id;
    static NSPasteboardURLReadingFileURLsOnlyKey: Id;
}

fn objects(board: Id, classes: Id, options: Id) -> Raw {
    type Send = unsafe extern "C-unwind" fn(Id, Id, Id, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, Send>(objc_msgSend) };
    let name = selector(c"readObjectsForClasses:options:");
    unsafe { send(board, name, classes, options) }
}

pub(super) fn await_files(view: Id) -> Result<()> {
    let kind = unsafe { NSPasteboardTypeFileURL };
    let kinds = required(object_arg(class(c"NSArray")?, c"arrayWithObject:", kind))?;
    set(view, c"registerForDraggedTypes:", kinds.as_ptr());
    Ok(())
}

fn files(board: Id) -> Result<Vec<PathBuf>> {
    let key = unsafe { NSPasteboardURLReadingFileURLsOnlyKey };
    let yes = required(number(class(c"NSNumber")?, true))?;
    let only = required(dictionary(class(c"NSDictionary")?, yes, key))?;
    let url = class(c"NSURL")?;
    let urls = required(object_arg(class(c"NSArray")?, c"arrayWithObject:", url))?;
    paths(required(objects(board, urls, only))?)
}

fn takes(this: Id, main: &Main) -> bool {
    content(this, main).is_some_and(|view| view.takes_files(main))
}

pub(super) extern "C" fn entered(this: Id, _: Id, _: Raw) -> usize {
    callback(|| if takes(this, &main_thread()) { COPY } else { 0 })
}

pub(super) extern "C" fn ready(this: Id, _: Id, _: Raw) -> bool {
    callback(|| takes(this, &main_thread()))
}

pub(super) extern "C" fn dropped(this: Id, _: Id, info: Raw) -> bool {
    callback(|| {
        let main = main_thread();
        let _owner = Borrowed::<Content>(this, PhantomData).retain();
        let (Some(view), Some(info)) = (content(this, &main), Id::new(info)) else {
            return false;
        };
        let read = || -> Result<(Vec<PathBuf>, Point)> {
            let board = required(get(info, c"draggingPasteboard"))?;
            let at = view_point(this, location(info, c"draggingLocation"))?;
            Ok((files(board)?, at))
        };
        read().is_ok_and(|(files, at)| view.files(&main, files, at))
    })
}

#[cfg(test)]
mod tests;
