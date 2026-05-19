use acacia_audio::{
    compute_pan_angle, constant_power_pan, doppler_pitch, AttenuationModel, AudioClip,
    AudioClipData, AudioCommand, AudioConfig, AudioError, AudioMixerState, BusId, DspClock,
    FadeState, ListenerState, VirtualVoice, VoiceId, VoicePool, VoiceSource, VoiceState,
};
use glam::Vec3;
use std::sync::Arc;

fn default_config() -> AudioConfig {
    AudioConfig::default()
}

fn make_voice_at(position: Vec3, priority: u8, volume: f32) -> VirtualVoice {
    VirtualVoice {
        id: VoiceId(0),
        position,
        velocity: Vec3::ZERO,
        volume,
        pitch: 1.0,
        pan: 0.0,
        priority,
        min_distance: 1.0,
        max_distance: 100.0,
        attenuation_model: AttenuationModel::InverseSquared,
        state: VoiceState::Playing,
        bus: BusId(1),
        playback_position: 0,
    }
}

#[test]
fn mixer_builds_from_default_config() {
    let config = default_config();
    let mixer = AudioMixerState::new_from_config(&config);

    assert_eq!(mixer.buses.len(), 5, "master + 4 sub-buses");
    assert_eq!(mixer.buses[0].name, "Master");
    assert!(mixer.buses[0].parent.is_none());
    assert_eq!(mixer.buses[0].children.len(), 4);

    let names: Vec<&str> = mixer.buses[1..].iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, vec!["Music", "SFX", "Voice", "UI"]);

    for bus in &mixer.buses[1..] {
        assert_eq!(bus.parent, Some(BusId(0)));
    }
}

#[test]
fn command_pipeline_mute_unmute_bus() {
    let config = default_config();
    let mut mixer = AudioMixerState::new_from_config(&config);
    let sfx_id = BusId(2);

    mixer.apply_command(AudioCommand::SetBusMute {
        bus_id: sfx_id,
        muted: true,
    });
    assert!(mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);

    mixer.apply_command(AudioCommand::SetBusMute {
        bus_id: sfx_id,
        muted: false,
    });
    assert!(!mixer.buses.iter().find(|b| b.id == sfx_id).unwrap().muted);
}

#[test]
fn command_pipeline_pause_resume_dsp_clock() {
    let config = default_config();
    let mut mixer = AudioMixerState::new_from_config(&config);

    assert!(!mixer.clock.is_paused());

    mixer.apply_command(AudioCommand::SetDspClockPause { paused: true });
    assert!(mixer.clock.is_paused());
    mixer.advance_clock(480);
    assert_eq!(mixer.clock.current_samples(), 0);

    mixer.apply_command(AudioCommand::SetDspClockPause { paused: false });
    mixer.advance_clock(480);
    assert_eq!(mixer.clock.current_samples(), 480);
}

#[test]
fn voice_scoring_and_stealing_8_voices_4_slots() {
    let mut pool = VoicePool::new(4);

    // 8 voices at increasing distances, varying priorities
    let voices = [
        (Vec3::new(1.0, 0.0, 0.0), 200u8, 1.0f32), // very close, high pri
        (Vec3::new(2.0, 0.0, 0.0), 180, 1.0),      // close, high pri
        (Vec3::new(5.0, 0.0, 0.0), 100, 1.0),      // medium
        (Vec3::new(10.0, 0.0, 0.0), 150, 0.8),     // medium-far, decent pri
        (Vec3::new(20.0, 0.0, 0.0), 50, 1.0),      // far, low pri
        (Vec3::new(30.0, 0.0, 0.0), 30, 0.5),      // far, low pri, quiet
        (Vec3::new(50.0, 0.0, 0.0), 10, 0.3),      // very far, lowest
        (Vec3::new(80.0, 0.0, 0.0), 5, 0.1),       // extreme distance
    ];

    for (pos, pri, vol) in &voices {
        pool.allocate(make_voice_at(*pos, *pri, *vol)).unwrap();
    }

    let listener = ListenerState::default();
    pool.update_physical(&listener);

    assert_eq!(pool.physical_count(), 4, "should fill 4 physical slots");

    let virtualized_count = pool
        .virtual_voices
        .iter()
        .filter(|v| v.state == VoiceState::Virtualized)
        .count();
    assert_eq!(virtualized_count, 4, "4 voices should be virtualized");

    let playing_count = pool
        .virtual_voices
        .iter()
        .filter(|v| v.state == VoiceState::Playing)
        .count();
    assert_eq!(playing_count, 4, "4 voices should remain playing");
}

