use super::*;
use acacia_audio_core::AudioConcurrencyOptions;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::command::DuckingRamp;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_mixer::{event::virtual_behavior::VirtualBehavior, event::virtual_behavior::VirtualSettings};
use std::f32::consts::FRAC_1_SQRT_2;

#[path = "behavior_streams.rs"]
mod streams;

const FRAMES: usize = 4_800;
const RAMP: usize = 96;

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

fn behavior(behavior: VirtualBehavior) -> VirtualSettings {
    VirtualSettings {
        behavior,
        volume_threshold_db: None,
    }
}

fn threshold(behavior: VirtualBehavior, db: f32) -> VirtualSettings {
    VirtualSettings {
        behavior,
        volume_threshold_db: Some(db),
    }
}

/// Sample `n` holds `(n + 1) / FRAMES`, so the output shows the position.
fn ramp_samples() -> Vec<f32> {
    (0..FRAMES).map(|frame| (frame + 1) as f32 / FRAMES as f32).collect()
}

fn ramp_clip() -> AudioClip {
    AudioClip::buffered(
        ramp_samples().into(),
        48_000,
        1,
        FRAMES as u64,
        FRAMES as f64 / 48_000.0,
    )
}

fn low_priority() -> AudioPlayOptions {
    AudioPlayOptions {
        priority: acacia_audio_core::AudioPriority::new(1),
        ..Default::default()
    }
}

fn play(h: &mut Harness, options: AudioPlayOptions, settings: VirtualSettings) -> AudioVoiceId {
    h.audio
        .play_event_voice(
            &ramp_clip(),
            &WithVirtual(options, settings),
            false,
            DuckingRamp::default(),
        )
        .unwrap()
}

fn left(output: &[f32]) -> Vec<f32> {
    output.iter().step_by(2).copied().collect()
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-6, "{actual} is not {expected}");
}

fn at_frame(frame: usize) -> f32 {
    (frame + 1) as f32 / FRAMES as f32 * FRAC_1_SQRT_2
}

fn seconds(frames: usize) -> f64 {
    frames as f64 / 48_000.0
}

/// The source at `from` onward, entering behind the 2 ms ramp a return uses.
fn assert_ramped_from(output: &[f32], from: usize) {
    assert!(output[0] <= at_frame(from) * 2.0 / RAMP as f32);
    for (frame, sample) in output.iter().enumerate().take(RAMP).skip(1) {
        let gain = sample / at_frame(from + frame);
        assert!(
            (gain - frame as f32 / RAMP as f32).abs() < 2.0 / RAMP as f32,
            "frame {frame} has gain {gain}"
        );
    }
    for (frame, sample) in output.iter().enumerate().skip(RAMP) {
        close(*sample, at_frame(from + frame));
    }
}

struct Return {
    while_away: f64,
    state_away: AudioRenderState,
    after: f64,
    output: Vec<f32>,
}

/// 160 frames in a slot, 320 behind a louder voice, then 256 back in the slot.
fn away_and_back(settings: VirtualSettings) -> Return {
    let mut h = Harness::new(1, 4);
    let voice = play(&mut h, low_priority(), settings);
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.render(160);
    let high = h.tone(255);
    h.render(320);
    let while_away = monitor.position_seconds();
    let state_away = monitor.read().state;
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    let output = left(&h.render(256));
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    Return {
        while_away,
        state_away,
        after: monitor.position_seconds(),
        output,
    }
}

#[test]
fn continue_returns_at_the_clock_with_no_ramp() {
    let back = away_and_back(behavior(VirtualBehavior::Continue));
    assert_eq!(back.state_away, AudioRenderState::Virtualized);
    assert_eq!(back.while_away, seconds(480));
    assert_eq!(back.after, seconds(736));
    for (frame, sample) in back.output.iter().enumerate() {
        close(*sample, at_frame(480 + frame));
    }
}

#[test]
fn play_from_elapsed_returns_at_the_clock_behind_a_ramp() {
    let back = away_and_back(behavior(VirtualBehavior::PlayFromElapsed));
    assert_eq!(back.state_away, AudioRenderState::Virtualized);
    assert_eq!(back.while_away, seconds(480));
    assert_eq!(back.after, seconds(736));
    assert_ramped_from(&back.output, 480);
}

