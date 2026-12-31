#[cfg(test)]
use super::Borrowed;
use super::{Boolean, CFIndex, CFRange};
use crate::{Error, Result};
use std::{
    ffi::c_void,
    marker::PhantomData,
    ptr::{self, NonNull},
};

pub(super) const MAX_STRING_BYTES: usize = 4 * 1024 * 1024;
pub(super) const CF_STRING_ENCODING_UTF8: CfStringEncoding = 0x0800_0100;

pub(super) type CfRaw = *const c_void;
pub(super) type CfNonNull = NonNull<c_void>;
pub(super) type CfStringEncoding = u32;

const EMPTY_BYTE: u8 = 0;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFDictionaryCreate(
        allocator: CfRaw,
        keys: *const CfRaw,
        values: *const CfRaw,
        num_values: CFIndex,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CfRaw;
    fn CFRelease(cf: CfNonNull);
    #[cfg(test)]
    fn CFRetain(cf: CfNonNull) -> CfRaw;
    fn CFStringCreateWithBytes(
        alloc: CfRaw,
        bytes: *const u8,
        num_bytes: CFIndex,
        encoding: CfStringEncoding,
        is_external: Boolean,
    ) -> CfRaw;
    fn CFStringCreateMutableCopy(alloc: CfRaw, max: CFIndex, string: CfNonNull) -> CfRaw;
    fn CFStringNormalize(string: CfNonNull, form: CFIndex);
    fn CFStringGetLength(string: CfNonNull) -> CFIndex;
    fn CFStringGetBytes(
        string: CfNonNull,
        range: CFRange,
        encoding: CfStringEncoding,
        loss_byte: u8,
        is_external: Boolean,
        buffer: *mut u8,
        max_buf_len: CFIndex,
        used_buf_len: *mut CFIndex,
    ) -> CFIndex;
}

pub(super) trait CfType {
    unsafe fn release(ptr: CfNonNull) {
        unsafe { CFRelease(ptr) }
    }
}

pub(super) struct Cf<T: CfType>(CfNonNull, PhantomData<T>);
pub(super) struct CfRef<'a, T: CfType>(CfNonNull, PhantomData<&'a T>);

impl<T: CfType> Cf<T> {
    pub(super) unsafe fn from_create(raw: CfRaw, call: &'static str) -> Result<Self> {
        let ptr = NonNull::new(raw.cast_mut()).ok_or(Error::Framework(call))?;
        Ok(Self(ptr, PhantomData))
    }

    pub(super) fn as_ptr(&self) -> CfNonNull {
        self.0
    }

    pub(super) fn borrow(&self) -> CfRef<'_, T> {
        CfRef(self.0, PhantomData)
    }
}

impl<T: CfType> Drop for Cf<T> {
    fn drop(&mut self) {
        unsafe { T::release(self.0) }
    }
}

pub(super) enum CfDictionaryTag {}
impl CfType for CfDictionaryTag {}

pub(super) unsafe fn dictionary<const N: usize>(
    pairs: [(CfRaw, CfRaw); N],
) -> Result<Cf<CfDictionaryTag>> {
    let (keys, values) = (pairs.map(|(key, _)| key), pairs.map(|(_, value)| value));
    let key_callbacks = ptr::addr_of!(kCFTypeDictionaryKeyCallBacks).cast();
    let value_callbacks = ptr::addr_of!(kCFTypeDictionaryValueCallBacks).cast();
    let raw = unsafe {
        CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            N as CFIndex,
            key_callbacks,
            value_callbacks,
        )
    };
    unsafe { Cf::from_create(raw, "CFDictionaryCreate") }
}

impl<T: CfType> CfRef<'_, T> {
    pub(super) fn as_ptr(&self) -> CfNonNull {
        self.0
    }

    pub(super) unsafe fn from_get(raw: CfRaw, call: &'static str) -> Result<Self> {
        let ptr = NonNull::new(raw.cast_mut()).ok_or(Error::Framework(call))?;
        Ok(Self(ptr, PhantomData))
    }

    #[cfg(test)]
    pub(super) fn retain(&self) -> Result<Cf<T>> {
        let retained = unsafe { CFRetain(self.0) };
        unsafe { Cf::from_create(retained, "CFRetain") }
    }
}

pub(super) enum CfStringTag {}
impl CfType for CfStringTag {}

#[cfg(test)]
pub(super) enum NsString {}