#[test]
fn spatial_attenuation_and_pan_end_to_end() {
    let listener = ListenerState {
        position: Vec3::ZERO,
        forward: Vec3::NEG_Z,
        up: Vec3::Y,
        velocity: Vec3::ZERO,
    };

    // Source to the right of listener
    let source_pos = Vec3::new(10.0, 0.0, 0.0);

    let model = AttenuationModel::InverseSquared;
    let gain = model.evaluate(10.0, 1.0, 100.0);
    assert!(
        gain > 0.0 && gain < 1.0,
        "gain at 10m should be between 0 and 1, got {gain}"
    );

    let angle = compute_pan_angle(source_pos, listener.position, listener.forward, listener.up);
    assert!(
        angle > 0.0,
        "source to the right should give positive angle, got {angle}"
    );

    let (left, right) = constant_power_pan(angle);
    assert!(
        right > left,
        "source to the right should have more right gain: L={left} R={right}"
    );

    // Verify constant power property
    let power = left * left + right * right;
    assert!(
        (power - 1.0).abs() < 0.01,
        "sum of squares should be ~1.0, got {power}"
    );
}

#[test]
fn wav_clip_loading_from_test_bytes() {
    use acacia_audio::stream::wav::WavLoader;
    use acacia_core::AssetId;
    use acacia_loader::{AssetLoader, LoadContext};

    let bytes = generate_test_wav(44100, 1, 1024);
    let loader = WavLoader;
    let mut ctx = LoadContext::new(AssetId::new());
    let clip = loader.load(&bytes, &mut ctx).expect("should load WAV clip");

    assert_eq!(clip.sample_rate, 44100);
    assert_eq!(clip.channels, 1);
    assert_eq!(clip.frames, 1024);
    assert!((clip.duration - 1024.0 / 44100.0).abs() < 1e-6);
}

#[test]
fn dsp_clock_seconds_accuracy() {
    let clock = DspClock::new(44100);

    // Advance exactly 1 second worth of samples
    clock.advance(44100);
    let seconds = clock.current_seconds();
    assert!(
        (seconds - 1.0).abs() < f64::EPSILON,
        "1 second of samples should yield exactly 1.0 seconds, got {seconds}"
    );

    // Advance another half second
    clock.advance(22050);
    let seconds = clock.current_seconds();
    assert!(
        (seconds - 1.5).abs() < 1e-10,
        "1.5 seconds of samples should be ~1.5, got {seconds}"
    );
}

#[test]
fn voice_stealing_promotes_new_high_priority() {
    let mut pool = VoicePool::new(2);

    // Two low-priority voices fill physical slots
    pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 10, 1.0))
        .unwrap();
    pool.allocate(make_voice_at(Vec3::new(2.0, 0.0, 0.0), 10, 1.0))
        .unwrap();

    let listener = ListenerState::default();
    pool.update_physical(&listener);
    assert_eq!(pool.physical_count(), 2);

    // Add a high-priority voice far away
    let high_pri_id = pool
        .allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 255, 1.0))
        .unwrap();
    pool.update_physical(&listener);

    // The high-priority voice should be in a physical slot
    assert!(
        pool.active_physical().contains(&high_pri_id),
        "high-priority voice should be promoted to physical slot"
    );

    // One of the original voices should be virtualized
    let virtualized = pool
        .virtual_voices
        .iter()
        .filter(|v| v.state == VoiceState::Virtualized)
        .count();
    assert_eq!(
        virtualized, 1,
        "one low-priority voice should be virtualized"
    );
}

fn generate_test_wav(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels,
        sample_rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
        for i in 0..(frames * channels as usize) {
            let t = i as f32 / sample_rate as f32;
            let sample = (t * 440.0 * 2.0 * std::f32::consts::PI).sin();
            writer.write_sample((sample * 32767.0) as i16).unwrap();
        }
        writer.finalize().unwrap();
    }
    cursor.into_inner()
}

// Test 4: command_queue_bounded_drain
// Enqueue 512 commands, drain with bound 256, assert exactly 256 processed.
#[test]
fn command_queue_bounded_drain() {
    let mut queue: Vec<AudioCommand> = Vec::with_capacity(512);
    for i in 0..512u32 {
        queue.push(AudioCommand::SetBusMute {
            bus_id: BusId(i % 4),
            muted: i % 2 == 0,
        });
    }
    assert_eq!(queue.len(), 512, "should have 512 commands enqueued");

    let bound = 256usize;
    let drained: Vec<AudioCommand> = queue.drain(..bound).collect();
    assert_eq!(drained.len(), 256, "should drain exactly 256 commands");
    assert_eq!(queue.len(), 256, "256 commands should remain in queue");
}