#[test]
fn play_from_beginning_holds_its_position_away_and_returns_to_the_start() {
    let back = away_and_back(behavior(VirtualBehavior::PlayFromBeginning));
    assert_eq!(back.state_away, AudioRenderState::Virtualized);
    assert_eq!(back.while_away, seconds(160));
    assert_eq!(back.after, seconds(256));
    assert_ramped_from(&back.output, 0);
}

#[test]
fn a_one_shot_ends_while_away_unless_it_is_waiting_to_rewind() {
    for (settings, ends) in [
        (VirtualBehavior::Continue, true),
        (VirtualBehavior::PlayFromElapsed, true),
        (VirtualBehavior::PlayFromBeginning, false),
    ] {
        let mut h = Harness::new(1, 4);
        let voice = play(&mut h, low_priority(), behavior(settings));
        let monitor = h.audio.voice_monitor(voice).unwrap();
        h.tone(255);
        h.render(FRAMES + 256);
        assert_eq!(h.mixer.active_voices.contains_key(&voice), !ends);
        let expected = if ends {
            AudioRenderState::Finished
        } else {
            AudioRenderState::Virtualized
        };
        assert_eq!(monitor.read().state, expected, "{settings:?}");
    }
}

#[test]
fn kill_ends_a_voice_that_loses_its_slot_for_good() {
    let mut h = Harness::new(1, 4);
    let voice = play(&mut h, low_priority(), behavior(VirtualBehavior::Kill));
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.render(160);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    let high = h.tone(255);
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Evicted);
    assert!(!h.mixer.active_voices.contains_key(&voice));
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    assert!(h.render(160).iter().all(|sample| *sample == 0.0));
}

