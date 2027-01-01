use super::checkpoint::finish;
use super::*;
use crate::command_capture::AudioCommandCaptureLog;
use crate::command_capture::AudioCommandReplay;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::command::DuckingRamp;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer::{event::virtual_behavior::VirtualBehavior, event::virtual_behavior::VirtualSettings};
use std::f32::consts::FRAC_1_SQRT_2;

/// Frames every block size in the comparison divides, so commands land together.
const COMMON_FRAMES: usize = 6_400;
const BEHAVIORS: [VirtualBehavior; 4] = [
    VirtualBehavior::Continue,
    VirtualBehavior::Kill,
    VirtualBehavior::PlayFromBeginning,
    VirtualBehavior::PlayFromElapsed,
];

struct WithVirtual(AudioPlayOptions, VirtualSettings);

impl std::borrow::Borrow<AudioPlayOptions> for WithVirtual {
    fn borrow(&self) -> &AudioPlayOptions {
        &self.0
    }
}

impl acacia_audio_mixer_control::preset::PlayPresetOptions for WithVirtual {
    fn virtualization(&self) -> VirtualSettings {
        self.1
    }
}

fn settings(behavior: VirtualBehavior) -> VirtualSettings {
    VirtualSettings {
        behavior,
        volume_threshold_db: None,
    }
}

/// A long ramp, so a rewind and a held position differ audibly.
fn ramp() -> AudioClip {
    let samples: Vec<_> = (0..48_000).map(|frame| frame as f32 / 48_000.0).collect();
    AudioClip::buffered(samples.into(), 48_000, 1, 48_000, 1.0)
}

fn at_frame(frame: usize) -> f32 {
    frame as f32 / 48_000.0 * FRAC_1_SQRT_2
}

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        buffer_size: 1_024,
        physical_voices: 1,
        virtual_voices: 4,
        ..Default::default()
    }
}

fn low(run: &mut Run, settings: VirtualSettings) -> AudioVoiceId {
    run.audio
        .play_event_voice(
            &ramp(),
            &WithVirtual(
                AudioPlayOptions {
                    priority: acacia_audio_core::AudioPriority::new(1),
                    ..Default::default()
                },
                settings,
            ),
            false,
            DuckingRamp::default(),
        )
        .unwrap()
}

fn high(run: &mut Run) -> AudioVoiceId {
    run.audio
        .play(
            &clip(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(255),
                looping: true,
                ..Default::default()
            },
        )
        .unwrap()
}

fn render_cut(run: &mut Run, frames: usize, block: usize) {
    assert_eq!(frames % block, 0);
    for _ in 0..frames / block {
        run.render(block);
    }
}

fn largest_difference(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

#[test]
fn virtual_behavior_commands_replay_exactly() {
    for behavior in BEHAVIORS {
        let mut run = Run::configured(config());
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        low(&mut run, settings(behavior));
        run.render(160);
        let loud = high(&mut run);
        run.render(320);
        run.audio.stop_at(loud, 0.into(), AudioFade::IMMEDIATE).unwrap();
        run.render(320);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.unavailable, 0, "{behavior:?}");
        assert_eq!(log.status.missed_commands, 0, "{behavior:?}");
        assert!(run.samples.iter().any(|sample| *sample != 0.0));
        assert_eq!(replay(log, &[113]), run.samples, "{behavior:?}");
    }
}

/// The voice is away when the checkpoint is taken, then returns inside the log.
#[test]
fn a_checkpoint_taken_while_away_returns_to_the_same_position() {
    for (behavior, base) in [
        (VirtualBehavior::Continue, 480),
        (VirtualBehavior::PlayFromElapsed, 480),
        (VirtualBehavior::PlayFromBeginning, 0),
    ] {
        let mut run = Run::configured(config());
        low(&mut run, settings(behavior));
        run.render(160);
        let loud = high(&mut run);
        run.render(160);
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(160);
        run.audio.stop_at(loud, 0.into(), AudioFade::IMMEDIATE).unwrap();
        run.render(256);
        let log = finish(run, capture);
        assert_eq!(log.status.unavailable, 0);

        let state = log.checkpoint.as_ref().unwrap();
        let away = state
            .active
            .iter()
            .flatten()
            .find(|voice| voice.voice.playback.start.priority == 1)
            .unwrap();
        assert_eq!(away.voice.playback.start.virtualization.behavior, behavior);
        assert_eq!(
            away.voice.virtual_away,
            behavior != VirtualBehavior::Continue,
            "{behavior:?}"
        );

        let replayed = replay(log, &[64]);
        let last = replayed[(160 + 255) * 2];
        assert!((last - at_frame(base + 255)).abs() < 1e-5, "{behavior:?}: {last}");
    }
}

