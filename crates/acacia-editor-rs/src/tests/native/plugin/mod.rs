use super::*;

#[test]
fn malformed_window_capture_does_not_leave_an_initialized_image() {
    extern "C" fn unused_host(_: *const u8, _: i32, _: *mut u8, _: i32) -> i32 {
        -1
    }
    let error = handle(
        json!({"operation": "initialize", "arguments": {"state": {"windows": false}}}),
        Some(unused_host),
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            PluginDispatchError::EditorSession(EditorSessionError::SavedWindow(
                crate::native::SavedWindowError::DecodeState(_)
            ))
        ),
        "{error}"
    );
    assert!(session().is_none());
}

#[test]
fn responses_survive_a_size_query_and_are_freed_after_copy() {
    let request = br#"{"operation":"missing","arguments":null}"#;
    // SAFETY: request is live for length bytes; null output with zero
    // capacity queries the retained response size.
    let required = unsafe { dispatch(request.as_ptr(), request.len() as i32, std::ptr::null_mut(), 0, None) };
    assert!(required > 0);
    let mut short = vec![0xa5; required as usize - 1];
    // SAFETY: The output has exactly the declared writable capacity.
    let repeated = unsafe { dispatch(std::ptr::null(), 0, short.as_mut_ptr(), short.len() as i32, None) };
    assert_eq!(repeated, required);
    assert!(short.iter().all(|byte| *byte == 0xa5));
    let mut output = vec![0; required as usize];
    // SAFETY: output has required writable bytes, with no input overlap.
    let copied = unsafe { dispatch(std::ptr::null(), 0, output.as_mut_ptr(), required, None) };
    assert_eq!(copied, required);
    let result: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(result["error"], "No Rust editor session is loaded");
    assert!(take_response().is_none());
    assert_eq!(
        // SAFETY: The output remains valid. No response is retained now.
        unsafe { dispatch(std::ptr::null(), 0, output.as_mut_ptr(), required, None) },
        -2
    );
}

#[test]
fn invalid_native_buffers_are_rejected_without_reading_or_writing() {
    assert_eq!(
        // SAFETY: Invalid lengths and missing buffers are rejected
        // before any dereference.
        unsafe { dispatch(std::ptr::null(), 1, std::ptr::null_mut(), 0, None) },
        -1
    );
    assert_eq!(
        // SAFETY: Null buffers carry no memory; capacity is invalid.
        unsafe { dispatch(std::ptr::null(), 0, std::ptr::null_mut(), -1, None) },
        -1
    );
    assert_eq!(
        // SAFETY: Null output with positive capacity must be rejected.
        unsafe { dispatch(std::ptr::null(), 0, std::ptr::null_mut(), 1, None) },
        -1
    );
}
