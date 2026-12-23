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
        Some(AudioVoiceMarker {
            index: 0,
            dsp_sample: 100
        })
    );
    assert_eq!(
        timeline.poll_marker(),
        Some(AudioVoiceMarker {
            index: 1,
            dsp_sample: 148
        })
    );
    assert!(timeline.poll_marker().is_none());
}

fn full_writer(positions: &[f64]) -> (PlaybackTimeline, MarkerWriter) {
    let timeline = PlaybackTimeline::from_frames(
        positions
            .iter()
            .enumerate()
            .map(|(index, &position)| (position, index as u32)),
        1000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut writer = timeline.take_marker_writer().unwrap();
    while !writer.is_full() {
        writer
            .push(AudioVoiceMarker {
                index: u32::MAX,
                dsp_sample: 0,
            })
            .unwrap();
    }
    (timeline, writer)
}

fn block(start: f64, end: f64, frames: usize, loop_region: Option<Range<f64>>) -> RenderProgress {
    RenderProgress {
        start,
        end,
        step: 0.001,
        frames,
        dsp_sample: 0,
        looping: loop_region.is_some(),
        loop_region,
    }
}

#[test]
fn a_full_writer_counts_every_marker_the_block_crosses_as_dropped() {
    let markers = [10.0, 20.0, 30.0, 40.0];
    for (progress, dropped) in [
        (block(0.010, 0.025, 15, None), 2),
        (block(0.005, 0.025, 20, Some(0.0..0.05)), 2),
        (block(0.030, 0.0, 150, Some(0.0..0.05)), 13),
        (block(0.030, 0.0, 20, Some(0.0..0.05)), 2),
    ] {
        let (timeline, mut writer) = full_writer(&markers);
        timeline.record_markers(progress.clone(), Some(&mut writer));
        assert_eq!(
            timeline.dropped(),
            dropped,
            "{}..{} over {} frames",
            progress.start,
            progress.end,
            progress.frames
        );
        assert!(timeline.poll_marker().is_some_and(|marker| marker.index == u32::MAX));
    }
}

#[test]
fn a_slice_covers_only_the_frames_inside_the_block() {
    let straight = RenderProgress {
        start: 1.0,
        end: 2.5,
        step: 0.25,
        frames: 6,
        dsp_sample: 500,
        loop_region: None,
        looping: false,
    };
    let part = |progress: &RenderProgress, start, end| {
        progress
            .slice(start, end)
            .map(|part| (part.start, part.end, part.frames, part.dsp_sample))
    };
    assert_eq!(part(&straight, 502, 504), Some((1.5, 2.0, 2, 502)));
    assert_eq!(part(&straight, 504, 507), Some((2.0, 2.5, 2, 504)));
    assert_eq!(part(&straight, 0, u64::MAX), Some((1.0, 2.5, 6, 500)));
    assert_eq!(part(&straight, 503, 503), None);
    assert_eq!(part(&straight, 505, 503), None);
    assert_eq!(part(&straight, 506, 600), None);
    let looping = RenderProgress {
        start: 1.5,
        end: 1.0,
        loop_region: Some(1.0..2.0),
        looping: true,
        ..straight
    };
    assert_eq!(part(&looping, 502, 505), Some((1.0, 1.75, 3, 502)));
}
