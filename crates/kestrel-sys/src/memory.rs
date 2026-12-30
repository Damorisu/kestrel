use crate::{Error, Result, retry};
use std::{
    ffi::{CStr, c_char, c_void},
    ptr,
};

const LEVEL: &CStr = c"kern.memorystatus_vm_pressure_level";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Pressure {
    Normal,
    Warning,
    Critical,
}

unsafe extern "C" {
    fn sysctlbyname(
        name: *const c_char,
        out: *mut c_void,
        len: *mut usize,
        new: *mut c_void,
        new_len: usize,
    ) -> i32;
}

pub fn pressure() -> Result<Pressure> {
    let mut level = 0_i32;
    let mut length = 0;
    retry("sysctlbyname", || {
        length = size_of::<i32>();
        unsafe {
            sysctlbyname(
                LEVEL.as_ptr(),
                (&raw mut level).cast(),
                &mut length,
                ptr::null_mut(),
                0,
            )
        }
    })?;
    if length != size_of::<i32>() || level < 1 {
        return Err(Error::Invalid("memory pressure"));
    }
    Ok(match level {
        1 => Pressure::Normal,
        2 | 3 => Pressure::Warning,
        _ => Pressure::Critical,
    })
}
