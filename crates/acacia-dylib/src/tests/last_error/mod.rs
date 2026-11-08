use super::*;
use core::ffi::{CStr, c_char};

#[test]
fn set_then_get_roundtrips() {
    set_last_error("hello");
    let ptr = get_last_error();
    // SAFETY: with `std` the error slot is thread-local, so `get_last_error` returns the `CString`
    // that `set_last_error` just stored for this thread; it stays alive and NUL-terminated until
    // this thread sets another error, and nothing here does before `msg` is read.
    let msg = unsafe { CStr::from_ptr(ptr as *const c_char) };
    assert_eq!(msg.to_str().unwrap(), "hello");
}

#[test]
fn unset_yields_empty_string() {
    // Runs on its own fresh thread so the thread-local starts unset,
    // independent of other tests in this module.
    let result = std::thread::spawn(|| {
        let ptr = get_last_error();
        // SAFETY: This fresh thread never called `set_last_error`, so `get_last_error` returns the
        // static empty `c""` string, which is NUL-terminated and lives for the whole program.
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
    // SAFETY: with `std` the error slot is thread-local; `set_last_error` stripped the interior
    // NUL and stored `ab` as this thread's `CString`, which stays alive and NUL-terminated because
    // this thread sets no other error before the read.
    let msg = unsafe { CStr::from_ptr(ptr as *const c_char) };
    assert_eq!(msg.to_str().unwrap(), "ab");
}
