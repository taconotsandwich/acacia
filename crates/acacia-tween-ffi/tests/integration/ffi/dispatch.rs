use super::*;
use acacia_ffi_abi::Out;
use acacia_tween::TweenClip;
use acacia_tween_ffi::*;
use std::mem::MaybeUninit;

#[test]
fn native_failure_reports_retain_utf8_and_identity_until_release() {
    let mut world = make_world(4);
    let handle = acacia_tween::engine::clip_play(
        &acacia_tween::engine::clip_callback(|_| panic!("失敗: native callback")),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    enter_world(&mut world, |_scope| {
        let mut report = MaybeUninit::<TweenDispatchReportFfi>::uninit();
        let mut failure = MaybeUninit::<TweenCallbackFailureFfi>::uninit();
        // SAFETY: aligned writable outputs remain valid; the returned owner is
        // retained through all borrowed message reads and released exactly once.
        unsafe {
            assert_eq!(acacia_tween_drain_callbacks(Out::null()), StatusCode::InvalidArgument);
            assert_eq!(acacia_tween_drain_callbacks(Out::from(&mut report)), StatusCode::Ok);
            let report = report.assume_init();
            assert_eq!((report.invoked, report.released, report.failure_count), (1, 1, 1));
            assert_eq!(
                acacia_tween_callback_failure(report.failures, 1, Out::from(&mut failure)),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_callback_failure(report.failures, 0, Out::from(&mut failure)),
                StatusCode::Ok
            );
            let entry = failure.assume_init();
            let identity = format!("{:016x}:{:08x}:{:08x}", entry.session, entry.index, entry.generation);
            assert_eq!(identity, handle.id().to_string());
            let message = std::slice::from_raw_parts(entry.message, entry.message_length as usize);
            assert_eq!(std::str::from_utf8(message).unwrap(), "失敗: native callback");
            assert_eq!(acacia_tween_callback_failures_release(report.failures), StatusCode::Ok);
            assert_eq!(
                acacia_tween_callback_failures_release(report.failures),
                StatusCode::InvalidHandle
            );
            assert_eq!(
                acacia_tween_callback_failure(report.failures, 0, Out::from(&mut failure)),
                StatusCode::InvalidHandle
            );
            assert_eq!(acacia_tween_callback_failures_release(0), StatusCode::InvalidArgument);
            assert_eq!(
                acacia_tween_callback_failure(0, 0, Out::from(&mut failure)),
                StatusCode::InvalidArgument
            );
            let mut empty = MaybeUninit::<TweenDispatchReportFfi>::uninit();
            assert_eq!(acacia_tween_drain_callbacks(Out::from(&mut empty)), StatusCode::Ok);
            assert_eq!(empty.assume_init().failures, 0);
        }
    })
    .unwrap();
}
