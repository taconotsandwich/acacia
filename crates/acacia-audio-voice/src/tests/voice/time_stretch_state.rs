use super::*;
use crate::voice::time_stretch::{AudioTimeStretchQuality, mapping::StreamFrame};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn save(source: &PreparedTimeStretch) -> Vec<u8> {
    let mut bytes = vec![0; source.snapshot_size().unwrap()];
    let operations = measure_memory_operations(|| {
        assert_eq!(source.write_snapshot(&mut bytes.as_mut_slice()).unwrap(), bytes.len());
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    bytes
}

fn fill(source: &mut PreparedTimeStretch, frames: usize, available: u64, looping: bool) {
    source.fill(frames, None, |index, samples| {
        if *index >= available {
            return InputFrame::Pending;
        }
        if *index >= 4096 {
            return InputFrame::End;
        }
        let start = *index;
        for (channel, sample) in samples.iter_mut().enumerate() {
            *sample = ((start * 7 + channel as u64 * 17) as f32 * 0.137).sin() * 0.4;
        }
        *index += 1;
        if looping {
            *index %= 4096;
        }
        InputFrame::Frame {
            position: SourceFrame {
                start: start as f64,
                end: *index as f64,
                advanced: 1.0,
                loop_start: 0.0,
                loop_end: 4096.0,
                looping,
                stream: Some(StreamFrame {
                    route: (start / 1024 % 2) as u8,
                    generation: 13,
                    consumed: start,
                }),
            },
        }
    });
}

#[test]
fn time_stretch_snapshots_keep_stream_gaps_loops_mapping_wrap_and_pcm_queues() {
    for quality in [
        AudioTimeStretchQuality::LowLatency,
        AudioTimeStretchQuality::Balanced,
        AudioTimeStretchQuality::HighQuality,
    ] {
        for channels in [1, 2, 8] {
            for warmup in [0, 1, 300] {
                let options = AudioTimeStretchOptions {
                    tempo: 1.3,
                    transpose_semitones: 7.13,
                    quality,
                };
                let mut original =
                    PreparedTimeStretch::new(options, channels, 48000, &acacia_audio_core::AudioMemory::default())
                        .unwrap();
                for _ in 0..warmup {
                    fill(&mut original, 113, if warmup == 1 { 1000 } else { u64::MAX }, true);
                    original.discard(89);
                }
                if warmup == 300 {
                    assert!(original.input_frames > 16_384);
                }
                let bytes = save(&original);
                let mut restored =
                    PreparedTimeStretch::new(options, channels, 48000, &acacia_audio_core::AudioMemory::default())
                        .unwrap();
                fill(&mut restored, 173, u64::MAX, true);
                restored.discard(89);
                restore(&mut restored, &bytes).unwrap();
                assert_eq!(save(&restored), bytes);
                let operations = measure_memory_operations(|| {
                    for index in 0..97 {
                        let tempo = [0.25, 0.7, 4.0][index % 3];
                        original.options.tempo = tempo;
                        restored.options.tempo = tempo;
                        fill(&mut original, 173, u64::MAX, true);
                        fill(&mut restored, 173, u64::MAX, true);
                        assert_eq!(original.samples(), restored.samples());
                        assert_eq!(original.read_frame, restored.read_frame);
                        for frame in 0..original.available_frames() {
                            let position = original.input_position(frame as f64 + 0.37);
                            assert_eq!(restored.input_position(frame as f64 + 0.37), position);
                            assert_eq!(original.mapping.position(position), restored.mapping.position(position));
                            assert_eq!(
                                original.mapping.get(position.floor() as u64),
                                restored.mapping.get(position.floor() as u64)
                            );
                        }
                        original.discard(137);
                        restored.discard(137);
                    }
                });
                assert_eq!(operations.allocations, 0);
                assert_eq!(operations.deallocations, 0);
                assert_eq!(save(&restored), save(&original));
            }
        }
    }
}

#[test]
fn time_stretch_snapshots_keep_end_draining_and_reset_positions() {
    let options = AudioTimeStretchOptions {
        tempo: 0.7,
        ..Default::default()
    };
    let mut original = PreparedTimeStretch::new(options, 2, 48000, &acacia_audio_core::AudioMemory::default()).unwrap();
    original.reset(4000);
    fill(&mut original, 173, u64::MAX, false);
    assert!(original.source_end.is_some());
    let mut restored = PreparedTimeStretch::new(options, 2, 48000, &acacia_audio_core::AudioMemory::default()).unwrap();
    restore(&mut restored, &save(&original)).unwrap();
    for _ in 0..100 {
        assert_eq!(original.samples(), restored.samples());
        assert_eq!(original.ended(), restored.ended());
        if original.ended() {
            break;
        }
        original.discard(17);
        restored.discard(17);
        fill(&mut original, 173, u64::MAX, false);
        fill(&mut restored, 173, u64::MAX, false);
    }
    assert!(original.ended());
    let bytes = save(&original);
    restore(&mut restored, &bytes).unwrap();
    assert_eq!(save(&restored), bytes);
    original.reset(1234);
    let bytes = save(&original);
    restore(&mut restored, &bytes).unwrap();
    assert_eq!(save(&restored), bytes);
    fill(&mut original, 17, u64::MAX, false);
    fill(&mut restored, 17, u64::MAX, false);
    assert_eq!(original.samples(), restored.samples());
}

#[test]
fn invalid_time_stretch_snapshot_preserves_live_processor_and_mapping() {
    let mut original =
        PreparedTimeStretch::new(Default::default(), 2, 48000, &acacia_audio_core::AudioMemory::default()).unwrap();
    fill(&mut original, 173, u64::MAX, true);
    let bytes = save(&original);
    for fault in 0..15 {
        let mut saved: State = postcard::from_bytes(&bytes).unwrap();
        match fault {
            0 => saved.options.tempo = f32::NAN,
            1 => saved.options.quality = AudioTimeStretchQuality::LowLatency,
            2 => saved.channels = 1,
            3 => saved.sample_rate += 1,
            4 => saved.emitted_position = f64::INFINITY,
            5 => saved.input_frames += 1,
            6 => saved.source_end = Some(u64::MAX),
            7 => saved.ended = true,
            8 => saved.last_input.stream.as_mut().unwrap().route = 2,
            9 => {
                saved.samples.pop();
            }
            10 => saved.samples[0] = f32::NAN,
            11 => saved.positions[0] = -1.0,
            12 => saved.next_position = saved.input_frames as f64 + 1.0,
            13 => saved.last_input.start += 1.0,
            14 => {
                let mut json = serde_json::to_value(&saved.mapping).unwrap();
                json["frames"].as_array_mut().unwrap().pop();
                saved.mapping = serde_json::from_value(json).unwrap();
            }
            _ => unreachable!(),
        }
        let invalid = postcard::to_stdvec(&saved).unwrap();
        assert_eq!(
            restore(&mut original, &invalid),
            Err(AudioProcessorSnapshotError::InvalidState),
            "fault {fault}"
        );
        assert_eq!(save(&original), bytes);
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    for invalid in [&[][..], &bytes[..bytes.len() - 1], &trailing] {
        assert_eq!(
            restore(&mut original, invalid),
            Err(AudioProcessorSnapshotError::InvalidState)
        );
        assert_eq!(save(&original), bytes);
    }
}

#[test]
fn time_stretch_snapshot_rejects_queued_positions_older_than_the_retained_mapping() {
    let options = AudioTimeStretchOptions {
        quality: AudioTimeStretchQuality::LowLatency,
        ..Default::default()
    };
    let mut source = PreparedTimeStretch::new(options, 2, 48000, &acacia_audio_core::AudioMemory::default()).unwrap();
    for _ in 0..200 {
        fill(&mut source, 173, u64::MAX, true);
        source.discard(137);
    }
    assert!(source.input_frames > 16_384);
    let before = save(&source);
    let mut saved: State = postcard::from_bytes(&before).unwrap();
    let mut json = serde_json::to_value(&saved.core).unwrap();
    assert!(!json["positions"].as_array().unwrap().is_empty());
    json["positions"][0]["frame"] = 0.0.into();
    saved.core = serde_json::from_value(json).unwrap();
    let invalid = postcard::to_stdvec(&saved).unwrap();
    assert_eq!(
        restore(&mut source, &invalid),
        Err(AudioProcessorSnapshotError::InvalidState)
    );
    assert_eq!(save(&source), before);
}

fn restore(source: &mut PreparedTimeStretch, bytes: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
    let mut result = Ok(());
    let operations = measure_memory_operations(|| {
        result = source.restore_snapshot(bytes);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    result
}

#[test]
fn a_source_that_ends_before_its_first_frame_still_needs_a_snapshot() {
    let mut source = PreparedTimeStretch::new(
        AudioTimeStretchOptions::default(),
        1,
        48_000,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert!(!source.needs_snapshot());
    source.fill(16, None, |_, _| InputFrame::End);
    assert!(source.ended());
    assert_eq!(
        (source.input_frames, source.read_frame, source.emitted_position),
        (0, 0, 0.0)
    );
    assert!(source.needs_snapshot());
}
