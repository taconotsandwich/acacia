use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;
use std::sync::Arc;

#[path = "monitor/timing.rs"]
mod timing;

#[path = "monitor/cues.rs"]
mod cues;

use crate::AudioState;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::{AudioClip, AudioVoiceId};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, command::VoiceStart, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::{voice::monitor::AudioVoiceMonitor, voice::source::AudioPlaybackState};

fn play(engine: &mut MixerEngine, id: u32, frames: usize, start: VoiceStart) -> AudioVoiceMonitor {
    let monitor = AudioVoiceMonitor::default();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: vec![0.5; frames].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                ..start
            },
        })
        .unwrap();
    monitor
}

#[test]
fn scheduled_completion_reports_actual_samples_within_a_callback() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let monitor = play(
        &mut engine,
        1,
        5,
        VoiceStart {
            start_at: Some((3).into()),
            ..Default::default()
        },
    );
    assert_eq!(monitor.read().state, AudioRenderState::Scheduled);
    engine.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(
        monitor.read(),
        acacia_audio_voice::voice::monitor::AudioVoiceStatus {
            state: AudioRenderState::Finished,
            dsp_sample: 8
        }
    );
}

#[test]
fn completion_frees_game_side_capacity_and_retained_monitor_survives() {
    let config = AudioMixerSettings {
        virtual_voices: 1,
        ..Default::default()
    };
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([0.5; 5]), 48_000, 1, 5, 0.0);
    let first = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    let monitor = state.voice_monitor(first).unwrap();
    assert_eq!(monitor.read().state, AudioRenderState::Pending);
    engine.apply_command(receiver.recv().unwrap()).unwrap();
    engine.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(state.voice_state(first), AudioPlaybackState::Invalid);
    state.reconcile_voices();
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert!(state.voice_monitor(first).is_none());
    assert_eq!(monitor.read().state, AudioRenderState::Finished);
    assert!(state.play(&clip, &AudioPlayOptions::default()).is_ok());
}

#[test]
fn stop_pause_eviction_and_rejection_have_distinct_states() {
    let config = AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 1,
        ..Default::default()
    };
    let mut engine = MixerEngine::new_from_config(&config);
    let first = play(
        &mut engine,
        1,
        50,
        VoiceStart {
            priority: 5,
            ..Default::default()
        },
    );
    engine
        .apply_command(AudioCommand::PauseVoice {
            voice_id: AudioVoiceId::from_raw(1),
        })
        .unwrap();
    assert_eq!(first.read().state, AudioRenderState::Paused);
    engine
        .apply_command(AudioCommand::ResumeVoice {
            voice_id: AudioVoiceId::from_raw(1),
        })
        .unwrap();
    assert_eq!(first.read().state, AudioRenderState::Playing);
    let second = play(
        &mut engine,
        2,
        50,
        VoiceStart {
            priority: 10,
            ..Default::default()
        },
    );
    assert_eq!(first.read().state, AudioRenderState::Evicted);
    let rejected = play(
        &mut engine,
        3,
        50,
        VoiceStart {
            priority: 1,
            ..Default::default()
        },
    );
    assert_eq!(rejected.read().state, AudioRenderState::Rejected);
    engine
        .apply_command(AudioCommand::StopVoice {
            voice_id: AudioVoiceId::from_raw(2),
            fade: AudioFade::linear(4.5 / 48_000.0),
        })
        .unwrap();
    assert_eq!(second.read().state, AudioRenderState::Stopping);
    engine.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(
        second.read(),
        acacia_audio_voice::voice::monitor::AudioVoiceStatus {
            state: AudioRenderState::Stopped,
            dsp_sample: 4
        }
    );
}

#[test]
fn generation_reset_retires_active_and_scheduled_voices() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let active = play(&mut engine, 1, 20, VoiceStart::default());
    let scheduled = play(
        &mut engine,
        2,
        20,
        VoiceStart {
            start_at: Some((100).into()),
            ..Default::default()
        },
    );
    engine.advance_clock(7);
    engine.reset_runtime_generation();
    for monitor in [active, scheduled] {
        assert_eq!(
            monitor.read(),
            acacia_audio_voice::voice::monitor::AudioVoiceStatus {
                state: AudioRenderState::Stopped,
                dsp_sample: 7
            }
        );
    }
}

#[test]
fn failed_enqueue_does_not_retain_a_monitor_or_consume_capacity() {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &AudioMixerSettings::default());
    let clip = AudioClip::buffered(Arc::from([0.0]), 48_000, 1, 1, 0.0);
    let first = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    assert!(state.play(&clip, &AudioPlayOptions::default()).is_err());
    assert_eq!(state.voice_pool.virtual_count(), 1);
    assert!(state.voice_monitor(first).is_some());
    assert!(state.voice_monitor(AudioVoiceId::from_raw(first.raw() + 1)).is_none());
    drop(receiver);
}

#[test]
fn terminal_state_cannot_be_overwritten_by_late_callback_work() {
    let monitor = AudioVoiceMonitor::default();
    monitor.update(AudioRenderState::Stopped, 42);
    monitor.update(AudioRenderState::Playing, 43);
    monitor.update(AudioRenderState::Finished, 44);
    assert_eq!(
        monitor.read(),
        acacia_audio_voice::voice::monitor::AudioVoiceStatus {
            state: AudioRenderState::Stopped,
            dsp_sample: 42
        }
    );
}

#[test]
fn stopping_an_empty_stream_finishes_without_callback_memory_operations() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let (_producer, stream) = acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).unwrap();
    let monitor = AudioVoiceMonitor::default();
    let command = AudioCommand::PlayStream {
        voice_id: AudioVoiceId::from_raw(1),
        stream,
        release: None,
        start: VoiceStart {
            monitor: Some(monitor.clone()),
            ..Default::default()
        },
    };
    engine.apply_command(command).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine
            .apply_command(AudioCommand::StopVoice {
                voice_id: AudioVoiceId::from_raw(1),
                fade: AudioFade::linear(4.5 / 48_000.0),
            })
            .unwrap();
        engine.render(&mut [0.0; 32], 16, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(
        monitor.read(),
        acacia_audio_voice::voice::monitor::AudioVoiceStatus {
            state: AudioRenderState::Stopped,
            dsp_sample: 4
        }
    );
}
