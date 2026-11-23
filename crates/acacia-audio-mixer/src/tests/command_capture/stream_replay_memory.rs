use super::*;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn format() -> RecordedStream {
    RecordedStream {
        id: 9,
        sample_rate: 48_000,
        channels: 1,
        capacity_frames: 8,
        decoded_capacity_frames: 8,
        claimed_cursor: None,
    }
}

fn commands() -> Vec<AudioCommandRecord> {
    vec![AudioCommandRecord {
        sequence: 0,
        submitted_dsp_sample: 0,
        disposition: AudioCommandDisposition::Dispatched,
        application: None,
        command: RecordedAudioCommand::StreamReplacement {
            replacement: Box::new(crate::command_capture::RecordedStreamReplacement {
                voice_id: acacia_audio_core::VoiceId(0),
                stream: format(),
                release: None,
                start_frame: 0,
                looping: false,
                loop_region: None,
                offset_seconds: 0.0,
            }),
        },
    }]
}

fn observations() -> Vec<RecordedStreamObservation> {
    vec![RecordedStreamObservation {
        stream: 9,
        event: RecordedStreamEvent::Pull {
            requested: 4,
            received: 4,
            status: RecordedStreamReadStatus::Running,
            changed: false,
            generation: 1,
            consumed: 4,
            ended: false,
            pcm_bits: vec![0.25_f32.to_bits(); 4],
        },
    }]
}

#[test]
fn stream_history_storage_follows_the_last_trace_and_reads_without_allocating() {
    let memory = AudioMemory::default();
    let commands = commands();
    let observations = observations();
    let input_bytes =
        (observations.capacity() * size_of::<RecordedStreamObservation>()) as u64 + 16;
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut registry = None;
    let allocations = measure_memory_operations(|| {
        registry = Some(StreamReplayRegistry::new(&commands, observations, None, &memory).unwrap());
    });
    assert_eq!(
        memory.usage(None).reserved_bytes,
        allocations.allocated_bytes + input_bytes - allocations.deallocated_bytes
    );
    let registry = registry.unwrap();
    let trace = registry.traces[0].1.clone();
    drop(registry);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Streams))
            .reserved_bytes,
        16
    );
    let operations = measure_memory_operations(|| {
        assert!(
            matches!(trace.next(), Some(RecordedStreamEvent::Pull { pcm_bits, .. }) if pcm_bits == &[0.25_f32.to_bits(); 4])
        );
        assert!(trace.next().is_none());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(
        trace
            .replay
            .as_ref()
            .unwrap()
            .failed
            .value
            .load(Ordering::Relaxed)
    );
    drop(trace);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replay_stream_ring_refusal_preserves_the_recipe_for_retry() {
    let memory = AudioMemory::default();
    let mut registry = StreamReplayRegistry::new(&commands(), vec![], None, &memory).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 63)
        .unwrap();
    assert!(matches!(
        registry.prepare(format()),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 64)
        .unwrap();
    let consumer = registry.prepare(format()).unwrap();
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Streams))
            .reserved_bytes,
        64
    );
    assert!(registry.prepare(format()).is_err());
    drop(registry);
    assert_eq!(
        memory
            .usage(Some(AudioMemoryCategory::Streams))
            .reserved_bytes,
        64
    );
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn stream_history_rejection_releases_partial_preparation() {
    let memory = AudioMemory::default();
    let commands = commands();
    drop(StreamReplayRegistry::new(&commands, observations(), None, &memory).unwrap());
    let peak = memory.usage(None).peak_bytes;
    for limit in [0, peak - 1] {
        memory.set_limit(None, limit).unwrap();
        assert!(matches!(
            StreamReplayRegistry::new(&commands, observations(), None, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    memory.set_limit(None, peak).unwrap();
    drop(StreamReplayRegistry::new(&commands, observations(), None, &memory).unwrap());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let mut invalid = observations();
    invalid[0].stream = 999;
    assert!(StreamReplayRegistry::new(&commands, invalid, None, &memory).is_err());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
