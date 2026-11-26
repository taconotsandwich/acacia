use std::sync::atomic::AtomicUsize;

use super::*;

#[test]
fn phase_render_block_budget_tracks_retained_callbacks_and_failed_preparation() {
    fn prepare(
        memory: &acacia_audio_core::AudioMemory,
        calls: &Arc<AtomicUsize>,
    ) -> Result<RcBlock<RenderHandler>, acacia_audio_core::AudioError> {
        let observed = calls.clone();
        block(
            move |_, _, _| {
                observed.fetch_add(1, Ordering::Relaxed);
                Ok(true)
            },
            || {},
            memory,
        )
    }

    let memory = acacia_audio_core::AudioMemory::default();
    let calls = Arc::new(AtomicUsize::new(0));
    memory.set_limit(None, 0).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            prepare(&memory, &calls),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let callback = prepare(&memory, &calls).unwrap();
    let bytes = memory.usage(None).reserved_bytes;
    let retained = callback.clone();
    drop(callback);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    let mut output = AudioBufferList {
        mNumberBuffers: 0,
        mBuffers: [objc2_core_audio_types::AudioBuffer {
            mNumberChannels: 0,
            mDataByteSize: 0,
            mData: std::ptr::null_mut(),
        }],
    };
    // SAFETY: all-zero numeric timestamp fields mark every field invalid.
    let timestamp: AudioTimeStamp = unsafe { std::mem::zeroed() };
    let mut silence = Bool::NO;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert_eq!(retained.call((&mut silence, &timestamp, 0, &mut output)), 0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    drop(retained);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(Arc::strong_count(&calls), 1);
    memory.set_limit(None, bytes - 1).unwrap();
    assert!(matches!(
        prepare(&memory, &calls),
        Err(acacia_audio_core::AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    assert_eq!(Arc::strong_count(&calls), 1);
    memory.set_limit(None, bytes).unwrap();
    let retry = prepare(&memory, &calls).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(retry);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn invalid_framework_arguments_do_not_reach_the_renderer() {
    let failures = Arc::new(AtomicUsize::new(0));
    let observed = failures.clone();
    let callback = block(
        |_, _, _| panic!("invalid pointers must not reach the renderer"),
        move || {
            observed.fetch_add(1, Ordering::Relaxed);
        },
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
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
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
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
