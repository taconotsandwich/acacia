//! A stop without a fade: over at once for everyone who asks, with a few
//! milliseconds of ramp for a voice that is heard.

use crate::config::AudioMixerSettings;
use crate::mixer::MixerEngine;
use crate::{AudioCommand, VoiceStart};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioMemory, AudioRenderState, AudioVoiceId};
use acacia_audio_voice::voice::monitor::{AudioVoiceMonitor, AudioVoiceMonitorInternal};
use acacia_audio_voice::voice::source::VoiceSource;
use std::sync::Arc;

/// The ramp at 48 kHz.
const RAMP: usize = 240;

fn engine(voices: u32) -> MixerEngine {
    MixerEngine::new_from_config(&AudioMixerSettings {
        sample_rate: 48_000,
        physical_voices: voices,
        virtual_voices: voices,
        ..Default::default()
    })
}

/// A looping voice at a steady level.
fn play(engine: &mut MixerEngine, id: u32) -> AudioVoiceMonitor {
    let monitor = AudioVoiceMonitor::new(&[], 48_000, 0.0, 0.0, &AudioMemory::default()).unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: VoiceSource::Buffer,
            clip_data: Arc::from(vec![0.5; 4_800]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                looping: true,
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        })
        .unwrap();
    monitor
}

fn stop(engine: &mut MixerEngine, id: u32, fade: AudioFade) {
    engine
        .apply_command(AudioCommand::StopVoice {
            voice_id: AudioVoiceId::from_raw(id),
            fade,
        })
        .unwrap();
}

/// The left channel of the next `frames`.
fn render(engine: &mut MixerEngine, frames: usize) -> Vec<f32> {
    let mut output = vec![0.0; frames * 2];
    engine.render(&mut output, frames, 2, 48_000);
    engine.clock_handle().advance(frames as u64);
    output.iter().step_by(2).copied().collect()
}

#[test]
fn a_stop_without_a_fade_ramps_to_silence() {
    let mut engine = engine(8);
    let monitor = play(&mut engine, 1);
    let level = *render(&mut engine, 256).last().unwrap();
    assert!(level > 0.1);

    stop(&mut engine, 1, AudioFade::IMMEDIATE);
    let status = monitor.read();
    assert_eq!((status.state, status.dsp_sample), (AudioRenderState::Stopped, 256));
    let output = render(&mut engine, 512);

    let mut last = level;
    for &sample in &output[..RAMP] {
        assert!(sample <= last && last - sample < level / 100.0, "{last} to {sample}");
        last = sample;
    }
    assert!((output[RAMP / 2] / level - 0.5).abs() < 0.01);
    assert!(output[RAMP..].iter().all(|sample| *sample == 0.0));
    assert!(engine.active_voices.is_empty());
    let status = monitor.read();
    assert_eq!((status.state, status.dsp_sample), (AudioRenderState::Stopped, 256));
}

#[test]
fn a_longer_fade_is_kept() {
    let mut engine = engine(8);
    play(&mut engine, 1);
    let level = *render(&mut engine, 256).last().unwrap();

    stop(&mut engine, 1, AudioFade::linear(0.01));
    let output = render(&mut engine, 512);

    assert!((output[RAMP] / level - 0.5).abs() < 0.01);
    assert!(output[2 * RAMP..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_voice_nobody_hears_leaves_at_once() {
    let mut engine = engine(8);
    let unheard = play(&mut engine, 1);
    stop(&mut engine, 1, AudioFade::IMMEDIATE);
    assert!(engine.active_voices.is_empty());
    assert_eq!(unheard.read().state, AudioRenderState::Stopped);

    play(&mut engine, 2);
    render(&mut engine, 256);
    engine
        .apply_command(AudioCommand::PauseVoice {
            voice_id: AudioVoiceId::from_raw(2),
        })
        .unwrap();
    stop(&mut engine, 2, AudioFade::IMMEDIATE);
    assert!(engine.active_voices.is_empty());
    assert!(render(&mut engine, 256).iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_stop_scheduled_for_a_sample_cuts_on_it() {
    let mut engine = engine(8);
    play(&mut engine, 1);
    render(&mut engine, 256);
    engine
        .apply_command(AudioCommand::StopVoiceAt {
            voice_id: AudioVoiceId::from_raw(1),
            at: 300.into(),
            fade: AudioFade::IMMEDIATE,
        })
        .unwrap();

    let output = render(&mut engine, 256);

    assert!(output[..44].iter().all(|sample| *sample > 0.1));
    assert!(output[44..].iter().all(|sample| *sample == 0.0));
}

#[test]
fn a_new_voice_takes_the_slot_of_one_that_stopped() {
    let mut engine = engine(1);
    let old = play(&mut engine, 1);
    render(&mut engine, 256);
    stop(&mut engine, 1, AudioFade::IMMEDIATE);
    assert_eq!(engine.active_voices.len(), 1);

    let new = play(&mut engine, 2);

    assert_eq!(old.read().state, AudioRenderState::Stopped);
    assert_eq!(new.read().state, AudioRenderState::Playing);
    assert_eq!(engine.active_voices.len(), 1);
}
