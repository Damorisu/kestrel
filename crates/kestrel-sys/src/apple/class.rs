use super::{Id, Owned, Raw, message::*, pool, queue::callback};
use crate::{Error, Result};
use std::{
    ffi::{CStr, c_char},
    marker::PhantomData,
    mem::transmute,
    ptr,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

unsafe extern "C-unwind" {
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Raw;
    fn objc_disposeClassPair(cls: Id);
    fn objc_registerClassPair(cls: Id);
    fn class_addIvar(
        cls: Id,
        name: *const c_char,
        size: usize,
        align: u8,
        encoding: *const c_char,
    ) -> bool;
    fn class_addMethod(
        cls: Id,
        sel: Id,
        imp: extern "C" fn(Id, Id),
        encoding: *const c_char,
    ) -> bool;
    fn objc_getProtocol(name: *const c_char) -> Raw;
    fn class_addProtocol(cls: Id, protocol: Id) -> bool;
    fn class_getInstanceVariable(cls: Id, name: *const c_char) -> Raw;
    fn ivar_getOffset(ivar: Id) -> isize;
}

struct Pending(Id);
impl Drop for Pending {
    fn drop(&mut self) {
        unsafe { objc_disposeClassPair(self.0) }
    }
}
const SLOT: &CStr = c"_kestrelState";
const NAME: &CStr = c"KestrelStateProbe";
type Registration = std::result::Result<(), &'static str>;
static REGISTERED: OnceLock<Registration> = OnceLock::new();

fn register(protocol: &CStr) -> Registration {
    let parent = class(c"NSObject").map_err(|_| "objc_getClass")?;
    let raw = unsafe { objc_allocateClassPair(parent, NAME.as_ptr(), 0) };
    let cls = Id::new(raw).ok_or("objc_allocateClassPair")?;
    let pending = Pending(cls);
    if !unsafe { class_addIvar(cls, SLOT.as_ptr(), size_of::<Raw>(), 3, c"^v".as_ptr()) } {
        return Err("class_addIvar");
    }
    let sel = selector(c"dealloc");
    if !unsafe { class_addMethod(cls, sel, dealloc, c"v16@0:8".as_ptr()) } {
        return Err("class_addMethod");
    }
    let raw = unsafe { objc_getProtocol(protocol.as_ptr()) };
    let proto = Id::new(raw).ok_or("objc_getProtocol")?;
    if !unsafe { class_addProtocol(cls, proto) } {
        return Err("class_addProtocol");
    }
    unsafe { objc_registerClassPair(cls) };
    std::mem::forget(pending);
    Ok(())
}

fn registered() -> Result<Id> {
    REGISTERED
        .get_or_init(|| register(c"NSCacheDelegate"))
        .map_err(Error::Framework)?;
    class(NAME).map_err(|_| Error::Framework("objc_getClass"))
}

struct State(&'static AtomicUsize);
impl Drop for State {
    fn drop(&mut self) {
        self.0.fetch_add(1, Relaxed);
    }
}

fn slot(object: Id) -> Result<*mut *mut State> {
    let cls = registered()?;
    let raw = unsafe { class_getInstanceVariable(cls, SLOT.as_ptr()) };
    let ivar = Id::new(raw).ok_or(Error::Framework("class_getInstanceVariable"))?;
    let offset = unsafe { ivar_getOffset(ivar) };
    if offset < 8 || offset % 8 != 0 {
        return Err(Error::Invalid("ivar offset"));
    }
    Ok(object.as_ptr().wrapping_offset(offset).cast())
}

extern "C" fn dealloc(object: Id, sel: Id) {
    callback(|| {
        let Ok(location) = slot(object) else {
            std::process::abort()
        };
        let state = unsafe { location.replace(ptr::null_mut()) };
        if !state.is_null() {
            drop(unsafe { Box::from_raw(state) })
        }
        let Ok(super_class) = class(c"NSObject") else {
            std::process::abort()
        };
        let mut target = Super {
            receiver: object,
            super_class,
        };
        type Release = unsafe extern "C-unwind" fn(*mut Super, Id);
        let send = unsafe { transmute::<Dispatch, Release>(objc_msgSendSuper) };
        unsafe { send(&mut target, sel) }
    })
}

fn instance(state: State) -> Result<Owned<State>> {
    let cls = registered()?;
    type New = unsafe extern "C-unwind" fn(Id, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, New>(objc_msgSend) };
    let raw = unsafe { send(cls, selector(c"new")) };
    let object = Id::new(raw).ok_or(Error::Framework("new"))?;
    let owned = Owned(object, PhantomData);
    let location = slot(object)?;
    unsafe { location.write(Box::into_raw(Box::new(state))) };
    Ok(owned)
}

#[test]
fn registration_once_and_state_drop_once() {
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    pool(|_| {
        assert_eq!(register(c"KestrelAbsentProtocol"), Err("objc_getProtocol"));
        assert!(class(NAME).is_err());
        let first = registered().unwrap();
        assert_eq!(registered(), Ok(first));
        assert_eq!(class(NAME), Ok(first));
        assert_eq!(register(c"NSCacheDelegate"), Err("objc_allocateClassPair"));
        let owner = instance(State(&DROPS)).unwrap();
        let retained = owner.borrow().retain();
        drop(owner);
        assert_eq!(DROPS.load(Relaxed), 0);
        drop(retained);
        assert_eq!(DROPS.load(Relaxed), 1);
    })
}
