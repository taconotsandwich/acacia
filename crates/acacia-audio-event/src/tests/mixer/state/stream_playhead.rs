use acacia_audio_mixer::voice::stream::{StreamingVoiceConsumer, streaming_voice_with_latency};

const STREAM_RATE: u32 = 48_000;

/// Play `clip` from a primed ring as voice 1, the way the worker feeds a
/// plain stream: the ring starts at clip frame zero.
fn play_stream(
    mixer: &mut MixerEngine,
    clip: &Arc<[f32]>,
    start: VoiceStart,
) -> StreamingVoiceProducer {
    let (producer, stream) = ring(clip);
    mixer
        .apply_command(AudioCommand::PlayStream {
            voice_id: VoiceId(1),
            stream,
            release: None,
            start,
        })
        .unwrap();
    producer
}

/// A primed ring already holding `samples`.
fn ring(samples: &[f32]) -> (StreamingVoiceProducer, StreamingVoiceConsumer) {
    let (mut producer, consumer) = streaming_voice(STREAM_RATE, 1).expect("valid stream");
    assert_eq!(producer.write_interleaved(samples), samples.len());
    (producer, consumer)
}

/// The loop body of `region` repeated, as the worker decodes a looping
/// region into its ring.
fn looped_body(clip: &[f32], region: std::ops::Range<usize>, repeats: usize) -> Vec<f32> {
    (0..repeats)
        .flat_map(|_| clip[region.clone()].iter().copied())
        .collect()
}

fn replace(
    mixer: &mut MixerEngine,
    stream: StreamingVoiceConsumer,
    release: Option<StreamingVoiceConsumer>,
    start_frame: u64,
    loop_region: Option<std::ops::Range<u64>>,
    offset_seconds: f64,
) {
    mixer
        .apply_command(AudioCommand::ReplaceStream {
            voice_id: VoiceId(1),
            stream,
            release,
            start_frame,
            looping: loop_region.is_some(),
            loop_region,
            offset_seconds,
        })
        .unwrap();
}

fn pending_jump(mixer: &MixerEngine) -> Option<u64> {
    mixer
        .active_voices
        .get(&VoiceId(1))
        .unwrap()
        .pending_seek
        .as_ref()
        .map(|pending| pending.at)
}

#[test]
fn a_replacement_stream_takes_over_behind_the_seek_ramp_and_reports_its_clip_offset() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    let monitor = acacia_audio_mixer::voice::monitor::VoiceMonitor::new(
        &[],
        STREAM_RATE,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let old = play_stream(
        &mut mixer,
        &clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..VoiceStart::default()
        },
    );
    let before = render_mono(&mut mixer, 256);
    assert_close(before[255], clip[255]);

    // The game reopened the decoder at frame 2 000: the new ring starts at
    // zero and the command carries the clip offset.
    let (_new, stream) = ring(&clip[2_000..]);
    replace(
        &mut mixer,
        stream,
        None,
        0,
        None,
        2_000.0 / f64::from(STREAM_RATE),
    );
    let output = render_mono(&mut mixer, 512);

    // 96 frames of ramp-out end in silence, the jump lands, 96 frames ramp in.
    assert_eq!(output[95], 0.0);
    assert_close(output[191], clip[2_095]);
    assert_close(output[300], clip[2_204]);
    let max_step = output
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(max_step < 0.01, "step of {max_step} would click");
    assert_eq!(playback_frame(&mixer), 416);
    assert!((monitor.position_seconds() - 2_416.0 / f64::from(STREAM_RATE)).abs() < 1e-9);
    assert_eq!(pending_jump(&mixer), None);
    assert_eq!(mixer.drain_reclaims(), 1);
    assert!(old.consumer_released());
}

#[test]
fn the_jump_waits_in_silence_until_the_replacement_ring_is_primed() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    play_stream(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);

    let (mut producer, stream) =
        streaming_voice_with_latency(STREAM_RATE, 1, 100).expect("valid stream");
    assert_eq!(producer.write_interleaved(&clip[2_000..2_500]), 500);
    replace(
        &mut mixer,
        stream,
        None,
        0,
        None,
        2_000.0 / f64::from(STREAM_RATE),
    );
    let output = render_mono(&mut mixer, 512);

    assert_eq!(output[95], 0.0);
    assert!(output[96..].iter().all(|sample| *sample == 0.0));
    assert_eq!(pending_jump(&mixer), Some(352));
    assert_eq!(playback_frame(&mixer), 768);

    // A quarter of the 100 ms ring primes it; the jump lands on the next block.
    assert_eq!(producer.write_interleaved(&clip[2_500..3_500]), 1_000);
    let output = render_mono(&mut mixer, 256);

    assert_close(output[95], clip[2_095]);
    assert_close(output[255], clip[2_255]);
    assert_eq!(playback_frame(&mixer), 256);
    assert_eq!(pending_jump(&mixer), None);
}

