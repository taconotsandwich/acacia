use crate::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
use acacia_core::engine::ToScript;

use acacia_audio_core::{AudioError, clip::AudioClip};
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::SpatialParams;
use acacia_audio_spatial::{
    spatial::listeners::AudioListener, spatial::listeners::AudioListenerBlend,
    spatial::listeners::AudioListenerSelection, spatial::listeners::ListenerSet,
    spatial::listeners::ListenerZoneFilter,
};

use acacia_audio_clock::AudioScheduledTime;
#[cfg(feature = "dimension-3d")]
use acacia_audio_core::AudioConcurrencyOptions;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::{
    event::concurrency::AudioConcurrencyRule, event::concurrency::AudioConcurrencySettings,
    state::options::AudioPlacement,
};

fn listener(x: f32) -> AudioListener {
    AudioListener {
        position: (glam::Vec3::X * x).to_script(),
        ..Default::default()
    }
}

fn clip() -> AudioClip {
    AudioClip::buffered(vec![0.5; 64].into(), 48_000, 1, 64, 64.0 / 48_000.0)
}

#[test]
fn listener_changes_validate_and_commit_only_after_queue_acceptance() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let state = AudioState::new(tx, &AudioMixerSettings::default());
    assert_eq!(state.listener(0).unwrap(), Some(AudioListener::default()));
    assert_eq!(state.listener(7).unwrap(), None);
    assert!(state.listener(8).is_err());
    assert!(state.set_listener(8, None).is_err());
    assert!(state.set_listener(2, Some(listener(f32::NAN))).is_err());
    assert!(rx.is_empty());
    state.set_listener(7, Some(listener(12.0))).unwrap();
    assert_eq!(state.listener(7).unwrap(), Some(listener(12.0)));
    assert!(matches!(state.set_listener(7, None), Err(AudioError::CommandQueueFull)));
    assert_eq!(state.listener(7).unwrap(), Some(listener(12.0)));
    rx.recv().unwrap();
    state.set_listener(7, None).unwrap();
    assert_eq!(state.listener(7).unwrap(), None);
}

#[test]
fn raw_invalid_listener_commands_do_not_change_controller_or_renderer() {
    let (tx, rx) = crossbeam_channel::bounded(8);
    let state = AudioState::new(tx, &AudioMixerSettings::default());
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    for (index, listener) in [(8, None), (0, Some(listener(f32::NAN)))] {
        state.try_send(AudioCommand::SetListener { index, listener }).unwrap();
        engine.apply_command(rx.recv().unwrap()).unwrap();
    }
    assert_eq!(state.listeners(), ListenerSet::default());
    assert_eq!(engine.listeners, ListenerSet::default());
}