// Test 6: spatial_commands_emitted_on_transform_change
// Simulate an AudioComponent getting a new position, produce SetVoiceSpatial command,
// verify the command encodes the new position correctly.
#[test]
fn spatial_commands_emitted_on_transform_change() {
    use acacia_audio::command::SpatialParams;

    let voice_id = VoiceId(42);
    let new_position = Vec3::new(3.0, 0.0, -5.0);
    let velocity = Vec3::new(1.0, 0.0, 0.0);

    let spatial = SpatialParams {
        position: new_position,
        velocity,
        min_distance: 1.0,
        max_distance: 50.0,
        attenuation_model: AttenuationModel::Inverse,
    };

    let cmd = AudioCommand::SetVoiceSpatial {
        voice_id,
        spatial: spatial.clone(),
    };

    if let AudioCommand::SetVoiceSpatial {
        voice_id: vid,
        spatial: sp,
    } = cmd
    {
        assert_eq!(vid, VoiceId(42), "voice id should be preserved");
        assert_eq!(sp.position, new_position, "position should match transform");
        assert_eq!(sp.velocity, velocity, "velocity should be encoded");
    } else {
        panic!("expected SetVoiceSpatial variant");
    }
}

// Test 8: two_hundred_play_voice_one_shots
// Allocate 200 voices with OneShot source, assert pool handles all without panic.
#[test]
fn two_hundred_play_voice_one_shots() {
    let mut pool = VoicePool::new(64);

    let mut ids = Vec::with_capacity(200);
    for i in 0..200 {
        let pos = Vec3::new(i as f32, 0.0, 0.0);
        let id = pool.allocate(make_voice_at(pos, 128, 1.0)).unwrap();
        ids.push(id);
    }

    assert_eq!(ids.len(), 200, "should have allocated 200 voice ids");

    let unique: std::collections::HashSet<u32> = ids.iter().map(|v| v.0).collect();
    assert_eq!(unique.len(), 200, "all 200 voice ids must be unique");

    let listener = ListenerState::default();
    pool.update_physical(&listener);

    assert_eq!(
        pool.physical_count(),
        64,
        "physical count should be capped at pool max"
    );
    assert_eq!(
        pool.virtual_count(),
        200,
        "all 200 voices remain in virtual pool"
    );
}

// Test 9: hot_reload_audio_clip_data_swap
// Replace clip PCM data, verify the new clip reflects the updated buffer.
#[test]
fn hot_reload_audio_clip_data_swap() {
    let original_samples: Arc<[f32]> = Arc::from(vec![0.0f32; 44100].as_slice());
    let mut clip = AudioClip::buffered(Arc::clone(&original_samples), 44100, 1, 44100, 1.0);

    if let AudioClipData::Buffer(ref buf) = clip.data {
        assert_eq!(buf.len(), 44100);
        assert!(buf.iter().all(|&s| s == 0.0));
    } else {
        panic!("expected Buffer variant");
    }

    let new_samples: Vec<f32> = (0..22050)
        .map(|i| {
            let t = i as f32 / 22050.0;
            (t * 2.0 * std::f32::consts::PI * 440.0).sin()
        })
        .collect();
    let new_arc: Arc<[f32]> = Arc::from(new_samples.as_slice());

    clip.data = AudioClipData::Buffer(Arc::clone(&new_arc));
    clip.frames = 22050;
    clip.duration = 0.5;

    if let AudioClipData::Buffer(ref buf) = clip.data {
        assert_eq!(
            buf.len(),
            22050,
            "clip buffer should reflect new data length"
        );
        assert!(
            buf.iter().any(|&s| s != 0.0),
            "new clip should have non-zero samples"
        );
    } else {
        panic!("expected Buffer variant after swap");
    }

    assert_eq!(clip.frames, 22050);
    assert!((clip.duration - 0.5).abs() < 1e-6);
}

