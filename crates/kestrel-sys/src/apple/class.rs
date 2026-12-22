use super::{Id, Owned, Raw, message::*, queue::callback};
use crate::{Error, Result};
use std::{
    ffi::{CStr, c_char},
    marker::PhantomData,
    mem::transmute,
    ptr,
    sync::OnceLock,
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
    fn class_addMethod(cls: Id, sel: Id, imp: *const (), encoding: *const c_char) -> bool;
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

pub(super) type Registration = std::result::Result<(), &'static str>;
pub(super) struct Method(pub &'static CStr, pub *const (), pub &'static CStr);
pub(super) trait State: Sized {
    const MAIN_ONLY: bool = true;
    const NAME: &'static CStr;
    const PARENT: &'static CStr;
    const PROTOCOL: Option<&'static CStr> = None;
    const METHODS: &'static [Method] = &[];
    fn cache() -> &'static OnceLock<Registration>;
}
fn register<T: State>(protocol: Option<&CStr>) -> Registration {
    let parent = class(T::PARENT).map_err(|_| "objc_getClass")?;
    let raw = unsafe { objc_allocateClassPair(parent, T::NAME.as_ptr(), 0) };
    let cls = Id::new(raw).ok_or("objc_allocateClassPair")?;
    let pending = Pending(cls);
    if !unsafe { class_addIvar(cls, SLOT.as_ptr(), size_of::<Raw>(), 3, c"^v".as_ptr()) } {
        return Err("class_addIvar");
    }

    let release = Method(c"dealloc", dealloc::<T> as *const (), c"v16@0:8");
    for Method(name, imp, encoding) in std::iter::once(&release).chain(T::METHODS) {
        if !unsafe { class_addMethod(cls, selector(name), *imp, encoding.as_ptr()) } {
            return Err("class_addMethod");
        }
    }
    if let Some(protocol) = protocol {
        let raw = unsafe { objc_getProtocol(protocol.as_ptr()) };
        let proto = Id::new(raw).ok_or("objc_getProtocol")?;
        if !unsafe { class_addProtocol(cls, proto) } {
            return Err("class_addProtocol");
        }
    }
    unsafe { objc_registerClassPair(cls) };
    std::mem::forget(pending);
    Ok(())
}

fn registered<T: State>() -> Result<Id> {
    T::cache()
        .get_or_init(|| register::<T>(T::PROTOCOL))
        .map_err(Error::Framework)?;
    class(T::NAME).map_err(|_| Error::Framework("objc_getClass"))
}
pub(super) unsafe fn state<T: State + Clone>(object: Id) -> Option<T> {
    let location = slot::<T>(object).ok()?;
    let pointer = unsafe { location.read() };
    unsafe { pointer.as_ref() }.cloned()
}
fn slot<T: State>(object: Id) -> Result<*mut *mut T> {
    let cls = registered::<T>()?;
    let raw = unsafe { class_getInstanceVariable(cls, SLOT.as_ptr()) };
    let ivar = Id::new(raw).ok_or(Error::Framework("class_getInstanceVariable"))?;
    let offset = unsafe { ivar_getOffset(ivar) };
    if offset < 8 || offset % 8 != 0 {
        return Err(Error::Invalid("ivar offset"));
    }
    Ok(object.as_ptr().wrapping_offset(offset).cast())
}

extern "C" fn dealloc<T: State>(object: Id, sel: Id) {
    callback(|| {
        if T::MAIN_ONLY && super::Main::get().is_err() {
            std::process::abort()
        }
        let Ok(location) = slot::<T>(object) else {
            std::process::abort()
        };
        let state = unsafe { location.replace(ptr::null_mut()) };
        if !state.is_null() {
            drop(unsafe { Box::from_raw(state) })
        }
        let Ok(super_class) = class(T::PARENT) else {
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

pub(super) fn instance<T: State>(state: T) -> Result<Owned<T>> {
    let cls = registered::<T>()?;
    type New = unsafe extern "C-unwind" fn(Id, Id) -> Raw;
    let send = unsafe { transmute::<Dispatch, New>(objc_msgSend) };
    let raw = unsafe { send(cls, selector(c"new")) };
    let object = Id::new(raw).ok_or(Error::Framework("new"))?;
    let owned = Owned(object, PhantomData);
    let location = slot::<T>(object)?;
    unsafe { location.write(Box::into_raw(Box::new(state))) };
    Ok(owned)
}

#[test]
fn registration_once_and_state_drop_once() {
    use super::pool;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    struct Probe(&'static AtomicUsize);
    impl State for Probe {
        const MAIN_ONLY: bool = false;
        const NAME: &'static CStr = c"KestrelStateProbe";
        const PARENT: &'static CStr = c"NSObject";
        const PROTOCOL: Option<&'static CStr> = Some(c"NSCacheDelegate");
        fn cache() -> &'static OnceLock<Registration> {
            static CACHE: OnceLock<Registration> = OnceLock::new();
            &CACHE
        }
    }
    impl Drop for Probe {
        fn drop(&mut self) {
            self.0.fetch_add(1, Relaxed);
        }
    }
    static DROPS: AtomicUsize = AtomicUsize::new(0);
    pool(|_| {
        assert_eq!(
            register::<Probe>(Some(c"KestrelAbsentProtocol")),
            Err("objc_getProtocol")
        );
        assert!(class(Probe::NAME).is_err());
        let first = registered::<Probe>().unwrap();
        assert_eq!(registered::<Probe>(), Ok(first));
        assert_eq!(class(Probe::NAME), Ok(first));
        assert_eq!(
            register::<Probe>(Probe::PROTOCOL),
            Err("objc_allocateClassPair")
        );
        let owner = instance(Probe(&DROPS)).unwrap();
        let retained = owner.borrow().retain();
        drop(owner);
        assert_eq!(DROPS.load(Relaxed), 0);
        drop(retained);
        assert_eq!(DROPS.load(Relaxed), 1);
    })
}