#[test]
fn a_region_replacement_loops_on_its_ring_and_keys_off_into_its_outro() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    play_stream(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);

    let (_body, stream) = ring(&looped_body(&clip, 100..200, 6));
    let (_outro, release) = ring(&clip[200..1_000]);
    replace(&mut mixer, stream, Some(release), 100, Some(100..200), 0.0);
    let output = render_mono(&mut mixer, 512);

    assert_eq!(output[95], 0.0);
    assert_close(output[191], clip[195]);
    assert_close(output[196], clip[100]);
    assert_close(output[511], clip[115]);
    assert_eq!(playback_frame(&mixer), 116);

    mixer
        .apply_command(AudioCommand::KeyOffVoice {
            voice_id: VoiceId(1),
        })
        .unwrap();
    let output = render_mono(&mut mixer, 200);

    assert_close(output[83], clip[199]);
    assert_close(output[84], clip[200]);
    assert_close(output[199], clip[315]);
    let voice = mixer.active_voices.get(&VoiceId(1)).unwrap();
    assert!(!voice.looping);
    assert_eq!(voice.loop_region, None);
    assert_eq!(mixer.drain_reclaims(), 1);
}

#[test]
fn a_second_replacement_retires_the_first_and_keeps_the_jump_time() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    play_stream(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);

    let (first, stream) = ring(&clip[1_000..]);
    replace(
        &mut mixer,
        stream,
        None,
        0,
        None,
        1_000.0 / f64::from(STREAM_RATE),
    );
    render_mono(&mut mixer, 50);
    let (_second, stream) = ring(&clip[2_000..]);
    replace(
        &mut mixer,
        stream,
        None,
        0,
        None,
        2_000.0 / f64::from(STREAM_RATE),
    );

    assert_eq!(mixer.drain_reclaims(), 1);
    assert!(first.consumer_released());
    assert_eq!(pending_jump(&mixer), Some(352));
    let output = render_mono(&mut mixer, 462);

    assert_eq!(output[45], 0.0);
    assert_close(output[141], clip[2_095]);
    assert_close(output[461], clip[2_415]);
}

#[test]
fn replacing_a_stream_never_allocates_on_the_render_thread() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    play_stream(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 64);
    let (_body, stream) = ring(&looped_body(&clip, 1_000..2_000, 2));
    let (_outro, release) = ring(&clip[2_000..]);
    let mut command = Some(AudioCommand::ReplaceStream {
        voice_id: VoiceId(1),
        stream,
        release: Some(release),
        start_frame: 1_000,
        looping: true,
        loop_region: Some(1_000..2_000),
        offset_seconds: 0.0,
    });
    let mut output = vec![0.0f32; 256];

    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        mixer
            .apply_command(command.take().expect("sent once"))
            .unwrap();
        mixer.render(&mut output, 256, 1, STREAM_RATE);
        mixer
            .apply_command(AudioCommand::KeyOffVoice {
                voice_id: VoiceId(1),
            })
            .unwrap();
        mixer.render(&mut output, 256, 1, STREAM_RATE);
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}

#[test]
fn a_replacement_for_a_missing_voice_or_with_an_unlooped_outro_goes_back_to_the_worker() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    let (body, stream) = ring(&clip[..100]);
    let (outro, release) = ring(&clip[100..200]);
    replace(&mut mixer, stream, Some(release), 0, Some(0..100), 0.0);

    assert_eq!(mixer.drain_reclaims(), 2);
    assert!(body.consumer_released());
    assert!(outro.consumer_released());
    assert_eq!(mixer.diagnostics().voices_rejected, 0);

    play_stream(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);
    // An outro has no loop region to leave, so the replacement is rejected.
    let (body, stream) = ring(&clip[1_000..]);
    let (outro, release) = ring(&clip[2_000..]);
    replace(&mut mixer, stream, Some(release), 0, None, 0.0);

    assert_eq!(mixer.diagnostics().voices_rejected, 1);
    assert_eq!(mixer.drain_reclaims(), 1);
    assert_eq!(pending_jump(&mixer), None);
    let output = render_mono(&mut mixer, 8);
    assert_close(output[0], clip[256]);
    assert!(body.consumer_released());
    assert!(outro.consumer_released());
}

#[test]
fn a_replacement_on_a_scheduled_voice_swaps_before_it_starts_without_a_ramp() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    let monitor = acacia_audio_mixer::voice::monitor::VoiceMonitor::new(
        &[],
        STREAM_RATE,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let old = play_stream(
        &mut mixer,
        &clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            start_at: Some((1_000).into()),
            ..VoiceStart::default()
        },
    );
    let (_new, stream) = ring(&clip[2_000..]);
    replace(
        &mut mixer,
        stream,
        None,
        0,
        None,
        2_000.0 / f64::from(STREAM_RATE),
    );

    assert_eq!(mixer.drain_reclaims(), 1);
    assert!(old.consumer_released());
    assert_eq!(monitor.position_seconds(), 2_000.0 / f64::from(STREAM_RATE));
    mixer.advance_clock(1_000);
    let output = render_mono(&mut mixer, 8);

    assert_close(output[0], clip[2_000]);
    assert_close(output[7], clip[2_007]);
}

#[test]
fn a_key_off_while_the_replacement_is_pending_plays_its_region_once_into_the_outro() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let clip = ramp_clip(4_800);
    play_stream(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);
    let (_body, stream) = ring(&looped_body(&clip, 100..200, 6));
    let (_outro, release) = ring(&clip[200..1_000]);
    replace(&mut mixer, stream, Some(release), 100, Some(100..200), 0.0);
    mixer
        .apply_command(AudioCommand::KeyOffVoice {
            voice_id: VoiceId(1),
        })
        .unwrap();
    let output = render_mono(&mut mixer, 512);

    assert_close(output[195], clip[199]);
    assert_close(output[196], clip[200]);
    assert_close(output[511], clip[515]);
    assert!(!mixer.active_voices.get(&VoiceId(1)).unwrap().looping);
}
