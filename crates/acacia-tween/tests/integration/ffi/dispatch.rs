use super::*;
use acacia_tween::{TweenClip, ffi::*};
use std::{mem::MaybeUninit, ptr};

#[test]
fn native_failure_reports_retain_utf8_and_identity_until_release() {
    let mut world = make_world(4);
    let handle = TweenClip::callback(|_| panic!("失敗: native callback"))
        .play(&mut world)
        .unwrap();
    handle.complete(&mut world).unwrap();
    let _guard = enter(&mut world);
    let mut report = MaybeUninit::<TweenDispatchReportFfi>::uninit();
    let mut failure = MaybeUninit::<TweenCallbackFailureFfi>::uninit();
    // SAFETY: aligned writable outputs remain valid; the returned owner is
    // retained through all borrowed message reads and released exactly once.
    unsafe {
        assert_eq!(
            acacia_tween_drain_callbacks(ptr::null_mut()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_drain_callbacks(report.as_mut_ptr()),
            StatusCode::Ok
        );
        let report = report.assume_init();
        assert_eq!(
            (report.invoked, report.released, report.failure_count),
            (1, 1, 1)
        );
        assert_eq!(
            acacia_tween_callback_failure(report.failures, 1, failure.as_mut_ptr()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tween_callback_failure(report.failures, 0, failure.as_mut_ptr()),
            StatusCode::Ok
        );
        let failure = failure.assume_init();
        let identity = format!(
            "{:016x}:{:08x}:{:08x}",
            failure.session, failure.index, failure.generation
        );
        assert_eq!(identity, handle.id().to_string());
        let message = std::slice::from_raw_parts(failure.message, failure.message_length as usize);
        assert_eq!(
            std::str::from_utf8(message).unwrap(),
            "失敗: native callback"
        );
        assert_eq!(
            acacia_tween_callback_failures_release(report.failures),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_tween_callback_failures_release(ptr::null_mut()),
            StatusCode::Ok
        );
        let mut empty = MaybeUninit::<TweenDispatchReportFfi>::uninit();
        assert_eq!(
            acacia_tween_drain_callbacks(empty.as_mut_ptr()),
            StatusCode::Ok
        );
        assert!(empty.assume_init().failures.is_null());
    }
}
