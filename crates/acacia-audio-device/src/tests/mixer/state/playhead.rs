fn ramp_clip(frames: usize) -> Arc<[f32]> {
    (0..frames)
        .map(|frame| frame as f32 / frames as f32)
        .collect::<Vec<_>>()
        .into()
}

fn play_ramp(mixer: &mut MixerEngine, clip: &Arc<[f32]>, start: VoiceStart) {
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::clone(clip),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start,
        })
        .unwrap();
}

fn render_mono(mixer: &mut MixerEngine, frames: usize) -> Vec<f32> {
    let mut output = vec![0.0f32; frames];
    mixer.render(&mut output, frames, 1, 48_000);
    mixer.advance_clock(frames as u64);
    output
}

fn seek(mixer: &mut MixerEngine, frame: u64) {
    mixer
        .apply_command(AudioCommand::SeekVoice {
            voice_id: AudioVoiceId::from_raw(1),
            frame,
        })
        .unwrap();
}

fn set_loop(mixer: &mut MixerEngine, looping: bool, loop_region: Option<std::ops::Range<u64>>) {
    mixer
        .apply_command(AudioCommand::SetVoiceLoop {
            voice_id: AudioVoiceId::from_raw(1),
            looping,
            loop_region,
        })
        .unwrap();
}

fn playback_frame(mixer: &MixerEngine) -> u64 {
    mixer
        .active_voices
        .get(&AudioVoiceId::from_raw(1))
        .unwrap()
        .playback_position
}

fn assert_close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "expected {expected}, got {actual}");
}

#[test]
fn seek_ramps_out_jumps_and_ramps_back_in() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    play_ramp(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 256);

    seek(&mut mixer, 2_000);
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
    assert_eq!(playback_frame(&mixer), 2_000 + 416);
    assert!(
        mixer
            .active_voices
            .get(&AudioVoiceId::from_raw(1))
            .unwrap()
            .pending_seek
            .is_none()
    );
}

#[test]
fn seek_wraps_into_the_loop_region() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(480);
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            looping: true,
            loop_region: Some(100..200),
            ..VoiceStart::default()
        },
    );
    render_mono(&mut mixer, 10);

    seek(&mut mixer, 250);
    let output = render_mono(&mut mixer, 200);

    // 250 wraps to 150; frames 150..200 then 100.. follow the jump.
    assert_close(output[191], clip[145]);
    assert_close(output[199], clip[153]);
    assert_eq!(playback_frame(&mixer), 154);
}

#[test]
fn seek_to_the_end_finishes_a_one_shot_voice() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(480);
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..VoiceStart::default()
        },
    );
    render_mono(&mut mixer, 10);

    seek(&mut mixer, 480);
    let output = render_mono(&mut mixer, 200);

    assert!(output[96..].iter().all(|sample| *sample == 0.0));
    assert!(mixer.active_voices.is_empty());
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Finished);
}

#[test]
fn seek_on_a_scheduled_voice_moves_the_start_without_a_ramp() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            start_at: Some((1_000).into()),
            ..VoiceStart::default()
        },
    );

    seek(&mut mixer, 500);
    assert_eq!(monitor.position_seconds(), 500.0 / 48_000.0);
    mixer.advance_clock(1_000);
    let output = render_mono(&mut mixer, 8);

    assert_close(output[0], clip[500]);
    assert_close(output[7], clip[507]);
}

#[test]
fn seek_onto_a_marker_fires_it_at_the_jump() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let markers = [0.0, 2_000.0 / 48_000.0, 3_000.0 / 48_000.0];
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::new(
        &markers,
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            ..VoiceStart::default()
        },
    );
    render_mono(&mut mixer, 256);
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker::new(0, 0))
    );
    assert_eq!(monitor.read_marker(), None);

    seek(&mut mixer, 2_000);
    render_mono(&mut mixer, 512);

    // The marker sitting on the landing frame fires at the jump sample.
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker::new(1, 352))
    );
    assert_eq!(monitor.read_marker(), None);

    render_mono(&mut mixer, 1_024);
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker::new(2, 1_352))
    );
}

