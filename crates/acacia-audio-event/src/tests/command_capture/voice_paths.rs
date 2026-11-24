use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_spatial::spatial::ListenerState;
use acacia_audio_spatial::{
    spatial::listeners::AudioListener, spatial::occlusion::OcclusionParams,
};

use super::*;
use acacia_audio_mixer::command::SpatialCommand;
use acacia_audio_spatial::spatial::paths::{VoicePath, VoicePaths};
use glam::Vec3;

fn spatial_voice(run: &mut Run) -> VoiceId {
    let voice = run
        .audio
        .play(
            &clip(),
            &PlayOptions {
                looping: true,
                ..Default::default()
            },
        )
        .unwrap();
    run.audio
        .try_send(AudioCommand::SetVoicePosition {
            voice_id: voice,
            position: Vec3::X,
            source_rotation: None,
        })
        .unwrap();
    voice
}

fn paths(gain: f32) -> VoicePaths {
    let mut paths = VoicePaths::default();
    paths.0[0] = Some(VoicePath {
        gain,
        ..Default::default()
    });
    paths
}

/// A route that bends: the voice moves, and the path filter closes.
fn bent() -> VoicePaths {
    let mut paths = paths(0.75);
    paths.0[0] = paths.0[0].map(|path| VoicePath {
        offset: Vec3::new(-3.0, 4.0, -2.0),
        occlusion: OcclusionParams {
            occlusion: 0.0,
            obstruction: 0.5,
        },
        ..path
    });
    paths
}

fn set_paths(voice_id: VoiceId, paths: VoicePaths) -> AudioCommand {
    AudioCommand::Spatial(SpatialCommand::SetVoicePaths { voice_id, paths })
}

fn route(run: &Run, voice: VoiceId, paths: VoicePaths) {
    run.audio.try_send(set_paths(voice, paths)).unwrap();
}

fn energy(samples: &[f32]) -> f32 {
    samples.iter().map(|sample| sample * sample).sum()
}

#[test]
fn voice_paths_replay_identically_at_two_block_sizes_and_are_recorded() {
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = spatial_voice(&mut run);
    run.render(131);
    route(&run, voice, bent());
    run.render(97);
    route(&run, voice, paths(0.0));
    run.render(89);
    route(&run, voice, VoicePaths::default());
    run.render(73);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.missed_commands, 0);
    let recorded = log
        .commands
        .iter()
        .filter(|record| matches!(record.command, RecordedAudioCommand::Spatial { .. }))
        .count();
    assert_eq!(recorded, 3);
    assert!(
        !log.commands
            .iter()
            .any(|record| matches!(record.command, RecordedAudioCommand::Unavailable { .. }))
    );

    let expected = std::mem::take(&mut run.samples);
    let closed = &expected[2 * (131 + 97)..2 * (131 + 97 + 89)];
    assert_eq!(energy(closed), 0.0, "a closed route renders silence");
    assert!(energy(&expected[..2 * 131]) > 0.0);
    assert!(energy(&expected[2 * (131 + 97 + 89)..]) > 0.0);
    drop(run);
    assert_eq!(replay(log.clone(), &[1, 17, 113]), expected);
    assert_eq!(replay(log, &[2048]), expected);
}

#[test]
fn a_capture_started_mid_session_keeps_voice_paths() {
    let render = |route_voice: bool| {
        let mut run = Run::new();
        let voice = spatial_voice(&mut run);
        if route_voice {
            route(&run, voice, paths(0.25));
        }
        run.render(117);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(19);
        run.render(113);
        (run, capture)
    };

    let (run, capture) = render(true);
    let routed = energy(&run.samples);
    let log = super::checkpoint::finish(run, capture);
    assert!(log.commands.is_empty(), "the checkpoint holds the route");

    let (direct, _capture) = render(false);
    let ratio = routed / energy(&direct.samples);
    assert!((ratio - 0.0625).abs() < 1e-3, "{ratio}");
}

#[test]
fn a_capture_started_mid_session_keeps_a_bent_route_and_its_filter() {
    let render = |paths: VoicePaths| {
        let mut run = Run::new();
        let voice = spatial_voice(&mut run);
        route(&run, voice, paths);
        run.render(117);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(19);
        run.render(113);
        (run, capture)
    };
    let (run, capture) = render(bent());
    let routed = run.samples.clone();
    let log = super::checkpoint::finish(run, capture);
    assert!(log.commands.is_empty(), "the checkpoint holds the route");
    let (direct, _capture) = render(VoicePaths::default());
    assert_ne!(routed, direct.samples, "the route is audible");
}

#[test]
fn an_invalid_voice_path_changes_nothing_and_cannot_be_replayed() {
    let render = |invalid: bool| {
        let mut run = Run::new();
        let voice = spatial_voice(&mut run);
        run.render(64);
        if invalid {
            route(&run, voice, paths(2.0));
        }
        run.render(64);
        run.samples
    };
    assert_eq!(render(true), render(false));
    assert!(paths(f32::NAN).validate().is_err());
    let mut bad = bent();
    bad.0[0].as_mut().unwrap().offset.x = f32::NAN;
    assert!(bad.validate().is_err());
    let mut bad = bent();
    bad.0[0].as_mut().unwrap().occlusion.obstruction = 1.5;
    assert!(bad.validate().is_err());

    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let voice = spatial_voice(&mut run);
    route(&run, voice, paths(2.0));
    run.render(64);
    capture.stop();
    let serialized = serde_json::to_vec(&capture.snapshot()).unwrap();
    let restored: AudioCommandCaptureLog = serde_json::from_slice(&serialized).unwrap();
    let refused = AudioCommandReplay::new(restored, &acacia_audio_core::AudioMemory::default())
        .and_then(|mut replay| {
            let mut output = vec![0.0; 128 * usize::from(replay.channels())];
            while !replay.is_finished() {
                replay.render(&mut output)?;
            }
            Ok(())
        })
        .is_err();
    assert!(refused);
}

#[test]
fn unit_and_empty_paths_render_like_a_voice_never_routed() {
    let render = |paths: Option<VoicePaths>| {
        let mut run = Run::new();
        let voice = spatial_voice(&mut run);
        if let Some(paths) = paths {
            route(&run, voice, paths);
        }
        run.render(257);
        run.samples
    };
    let bits = |samples: Vec<f32>| -> Vec<u32> { samples.iter().map(|s| s.to_bits()).collect() };
    let direct = bits(render(None));
    assert!(direct.iter().any(|sample| *sample != 0));
    assert_eq!(bits(render(Some(VoicePaths::default()))), direct);
    assert_eq!(bits(render(Some(paths(1.0)))), direct);
}

#[test]
fn applying_and_rendering_a_voice_path_does_not_allocate() {
    let mut run = Run::new();
    let voice = spatial_voice(&mut run);
    run.audio
        .set_listener(
            1,
            Some(AudioListener {
                state: ListenerState {
                    position: Vec3::new(4.0, 0.0, 0.0),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .unwrap();
    run.render(64);
    let mut both = bent();
    both.0[1] = both.0[0];
    let command = set_paths(voice, both);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        run.mixer.apply_command(command).unwrap();
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut output = [0.0; 128];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        run.mixer.render(&mut output, 64, 2, 48000);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(energy(&output) > 0.0);
}