#[test]
fn scheduled_voice_selection_is_transactional_and_stale_handles_are_rejected() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &AudioMixerSettings::default());
    let selection = AudioListenerSelection {
        mask: 0x80,
        blend: AudioListenerBlend::Weighted,
    };
    let voice = state
        .play(
            &clip(),
            &AudioPlayOptions {
                listeners: selection,
                start_at: Some(AudioScheduledTime::DspSample(100)),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(state.voice_listeners(voice).unwrap(), selection);
    let silent = AudioListenerSelection {
        mask: 0,
        ..Default::default()
    };
    assert!(matches!(
        state.set_voice_listeners(voice, silent),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(state.voice_listeners(voice).unwrap(), selection);
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    engine.apply_command(rx.recv().unwrap()).unwrap();
    state.set_voice_listeners(voice, silent).unwrap();
    engine.apply_command(rx.recv().unwrap()).unwrap();
    assert_eq!(state.voice_listeners(voice).unwrap(), silent);
    state
        .try_send(AudioCommand::SetVoiceListeners {
            voice_id: voice,
            selection,
        })
        .unwrap();
    assert_eq!(state.voice_listeners(voice).unwrap(), selection);
    engine.apply_command(rx.recv().unwrap()).unwrap();
    engine.advance_clock(100);
    engine.render(&mut [0.0; 2], 1, 2, 48_000);
    assert_eq!(engine.active_voices.get(&voice).unwrap().listeners, selection);
    state.stop(voice, AudioFade::IMMEDIATE).unwrap();
    engine.apply_command(rx.recv().unwrap()).unwrap();
    assert!(state.voice_listeners(voice).is_err());
    assert!(state.set_voice_listeners(voice, selection).is_err());
}

#[test]
fn listener_zone_filter_validates_index_preserves_state_on_queue_failure_and_commits() {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let state = AudioState::new(tx, &AudioMixerSettings::default());
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());

    let default = ListenerZoneFilter::default();
    assert_eq!(state.get_listener_zone_filter(0).unwrap(), default);
    assert!(state.get_listener_zone_filter(8).is_err());
    assert!(state.set_listener_zone_filter(8, default).is_err());
    state.set_listener_zone_filter(0, default).unwrap();
    assert!(rx.is_empty());

    let custom = ListenerZoneFilter {
        dimension: acacia_audio_spatial::AudioGeometryDimension::TwoD,
        layers: 0x05,
    };
    state.set_listener_zone_filter(2, custom).unwrap();
    assert_eq!(state.get_listener_zone_filter(2).unwrap(), custom);
    assert!(matches!(
        state.set_listener_zone_filter(3, custom),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(state.get_listener_zone_filter(3).unwrap(), default);

    engine.apply_command(rx.recv().unwrap()).unwrap();
    assert_eq!(engine.listeners.zone_filter(2), custom);
    assert_eq!(engine.listeners.zone_filter(3), default);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn farthest_admission_uses_each_voice_selection_and_tracks_live_changes() {
    let (tx, rx) = crossbeam_channel::bounded(16);
    let mut state = AudioState::new(tx, &AudioMixerSettings::default());
    state
        .configure_concurrency(
            "space",
            AudioConcurrencySettings {
                rule: AudioConcurrencyRule::StopFarthestThenPreventNew,
                ..Default::default()
            },
        )
        .unwrap();
    state.set_listener(7, Some(listener(100.0))).unwrap();
    let mut options = AudioPlayOptions {
        concurrency: AudioConcurrencyOptions {
            groups: vec!["space".into()],
            ..Default::default()
        },
        placement: Some(AudioPlacement::At3D((glam::Vec3::X * 99.0).to_script())),
        ..Default::default()
    };
    let retained = state.play(&clip(), &options).unwrap();
    options.placement = Some(AudioPlacement::At3D((glam::Vec3::X * 3.0).to_script()));
    assert!(state.play(&clip(), &options).is_err());
    state
        .set_voice_listeners(
            retained,
            AudioListenerSelection {
                mask: 1,
                ..Default::default()
            },
        )
        .unwrap();
    state.play(&clip(), &options).unwrap();
    assert!(!rx.is_empty());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn source_component_updates_refresh_group_distance_and_nonspatial_priority() {
    let (tx, _rx) = crossbeam_channel::bounded(16);
    let mut state = AudioState::new(tx, &AudioMixerSettings::default());
    state.set_listener(7, Some(listener(4.0))).unwrap();
    state
        .configure_concurrency(
            "space",
            AudioConcurrencySettings {
                rule: AudioConcurrencyRule::StopFarthestThenPreventNew,
                ..Default::default()
            },
        )
        .unwrap();
    let mut options = AudioPlayOptions {
        concurrency: AudioConcurrencyOptions {
            groups: vec!["space".into()],
            ..Default::default()
        },
        placement: Some(AudioPlacement::At3D((glam::Vec3::X * 12.0).to_script())),
        ..Default::default()
    };
    let voice = state.play(&clip(), &options).unwrap();
    state
        .try_send(AudioCommand::UpdateVoice {
            source_rotation: None,
            listeners: Default::default(),
            voice_id: voice,
            volume: 0.5,
            playback_rate: 1.0,
            pan: 0.0,
            spatial: None,
        })
        .unwrap();
    options.placement = Some(AudioPlacement::At3D(Vector3::UNIT_X));
    assert!(state.play(&clip(), &options).is_err());
    for mask in [0x80, 1] {
        let selection = AudioListenerSelection {
            mask,
            blend: AudioListenerBlend::Nearest,
        };
        state
            .try_send(AudioCommand::UpdateVoice {
                source_rotation: None,
                listeners: selection,
                voice_id: voice,
                volume: 0.5,
                playback_rate: 1.0,
                pan: 0.0,
                spatial: Some(SpatialParams {
                    position: glam::Vec3::X * 3.0,
                    ..Default::default()
                }),
            })
            .unwrap();
        assert_eq!(state.voice_listeners(voice).unwrap(), selection);
        if mask == 0x80 {
            assert!(state.play(&clip(), &options).is_err());
        } else {
            state.play(&clip(), &options).unwrap();
        }
    }
}
