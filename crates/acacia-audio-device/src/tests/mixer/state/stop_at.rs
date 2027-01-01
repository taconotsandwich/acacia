fn stop_at(mixer: &mut MixerEngine, dsp_sample: u64, fade: AudioFade) {
    mixer
        .apply_command(AudioCommand::StopVoiceAt {
            voice_id: AudioVoiceId::from_raw(1),
            at: dsp_sample.into(),
            fade,
        })
        .unwrap();
}

fn pending_stop(mixer: &MixerEngine) -> Option<u64> {
    mixer.active_voices.get(&AudioVoiceId::from_raw(1)).and_then(|voice| {
        voice
            .pending_stop
            .as_ref()
            .filter(|pending| !pending.started)
            .map(|pending| pending.at.deadline_sample())
    })
}

fn monitored_ramp(
    mixer: &mut MixerEngine,
    clip: &Arc<[f32]>,
    start_at: Option<u64>,
) -> acacia_audio_voice::voice::monitor::AudioVoiceMonitor {
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        mixer,
        clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            start_at: start_at.map(Into::into),
            ..VoiceStart::default()
        },
    );
    monitor
}

#[test]
fn a_scheduled_stop_cuts_the_voice_on_its_sample_inside_a_block() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = monitored_ramp(&mut mixer, &clip, None);
    render_mono(&mut mixer, 256);

    stop_at(&mut mixer, 300, AudioFade::IMMEDIATE);
    assert_eq!(pending_stop(&mixer), Some(300));
    let output = render_mono(&mut mixer, 512);

    assert_close(output[43], clip[299]);
    assert!(output[44..].iter().all(|sample| *sample == 0.0));
    assert!(mixer.active_voices.is_empty());
    let status = monitor.read();
    assert_eq!(status.state, acacia_audio_core::AudioRenderState::Stopped);
    assert_eq!(status.dsp_sample, 300);
    assert_eq!(mixer.drain_reclaims(), 1);
}

#[test]
fn a_scheduled_fade_out_starts_on_its_sample() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = monitored_ramp(&mut mixer, &clip, None);
    render_mono(&mut mixer, 256);

    stop_at(&mut mixer, 300, AudioFade::linear(0.002));
    let output = render_mono(&mut mixer, 512);

    // Full gain up to the stop sample, then 96 frames down to silence.
    assert_close(output[43], clip[299]);
    assert_close(output[44], clip[300] * 95.0 / 96.0);
    assert_close(output[92], clip[348] * 47.0 / 96.0);
    assert_eq!(output[139], 0.0);
    assert!(output[140..].iter().all(|sample| *sample == 0.0));
    assert!(mixer.active_voices.is_empty());
    let status = monitor.read();
    assert_eq!(status.state, acacia_audio_core::AudioRenderState::Stopped);
    assert_eq!(status.dsp_sample, 396);
}

#[test]
fn a_stop_already_due_applies_at_once() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = monitored_ramp(&mut mixer, &clip, None);
    render_mono(&mut mixer, 256);

    stop_at(&mut mixer, 100, AudioFade::linear(0.002));

    assert_eq!(pending_stop(&mixer), None);
    let voice = mixer.active_voices.get(&AudioVoiceId::from_raw(1)).unwrap();
    assert_eq!(voice.state, AudioPlaybackState::Stopping);
    let status = monitor.read();
    assert_eq!(status.state, acacia_audio_core::AudioRenderState::Stopping);
    assert_eq!(status.dsp_sample, 256);

    stop_at(&mut mixer, 256, AudioFade::IMMEDIATE);
    assert!(mixer.active_voices.is_empty());
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Stopped);
}

#[test]
fn a_stop_at_or_before_a_scheduled_start_cancels_the_voice() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = monitored_ramp(&mut mixer, &clip, Some(1_000));
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Scheduled);

    stop_at(&mut mixer, 1_000, AudioFade::linear(0.5));

    assert!(mixer.scheduled_voices.is_empty());
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Stopped);
    assert_eq!(mixer.drain_reclaims(), 1);
    mixer.advance_clock(1_000);
    let output = render_mono(&mut mixer, 64);
    assert!(output.iter().all(|sample| *sample == 0.0));
    assert!(mixer.active_voices.is_empty());
}

#[test]
fn a_stop_after_a_scheduled_start_lands_inside_the_starting_block() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = monitored_ramp(&mut mixer, &clip, Some(1_000));

    stop_at(&mut mixer, 1_010, AudioFade::IMMEDIATE);
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Scheduled);
    mixer.advance_clock(992);
    let output = render_mono(&mut mixer, 64);

    // Silence, ten frames of the clip, then silence again.
    assert!(output[..8].iter().all(|sample| *sample == 0.0));
    assert_close(output[8], clip[0]);
    assert_close(output[17], clip[9]);
    assert!(output[18..].iter().all(|sample| *sample == 0.0));
    assert!(mixer.active_voices.is_empty());
    let status = monitor.read();
    assert_eq!(status.state, acacia_audio_core::AudioRenderState::Stopped);
    assert_eq!(status.dsp_sample, 1_010);
}

#[test]
fn a_later_stop_replaces_the_pending_one_and_an_immediate_stop_wins() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    play_ramp(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);

    stop_at(&mut mixer, 300, AudioFade::IMMEDIATE);
    stop_at(&mut mixer, 400, AudioFade::IMMEDIATE);
    assert_eq!(pending_stop(&mixer), Some(400));

    mixer
        .apply_command(AudioCommand::StopVoice {
            voice_id: AudioVoiceId::from_raw(1),
            fade: AudioFade::linear(0.002),
        })
        .unwrap();
    assert_eq!(pending_stop(&mixer), None);
    let output = render_mono(&mut mixer, 512);

    assert_close(output[0], clip[256] * 95.0 / 96.0);
    assert_eq!(output[95], 0.0);
    assert!(output[96..].iter().all(|sample| *sample == 0.0));
    assert!(mixer.active_voices.is_empty());
}

#[test]
fn a_pending_stop_fades_a_paused_voice_out_from_where_it_paused() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    play_ramp(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);
    mixer
        .apply_command(AudioCommand::PauseVoice { voice_id: AudioVoiceId::from_raw(1) })
        .unwrap();

    stop_at(&mut mixer, 300, AudioFade::linear(0.002));
    let output = render_mono(&mut mixer, 512);

    assert!(output[..44].iter().all(|sample| *sample == 0.0));
    assert_close(output[44], clip[256] * 95.0 / 96.0);
    assert_eq!(output[139], 0.0);
    assert!(mixer.active_voices.is_empty());
}

#[test]
fn a_pending_stop_never_allocates_on_the_render_thread() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    play_ramp(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 64);
    let mut output = vec![0.0f32; 256];

    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        stop_at(&mut mixer, 200, AudioFade::linear(0.002));
        mixer.render(&mut output, 256, 1, 48_000);
        mixer.advance_clock(256);
        mixer.render(&mut output, 256, 1, 48_000);
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(mixer.active_voices.is_empty());
}