#[test]
fn kill_spares_a_protected_voice_which_stays_virtual() {
    let mut h = Harness::new(1, 4);
    let options = AudioPlayOptions {
        priority: acacia_audio_core::AudioPriority::new(1),
        concurrency: AudioConcurrencyOptions {
            protected: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let voice = play(&mut h, options, behavior(VirtualBehavior::Kill));
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.render(16);
    let high = h.tone(255);
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(monitor.position_seconds(), seconds(32));
    h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    let output = left(&h.render(16));
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    for (frame, sample) in output.iter().enumerate() {
        close(*sample, at_frame(32 + frame));
    }
}

#[test]
fn a_paused_voice_neither_dies_nor_rewinds() {
    for settings in [VirtualBehavior::Kill, VirtualBehavior::PlayFromBeginning] {
        let mut h = Harness::new(1, 4);
        let voice = play(&mut h, low_priority(), behavior(settings));
        let monitor = h.audio.voice_monitor(voice).unwrap();
        h.render(160);
        h.audio.pause(voice).unwrap();
        let high = h.tone(255);
        h.render(160);
        let paused = h.mixer.active_voices.get(&voice).expect("still present");
        assert!(!paused.virtual_away, "{settings:?}");
        assert_eq!(monitor.position_seconds(), seconds(160), "{settings:?}");
        h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
        h.audio.resume(voice).unwrap();
        let output = left(&h.render(16));
        assert_eq!(monitor.read().state, AudioRenderState::Playing, "{settings:?}");
        assert_eq!(monitor.position_seconds(), seconds(176), "{settings:?}");
        close(output[15], at_frame(175));
    }
}

#[test]
fn a_voice_on_a_paused_bus_neither_dies_nor_rewinds() {
    for settings in [VirtualBehavior::Kill, VirtualBehavior::PlayFromBeginning] {
        let mut h = Harness::new(1, 4);
        let voice = play(&mut h, low_priority(), behavior(settings));
        h.render(16);
        let bus = h.mixer.active_voices.get(&voice).unwrap().bus;
        h.mixer
            .apply_command(AudioCommand::SetBusPause {
                bus_id: bus,
                paused: true,
            })
            .unwrap();
        h.tone(255);
        h.render(16);
        let paused = h.mixer.active_voices.get(&voice).expect("still present");
        assert!(!paused.virtual_away, "{settings:?}");
    }
}

#[test]
fn threshold_virtualizes_with_spare_slots_and_returns_when_volume_rises() {
    let mut h = Harness::new(4, 4);
    let quiet = AudioPlayOptions {
        volume: 0.05,
        looping: true,
        ..Default::default()
    };
    let filtered = play(&mut h, quiet.clone(), threshold(VirtualBehavior::Continue, -20.0));
    let plain = h.audio.play(&ramp_clip(), &quiet).unwrap();
    let filtered_monitor = h.audio.voice_monitor(filtered).unwrap();
    let plain_monitor = h.audio.voice_monitor(plain).unwrap();

    let output = left(&h.render(32));
    assert_eq!(filtered_monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(plain_monitor.read().state, AudioRenderState::Playing);
    assert_eq!(
        h.mixer
            .spatial_voices
            .iter()
            .filter(|spatial| spatial.voice.is_some())
            .count(),
        1,
        "three slots stay spare"
    );
    close(output[20], at_frame(20) * 0.05);
    assert_eq!(filtered_monitor.position_seconds(), seconds(32));

    h.audio.set_volume(filtered, 1.0, AudioFade::IMMEDIATE).unwrap();
    let output = left(&h.render(32));
    assert_eq!(filtered_monitor.read().state, AudioRenderState::Playing);
    close(output[20], at_frame(52) * 1.05);

    h.audio.set_volume(filtered, 0.05, AudioFade::IMMEDIATE).unwrap();
    h.render(32);
    assert_eq!(filtered_monitor.read().state, AudioRenderState::Virtualized);
}

#[test]
fn a_threshold_just_under_the_volume_stays_physical() {
    let mut h = Harness::new(4, 4);
    let options = AudioPlayOptions {
        volume: 0.5,
        ..Default::default()
    };
    let db = 20.0 * 0.5f32.log10();
    let voice = play(&mut h, options, threshold(VirtualBehavior::Continue, db - 0.01));
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
}

#[test]
fn kill_ends_a_voice_under_its_threshold_with_slots_spare() {
    let mut h = Harness::new(4, 4);
    let voice = play(
        &mut h,
        AudioPlayOptions::default(),
        threshold(VirtualBehavior::Kill, -20.0),
    );
    let monitor = h.audio.voice_monitor(voice).unwrap();
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    h.audio.set_volume(voice, 0.01, AudioFade::IMMEDIATE).unwrap();
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Evicted);
    assert!(!h.mixer.active_voices.contains_key(&voice));
}

#[test]
fn default_settings_render_exactly_like_plain_play_through_a_virtual_cycle() {
    let run = |route_settings: bool| {
        let mut h = Harness::new(1, 4);
        if route_settings {
            play(&mut h, low_priority(), VirtualSettings::default());
        } else {
            h.audio.play(&ramp_clip(), &low_priority()).unwrap();
        }
        let mut output = h.render(160);
        let high = h.tone(255);
        output.extend(h.render(320));
        h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
        output.extend(h.render(320));
        output
    };
    assert_eq!(run(true), run(false));
}

#[test]
fn every_behavior_leaves_and_returns_without_allocating() {
    let mut h = Harness::new(4, 8);
    let looping = AudioPlayOptions {
        priority: acacia_audio_core::AudioPriority::new(1),
        looping: true,
        ..Default::default()
    };
    for settings in [
        VirtualBehavior::Continue,
        VirtualBehavior::Kill,
        VirtualBehavior::PlayFromBeginning,
        VirtualBehavior::PlayFromElapsed,
    ] {
        play(&mut h, looping.clone(), behavior(settings));
    }
    h.render(16);
    let highs = [h.tone(255), h.tone(255), h.tone(255), h.tone(255)];
    let measured = |h: &mut Harness| {
        let mut output = [0.0; 32];
        let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            h.commands();
            h.mixer.render(&mut output, 16, 2, 48_000);
            h.mixer.advance_clock(16);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    };
    measured(&mut h);
    assert_eq!(h.mixer.active_voices.len(), 7);
    measured(&mut h);
    for high in highs {
        h.audio.stop_at(high, 0.into(), AudioFade::IMMEDIATE).unwrap();
    }
    measured(&mut h);
    assert_eq!(h.mixer.active_voices.len(), 3);
    measured(&mut h);
    assert!(
        h.mixer
            .active_voices
            .slots()
            .iter()
            .flatten()
            .all(|voice| !voice.virtual_away)
    );
    h.mixer.drain_reclaims();
}