#[test]
fn seek_moves_the_reported_position_even_while_the_bus_is_paused() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            monitor: Some(monitor.clone()),
            bus: AudioBusId::from_raw(1),
            ..VoiceStart::default()
        },
    );
    render_mono(&mut mixer, 10);
    mixer
        .apply_command(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(1),
            paused: true,
        })
        .unwrap();

    seek(&mut mixer, 2_000);
    render_mono(&mut mixer, 200);
    assert_eq!(monitor.position_seconds(), 2_000.0 / 48_000.0);

    mixer
        .apply_command(AudioCommand::SetBusPause {
            bus_id: AudioBusId::from_raw(1),
            paused: false,
        })
        .unwrap();
    let output = render_mono(&mut mixer, 96);
    assert_close(output[95], clip[2_095]);
    assert_eq!(monitor.position_seconds(), 2_096.0 / 48_000.0);
}

#[test]
fn set_loop_region_redirects_a_playing_voice() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(480);
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            looping: true,
            ..VoiceStart::default()
        },
    );
    render_mono(&mut mixer, 10);

    set_loop(&mut mixer, true, Some(300..400));
    let output = render_mono(&mut mixer, 500);

    // The voice plays into the region and loops once it reaches the end.
    assert_close(output[389], clip[399]);
    assert_close(output[390], clip[300]);
    assert_close(output[395], clip[305]);
    assert_eq!(playback_frame(&mixer), 310);

    set_loop(&mut mixer, false, None);
    let output = render_mono(&mut mixer, 480);

    assert_close(output[169], clip[479]);
    assert_eq!(output[170], 0.0);
    render_mono(&mut mixer, 8);
    assert!(mixer.active_voices.is_empty());
}

#[test]
fn an_invalid_loop_region_leaves_the_voice_unchanged() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(480);
    play_ramp(
        &mut mixer,
        &clip,
        VoiceStart {
            looping: true,
            loop_region: Some(100..200),
            ..VoiceStart::default()
        },
    );

    let reversed = std::ops::Range { start: 200, end: 100 };
    set_loop(&mut mixer, false, Some(reversed));
    set_loop(&mut mixer, false, Some(0..481));

    let voice = mixer.active_voices.get(&AudioVoiceId::from_raw(1)).unwrap();
    assert!(voice.looping);
    assert_eq!(voice.loop_region, Some(100..200));
}

#[test]
fn a_second_seek_while_pending_replaces_the_frame_and_keeps_the_jump_time() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    play_ramp(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 10);

    seek(&mut mixer, 1_000);
    render_mono(&mut mixer, 50);
    seek(&mut mixer, 2_000);
    render_mono(&mut mixer, 46);

    let pending = match &mixer
        .active_voices
        .get(&AudioVoiceId::from_raw(1))
        .unwrap()
        .pending_seek
    {
        Some(acacia_audio_mixer::mixer::state::playhead::PendingSeek {
            target: acacia_audio_mixer::mixer::state::playhead::SeekTarget::Frame(frame),
            at,
        }) => Some((*frame, *at)),
        _ => None,
    };
    assert_eq!(pending, Some((2_000, 106)));

    let output = render_mono(&mut mixer, 1);
    assert_close(output[0], clip[2_000] / 96.0);
    assert_eq!(playback_frame(&mixer), 2_001);
}

#[test]
fn seeking_and_relooping_never_allocate_on_the_render_thread() {
    let mut mixer = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let clip = ramp_clip(4_800);
    play_ramp(&mut mixer, &clip, VoiceStart::default());
    render_mono(&mut mixer, 64);
    let mut output = vec![0.0f32; 256];

    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        seek(&mut mixer, 2_000);
        mixer.render(&mut output, 256, 1, 48_000);
        set_loop(&mut mixer, true, Some(100..2_000));
        mixer.render(&mut output, 256, 1, 48_000);
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
}
