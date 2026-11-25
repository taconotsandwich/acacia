use acacia_audio_clock::Fade;
use acacia_audio_mixer::mixer::state::MixerEngineInternal;
use acacia_audio_voice::voice::monitor::VoiceMonitorInternal;
use std::sync::Arc;

#[path = "monitor/timing.rs"]
mod timing;

#[path = "monitor/cues.rs"]
mod cues;

use crate::MixerEngine;
use acacia_audio_core::{AudioClip, VoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::{
    command::AudioCommand, command::VoiceStart, config::AudioConfig, state::options::PlayOptions,
};
use acacia_audio_voice::{
    voice::monitor::PlaybackState, voice::monitor::VoiceMonitor, voice::source::VoiceState,
};

fn play(engine: &mut MixerEngine, id: u32, frames: usize, start: VoiceStart) -> VoiceMonitor {
    let monitor = VoiceMonitor::default();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(id),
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
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let monitor = play(
        &mut engine,
        1,
        5,
        VoiceStart {
            start_at: Some((3).into()),
            ..Default::default()
        },
    );
    assert_eq!(monitor.read().state, PlaybackState::Scheduled);
    engine.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(
        monitor.read(),
        acacia_audio_voice::voice::monitor::VoiceStatus {
            state: PlaybackState::Finished,
            dsp_sample: 8
        }
    );
}

#[test]
fn completion_frees_game_side_capacity_and_retained_monitor_survives() {
    let config = AudioConfig {
        virtual_voices: 1,
        ..Default::default()
    };
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([0.5; 5]), 48_000, 1, 5, 0.0);
    let first = state.play(&clip, &PlayOptions::default()).unwrap();
    let monitor = state.voice_monitor(first).unwrap();
    assert_eq!(monitor.read().state, PlaybackState::Pending);
    engine.apply_command(receiver.recv().unwrap()).unwrap();
    engine.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(state.voice_state(first), VoiceState::Inactive);
    state.reconcile_voices();
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert!(state.voice_monitor(first).is_none());
    assert_eq!(monitor.read().state, PlaybackState::Finished);
    assert!(state.play(&clip, &PlayOptions::default()).is_ok());
}

#[test]
fn stop_pause_eviction_and_rejection_have_distinct_states() {
    let config = AudioConfig {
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
            voice_id: VoiceId(1),
        })
        .unwrap();
    assert_eq!(first.read().state, PlaybackState::Paused);
    engine
        .apply_command(AudioCommand::ResumeVoice {
            voice_id: VoiceId(1),
        })
        .unwrap();
    assert_eq!(first.read().state, PlaybackState::Playing);
    let second = play(
        &mut engine,
        2,
        50,
        VoiceStart {
            priority: 10,
            ..Default::default()
        },
    );
    assert_eq!(first.read().state, PlaybackState::Evicted);
    let rejected = play(
        &mut engine,
        3,
        50,
        VoiceStart {
            priority: 1,
            ..Default::default()
        },
    );
    assert_eq!(rejected.read().state, PlaybackState::Rejected);
    engine
        .apply_command(AudioCommand::StopVoice {
            voice_id: VoiceId(2),
            fade: Fade::linear(4.5 / 48_000.0),
        })
        .unwrap();
    assert_eq!(second.read().state, PlaybackState::Stopping);
    engine.render(&mut [0.0; 32], 16, 2, 48_000);
    assert_eq!(
        second.read(),
        acacia_audio_voice::voice::monitor::VoiceStatus {
            state: PlaybackState::Stopped,
            dsp_sample: 4
        }
    );
}

#[cfg(feature = "ffi")]
#[test]
fn managed_position_survives_completion_until_game_side_reconciliation() {
    use acacia_audio_device::ffi::voice::{
        acacia_audio_voice_get_position, acacia_audio_voice_get_state,
    };
    use acacia_scripting_core::ffi::world_ptr::enter_world;

    let config = AudioConfig::default();
    let mut engine = MixerEngine::new_from_config(&config);
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut state = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([0.0; 2]), 48_000, 1, 2, 0.0);
    let voice = state.play(&clip, &PlayOptions::default()).unwrap();
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(state);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_voice_get_state(voice.0), 1);
        engine.apply_command(receiver.recv().unwrap()).unwrap();
        engine.render(&mut [0.0; 8], 4, 2, 48_000);
        assert_eq!(acacia_audio_voice_get_state(voice.0), 0);
        assert_eq!(acacia_audio_voice_get_position(voice.0), 2.0 / 48_000.0);

        scope.with_mut(|world| world.resource_mut::<AudioState>().reconcile_voices());
        assert!(acacia_audio_voice_get_position(voice.0).is_nan());
    })
    .expect("no world is bound");
}

#[test]
fn generation_reset_retires_active_and_scheduled_voices() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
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
            acacia_audio_voice::voice::monitor::VoiceStatus {
                state: PlaybackState::Stopped,
                dsp_sample: 7
            }
        );
    }
}

#[test]
fn failed_enqueue_does_not_retain_a_monitor_or_consume_capacity() {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &AudioConfig::default());
    let clip = AudioClip::buffered(Arc::from([0.0]), 48_000, 1, 1, 0.0);
    let first = state.play(&clip, &PlayOptions::default()).unwrap();
    assert!(state.play(&clip, &PlayOptions::default()).is_err());
    assert_eq!(state.voice_pool.virtual_count(), 1);
    assert!(state.voice_monitor(first).is_some());
    assert!(state.voice_monitor(VoiceId(first.0 + 1)).is_none());
    drop(receiver);
}

#[test]
fn terminal_state_cannot_be_overwritten_by_late_callback_work() {
    let monitor = VoiceMonitor::default();
    monitor.update(PlaybackState::Stopped, 42);
    monitor.update(PlaybackState::Playing, 43);
    monitor.update(PlaybackState::Finished, 44);
    assert_eq!(
        monitor.read(),
        acacia_audio_voice::voice::monitor::VoiceStatus {
            state: PlaybackState::Stopped,
            dsp_sample: 42
        }
    );
}

#[test]
fn stopping_an_empty_stream_finishes_without_callback_memory_operations() {
    let mut engine = MixerEngine::new_from_config(&AudioConfig::default());
    let (_producer, stream) =
        acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).unwrap();
    let monitor = VoiceMonitor::default();
    let command = AudioCommand::PlayStream {
        voice_id: VoiceId(1),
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
                voice_id: VoiceId(1),
                fade: Fade::linear(4.5 / 48_000.0),
            })
            .unwrap();
        engine.render(&mut [0.0; 32], 16, 2, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(
        monitor.read(),
        acacia_audio_voice::voice::monitor::VoiceStatus {
            state: PlaybackState::Stopped,
            dsp_sample: 4
        }
    );
}
