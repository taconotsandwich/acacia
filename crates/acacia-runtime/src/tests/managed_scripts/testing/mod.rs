use super::*;

#[test]
fn loaded_host_presence_does_not_hide_an_invalid_managed_session() {
    let mut world = World::new();
    assert!(!managed_test_host_loaded(&world));
    world.insert_resource(super::super::play::ManagedWebRuntimeResource);
    assert!(managed_test_host_loaded(&world));
    assert!(dispatch_managed_test(&mut world, r#"{"op":"discover"}"#).is_err());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_dispatch_executes_once_then_copies_the_cached_utf8_response() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static INVOCATIONS: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "C" fn dispatch(request: *const u8, len: i32, output: *mut u8, capacity: i32) -> i32 {
        let response = "{\"value\":\"測試\"}".as_bytes();
        if !request.is_null() {
            assert!(len > 0);
            assert!(output.is_null());
            INVOCATIONS.fetch_add(1, Ordering::SeqCst);
        } else {
            assert_eq!(len, 0);
            assert_eq!(capacity as usize, response.len());
            // SAFETY: This is the null-request copy call, where `dispatch_native` passes `vec![0;
            // required]` and `required` as `capacity`; `required` is the `response.len()` this fake
            // returned before, which the assert above rechecks. The source is a static literal, so
            // the regions are distinct and `response.len()` bytes are readable and writable.
            unsafe {
                std::ptr::copy_nonoverlapping(response.as_ptr(), output, response.len());
            }
        }
        response.len() as i32
    }
    assert_eq!(dispatch_native(dispatch, "request").unwrap(), "{\"value\":\"測試\"}");
    assert_eq!(INVOCATIONS.load(Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn native_dispatch_rejects_oversized_or_changed_responses() {
    extern "C" fn oversized(_: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
        MAX_RESPONSE_BYTES as i32 + 1
    }
    unsafe extern "C" fn changed(request: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
        if request.is_null() { 4 } else { 3 }
    }
    let oversized_error = dispatch_native(oversized, "request").unwrap_err();
    assert!(matches!(
        oversized_error,
        ManagedTestDispatchError::InvalidResponseLength { .. }
    ));
    assert!(oversized_error.to_string().contains("invalid response length"));
    let changed_error = dispatch_native(changed, "request").unwrap_err();
    assert!(matches!(
        changed_error,
        ManagedTestDispatchError::ResponseSizeChanged { .. }
    ));
    assert!(changed_error.to_string().contains("changed size"));
}
