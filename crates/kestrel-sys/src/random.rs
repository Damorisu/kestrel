use crate::{Error, retry};
unsafe extern "C" {
    fn getentropy(buf: *mut u8, size: usize) -> i32;
}
pub fn fill(buf: &mut [u8]) -> Result<(), Error> {
    for part in buf.chunks_mut(256) {
        retry("getentropy", || unsafe {
            getentropy(part.as_mut_ptr(), part.len())
        })?;
    }
    Ok(())
}
