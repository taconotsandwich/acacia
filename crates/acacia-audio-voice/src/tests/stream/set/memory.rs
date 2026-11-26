use super::*;

#[test]
fn insufficient_resize_headroom_preserves_all_decoders_and_release_tails() {
    let memory = acacia_audio_core::AudioMemory::default();
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(2, diagnostics.clone(), &memory).unwrap();
    let table_bytes = memory.usage(None).reserved_bytes;
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let mut consumers = Vec::new();
    for tail in [false, true] {
        let (producer, consumer) = crate::voice::stream::streaming_voice_with_capacity(
            1000,
            1,
            100,
            100,
            None,
            Some(&memory),
        )
        .unwrap();
        consumers.push(consumer);
        let release = if tail {
            let (producer, consumer) = crate::voice::stream::streaming_voice_with_capacity(
                1000,
                1,
                100,
                100,
                None,
                Some(&memory),
            )
            .unwrap();
            consumers.push(consumer);
            Some(producer)
        } else {
            None
        };
        set.open(
            StreamRequest {
                restart: None,
                buffers: acacia_audio_codec::stream::buffers::StreamBufferOptions {
                    ring_ms: 100,
                    decode_frames: 128,
                    prebuffer_percent: 0,
                    refill_percent: 100,
                    ..Default::default()
                },
                source: source(2048, 1000),
                codec: AudioCodec::Wav,
                source_rate: 1000,
                start_frame: 0,
                looping: false,
                loop_region: tail.then_some(0..1024),
                release,
                producer,
                permit: StreamPermit::acquire(&count, 2).unwrap(),
            }
            .prepare()
            .unwrap(),
        );
    }
    set.pump_round(false);
    let before = diagnostics.stream_buffers();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained + 2 * 200 * 4).unwrap();
    assert!(matches!(
        set.configure_buffers(acacia_audio_codec::stream::buffers::StreamBufferOptions {
            ring_ms: 200,
            decode_frames: 128,
            prebuffer_percent: 0,
            ..Default::default()
        }),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(diagnostics.stream_buffers(), before);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    for (index, consumer) in consumers.into_iter().enumerate() {
        assert_eq!(consumer.monitor().capacity_frames(), 100);
        let mut stream = consumer.claim();
        let mut output = [0.0; 8];
        assert_eq!(stream.read_interleaved(&mut output, 8).frames_read, 8);
        let start = if index == 2 { 1024 } else { 0 };
        for (frame, sample) in output.into_iter().enumerate() {
            assert_eq!(sample, (start + frame) as f32 / 2048.0);
        }
    }
    set.clear();
    assert_eq!(memory.usage(None).reserved_bytes, table_bytes);
    drop(set);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn replacing_only_decoder_scratch_reserves_overlap_and_keeps_the_old_policy_on_failure() {
    let memory = acacia_audio_core::AudioMemory::default();
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(1, diagnostics.clone(), &memory).unwrap();
    let table_bytes = memory.usage(None).reserved_bytes;
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let (producer, consumer) =
        crate::voice::stream::streaming_voice_with_capacity(1000, 1, 100, 100, None, Some(&memory))
            .unwrap();
    let buffers = acacia_audio_codec::stream::buffers::StreamBufferOptions {
        ring_ms: 100,
        decode_frames: 128,
        prebuffer_percent: 0,
        refill_percent: 100,
        ..Default::default()
    };
    set.open(
        StreamRequest {
            restart: None,
            buffers,
            source: source(2048, 1000),
            codec: AudioCodec::Wav,
            source_rate: 1000,
            start_frame: 0,
            looping: false,
            loop_region: None,
            release: None,
            producer,
            permit: StreamPermit::acquire(&count, 1).unwrap(),
        }
        .prepare()
        .unwrap(),
    );
    set.pump_round(false);
    let before = diagnostics.stream_buffers();
    let retained = memory.usage(None).reserved_bytes;
    assert!(retained > 800 + 128 * 4);
    let replacement = acacia_audio_codec::stream::buffers::StreamBufferOptions {
        decode_frames: 256,
        ..buffers
    };
    let policy_bytes = size_of::<PreparedPolicies>() as u64;
    memory
        .set_limit(None, retained + policy_bytes + 256 * 4 - 1)
        .unwrap();
    assert!(matches!(
        set.configure_buffers(replacement),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(diagnostics.stream_buffers(), before);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(consumer.monitor().buffered_frames(), 100);
    memory
        .set_limit(None, retained + policy_bytes + 256 * 4)
        .unwrap();
    set.configure_buffers(replacement).unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        retained + (256 - 128) * 4
    );
    assert_eq!(
        memory.usage(None).peak_bytes,
        retained + policy_bytes + 256 * 4
    );
    let mut stream = consumer.claim();
    let mut output = [0.0; 8];
    assert_eq!(stream.read_interleaved(&mut output, 8).frames_read, 8);
    for (frame, value) in output.into_iter().enumerate() {
        assert_eq!(value, frame as f32 / 2048.0);
    }
    set.clear();
    assert_eq!(memory.usage(None).reserved_bytes, table_bytes + 800);
    drop(stream);
    assert_eq!(memory.usage(None).reserved_bytes, table_bytes);
    drop(set);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn stream_slot_storage_is_admitted_before_allocation_and_retained_until_drop() {
    let memory = acacia_audio_core::AudioMemory::default();
    let diagnostics = AudioDiagnostics::default();
    let bytes = 2 * size_of::<Option<OpenStream>>() as u64;
    memory.set_limit(None, bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            StreamSet::new(2, diagnostics.clone(), &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(None, bytes).unwrap();
    let mut set = None;
    let operations = measure_memory_operations(|| {
        set = Some(StreamSet::new(2, diagnostics.clone(), &memory).unwrap());
    });
    assert_eq!(operations.allocated_bytes, bytes);
    assert_eq!(
        memory
            .usage(Some(acacia_audio_core::AudioMemoryCategory::Streams))
            .reserved_bytes,
        bytes
    );
    set.as_mut().unwrap().clear();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(set);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn stream_policy_table_rejection_precedes_decoder_preparation_and_preserves_pcm() {
    let memory = acacia_audio_core::AudioMemory::default();
    let diagnostics = AudioDiagnostics::default();
    let mut set = StreamSet::new(2, diagnostics.clone(), &memory).unwrap();
    let count = StreamCounter::new(&acacia_audio_core::AudioMemory::default()).unwrap();
    let consumer = enqueue(&mut set, &count, 2048, 1000, false, 0);
    set.pump_round(false);
    let before = diagnostics.stream_buffers();
    let retained = memory.usage(None).reserved_bytes;
    let bytes = size_of::<PreparedPolicies>() as u64;
    memory.set_limit(None, retained + bytes - 1).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            set.configure_buffers(acacia_audio_codec::stream::buffers::StreamBufferOptions {
                ring_ms: 200,
                decode_frames: 128,
                ..Default::default()
            }),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(diagnostics.stream_buffers(), before);
    let mut stream = consumer.claim();
    let mut output = [0.0; 8];
    assert_eq!(stream.read_interleaved(&mut output, 8).frames_read, 8);
    for (frame, sample) in output.into_iter().enumerate() {
        assert_eq!(sample, frame as f32 / 2048.0);
    }
}
