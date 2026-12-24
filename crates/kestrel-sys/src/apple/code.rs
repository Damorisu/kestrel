use super::{
    Boolean, CFIndex, CFRange,
    cf::{Cf, CfNonNull, CfRaw, CfRef, CfType, dictionary},
};
use crate::{Error, Result, abi::AuditToken};
use std::{ffi::c_void, ptr};

pub(super) const DYNAMIC_INFORMATION: u32 = 1 << 3;
pub(super) const NUMBER_INT64: CFIndex = 4;
pub(super) const VALID: i64 = 0x1;
pub(super) const DEBUGGABLE: i64 = 0x4;
pub(super) const RUNTIME: i64 = 0x1_0000;
pub(super) const DEBUGGED: i64 = 0x1000_0000;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(alloc: CfRaw, bytes: *const u8, length: CFIndex) -> CfRaw;
    fn CFDataGetLength(data: CfNonNull) -> CFIndex;
    fn CFDataGetBytes(data: CfNonNull, range: CFRange, buffer: *mut u8);
    fn CFDictionaryGetValue(dictionary: CfNonNull, key: CfRaw) -> CfRaw;
    fn CFNumberGetValue(number: CfNonNull, kind: CFIndex, value: *mut c_void) -> Boolean;
    fn CFGetTypeID(object: CfNonNull) -> usize;
    safe fn CFDataGetTypeID() -> usize;
    safe fn CFNumberGetTypeID() -> usize;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecGuestAttributeAudit: CfRaw;
    static kSecCodeInfoUnique: CfRaw;
    static kSecCodeInfoStatus: CfRaw;
    fn SecCodeCopySelf(flags: u32, code: *mut CfRaw) -> i32;
    fn SecCodeCopyGuestWithAttributes(
        host: CfRaw,
        attributes: CfNonNull,
        flags: u32,
        guest: *mut CfRaw,
    ) -> i32;
    fn SecCodeCheckValidity(code: CfNonNull, flags: u32, requirement: CfRaw) -> i32;
    fn SecCodeCopySigningInformation(code: CfNonNull, flags: u32, found: *mut CfRaw) -> i32;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Code {
    pub hash: [u8; 20],
    pub hardened: bool,
}

enum SecCodeTag {}
impl CfType for SecCodeTag {}

enum CfDataTag {}
impl CfType for CfDataTag {}

enum InformationTag {}
impl CfType for InformationTag {}

fn copied<T: CfType>(call: &'static str, copy: impl FnOnce(&mut CfRaw) -> i32) -> Result<Cf<T>> {
    let mut raw = ptr::null();
    if copy(&mut raw) != 0 {
        return Err(Error::Framework(call));
    }
    unsafe { Cf::from_create(raw, call) }
}

fn found(
    information: &Cf<InformationTag>,
    key: CfRaw,
    kind: usize,
) -> Result<CfRef<'_, InformationTag>> {
    let raw = unsafe { CFDictionaryGetValue(information.as_ptr(), key) };
    let value = unsafe { CfRef::from_get(raw, "CFDictionaryGetValue") }?;
    if unsafe { CFGetTypeID(value.as_ptr()) } != kind {
        return Err(Error::Invalid("signing information"));
    }
    Ok(value)
}

fn read(code: &Cf<SecCodeTag>) -> Result<Code> {
    if unsafe { SecCodeCheckValidity(code.as_ptr(), 0, ptr::null()) } != 0 {
        return Err(Error::Framework("SecCodeCheckValidity"));
    }
    let information = copied("SecCodeCopySigningInformation", |raw| unsafe {
        SecCodeCopySigningInformation(code.as_ptr(), DYNAMIC_INFORMATION, raw)
    })?;
    let unique = found(
        &information,
        unsafe { kSecCodeInfoUnique },
        CFDataGetTypeID(),
    )?;
    let mut hash = [0; 20];
    if unsafe { CFDataGetLength(unique.as_ptr()) } != hash.len() as CFIndex {
        return Err(Error::Invalid("code hash"));
    }
    let whole = CFRange {
        location: 0,
        length: hash.len() as CFIndex,
    };
    unsafe { CFDataGetBytes(unique.as_ptr(), whole, hash.as_mut_ptr()) };
    let number = found(
        &information,
        unsafe { kSecCodeInfoStatus },
        CFNumberGetTypeID(),
    )?;
    let mut status = 0_i64;
    let read = unsafe {
        CFNumberGetValue(
            number.as_ptr(),
            NUMBER_INT64,
            (&raw mut status).cast::<c_void>(),
        )
    };
    if read == 0 {
        return Err(Error::Invalid("code status"));
    }
    Ok(Code {
        hash,
        hardened: is_hardened(status),
    })
}

const fn is_hardened(status: i64) -> bool {
    status & (VALID | RUNTIME) == VALID | RUNTIME && status & (DEBUGGABLE | DEBUGGED) == 0
}

pub fn own_code() -> Result<Code> {
    let code = copied("SecCodeCopySelf", |raw| unsafe { SecCodeCopySelf(0, raw) })?;
    read(&code)
}

pub(crate) fn code_of(token: &AuditToken) -> Result<Code> {
    let bytes = token.bytes();
    let raw = unsafe { CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as CFIndex) };
    let data = unsafe { Cf::<CfDataTag>::from_create(raw, "CFDataCreate") }?;
    let audit = unsafe { kSecGuestAttributeAudit };
    let attributes = unsafe { dictionary([(audit, data.as_ptr().as_ptr().cast_const())]) }?;
    let code = copied("SecCodeCopyGuestWithAttributes", |raw| unsafe {
        SecCodeCopyGuestWithAttributes(ptr::null(), attributes.as_ptr(), 0, raw)
    })?;
    read(&code)
}

#[test]
fn only_a_valid_runtime_without_a_debugger_is_hardened() {
    let hardened = [0x2201_1311, VALID | RUNTIME];
    let weak = [0x2202_0201, RUNTIME, VALID, 0];
    assert!(hardened.into_iter().all(is_hardened));
    assert!(!weak.into_iter().any(is_hardened));
    for extra in [DEBUGGABLE, DEBUGGED] {
        assert!(!is_hardened(VALID | RUNTIME | extra));
    }
}
