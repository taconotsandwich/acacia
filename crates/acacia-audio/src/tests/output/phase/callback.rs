use std::sync::atomic::AtomicUsize;

use super::*;

#[test]
fn invalid_framework_arguments_do_not_reach_the_renderer() {
    let failures = Arc::new(AtomicUsize::new(0));
    let observed = failures.clone();
    let callback = block(
        |_, _, _| panic!("invalid pointers must not reach the renderer"),
        move || {
            observed.fetch_add(1, Ordering::Relaxed);
        },
    );
    assert_eq!(
        callback.call((
            std::ptr::null_mut(),
            std::ptr::null(),
            0,
            std::ptr::null_mut()
        )),
        -50,
    );
    assert_eq!(failures.load(Ordering::Relaxed), 1);
}

#[test]
fn renderer_unwind_stays_inside_the_block_and_releases_exclusive_access() {
    let failures = Arc::new(AtomicUsize::new(0));
    let observed = failures.clone();
    let mut first = true;
    let callback = block(
        move |_, _, _| {
            if std::mem::take(&mut first) {
                panic!("injected render failure");
            }
            Ok(true)
        },
        move || {
            observed.fetch_add(1, Ordering::Relaxed);
        },
    );
    let mut output = AudioBufferList {
        mNumberBuffers: 0,
        mBuffers: [objc2_core_audio_types::AudioBuffer {
            mNumberChannels: 0,
            mDataByteSize: 0,
            mData: std::ptr::null_mut(),
        }],
    };
    // SAFETY: this C timestamp contains only numeric fields and bit flags;
    // zero denotes no valid timestamp fields, which this renderer ignores.
    let timestamp: AudioTimeStamp = unsafe { std::mem::zeroed() };
    let mut silence = Bool::NO;
    assert_eq!(
        callback.call((&mut silence, &timestamp, 0, &mut output)),
        -50
    );
    assert_eq!(callback.call((&mut silence, &timestamp, 0, &mut output)), 0);
    assert!(silence.as_bool());
    assert_eq!(failures.load(Ordering::Relaxed), 1);
}
