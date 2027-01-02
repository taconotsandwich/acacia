use super::checkpoint::finish;
use super::*;
use crate::command_capture::AudioCommandReplay;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::schema::hdr::AudioHdrConfig;
use acacia_audio_mixer::schema::hdr::AudioHdrReleaseMode;
use acacia_audio_mixer::state::options::AudioPlayOptions;

fn window() -> AudioHdrConfig {
    AudioHdrConfig::default()
        .with_threshold_db(-12.0)
        .with_ratio(4.0)
        .with_attack_seconds(0.002)
        .with_release_seconds(0.02)
        .with_release_mode(AudioHdrReleaseMode::Exponential)
}
const MASTER: AudioBusId = AudioBusId::MASTER;

fn voice(run: &mut Run, volume: f32) -> AudioVoiceId {
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions::default().with_volume(volume).with_looping(true),
        )
        .unwrap()
}

fn fade(seconds: f32) -> AudioFade {
    AudioFade::IMMEDIATE.with_seconds(seconds)
}

#[test]
fn hdr_commands_replay_exactly_and_render_without_allocating() {
    let mut run = Run::new();
    voice(&mut run, 1.0);
    voice(&mut run, 0.1);
    run.render(64);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.audio.set_bus_hdr(MASTER, Some(window())).unwrap();
    run.render(256);
    run.audio
        .set_bus_hdr(
            MASTER,
            Some(
                window()
                    .with_threshold_db(-24.0)
                    .with_release_mode(AudioHdrReleaseMode::Linear),
            ),
        )
        .unwrap();
    run.render(256);
    run.audio.set_bus_hdr(MASTER, None).unwrap();
    run.render(256);
    let log = finish(run, capture);
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.commands.len(), 3);
}

/// Frames every block size in the comparison divides, so commands land together.
const COMMON_FRAMES: usize = 6_400;

/// Render the same mix cut into `block` frames and check its replay.
fn captured_at(block: usize, window: Option<AudioHdrConfig>) -> Vec<f32> {
    let mut run = Run::configured(
        AudioMixerSettings::default()
            .with_buffer_size(1_024)
            .with_physical_voices(4)
            .with_virtual_voices(4),
    );
    let render = |run: &mut Run| {
        for _ in 0..COMMON_FRAMES / block {
            run.render(block);
        }
        // A larger block has to be a larger DSP chunk, or the comparison is empty.
        if window.is_some() {
            assert_eq!(run.mixer.graph.hdr.chunk_frames(), block);
        }
    };
    run.render(block);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.audio.set_bus_hdr(MASTER, window).unwrap();
    let loud = voice(&mut run, 1.0);
    voice(&mut run, 0.1);
    render(&mut run);
    run.audio.set_volume(loud, 0.25, fade(0.01)).unwrap();
    render(&mut run);
    run.audio.set_volume(loud, 1.0, fade(0.005)).unwrap();
    render(&mut run);
    run.audio.stop(loud, fade(0.01)).unwrap();
    render(&mut run);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    let rendered = std::mem::take(&mut run.samples);
    assert_eq!(replay(log, &[113]), rendered);
    rendered
}

fn largest_difference(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn hdr_replay_at_two_block_sizes_agrees_within_tolerance() {
    let dry = captured_at(64, None);
    let windowed = captured_at(64, Some(window()));
    assert!(windowed.iter().any(|sample| sample.abs() > 0.05));
    // The window has to be doing something for its agreement to mean anything.
    assert!(largest_difference(&dry, &windowed) > 0.05);
    for block in [100, 256] {
        let difference = largest_difference(&windowed, &captured_at(block, Some(window())));
        let without = largest_difference(&dry, &captured_at(block, None));
        println!("64 against {block} frame blocks: {difference} with the window, {without} without");
        assert!(difference < 1e-3, "{block} frame blocks disagree by {difference}");
    }
}

#[test]
fn hdr_checkpoint_resumes_a_window_mid_release() {
    let mut run = Run::new();
    run.audio.set_bus_hdr(MASTER, Some(window())).unwrap();
    let loud = voice(&mut run, 1.0);
    voice(&mut run, 0.1);
    run.render(1_024);
    run.audio.stop(loud, AudioFade::IMMEDIATE).unwrap();
    run.render(128);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(19);
    run.render(113);
    run.render(512);
    let log = finish(run, capture);
    let state = log.checkpoint.unwrap();
    let master = &state.graph.buses[0];
    assert_eq!(master.hdr, Some(window()));
    assert!(master.hdr_reduction_db > 0.0);
    assert!(master.hdr_reduction_db < 9.0);
}

#[test]
fn hdr_checkpoint_stays_out_of_the_log_while_no_window_is_set() {
    let mut run = Run::new();
    voice(&mut run, 1.0);
    run.render(64);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(64);
    let log = finish(run, capture);
    let json = serde_json::to_string(&log.checkpoint).unwrap();
    assert!(!json.contains("hdr"));
}

#[test]
fn hdr_replay_refuses_a_tampered_window() {
    let mut run = Run::new();
    run.audio.set_bus_hdr(MASTER, Some(window())).unwrap();
    voice(&mut run, 1.0);
    run.render(64);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(64);
    capture.stop();
    let mut log = capture.snapshot();
    log.checkpoint.as_mut().unwrap().graph.buses[0].hdr_reduction_db = -1.0;
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}
