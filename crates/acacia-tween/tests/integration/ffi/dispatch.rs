use super::*;
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_tween::{TweenClip, ffi::*};
use std::{mem::MaybeUninit, ptr};

#[test]
fn native_failure_reports_retain_utf8_and_identity_until_release() {
    let mut world = make_world(4);
    let handle = TweenClip::callback(|_| panic!("失敗: native callback"))
        .play(&mut world)
        .unwrap();
    handle.complete(&mut world).unwrap();
    enter_world(&mut world, |_scope| {
        let mut report = MaybeUninit::<TweenDispatchReportFfi>::uninit();
        let mut failure = MaybeUninit::<TweenCallbackFailureFfi>::uninit();
        // SAFETY: aligned writable outputs remain valid; the returned owner is
        // retained through all borrowed message reads and released exactly once.
        unsafe {
            assert_eq!(
                acacia_tween_drain_callbacks(Out::null()),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_drain_callbacks(Out::from(&mut report)),
                StatusCode::Ok
            );
            let report = report.assume_init();
            assert_eq!(
                (report.invoked, report.released, report.failure_count),
                (1, 1, 1)
            );
            assert_eq!(
                acacia_tween_callback_failure(report.failures, 1, Out::from(&mut failure)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_callback_failure(report.failures, 0, Out::from(&mut failure)),
                StatusCode::Ok
            );
            let failure = failure.assume_init();
            let identity = format!(
                "{:016x}:{:08x}:{:08x}",
                failure.session, failure.index, failure.generation
            );
            assert_eq!(identity, handle.id().to_string());
            let message =
                std::slice::from_raw_parts(failure.message, failure.message_length as usize);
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
                acacia_tween_drain_callbacks(Out::from(&mut empty)),
                StatusCode::Ok
            );
            assert!(empty.assume_init().failures.is_null());
        }
    })
    .unwrap();
}
