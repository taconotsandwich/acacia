use super::*;
use crate::mixer::analysis::AudioAnalyzer;
use acacia_audio_core::AudioClipData;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn take(frames: u32) -> (Tap, AudioRecording) {
    start(
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        AudioRecordingOptions { max_frames: frames },
        None,
        None,
    )
    .unwrap()
}

fn samples(clip: &AudioClip) -> &[f32] {
    let AudioClipData::Buffer(samples) = &clip.data else {
        panic!("buffered clip")
    };
    samples
}

#[test]
fn recording_is_bounded_whole_frame_pcm_and_survives_its_source() {
    let (mut tap, recording) = take(3);
    tap.analyze(&[0.1, 0.2, 0.3, 0.4], 2, 48_000, 0);
    tap.analyze(&[0.5, 0.6, 0.7, 0.8], 2, 48_000, 2);
    assert!(recording.status().limit_reached);
    assert!(recording.status().finished);
    assert!(recording.set_paused(true).is_err());
    drop(tap);
    let recorded = recording.finish();
    assert_eq!(samples(&recorded.clip), [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
    assert_eq!(
        (
            recorded.clip.frames,
            recorded.clip.sample_rate,
            recorded.clip.channels
        ),
        (3, 48_000, 2)
    );
    assert_eq!(recorded.clip.duration, 3.0 / 48_000.0);
    assert_eq!(recorded.status.frames, 3);
    assert_eq!(recorded.status.dropped_frames, 0);
}

#[test]
fn recording_pause_omits_audio_and_source_gaps_are_counted_once() {
    let (mut tap, recording) = take(8);
    tap.write_stamped(
        &[0.1, 0.2],
        AudioPcmRead {
            source_frame: 10,
            ..Default::default()
        },
    );
    recording.set_paused(true).unwrap();
    tap.write_stamped(
        &[0.3, 0.4],
        AudioPcmRead {
            source_frame: 11,
            ..Default::default()
        },
    );
    recording.set_paused(false).unwrap();
    tap.write_stamped(
        &[0.5, 0.6],
        AudioPcmRead {
            source_frame: 12,
            ..Default::default()
        },
    );
    tap.write_stamped(
        &[0.7, 0.8],
        AudioPcmRead {
            source_frame: 16,
            dropped_frames: 3,
            discontinuous: true,
            ..Default::default()
        },
    );
    let recorded = recording.finish();
    assert_eq!(samples(&recorded.clip), [0.1, 0.2, 0.5, 0.6, 0.7, 0.8]);
    assert_eq!(
        (
            recorded.status.dropped_frames,
            recorded.status.discontinuities
        ),
        (3, 1)
    );
    assert!(recorded.status.finished && !recorded.status.paused && !recorded.status.limit_reached);
}

#[test]
fn recording_callback_does_not_allocate_free_or_overwrite_a_finished_take() {
    let (mut tap, recording) = take(4);
    let operations = measure_memory_operations(|| {
        tap.analyze(&[1.0; 4], 2, 48_000, 0);
        tap.reset();
        tap.analyze(&[0.5; 4], 2, 48_000, 2);
        tap.analyze(&[0.0; 4], 2, 48_000, 4);
        tap.finish();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let recorded = recording.finish();
    assert_eq!(
        samples(&recorded.clip),
        [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5]
    );
    assert_eq!(recorded.status.discontinuities, 1);
}

#[test]
fn recording_stop_format_change_and_source_end_preserve_the_take() {
    for mode in 0..3 {
        let (mut tap, recording) = take(4);
        tap.analyze(&[0.25; 2], 2, 48_000, 0);
        match mode {
            0 => recording.stop(),
            1 => tap.analyze(&[0.5; 2], 2, 44_100, 1),
            _ => tap.finish(),
        }
        tap.analyze(&[0.75; 2], 2, 48_000, 2);
        assert!(recording.status().finished);
        let recorded = recording.finish();
        assert_eq!(samples(&recorded.clip), [0.25; 2]);
        assert!(!recorded.status.limit_reached);
    }
}

#[test]
fn recording_refuses_invalid_formats_and_memory_budgets_before_allocating() {
    for (channels, sample_rate, max_frames) in [
        (0, 48_000, 4),
        (65, 48_000, 4),
        (2, 0, 4),
        (2, 48_000, 0),
        (2, 48_000, u32::MAX),
    ] {
        assert!(
            start(
                AudioPcmFormat {
                    channels,
                    sample_rate
                },
                AudioRecordingOptions { max_frames },
                None,
                None,
            )
            .is_err()
        );
    }
}

#[test]
fn finishing_while_the_source_writes_returns_a_whole_committed_prefix() {
    for _ in 0..32 {
        let (mut tap, recording) = take(128);
        let thread = std::thread::spawn(move || {
            for i in 0..128 {
                tap.analyze(&[i as f32; 2], 2, 48_000, i);
            }
        });
        let recorded = recording.finish();
        thread.join().unwrap();
        assert_eq!(
            samples(&recorded.clip).len(),
            recorded.status.frames as usize * 2
        );
        for (i, frame) in samples(&recorded.clip)
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
        {
            assert_eq!(*frame, [i as f32; 2]);
        }
    }
}