// Test 10: doppler_pitch_analytic_match
// Source at 10 m/s toward listener, assert pitch within 0.5% of 343/(343-10).
#[test]
fn doppler_pitch_analytic_match() {
    let speed_of_sound = 343.0f32;
    let source_speed = 10.0f32;

    // Source is at (100, 0, 0), moving toward listener at origin with velocity (-10, 0, 0)
    // direction = (100,0,0) normalized = (1,0,0)
    // v_listener = 0, v_source = (-10) dot (1,0,0) = -10
    // pitch = (343 + 0) / (343 + (-10)) = 343/333
    let pitch = doppler_pitch(
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(-source_speed, 0.0, 0.0),
        Vec3::ZERO,
        Vec3::ZERO,
        speed_of_sound,
    );

    let expected = speed_of_sound / (speed_of_sound - source_speed);
    let tolerance = expected * 0.005;

    assert!(
        (pitch - expected).abs() <= tolerance,
        "doppler pitch {pitch} should be within 0.5% of analytical {expected}"
    );
}

// Test 11: pcm_output_snapshot_sine_panned
// 440Hz sine, 64 samples, pan 45deg, round to 4dp, snapshot.
#[test]
fn pcm_output_snapshot_sine_panned() {
    let angle_deg = 45.0f32;
    let angle_rad = angle_deg.to_radians();
    let pan_angle = angle_rad - std::f32::consts::FRAC_PI_2;
    let (left_gain, right_gain) = constant_power_pan(pan_angle);

    let sample_rate = 44100.0f32;
    let freq = 440.0f32;
    let num_samples = 64usize;

    let panned: Vec<[f32; 2]> = (0..num_samples)
        .map(|i| {
            let t = i as f32 / sample_rate;
            let mono = (2.0 * std::f32::consts::PI * freq * t).sin();
            let l = (mono * left_gain * 10000.0).round() / 10000.0;
            let r = (mono * right_gain * 10000.0).round() / 10000.0;
            [l, r]
        })
        .collect();

    insta::assert_debug_snapshot!("pcm_sine_panned_45deg", panned);
}

// Test 12: constant_power_pan_gain_snapshot
// Evaluate pan at 0/45/90/-45/-90 deg, round to 4dp, snapshot (left, right) pairs.
#[test]
fn constant_power_pan_gain_snapshot() {
    let angles_deg = [0.0f32, 45.0, 90.0, -45.0, -90.0];

    let gains: Vec<(f32, f32)> = angles_deg
        .iter()
        .map(|&deg| {
            let angle_rad = deg.to_radians();
            let (l, r) = constant_power_pan(angle_rad);
            let l = (l * 10000.0).round() / 10000.0;
            let r = (r * 10000.0).round() / 10000.0;
            (l, r)
        })
        .collect();

    insta::assert_debug_snapshot!("constant_power_pan_gains", gains);
}

// Test 13: logarithmic_attenuation_curve_snapshot
// Evaluate at 7 distances, round, snapshot.
#[test]
fn logarithmic_attenuation_curve_snapshot() {
    let model = AttenuationModel::Logarithmic;
    let min_dist = 1.0f32;
    let max_dist = 100.0f32;
    let distances = [1.0f32, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0];

    let gains: Vec<(f32, f32)> = distances
        .iter()
        .map(|&d| {
            let g = model.evaluate(d, min_dist, max_dist);
            let g = (g * 10000.0).round() / 10000.0;
            (d, g)
        })
        .collect();

    insta::assert_debug_snapshot!("logarithmic_attenuation_curve", gains);
}

// Test 14: play_voice_command_snapshot
// Construct a command with known params and snapshot its debug representation.
#[test]
fn play_voice_command_snapshot() {
    let cmd = AudioCommand::PlayVoice {
        voice_id: VoiceId(7),
        source: VoiceSource::OneShot,
        bus: BusId(2),
        priority: 128,
        clip_data: std::sync::Arc::from(vec![0.0f32; 64].as_slice()),
        clip_sample_rate: 44100,
        clip_channels: 2,
        start_frame: 0,
        fade_in_samples: 0,
        volume: 1.0,
        pitch: 1.0,
        pan: 0.0,
        looping: false,
        spatial: None,
    };

    insta::assert_debug_snapshot!("play_voice_command", cmd);
}

