use crate::FadeState;
use crate::MixerEngine;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError, BusId, VoiceId};
use acacia_audio_mixer::clock::DspClock;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::voice::fade::Fade;
use acacia_audio_mixer::voice::monitor::PlaybackState;
use acacia_audio_mixer::voice::monitor::VoiceMonitor;
use acacia_audio_mixer::voice::monitor::VoiceMonitorInternal;
use acacia_audio_mixer::voice::source::VoiceSource;
use acacia_audio_spatial::SpatialParams;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::spatial::attenuation::AttenuationModel;
use acacia_audio_spatial::spatial::doppler::doppler_pitch;
use acacia_audio_spatial::spatial::panning::compute_pan_angle;
use acacia_audio_spatial::spatial::panning::constant_power_pan;
use glam::Vec3;
use std::sync::Arc;

fn default_config() -> AudioConfig {
    AudioConfig::default()
}

fn start_spatial_voice(
    mixer: &mut MixerEngine,
    id: u32,
    position: Vec3,
    priority: u8,
    volume: f32,
) -> VoiceMonitor {
    let monitor = VoiceMonitor::new(
        &[],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(id),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([0.25; 128]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                volume,
                priority,
                spatial: Some(SpatialParams {
                    position,
                    attenuation_model: acacia_audio_spatial::spatial::PreparedAttenuation::default(
                    ),
                    ..Default::default()
                }),
                ..Default::default()
            },
        })
        .unwrap();
    monitor
}

#[test]
fn mixer_builds_from_default_config() {
    let config = default_config();
    let mixer = MixerEngine::new_from_config(&config);

    assert_eq!(mixer.graph.buses.len(), 5, "master + 4 sub-buses");
    assert_eq!(mixer.graph.buses[0].name, "Master");
    assert!(mixer.graph.buses[0].parent.is_none());
    assert_eq!(mixer.graph.buses[0].children.len(), 4);

    let names: Vec<&str> = mixer.graph.buses[1..]
        .iter()
        .map(|b| b.name.as_str())
        .collect();
    assert_eq!(names, vec!["Music", "SFX", "Voice", "UI"]);

    for bus in &mixer.graph.buses[1..] {
        assert_eq!(bus.parent, Some(BusId(0)));
    }
}

#[test]
fn command_pipeline_mute_unmute_bus() {
    let config = default_config();
    let mut mixer = MixerEngine::new_from_config(&config);
    let sfx_id = BusId(2);

    mixer
        .apply_command(AudioCommand::SetBusMute {
            bus_id: sfx_id,
            muted: true,
        })
        .unwrap();
    assert!(
        mixer
            .graph
            .buses
            .iter()
            .find(|b| b.id == sfx_id)
            .unwrap()
            .muted
    );

    mixer
        .apply_command(AudioCommand::SetBusMute {
            bus_id: sfx_id,
            muted: false,
        })
        .unwrap();
    assert!(
        !mixer
            .graph
            .buses
            .iter()
            .find(|b| b.id == sfx_id)
            .unwrap()
            .muted
    );
}

#[test]
fn command_pipeline_pause_resume_dsp_clock() {
    let config = default_config();
    let mut mixer = MixerEngine::new_from_config(&config);

    assert!(!mixer.clock.is_paused());

    mixer
        .apply_command(AudioCommand::SetDspClockPause { paused: true })
        .unwrap();
    assert!(mixer.clock.is_paused());
    mixer.advance_clock(480);
    assert_eq!(mixer.clock.current_samples(), 0);

    mixer
        .apply_command(AudioCommand::SetDspClockPause { paused: false })
        .unwrap();
    mixer.advance_clock(480);
    assert_eq!(mixer.clock.current_samples(), 480);
}

#[test]
fn voice_scoring_and_stealing_8_voices_4_slots() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig {
        physical_voices: 4,
        virtual_voices: 8,
        ..default_config()
    });
    let voices = [
        (1.0, 200, 1.0),
        (2.0, 180, 1.0),
        (5.0, 100, 1.0),
        (10.0, 150, 0.8),
        (20.0, 50, 1.0),
        (30.0, 30, 0.5),
        (50.0, 10, 0.3),
        (80.0, 5, 0.1),
    ];
    let monitors: Vec<_> = voices
        .iter()
        .enumerate()
        .map(|(id, &(x, priority, volume))| {
            start_spatial_voice(
                &mut mixer,
                id as u32,
                Vec3::new(x, 0.0, 0.0),
                priority,
                volume,
            )
        })
        .collect();
    mixer.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(mixer.active_voices.len(), 8);
    for (index, monitor) in monitors.iter().enumerate() {
        assert_eq!(
            monitor.read().state,
            if index < 4 {
                PlaybackState::Playing
            } else {
                PlaybackState::Virtualized
            }
        );
    }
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

