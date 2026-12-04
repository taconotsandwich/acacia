use super::*;

#[test]
fn copying_a_response_never_replays_a_mutation() {
    let cache = CallbackResponse::default();
    let request = br#"{"api":"edit","arguments":{}}"#;
    let mut calls = 0;
    // SAFETY: `request` is a static byte literal, so `request.len()` readable bytes stay valid for
    // the call, and `exchange` constrains only non-null outputs, so the null `output` with capacity
    // `0` asks for the size alone and nothing is written.
    let required = unsafe {
        cache.exchange::<crate::EditorHostRequest>(
            request.as_ptr(),
            request.len() as i32,
            std::ptr::null_mut(),
            0,
            |_| {
                calls += 1;
                EditorHostResponse::success(Some("changed".into()))
            },
        )
    };
    assert!(required > 0);
    let mut bytes = vec![0; required as usize];
    // SAFETY: The null request with length `0` is the copy-only path, which reads no request bytes;
    // `bytes` is a live, writable `Vec` of `required` bytes and that exact count is passed as
    // `capacity`, with no overlap.
    let copied = unsafe {
        cache.exchange::<crate::EditorHostRequest>(std::ptr::null(), 0, bytes.as_mut_ptr(), required, |_| {
            panic!("copy must not dispatch")
        })
    };
    assert_eq!(copied, required);
    assert_eq!(calls, 1);
    let response = crate::decode_response(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(response.value, Some("changed".into()));
    cache.clear();
    assert_eq!(
        // SAFETY: Both buffers are null with zero sizes, which the `exchange` contract allows
        // because only non-null pointers must reference bytes; with the cache cleared it returns
        // `-2` without reading or writing any memory.
        unsafe {
            cache.exchange::<crate::EditorHostRequest>(std::ptr::null(), 0, std::ptr::null_mut(), 0, |_| unreachable!())
        },
        -2
    );
}

#[test]
fn an_exchange_carries_messages_of_up_to_sixteen_mebibytes() {
    let limit = 16 * 1024 * 1024;
    let buffer = std::ptr::NonNull::<u8>::dangling().as_ptr();
    assert!(valid_exchange_buffers(buffer, limit, buffer, limit));
    assert!(
        !valid_exchange_buffers(buffer, limit + 1, buffer, 0),
        "request past the limit"
    );
    assert!(
        !valid_exchange_buffers(buffer, 0, buffer, limit + 1),
        "output past the limit"
    );
}
