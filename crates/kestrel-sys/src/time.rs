use crate::{Error, abi::*, clear_errno, errno, retry};
use std::time::Duration;
unsafe extern "C" {
    fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    fn clock_gettime(id: u32, out: *mut Timespec) -> i32;
}
pub fn local_offset(unix_seconds: i64) -> Result<i32, Error> {
    let mut tm = Tm::default();
    loop {
        clear_errno();
        if !unsafe { localtime_r(&unix_seconds, &mut tm) }.is_null() {
            break;
        }
        let e = errno();
        if e != EINTR {
            return Err(Error::Os {
                call: "localtime_r",
                errno: e,
            });
        }
    }
    let offset = i64::from_ne_bytes(tm.field(GMTOFF));
    if offset.unsigned_abs() >= 86400 {
        return Err(Error::Invalid("UTC offset"));
    }
    Ok(offset as i32)
}
pub fn monotonic_raw() -> Duration {
    let mut ts = Timespec::default();
    if retry("clock_gettime", || unsafe {
        clock_gettime(CLOCK_MONOTONIC_RAW, &mut ts)
    })
    .is_err()
    {
        std::process::abort()
    }
    Duration::new(
        u64::from_ne_bytes(ts.field(SEC)),
        u64::from_ne_bytes(ts.field(NSEC)) as u32,
    )
}