impl<'a> CfRef<'a, CfStringTag> {
    pub(super) fn to_utf8(&self, max: usize) -> Result<String> {
        let raw = self.0;
        decode_utf8(
            max,
            || unsafe { CFStringGetLength(raw) },
            |range, buffer, used| {
                let (ptr, cap) = match buffer {
                    Some(slice) => (slice.as_mut_ptr(), slice.len() as CFIndex),
                    None => (ptr::null_mut(), 0),
                };
                unsafe {
                    CFStringGetBytes(raw, range, CF_STRING_ENCODING_UTF8, 0, 0, ptr, cap, used)
                }
            },
        )
    }

    #[cfg(test)]
    pub(super) fn as_nsstring(&self) -> Borrowed<'a, NsString> {
        Borrowed(self.0, PhantomData)
    }

    #[cfg(test)]
    pub(super) fn from_nsstring(string: &Borrowed<'a, NsString>) -> Self {
        Self(string.0, PhantomData)
    }
}

pub struct CfString(Cf<CfStringTag>);

impl CfString {
    pub fn nfc(s: &str) -> Result<String> {
        let source = Self::new(s)?;
        let raw = unsafe { CFStringCreateMutableCopy(ptr::null(), 0, source.as_ptr()) };
        let copy = Self(unsafe { Cf::from_create(raw, "CFStringCreateMutableCopy") }?);
        const FORM_C: CFIndex = 2;
        unsafe { CFStringNormalize(copy.as_ptr(), FORM_C) };
        copy.to_utf8(MAX_STRING_BYTES)
    }

    pub fn new(s: &str) -> Result<Self> {
        Self::from_utf8_bytes(s.as_bytes())
    }

    pub(super) fn as_ptr(&self) -> CfNonNull {
        self.0.as_ptr()
    }

    pub fn to_utf8(&self, max: usize) -> Result<String> {
        self.0.borrow().to_utf8(max)
    }

    fn from_utf8_bytes(bytes: &[u8]) -> Result<Self> {
        create_bytes(bytes, |checked| {
            let len = checked.len() as CFIndex;
            let ptr = if checked.is_empty() {
                &EMPTY_BYTE
            } else {
                checked.as_ptr()
            };
            let raw = unsafe {
                CFStringCreateWithBytes(ptr::null(), ptr, len, CF_STRING_ENCODING_UTF8, 0)
            };
            let cf = unsafe { Cf::from_create(raw, "CFStringCreateWithBytes") }?;
            Ok(Self(cf))
        })
    }

    #[cfg(test)]
    pub(super) fn as_nsstring(&self) -> Borrowed<'_, NsString> {
        self.0.borrow().as_nsstring()
    }
}

fn create_bytes<T>(bytes: &[u8], create: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
    if bytes.len() > MAX_STRING_BYTES {
        return Err(Error::Limit("cf string"));
    }
    create(bytes)
}

fn decode_utf8(
    max: usize,
    get_len: impl FnOnce() -> CFIndex,
    mut get_bytes: impl FnMut(CFRange, Option<&mut [u8]>, &mut CFIndex) -> CFIndex,
) -> Result<String> {
    if max > MAX_STRING_BYTES {
        return Err(Error::Limit("cf string"));
    }
    let u16_len = get_len();
    let u16_usize = usize::try_from(u16_len).map_err(|_| Error::Framework("CFStringGetLength"))?;
    if u16_usize > max {
        return Err(Error::Limit("cf string"));
    }
    if u16_len == 0 {
        return Ok(String::new());
    }
    let range = CFRange {
        location: 0,
        length: u16_len,
    };
    let mut needed: CFIndex = 0;
    let measured = get_bytes(range, None, &mut needed);
    if measured < 0 || measured > u16_len {
        return Err(Error::Framework("CFStringGetBytes"));
    }
    if measured != u16_len {
        return Err(Error::Invalid("cf string"));
    }
    let needed_usize = usize::try_from(needed).map_err(|_| Error::Framework("CFStringGetBytes"))?;
    if needed_usize < u16_usize {
        return Err(Error::Framework("CFStringGetBytes"));
    }
    if needed_usize > max {
        return Err(Error::Limit("cf string"));
    }
    let mut buf = vec![0u8; needed_usize];
    let mut written: CFIndex = 0;
    let copied = get_bytes(range, Some(&mut buf), &mut written);
    if copied != u16_len || written != needed {
        return Err(Error::Framework("CFStringGetBytes"));
    }
    String::from_utf8(buf).map_err(|_| Error::Invalid("cf string"))
}

#[cfg(test)]
mod tests;
