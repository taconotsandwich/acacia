use acacia_audio_voice::voice::stream::StreamingReadStatus;
use acacia_audio_voice::{voice::stream::StreamingVoiceProducer, voice::stream::streaming_voice};
use realfft::num_traits::Signed;

fn apply_streaming_test_voice(
    mixer: &mut MixerEngine,
    voice_id: AudioVoiceId,
    sample_rate: u32,
    channels: u16,
) -> StreamingVoiceProducer {
    let (producer, stream) = streaming_voice(sample_rate, channels).expect("valid streaming voice format");
    mixer
        .apply_command(AudioCommand::PlayStream {
            voice_id,
            stream,
            release: None,
            start: VoiceStart::default(),
        })
        .unwrap();
    producer
}

#[test]
fn a_streaming_voice_plays_the_samples_the_producer_wrote_in_order_and_finishes_when_the_stream_ends() {
    const SAMPLE_RATE: u32 = 48_000;
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let voice_id = AudioVoiceId::from_raw(50);
    let mut producer = apply_streaming_test_voice(&mut mixer, voice_id, SAMPLE_RATE, 1);

    assert_eq!(producer.capacity_frames(), 5_760);
    assert_eq!(producer.write_interleaved(&[0.25, -0.5, 0.75]), 3);
    producer.finish();

    let mut output = [1.0; 5];
    mixer.render(&mut output, 5, 1, SAMPLE_RATE);

    assert_eq!(output, [0.25, -0.5, 0.75, 0.0, 0.0]);
    assert_eq!(producer.underrun_frames(), 0);
    assert!(!mixer.active_voices.contains_key(&voice_id));
}