#[test]
fn default_voices_keep_the_new_fields_out_of_a_checkpoint() {
    let mut run = Run::configured(config());
    run.audio.play(&ramp(), &AudioPlayOptions::default()).unwrap();
    run.render(64);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.render(64);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.checkpoint.is_some());
    let json = serde_json::to_string(&log.checkpoint).unwrap();
    assert!(!json.contains("virtualization"));
    assert!(!json.contains("virtual_away"));
}

#[test]
fn settings_survive_a_checkpoint_round_trip() {
    let mut run = Run::configured(config());
    let carried = VirtualSettings {
        behavior: VirtualBehavior::PlayFromElapsed,
        volume_threshold_db: Some(-20.0),
    };
    low(&mut run, carried);
    run.render(64);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.render(64);
    let log = finish(run, capture);
    let json = serde_json::to_vec(&log).unwrap();
    let restored: AudioCommandCaptureLog = serde_json::from_slice(&json).unwrap();
    let state = restored.checkpoint.unwrap();
    let voice = state.active.iter().flatten().next().unwrap();
    assert_eq!(voice.voice.playback.start.virtualization, carried);
}

#[test]
fn a_tampered_threshold_is_refused() {
    let mut run = Run::configured(config());
    low(
        &mut run,
        VirtualSettings {
            behavior: VirtualBehavior::Continue,
            volume_threshold_db: Some(-20.0),
        },
    );
    run.render(64);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.render(64);
    capture.stop();
    let mut log = capture.snapshot();
    let state = log.checkpoint.as_mut().unwrap();
    let voice = state.active.iter_mut().flatten().next().unwrap();
    voice.voice.playback.start.virtualization.volume_threshold_db = Some(f32::NAN);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

/// One slot taken and given back, cut into `block`, with its replay checked.
fn captured_cycle(behavior: VirtualBehavior, block: usize) -> Vec<f32> {
    let mut run = Run::configured(config());
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    low(&mut run, settings(behavior));
    render_cut(&mut run, COMMON_FRAMES, block);
    let loud = high(&mut run);
    render_cut(&mut run, COMMON_FRAMES, block);
    run.audio.stop_at(loud, 0.into(), AudioFade::IMMEDIATE).unwrap();
    render_cut(&mut run, COMMON_FRAMES, block);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_commands, 0);
    let rendered = std::mem::take(&mut run.samples);
    assert_eq!(replay(log, &[113]), rendered);
    rendered
}

#[test]
fn every_behavior_returns_to_the_same_position_at_any_block_size() {
    for behavior in BEHAVIORS {
        let reference = captured_cycle(behavior, 64);
        assert_eq!(reference.len(), COMMON_FRAMES * 3 * 2);
        let last = reference[reference.len() - 2];
        let expected = match behavior {
            VirtualBehavior::Continue | VirtualBehavior::PlayFromElapsed => at_frame(COMMON_FRAMES * 3 - 1),
            VirtualBehavior::PlayFromBeginning => at_frame(COMMON_FRAMES - 1),
            VirtualBehavior::Kill => 0.0,
        };
        assert!((last - expected).abs() < 1e-5, "{behavior:?}: {last}");
        for block in [100, 256] {
            let largest = largest_difference(&reference, &captured_cycle(behavior, block));
            assert!(largest < 1e-6, "{behavior:?} at {block}: {largest}");
        }
    }
}

/// A fade through the threshold, which selection only sees at chunk starts.
fn threshold_fade(block: usize) -> Vec<f32> {
    let mut run = Run::configured(config());
    let voice = low(
        &mut run,
        VirtualSettings {
            behavior: VirtualBehavior::Continue,
            volume_threshold_db: Some(-20.0),
        },
    );
    render_cut(&mut run, COMMON_FRAMES, block);
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.samples.clear();
    run.audio
        .set_volume(
            voice,
            0.0,
            AudioFade {
                seconds: 0.05,
                ..AudioFade::IMMEDIATE
            },
        )
        .unwrap();
    render_cut(&mut run, COMMON_FRAMES, block);
    capture.stop();
    let log = capture.snapshot();
    assert_eq!(log.status.unavailable, 0);
    let rendered = std::mem::take(&mut run.samples);
    assert_eq!(replay(log, &[113]), rendered);
    rendered
}

fn last_audible_frame(samples: &[f32]) -> usize {
    samples
        .chunks(2)
        .rposition(|frame| frame[0] != 0.0)
        .expect("something played")
}

#[test]
fn a_threshold_crossed_during_a_fade_lands_within_one_block() {
    let fine = last_audible_frame(&threshold_fade(64));
    assert!(fine < 2_400, "the voice left before its fade ended: {fine}");
    for block in [100, 256] {
        let coarse = last_audible_frame(&threshold_fade(block));
        assert!(fine.abs_diff(coarse) <= block, "{block}: {fine} against {coarse}");
    }
}
