use super::*;

#[test]
fn marker_publication_does_not_wait_for_a_reader_and_has_one_writer() {
    let timeline = PlaybackTimeline::from_frames(
        [(0.0, 0), (48.0, 1)].into_iter(),
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut writer = timeline.take_marker_writer().unwrap();
    assert!(timeline.take_marker_writer().is_none());
    let reader = timeline.markers.as_ref().unwrap().receiver.lock().unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        timeline.record(
            RenderProgress {
                start: 0.0,
                end: 0.002,
                step: 1.0 / 48_000.0,
                frames: 96,
                dsp_sample: 100,
                loop_region: None,
                looping: false,
            },
            Some(&mut writer),
        );
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    drop(reader);
    assert_eq!(
        timeline.poll_marker(),
        Some(VoiceMarker {
            index: 0,
            dsp_sample: 100
        })
    );
    assert_eq!(
        timeline.poll_marker(),
        Some(VoiceMarker {
            index: 1,
            dsp_sample: 148
        })
    );
    assert!(timeline.poll_marker().is_none());
}