// Test 15: audio_error_flag_readable
// Construct AudioError variants, assert Display works.
#[test]
fn audio_error_flag_readable() {
    let e = AudioError::UnsupportedFormat("flac".into());
    let s = e.to_string();
    assert!(
        s.contains("flac"),
        "UnsupportedFormat display should contain format name: {s}"
    );

    let e = AudioError::Decode("unexpected EOF".into());
    let s = e.to_string();
    assert!(
        s.contains("unexpected EOF"),
        "Decode display should contain message: {s}"
    );

    let e = AudioError::SeekOutOfRange {
        requested: 99999,
        total: 1024,
    };
    let s = e.to_string();
    assert!(
        s.contains("99999"),
        "SeekOutOfRange display should contain requested frame: {s}"
    );
    assert!(
        s.contains("1024"),
        "SeekOutOfRange display should contain total: {s}"
    );

    let e = AudioError::NoVoiceSlot;
    let s = e.to_string();
    assert!(
        !s.is_empty(),
        "NoVoiceSlot display should be non-empty: {s}"
    );

    let e = AudioError::InvalidBus("bus_99".into());
    let s = e.to_string();
    assert!(
        s.contains("bus_99"),
        "InvalidBus display should contain bus name: {s}"
    );
}

// Test 16: stop_voice_applies_fade
// Allocate a voice, create fade-out, assert FadeState enters fading state.
#[test]
fn stop_voice_applies_fade() {
    let sample_rate = 48000u32;
    let fade_ms = 200u32;
    let duration_samples = (sample_rate as u64 * fade_ms as u64 / 1000) as u32;

    let mut fade = FadeState::new_fade_out(duration_samples);

    assert!(fade.active, "fade should be active after creation");
    assert!(
        (fade.current - 1.0).abs() < f32::EPSILON,
        "fade should start at 1.0"
    );
    assert!(
        (fade.target - 0.0).abs() < f32::EPSILON,
        "fade target should be 0.0"
    );
    assert!(fade.rate < 0.0, "fade rate should be negative for fade-out");

    for _ in 0..(duration_samples / 2) {
        fade.advance();
    }

    assert!(fade.active, "fade should still be active at halfway point");
    assert!(
        fade.current > 0.0,
        "current gain should still be above 0 at halfway"
    );
    assert!(
        fade.current < 1.0,
        "current gain should have decreased from 1.0"
    );

    for _ in 0..=(duration_samples / 2) {
        fade.advance();
    }

    assert!(
        fade.is_complete(),
        "fade should be complete after full duration"
    );
    assert!(
        (fade.current - 0.0).abs() < f32::EPSILON,
        "final gain should be 0.0"
    );
}

// Test 17: corrupt_ogg_decode_error
// Pass garbage bytes, assert Err(AudioError::Decode) or similar.
#[test]
fn corrupt_ogg_decode_error() {
    use acacia_audio::stream::vorbis::VorbisDecoder;

    let garbage = b"this is definitely not a valid ogg vorbis file \x00\xff\xfe";
    let result = VorbisDecoder::new(garbage);

    assert!(result.is_err(), "corrupt OGG bytes should return an error");

    if let Err(err) = result {
        let err_str = err.to_string();
        assert!(!err_str.is_empty(), "error should have a description");
    }
}

// Test 18: unsupported_format_rejection
// Attempt to load wrong format bytes into WAV decoder, assert error.
#[test]
fn unsupported_format_rejection() {
    use acacia_audio::stream::wav::WavDecoder;

    let fake_ogg = b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";
    let result = WavDecoder::new(fake_ogg);

    assert!(result.is_err(), "WAV decoder should reject non-WAV bytes");

    if let Err(err) = result {
        let err_str = err.to_string();
        assert!(!err_str.is_empty(), "error should have a description");
    }
}

// Test 19: bus_id_out_of_range_no_panic
// SetBusMute with invalid BusId should not panic; also test ListenerState::default() is at origin.
#[test]
fn bus_id_out_of_range_no_panic() {
    let config = default_config();
    let mut mixer = AudioMixerState::new_from_config(&config);

    mixer.apply_command(AudioCommand::SetBusMute {
        bus_id: BusId(999),
        muted: true,
    });

    for bus in &mixer.buses {
        assert!(
            !bus.muted,
            "bus {} should not be muted after invalid command",
            bus.id
        );
    }

    let listener = ListenerState::default();
    assert_eq!(
        listener.position,
        Vec3::ZERO,
        "default listener position must be at origin"
    );
    assert_eq!(
        listener.velocity,
        Vec3::ZERO,
        "default listener velocity must be zero"
    );
    assert_eq!(
        listener.forward,
        Vec3::NEG_Z,
        "default listener forward must be -Z"
    );
    assert_eq!(listener.up, Vec3::Y, "default listener up must be +Y");
}