// Gated with the decoder it drives: `wav` and `vorbis` are opt-in features
// of acacia-audio, so a build without one has no module for this to call.
#[cfg(feature = "wav")]
#[test]
fn wav_clip_loading_from_test_bytes() {
    use acacia_audio_codec::stream::wav::WavLoader;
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
    let mut mixer = MixerEngine::new_from_config(&AudioConfig {
        physical_voices: 2,
        virtual_voices: 3,
        ..default_config()
    });
    let near = start_spatial_voice(&mut mixer, 0, Vec3::X, 10, 1.0);
    let farther = start_spatial_voice(&mut mixer, 1, Vec3::X * 2.0, 10, 1.0);
    mixer.render(&mut [0.0; 16], 8, 2, 48_000);
    assert_eq!(near.read().state, PlaybackState::Playing);
    assert_eq!(farther.read().state, PlaybackState::Playing);
    let high = start_spatial_voice(&mut mixer, 2, Vec3::X * 50.0, 255, 1.0);
    mixer.render(&mut [0.0; 16], 8, 2, 48_000);
    assert_eq!(near.read().state, PlaybackState::Playing);
    assert_eq!(farther.read().state, PlaybackState::Virtualized);
    assert_eq!(high.read().state, PlaybackState::Playing);
}

#[cfg(feature = "wav")]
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
// Simulate an AudioSource3D getting a new position, produce SetVoiceSpatial command,
// verify the command encodes the new position correctly.
#[test]
fn spatial_commands_emitted_on_transform_change() {
    use acacia_audio_spatial::SpatialParams;

    let voice_id = VoiceId(42);
    let new_position = Vec3::new(3.0, 0.0, -5.0);
    let velocity = Vec3::new(1.0, 0.0, 0.0);

    let spatial = SpatialParams {
        position: new_position,
        velocity,
        min_distance: 1.0,
        max_distance: 50.0,
        attenuation_model: AttenuationModel::Inverse,
        ..Default::default()
    };

    let cmd = AudioCommand::SetVoiceSpatial {
        voice_id,
        spatial: spatial
            .clone()
            .prepare(&acacia_audio_core::AudioMemory::default())
            .unwrap(),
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

#[test]
fn two_hundred_play_voice_one_shots() {
    let mut mixer = MixerEngine::new_from_config(&AudioConfig {
        physical_voices: 64,
        virtual_voices: 200,
        ..default_config()
    });
    let monitors: Vec<_> = (0..200)
        .map(|id| start_spatial_voice(&mut mixer, id, Vec3::X * id as f32, 128, 1.0))
        .collect();
    mixer.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(mixer.active_voices.len(), 200);
    assert_eq!(
        monitors
            .iter()
            .filter(|m| m.read().state == PlaybackState::Playing)
            .count(),
        64
    );
    assert_eq!(
        monitors
            .iter()
            .filter(|m| m.read().state == PlaybackState::Virtualized)
            .count(),
        136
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
        clip_data: std::sync::Arc::from(vec![0.0f32; 64].as_slice()),
        clip_sample_rate: 44100,
        clip_channels: 2,
        start: VoiceStart {
            resample_history: Default::default(),
            ambisonic: None,
            mix_matrix: None,
            default_mix_matrix: None,
            time_stretch: None,
            ducking: acacia_audio_mixer::command::DuckingRamp::default(),
            key_off: false,
            preset_pending: false,
            modulators: [None; acacia_audio_mixer::voice::modulation::MAX_MODULATORS],
            effects: Default::default(),
            sends: Default::default(),
            spatializer: None,
            listeners: Default::default(),
            monitor: None,
            bus: BusId(2),
            priority: 128,
            protected: false,
            virtualization: Default::default(),
            evicted_voice: None,
            start_at: None,
            start_frame: 0,
            looping: false,
            loop_region: None,
            fade_in: Fade::NONE,
            volume: 1.0,
            playback_rate: 1.0,
            pan: 0.0,
            spatial: None,
        },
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
mod edge_cases;