#[test]
fn a_producer_that_stops_writing_makes_the_voice_emit_silence_and_counts_every_missing_frame() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    const SAMPLE_RATE: u32 = 48_000;
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let voice_id = AudioVoiceId::from_raw(51);
    let (mut producer, stream) = streaming_voice(SAMPLE_RATE, 2).expect("valid stream");
    assert_eq!(
        producer.allocated_sample_bytes() + stream.allocated_sample_bytes(),
        92_160
    );
    assert_eq!(producer.write_interleaved(&[0.5, 0.5, -0.25, -0.25]), 2);
    mixer.prepare_render(RenderLimits::new(5, 1), SAMPLE_RATE).unwrap();
    let mut play = Some(AudioCommand::PlayStream {
        voice_id,
        stream,
        release: None,
        start: VoiceStart::default(),
    });

    let mut output = [1.0; 5];
    let operations = measure_memory_operations(|| {
        mixer
            .apply_command(play.take().expect("play command is sent once"))
            .unwrap();
        mixer.render(&mut output, 5, 1, SAMPLE_RATE);
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(output, [0.5, -0.25, 0.0, 0.0, 0.0]);
    assert_eq!(producer.underrun_frames(), 3);
    assert!(mixer.active_voices.contains_key(&voice_id));
    let diagnostics = mixer.diagnostics();
    assert_eq!(diagnostics.stream_starvations, 1);
    assert_eq!(diagnostics.stream_underrun_frames, 3);
}

#[test]
fn streaming_voice_monitoring_tracks_buffered_and_underrun_frames_from_either_handle() {
    const SAMPLE_RATE: u32 = 1_000;
    let (mut producer, consumer) = streaming_voice(SAMPLE_RATE, 1).expect("valid stream");
    let monitor = consumer.monitor();
    assert_eq!(
        monitor.cursor(),
        Some(acacia_audio_capture_api::AudioStreamCursor {
            generation: producer.generation(),
            consumed_frames: 0,
        })
    );

    assert!(!monitor.is_claimed());
    assert!(!monitor.is_active());
    let mut source = consumer.claim();
    assert!(monitor.is_claimed());
    assert!(monitor.is_active());

    let capacity_frames = producer.capacity_frames();
    assert_eq!(producer.buffered_frames(), 0);
    assert_eq!(producer.writable_frames(), capacity_frames);
    assert_eq!(monitor.buffered_frames(), 0);
    assert_eq!(producer.write_interleaved(&[1.0, 2.0, 3.0, 4.0]), 4);
    assert_eq!(producer.buffered_frames(), 4);
    assert_eq!(producer.writable_frames(), capacity_frames - 4);
    assert_eq!(monitor.buffered_frames(), producer.buffered_frames());

    let mut first_output = [0.0; 2];
    let first_read = source.read_interleaved(&mut first_output, 2);
    assert_eq!(first_read.status, StreamingReadStatus::Running);
    assert_eq!(first_output, [1.0, 2.0]);
    assert_eq!(monitor.cursor().expect("stable cursor").consumed_frames, 2);
    assert_eq!(producer.buffered_frames(), 2);
    assert_eq!(producer.writable_frames(), capacity_frames - 2);
    assert_eq!(monitor.buffered_frames(), producer.buffered_frames());

    let mut starved_output = [0.0; 4];
    let starved_read = source.read_interleaved(&mut starved_output, 4);
    assert_eq!(starved_read.status, StreamingReadStatus::Running);
    assert_eq!(starved_output, [3.0, 4.0, 0.0, 0.0]);
    assert_eq!(monitor.buffered_frames(), 0);
    assert_eq!(producer.writable_frames(), capacity_frames);
    assert_eq!(monitor.underrun_frames(), 2);
    assert_eq!(monitor.underrun_frames(), producer.underrun_frames());
    assert_eq!(monitor.cursor().expect("stable cursor").consumed_frames, 4);

    assert_eq!(producer.write_interleaved(&[5.0, 6.0, 7.0]), 3);
    assert_eq!(monitor.buffered_frames(), 3);
    assert_eq!(producer.writable_frames(), capacity_frames - 3);
    let generation = producer.flush();
    assert_eq!(producer.buffered_frames(), 0);
    assert_eq!(producer.writable_frames(), capacity_frames);
    assert_eq!(monitor.buffered_frames(), producer.buffered_frames());
    assert_eq!(monitor.underrun_frames(), 2);
    assert_eq!(monitor.ended_generation(), None);
    assert_eq!(
        monitor.cursor(),
        Some(acacia_audio_capture_api::AudioStreamCursor {
            generation,
            consumed_frames: 0,
        })
    );

    let ended_generation = producer.generation();
    assert_eq!(producer.write_interleaved(&[8.0, 9.0]), 2);
    producer.finish();
    let mut ending_output = [0.0; 2];
    let ending_read = source.read_interleaved(&mut ending_output, 2);
    assert_eq!(ending_read.status, StreamingReadStatus::Ended);
    assert_eq!(ending_output, [8.0, 9.0]);
    assert_eq!(monitor.ended_generation(), Some(ended_generation));
    assert_eq!(monitor.cursor().expect("stable cursor").consumed_frames, 2);

    drop(source);
    assert!(monitor.is_claimed());
    assert!(!monitor.is_active());
    assert!(!monitor.is_released(), "the producer still owns the ring");
    drop(producer);
    assert!(monitor.is_released());
}

#[test]
fn a_streaming_voice_monitor_shares_the_ring_without_its_own_sample_storage() {
    use acacia_audio_voice::voice::stream::StreamingVoiceMonitor;
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let (producer, consumer) = streaming_voice(48_000, 2).expect("valid stream");
    let sample_bytes = producer.allocated_sample_bytes() + consumer.allocated_sample_bytes();
    let mut monitors = None;
    let operations = measure_memory_operations(|| {
        let monitor = consumer.monitor();
        monitors = Some((monitor.clone(), monitor));
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(
        std::mem::size_of::<StreamingVoiceMonitor>(),
        std::mem::size_of::<usize>()
    );
    assert_eq!(
        producer.allocated_sample_bytes() + consumer.allocated_sample_bytes(),
        sample_bytes
    );
    let (first, second) = monitors.expect("monitors were created");
    drop(consumer);
    drop(producer);
    assert!(!first.is_released(), "the second monitor still owns the ring");
    drop(second);
    assert!(first.is_released());
}

#[test]
fn a_flush_makes_samples_written_before_it_unreachable_and_plays_the_first_new_sample_first() {
    const SAMPLE_RATE: u32 = 48_000;
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let mut producer = apply_streaming_test_voice(&mut mixer, AudioVoiceId::from_raw(52), SAMPLE_RATE, 1);

    assert_eq!(producer.write_interleaved(&[9.0, 8.0, 7.0]), 3);
    let old_generation = producer.generation();
    let new_generation = producer.flush();
    assert_ne!(new_generation, old_generation);
    assert_eq!(producer.write_interleaved(&[0.125, -0.25]), 2);
    producer.finish();

    let mut output = [1.0; 4];
    mixer.render(&mut output, 4, 1, SAMPLE_RATE);

    assert_eq!(output, [0.125, -0.25, 0.0, 0.0]);
    assert_eq!(producer.underrun_frames(), 0);
    assert!(mixer.active_voices.is_empty());
}

#[test]
fn a_flush_issued_while_the_consumer_is_mid_buffer_does_not_play_a_stale_sample() {
    use std::sync::atomic::{AtomicBool, Ordering};

    const SAMPLE_RATE: u32 = 48_000;
    let (mut producer, consumer) = streaming_voice(SAMPLE_RATE, 1).expect("valid stream");
    assert_eq!(producer.write_interleaved(&[1.0, 2.0, 3.0]), 3);
    let mut source = consumer.claim();
    let start_flush = Arc::new(AtomicBool::new(false));
    let flush_published = Arc::new(AtomicBool::new(false));
    let producer_start_flush = Arc::clone(&start_flush);
    let producer_flush_published = Arc::clone(&flush_published);
    let producer_thread = std::thread::spawn(move || {
        while !producer_start_flush.load(Ordering::Acquire) {
            std::hint::spin_loop();
        }
        producer.flush_with_test_hook(|| {
            producer_flush_published.store(true, Ordering::Release);
        });
        assert_eq!(producer.write_interleaved(&[4.0, 5.0]), 2);
        producer.finish();
        producer
    });

    let mut interrupted_output = [0.0; 3];
    let interrupted = source.read_interleaved_with_test_hook(&mut interrupted_output, 3, || {
        start_flush.store(true, Ordering::Release);
        while !flush_published.load(Ordering::Acquire) {
            std::hint::spin_loop();
        }
    });
    assert_eq!(interrupted.status, StreamingReadStatus::Flushed);
    assert_eq!(interrupted_output, [0.0, 0.0, 0.0]);

    let producer = producer_thread.join().expect("producer thread succeeds");
    let mut post_flush_output = [0.0; 2];
    let post_flush = source.read_interleaved(&mut post_flush_output, 2);

    assert_eq!(post_flush.status, StreamingReadStatus::Ended);
    assert_eq!(post_flush_output, [4.0, 5.0]);
    assert_eq!(producer.underrun_frames(), 0);
}

#[test]
fn sample_rate_conversion_on_a_streaming_voice_matches_the_same_samples_played_from_a_buffer() {
    const SOURCE_RATE: u32 = 24_000;
    const OUTPUT_RATE: u32 = 48_000;
    const OUTPUT_FRAMES: usize = 8;
    let samples = [0.0, 1.0, 0.0, -1.0];

    let mut buffer_mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    buffer_mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(54),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: Arc::from(samples),
            clip_sample_rate: SOURCE_RATE,
            clip_channels: 1,
            start: VoiceStart::default(),
        })
        .unwrap();

    let mut stream_mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let mut producer = apply_streaming_test_voice(&mut stream_mixer, AudioVoiceId::from_raw(55), SOURCE_RATE, 1);
    assert_eq!(producer.write_interleaved(&samples), samples.len());
    producer.finish();

    let mut buffer_output = [0.0; OUTPUT_FRAMES];
    let mut stream_output = [0.0; OUTPUT_FRAMES];
    buffer_mixer.render(&mut buffer_output, OUTPUT_FRAMES, 1, OUTPUT_RATE);
    stream_mixer.render(&mut stream_output, OUTPUT_FRAMES, 1, OUTPUT_RATE);

    assert!(buffer_output.iter().all(|sample| sample.is_finite()));
    assert!(buffer_output.iter().any(|sample| sample.abs() > 0.5));
    assert_eq!(stream_output, buffer_output);
}

#[test]
fn streaming_resampling_keeps_the_consumed_cursor_within_two_source_frames_over_two_minutes() {
    const SOURCE_RATE: u32 = 48_000;
    const OUTPUT_RATE: u32 = 44_100;
    const CALLBACK_FRAMES: usize = 512;
    const CALLBACKS: usize = 10_336;

    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    mixer
        .prepare_render(RenderLimits::new(CALLBACK_FRAMES, 1), OUTPUT_RATE)
        .unwrap();
    let mut producer = apply_streaming_test_voice(&mut mixer, AudioVoiceId::from_raw(56), SOURCE_RATE, 1);
    let refill = vec![0.25; producer.capacity_frames()];
    assert_eq!(producer.write_interleaved(&refill), refill.len());
    let mut output = [0.0; CALLBACK_FRAMES];
    let mut max_drift_frames = 0.0_f64;

    for callback in 1..=CALLBACKS {
        mixer.render(&mut output, CALLBACK_FRAMES, 1, OUTPUT_RATE);
        let cursor = producer.cursor().expect("cursor is stable between callbacks");
        let expected = callback as f64 * CALLBACK_FRAMES as f64 * SOURCE_RATE as f64 / OUTPUT_RATE as f64;
        max_drift_frames = max_drift_frames.max((cursor.consumed_frames as f64 - expected).abs());

        let writable = producer.writable_frames();
        assert_eq!(producer.write_interleaved(&refill[..writable]), writable);
    }

    let consumed = producer.cursor().expect("cursor after rendering").consumed_frames;
    eprintln!("streaming resample cursor: consumed={consumed} max_drift_frames={max_drift_frames:.6}");
    assert!(consumed > 0, "the mixer must consume source frames");
    assert_eq!(producer.underrun_frames(), 0);
    assert!(
        max_drift_frames <= 2.0,
        "cursor drifted {max_drift_frames:.6} source frames"
    );
}

#[test]
fn resampled_cursor_retains_fractional_phase_through_repeated_underruns() {
    const SOURCE_RATE: u32 = 48_000;
    const OUTPUT_RATE: u32 = 44_100;
    const CALLBACK_FRAMES: usize = 512;
    const SUPPLIED_FRAMES: usize = 137;
    const CALLBACKS: usize = 256;

    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    mixer
        .prepare_render(RenderLimits::new(CALLBACK_FRAMES, 1), OUTPUT_RATE)
        .unwrap();
    let mut producer = apply_streaming_test_voice(&mut mixer, AudioVoiceId::from_raw(58), SOURCE_RATE, 1);
    let supplied = [0.25; SUPPLIED_FRAMES];
    let mut output = [0.0; CALLBACK_FRAMES];
    let mut max_drift_frames = 0.0_f64;

    for callback in 1..=CALLBACKS {
        assert_eq!(producer.write_interleaved(&supplied), SUPPLIED_FRAMES);
        mixer.render(&mut output, CALLBACK_FRAMES, 1, OUTPUT_RATE);
        let cursor = producer.cursor().expect("cursor after partial callback");
        let expected = callback as f64 * CALLBACK_FRAMES as f64 * SOURCE_RATE as f64 / OUTPUT_RATE as f64
            - producer.underrun_frames() as f64;
        max_drift_frames = max_drift_frames.max((cursor.consumed_frames as f64 - expected).abs());
    }

    let cursor = producer.cursor().expect("cursor after underruns");
    let underrun_frames = producer.underrun_frames();
    eprintln!(
        "streaming resample underruns: consumed={} underrun_frames={underrun_frames} max_drift_frames={max_drift_frames:.6}",
        cursor.consumed_frames
    );
    assert!(cursor.consumed_frames > 0);
    assert!(underrun_frames > 0, "the test must induce underruns");
    assert!(
        max_drift_frames <= 3.0,
        "cursor drifted {max_drift_frames:.6} source frames across repeated underruns"
    );
}

#[test]
fn a_paused_resampled_stream_does_not_advance_its_consumed_cursor() {
    const SOURCE_RATE: u32 = 48_000;
    const OUTPUT_RATE: u32 = 44_100;
    const CALLBACK_FRAMES: usize = 512;

    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    mixer
        .prepare_render(RenderLimits::new(CALLBACK_FRAMES, 1), OUTPUT_RATE)
        .unwrap();
    let voice_id = AudioVoiceId::from_raw(57);
    let mut producer = apply_streaming_test_voice(&mut mixer, voice_id, SOURCE_RATE, 1);
    let samples = vec![0.25; producer.capacity_frames()];
    assert_eq!(producer.write_interleaved(&samples), samples.len());
    let mut output = [0.0; CALLBACK_FRAMES];

    mixer.render(&mut output, CALLBACK_FRAMES, 1, OUTPUT_RATE);
    let before_pause = producer.cursor().expect("cursor after playback").consumed_frames;
    assert!(before_pause > 0);
    mixer.apply_command(AudioCommand::PauseVoice { voice_id }).unwrap();
    for _ in 0..8 {
        mixer.render(&mut output, CALLBACK_FRAMES, 1, OUTPUT_RATE);
    }
    assert_eq!(
        producer.cursor().expect("cursor while paused").consumed_frames,
        before_pause
    );

    mixer.apply_command(AudioCommand::ResumeVoice { voice_id }).unwrap();
    mixer.render(&mut output, CALLBACK_FRAMES, 1, OUTPUT_RATE);
    assert!(producer.cursor().expect("cursor after resume").consumed_frames > before_pause);
}

#[test]
fn ring_positions_past_two_to_the_thirty_second_play_the_same_samples_as_positions_from_zero() {
    const SOURCE_RATE: u32 = 44_100;
    const OUTPUT_RATE: u32 = 48_000;
    const CALLBACK_FRAMES: usize = 512;
    const CALLBACKS: usize = 32;
    const FLUSH_CALLBACK: usize = 16;
    // A 32-bit position seeded this far below 2^32 wraps inside the first
    // fill, and the reads cross it before the flush.
    const BEFORE_WRAP: u64 = 3_001;

    let play = |seed: u64| {
        let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
        mixer
            .prepare_render(RenderLimits::new(CALLBACK_FRAMES, 2), OUTPUT_RATE)
            .unwrap();
        let (mut producer, stream) = streaming_voice(SOURCE_RATE, 2).expect("valid stream");
        producer.seed_position(seed);
        mixer
            .apply_command(AudioCommand::PlayStream {
                voice_id: AudioVoiceId::from_raw(59),
                stream,
                release: None,
                start: VoiceStart::default(),
            })
            .unwrap();
        let mut written = 0_usize;
        let mut output = Vec::with_capacity(CALLBACKS * CALLBACK_FRAMES * 2);
        let mut block = [0.0; CALLBACK_FRAMES * 2];
        for callback in 0..CALLBACKS {
            if callback == FLUSH_CALLBACK {
                let consumed = producer.cursor().expect("stable cursor").consumed_frames;
                assert!(consumed > BEFORE_WRAP, "reads cross 2^32 before the flush");
                producer.flush();
            }
            let samples: Vec<f32> = (written..written + producer.writable_frames())
                .flat_map(|frame| {
                    let value = (frame % 1_000) as f32 / 1_000.0;
                    [value, -value]
                })
                .collect();
            written += producer.write_interleaved(&samples);
            mixer.render(&mut block, CALLBACK_FRAMES, 2, OUTPUT_RATE);
            output.extend_from_slice(&block);
        }
        (output, producer.underrun_frames(), producer.cursor())
    };

    let wrapped = play((1 << 32) - BEFORE_WRAP);
    assert!(wrapped.0.iter().any(|sample| sample.abs() > 0.1));
    assert_eq!(wrapped, play(0));
}

#[test]
fn loop_regions_past_two_to_the_thirty_second_frames_loop_and_release_like_regions_near_zero() {
    const SOURCE_RATE: u32 = 44_100;
    const OUTPUT_RATE: u32 = 48_000;
    const CALLBACK_FRAMES: usize = 512;
    const CALLBACKS: usize = 24;
    const KEY_OFF_CALLBACK: usize = 12;
    const LEAD_IN: u64 = 300;
    const LOOP_FRAMES: u64 = 1_000;
    const OUTRO_FRAMES: usize = 2_000;
    // Every frame and sample position of the voice is past 2^32, so a 32-bit
    // position or loop bound would truncate it.
    const PAST: u64 = (1 << 32) + 3_001;

    // The source frame the decoder writes as the ring's `frame`: the lead-in,
    // then the loop region over and over.
    let source_frame = |frame: u64| {
        if frame < LEAD_IN + LOOP_FRAMES {
            frame
        } else {
            LEAD_IN + (frame - LEAD_IN) % LOOP_FRAMES
        }
    };
    let play = |base: u64| {
        let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
        mixer
            .prepare_render(RenderLimits::new(CALLBACK_FRAMES, 2), OUTPUT_RATE)
            .unwrap();
        let (mut body, stream) = streaming_voice(SOURCE_RATE, 2).expect("valid stream");
        let (mut outro, release) = streaming_voice(SOURCE_RATE, 2).expect("valid stream");
        let outro_samples: Vec<f32> = (0..OUTRO_FRAMES)
            .flat_map(|frame| {
                let value = 0.5 + (frame % 500) as f32 / 1_000.0;
                [value, -value]
            })
            .collect();
        assert_eq!(outro.write_interleaved(&outro_samples), OUTRO_FRAMES);
        outro.finish();
        mixer
            .apply_command(AudioCommand::PlayStream {
                voice_id: AudioVoiceId::from_raw(60),
                stream,
                release: Some(release),
                start: VoiceStart {
                    start_frame: base,
                    looping: true,
                    loop_region: Some(base + LEAD_IN..base + LEAD_IN + LOOP_FRAMES),
                    ..VoiceStart::default()
                },
            })
            .unwrap();
        let mut written = 0_u64;
        let mut output = Vec::with_capacity(CALLBACKS * CALLBACK_FRAMES * 2);
        let mut positions = Vec::with_capacity(CALLBACKS);
        let mut block = [0.0; CALLBACK_FRAMES * 2];
        for callback in 0..CALLBACKS {
            if callback == KEY_OFF_CALLBACK {
                mixer
                    .apply_command(AudioCommand::KeyOffVoice { voice_id: AudioVoiceId::from_raw(60) })
                    .unwrap();
            }
            let samples: Vec<f32> = (written..written + body.writable_frames() as u64)
                .flat_map(|frame| {
                    let value = source_frame(frame) as f32 / 4_000.0;
                    [value, -value]
                })
                .collect();
            written += body.write_interleaved(&samples) as u64;
            mixer.render(&mut block, CALLBACK_FRAMES, 2, OUTPUT_RATE);
            output.extend_from_slice(&block);
            // Source frames relative to `base`, while the voice plays.
            positions.push(
                mixer
                    .active_voices
                    .get(&AudioVoiceId::from_raw(60))
                    .map(|voice| (voice.playback_position / 2).wrapping_sub(base)),
            );
        }
        (output, positions, body.underrun_frames())
    };

    let past = play(PAST);
    let looped = &past.1[..KEY_OFF_CALLBACK];
    assert!(
        looped.windows(2).any(|pair| pair[1] < pair[0]),
        "the body wraps to its loop start before key-off: {looped:?}"
    );
    assert!(
        looped.iter().flatten().all(|frame| *frame < LEAD_IN + LOOP_FRAMES),
        "the body stays inside its loop region before key-off: {looped:?}"
    );
    assert!(
        past.1.iter().flatten().any(|frame| *frame > LEAD_IN + LOOP_FRAMES),
        "key-off plays on past the loop end into the outro: {:?}",
        past.1
    );
    assert_eq!(past.1.last(), Some(&None), "the voice ends with its outro");
    assert_eq!(past, play(0));
}
