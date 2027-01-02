use super::*;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory, MAX_AUDIO_CHANNELS};

const LIMIT_SAMPLES: usize = 16 * 1024 * 1024;

fn stream(channels: u16) -> RecordedStream {
    RecordedStream {
        id: 1,
        sample_rate: 48_000,
        channels,
        capacity_frames: 4096,
        decoded_capacity_frames: 8192,
        claimed_cursor: Some(AudioStreamCursor {
            generation: (1 << 62) - 1,
            consumed_frames: 10,
        }),
    }
}

fn replay(events: Vec<RecordedStreamEvent>, memory: &AudioMemory) -> (Arc<StreamReplay>, Arc<ReplayFailure>) {
    let failure = ReplayFailure::new(memory).unwrap();
    let replay = StreamReplay::new(
        DspBuffer::copy_from(&events, memory).unwrap(),
        Arc::clone(&failure),
        memory.reserve(AudioMemoryCategory::Recording, 0).unwrap(),
        memory.reserve(AudioMemoryCategory::Streams, 0).unwrap(),
    );
    (Arc::new(replay), failure)
}

#[test]
fn every_stream_event_survives_its_capture_header() {
    let mut events = vec![
        RecordedStreamEvent::Claim {
            generation: 1 << 50,
            consumed: 17,
        },
        RecordedStreamEvent::Primed { value: true },
        RecordedStreamEvent::Primed { value: false },
        RecordedStreamEvent::Rate {
            source_rate: 44_100.25,
            frames: 512,
            output_rate: 48_000,
            dsp_sample: u64::MAX - 1,
            maximum: 2.5,
            result: -0.125,
        },
        RecordedStreamEvent::Cursor {
            generation: 4,
            consumed: 1 << 33,
        },
    ];
    for changed in [None, Some(false), Some(true)] {
        events.push(RecordedStreamEvent::Synchronize {
            changed,
            generation: 9,
            consumed: 11,
        });
    }
    for (status, changed, ended) in [
        (RecordedStreamReadStatus::Running, true, false),
        (RecordedStreamReadStatus::Flushed, false, true),
        (RecordedStreamReadStatus::Ended, true, true),
    ] {
        events.push(RecordedStreamEvent::Pull {
            requested: 256,
            received: 200,
            status,
            changed,
            generation: 6,
            consumed: 1000,
            ended,
            pcm_bits: vec![0.5_f32.to_bits(), 7],
        });
    }
    for event in events {
        let pcm = match &event {
            RecordedStreamEvent::Pull { pcm_bits, .. } => pcm_bits.clone(),
            _ => Vec::new(),
        };
        assert_eq!(RecordedStreamEvent::from_header(event.header(), pcm), event);
    }
}

#[test]
fn replay_traces_share_one_cursor_and_fail_past_the_record() {
    let memory = AudioMemory::default();
    let events = vec![
        RecordedStreamEvent::Primed { value: true },
        RecordedStreamEvent::Cursor {
            generation: 2,
            consumed: 5,
        },
    ];
    let (replay, failure) = replay(events.clone(), &memory);
    let trace = StreamTrace::replay(11, Arc::clone(&replay));
    let clone = trace.clone();
    assert_eq!(trace.id(), 11);
    assert!(trace.replaying());
    assert!(clone.replaying());
    trace.record(RecordedStreamEvent::Primed { value: false });
    assert!(!trace.complete());
    assert_eq!(trace.next(), Some(&events[0]));
    assert_eq!(clone.next(), Some(&events[1]));
    assert!(trace.complete());
    assert!(!failure.failed());
    assert_eq!(trace.next(), None);
    assert!(failure.failed());
}

#[test]
fn fail_marks_only_a_replay() {
    let memory = AudioMemory::default();
    let (replay, failure) = replay(Vec::new(), &memory);
    let trace = StreamTrace::replay(3, replay);
    assert!(trace.complete());
    trace.fail();
    assert!(failure.failed());

    let timeline = Arc::new(crate::Timeline::new(1, &memory).unwrap());
    let buffer = Arc::new(InputCaptureBuffer::new(1024, timeline, &memory).unwrap());
    let first = StreamTrace::capture(&buffer);
    let second = StreamTrace::capture(&buffer);
    assert_ne!(first.id(), second.id());
    assert!(!first.replaying());
    assert_eq!(first.next(), None);
    first.fail();
    assert!(buffer.snapshot().streams.is_empty());
}

#[test]
fn recorded_stream_formats_validate_their_ranges() {
    stream(2).validate().unwrap();
    let channels = MAX_AUDIO_CHANNELS as u16;
    stream(channels).validate().unwrap();
    let largest = RecordedStream {
        capacity_frames: LIMIT_SAMPLES / 3,
        decoded_capacity_frames: LIMIT_SAMPLES / 3,
        claimed_cursor: None,
        ..stream(3)
    };
    largest.validate().unwrap();
    let invalid = [
        RecordedStream { id: 0, ..stream(2) },
        RecordedStream {
            sample_rate: 0,
            ..stream(2)
        },
        stream(0),
        stream(channels + 1),
        RecordedStream {
            capacity_frames: 0,
            ..stream(2)
        },
        RecordedStream {
            capacity_frames: largest.capacity_frames + 1,
            ..largest
        },
        RecordedStream {
            decoded_capacity_frames: 0,
            ..stream(2)
        },
        RecordedStream {
            decoded_capacity_frames: largest.decoded_capacity_frames + 1,
            ..largest
        },
        RecordedStream {
            claimed_cursor: Some(AudioStreamCursor {
                generation: 1 << 62,
                consumed_frames: 0,
            }),
            ..stream(2)
        },
    ];
    for stream in invalid {
        assert!(stream.validate().is_err(), "{stream:?}");
    }
}

#[test]
fn replacements_validate_both_streams_and_the_offset() {
    let replacement = RecordedStreamReplacement {
        voice_id: AudioVoiceId::from_raw(4),
        stream: stream(2),
        release: Some(stream(1)),
        start_frame: 0,
        looping: true,
        loop_region: Some(0..100),
        offset_seconds: 0.5,
    };
    replacement.validate().unwrap();
    for invalid in [
        RecordedStreamReplacement {
            stream: stream(0),
            ..replacement.clone()
        },
        RecordedStreamReplacement {
            release: Some(stream(0)),
            ..replacement.clone()
        },
        RecordedStreamReplacement {
            offset_seconds: f64::NAN,
            ..replacement.clone()
        },
        RecordedStreamReplacement {
            offset_seconds: f64::INFINITY,
            ..replacement.clone()
        },
    ] {
        assert!(invalid.validate().is_err(), "{invalid:?}");
    }
}
