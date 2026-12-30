use super::*;
use std::ffi::{CStr, c_char};

unsafe extern "C-unwind" {
    fn _Block_copy(block: *const Block) -> *const Block;
    fn _Block_signature(block: *const Block) -> *const c_char;
}

#[test]
fn the_system_reads_our_block_as_its_own() {
    let block = &raw const ANSWERED;
    assert_eq!(unsafe { _Block_copy(block) }, block);
    let signature = unsafe { _Block_signature(block) };
    let signature = unsafe { CStr::from_ptr(signature) };
    assert_eq!(signature, c"v20@?0B8@12");
    (ANSWERED.invoke)(block, true, ptr::null_mut());
}

#[test]
fn outside_an_app_bundle_nothing_is_sent_and_nothing_breaks() {
    let outside = Err(Error::Unsupported("notices outside an app bundle"));
    assert_eq!(ask_for_notices(), outside);
    assert_eq!(notify("a", "끝", "시험"), outside);
}
