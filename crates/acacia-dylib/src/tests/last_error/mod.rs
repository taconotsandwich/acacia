use super::*;
use core::ffi::{CStr, c_char};

#[test]
fn set_then_get_roundtrips() {
    set_last_error("hello");
    let ptr = get_last_error();
    let msg = unsafe { CStr::from_ptr(ptr as *const c_char) };
    assert_eq!(msg.to_str().unwrap(), "hello");
}

#[test]
#[cfg(feature = "std")]
fn unset_yields_empty_string() {
    // Runs on its own fresh thread so the thread-local starts unset,
    // independent of other tests in this module.
    let result = std::thread::spawn(|| {
        let ptr = get_last_error();
        let msg = unsafe { CStr::from_ptr(ptr as *const c_char) };
        msg.to_str().unwrap().to_owned()
    })
    .join()
    .unwrap();
    assert_eq!(result, "");
}

#[test]
fn interior_nul_is_stripped() {
    set_last_error("a\0b");
    let ptr = get_last_error();
    let msg = unsafe { CStr::from_ptr(ptr as *const c_char) };
    assert_eq!(msg.to_str().unwrap(), "ab");
}
