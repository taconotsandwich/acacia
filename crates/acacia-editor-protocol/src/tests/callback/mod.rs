use super::*;

#[test]
fn copying_a_response_never_replays_a_mutation() {
    let cache = CallbackResponse::default();
    let request = br#"{"api":"edit","arguments":{}}"#;
    let mut calls = 0;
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
    let copied = unsafe {
        cache.exchange::<crate::EditorHostRequest>(
            std::ptr::null(),
            0,
            bytes.as_mut_ptr(),
            required,
            |_| panic!("copy must not dispatch"),
        )
    };
    assert_eq!(copied, required);
    assert_eq!(calls, 1);
    let response = crate::decode_response(std::str::from_utf8(&bytes).unwrap()).unwrap();
    assert_eq!(response.value, Some("changed".into()));
    cache.clear();
    assert_eq!(
        unsafe {
            cache.exchange::<crate::EditorHostRequest>(
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                |_| unreachable!(),
            )
        },
        -2
    );
}
