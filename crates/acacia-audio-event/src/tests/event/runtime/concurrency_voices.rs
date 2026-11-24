use super::*;
use acacia_audio_core::VoiceId;
use acacia_audio_device::Instrument;
use acacia_audio_mixer::clock::Quantization;
use acacia_audio_mixer::config::AudioConfig;
use acacia_audio_mixer::event::concurrency::ConcurrencyOptions;
use acacia_audio_mixer::event::concurrency::ConcurrencyRule;
use acacia_audio_mixer::event::concurrency::ConcurrencySettings;
use acacia_audio_mixer::event::ducking::ConcurrencyDucking;
use acacia_audio_mixer::event::ducking::DuckingMode;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_mixer::state::options::PlayOptions;
use acacia_audio_mixer::voice::monitor::PlaybackState;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::listeners::AudioListener;

fn options() -> PlayOptions {
    PlayOptions {
        concurrency: ConcurrencyOptions {
            groups: vec!["shared".into()],
            ..Default::default()
        },
        ..Default::default()
    }
}

fn play(h: &mut Harness, options: PlayOptions) -> Result<VoiceId, AudioError> {
    let clip = h.clips["tone"].get().unwrap();
    h.audio.play(&*clip, &options)
}

#[test]
fn raw_voices_and_events_share_limits_without_counting_event_voices_twice() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            ConcurrencySettings {
                max_count: 2,
                ..Default::default()
            },
        )
        .unwrap();
    let raw = play(&mut h, options()).unwrap();
    let mut definition = event("event", &["shared"]);
    definition.instrument = Instrument::Single {
        clip: "tone".into(),
    };
    let id = h.events.create(Arc::new(definition)).unwrap();
    start(&mut h, id);
    h.tick();
    h.render(1);
    assert_eq!(h.audio.voice_pool.virtual_count(), 2);
    assert!(play(&mut h, options()).is_err());
    h.audio.pause(raw).unwrap();
    assert!(play(&mut h, options()).is_err());
    h.audio.stop(raw, Fade::linear(1.0)).unwrap();
    play(&mut h, options()).unwrap();
}

#[test]
fn steals_cross_from_events_to_voices_and_back() {
    let mut h = Harness::new(32);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency("shared", settings(ConcurrencyRule::StopOldest))
        .unwrap();
    let raw = play(&mut h, options()).unwrap();
    let monitor = h.audio.voice_monitor(raw).unwrap();
    h.render(1);
    let id = create(&mut h, "event", &["shared"]);
    start(&mut h, id);
    h.tick();
    h.render(1);
    assert_eq!(monitor.read().state, PlaybackState::Stopped);
    let next = play(&mut h, options()).unwrap();
    h.tick();
    h.render(1);
    assert_eq!(h.events.state(id), EventState::Stopped);
    assert!(
        !h.audio
            .voice_monitor(next)
            .unwrap()
            .read()
            .state
            .is_terminal()
    );
}

#[test]
fn failed_submission_preserves_the_victim_and_does_not_consume_cooldown() {
    let mut h = Harness::new(1);
    h.clip("tone", 96_000);
    h.audio
        .configure_concurrency(
            "shared",
            ConcurrencySettings {
                retrigger_seconds: 1.0,
                ..settings(ConcurrencyRule::StopOldest)
            },
        )
        .unwrap();
    let raw = play(&mut h, options()).unwrap();
    h.render(1);
    h.engine.advance_clock(47_999);
    h.audio.set_master_volume(1.0).unwrap();
    let memory = h.audio.memory();
    let retained = memory.usage(None).reserved_bytes;
    assert!(matches!(
        play(&mut h, options()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert!(h.audio.remove_concurrency("shared").is_err());
    assert_eq!(h.audio.voice_pool.virtual_count(), 1);
    h.render(1);
    assert_eq!(
        h.audio.voice_monitor(raw).unwrap().read().state,
        PlaybackState::Playing
    );
    let id = create(&mut h, "event", &["shared"]);
    start(&mut h, id);
    h.tick();
    h.render(1);
    assert_eq!(
        h.audio.voice_monitor(raw).unwrap().read().state,
        PlaybackState::Stopped
    );
}

#[test]
fn voice_capacity_failure_does_not_steal_the_existing_group_member() {
    let mut h = Harness::with_config(
        AudioConfig {
            virtual_voices: 1,
            ..Default::default()
        },
        16,
    );
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency("shared", settings(ConcurrencyRule::StopOldest))
        .unwrap();
    let raw = play(&mut h, options()).unwrap();
    h.render(1);
    assert!(matches!(
        play(&mut h, options()),
        Err(AudioError::NoVoiceSlot)
    ));
    assert!(h.audio.remove_concurrency("shared").is_err());
    h.render(1);
    assert_eq!(
        h.audio.voice_monitor(raw).unwrap().read().state,
        PlaybackState::Playing
    );
    h.audio.voice_pool.max_virtual_voices = 2;
    play(&mut h, options()).unwrap();
    h.render(1);
    assert_eq!(
        h.audio.voice_monitor(raw).unwrap().read().state,
        PlaybackState::Stopped
    );
}

#[test]
fn protected_voices_count_but_cannot_be_selected_by_group_stealing() {
    for rule in [
        ConcurrencyRule::StopOldest,
        ConcurrencyRule::StopQuietest,
        ConcurrencyRule::StopLowestPriority,
        ConcurrencyRule::StopLowestPriorityThenPreventNew,
        ConcurrencyRule::StopFarthestThenOldest,
        ConcurrencyRule::StopFarthestThenPreventNew,
    ] {
        let mut h = Harness::new(16);
        h.clip("tone", 48_000);
        h.audio
            .configure_concurrency("shared", settings(rule))
            .unwrap();
        let mut protected = options();
        protected.concurrency.protected = true;
        let raw = play(&mut h, protected).unwrap();
        let id = create(&mut h, "incoming", &["shared"]);
        assert!(h.events.start(id, Quantization::Immediate).is_err());
        assert!(play(&mut h, options()).is_err());
        h.audio.stop(raw, Fade::NONE).unwrap();
        start(&mut h, id);
    }
}

#[test]
fn owner_scopes_and_natural_completion_apply_across_playback_kinds() {
    let mut h = Harness::new(16);
    h.clip("tone", 4);
    h.audio
        .configure_concurrency(
            "shared",
            ConcurrencySettings {
                limit_to_owner: true,
                ..Default::default()
            },
        )
        .unwrap();
    let mut raw = options();
    raw.concurrency.owner = 7;
    play(&mut h, raw).unwrap();
    let id = create(&mut h, "same-owner", &["shared"]);
    h.events.set_concurrency_owner(id, 7).unwrap();
    assert!(h.events.start(id, Quantization::Immediate).is_err());
    let other = create(&mut h, "other-owner", &["shared"]);
    h.events.set_concurrency_owner(other, 8).unwrap();
    start(&mut h, other);
    h.render(8);
    start(&mut h, id);
}

#[test]
fn shared_priority_ducking_is_present_in_the_initial_raw_voice_command() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            ConcurrencySettings {
                max_count: 2,
                ducking: ConcurrencyDucking {
                    mode: DuckingMode::Priority,
                    volume_scale: 0.25,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    let mut high = event("high", &["shared"]);
    high.priority = 200;
    let id = h.events.create(Arc::new(high)).unwrap();
    start(&mut h, id);
    let raw = play(&mut h, options()).unwrap();
    h.render(1);
    assert_eq!(
        h.engine
            .active_voices
            .get(&raw)
            .unwrap()
            .ducking_fade
            .current,
        0.25
    );
    h.events.stop(id, Fade::NONE).unwrap();
    h.tick();
    h.render(1);
    assert_eq!(
        h.engine
            .active_voices
            .get(&raw)
            .unwrap()
            .ducking_fade
            .current,
        1.0
    );
}

#[test]
fn quietest_selection_observes_accepted_raw_voice_volume_changes() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            ConcurrencySettings {
                max_count: 2,
                ..settings(ConcurrencyRule::StopQuietest)
            },
        )
        .unwrap();
    let a = play(&mut h, options()).unwrap();
    let b = play(&mut h, options()).unwrap();
    h.audio.set_volume(b, 0.01, Fade::NONE).unwrap();
    let id = create(&mut h, "incoming", &["shared"]);
    start(&mut h, id);
    h.tick();
    h.render(1);
    assert_eq!(
        h.audio.voice_monitor(a).unwrap().read().state,
        PlaybackState::Playing
    );
    assert_eq!(
        h.audio.voice_monitor(b).unwrap().read().state,
        PlaybackState::Stopped
    );
}

#[test]
#[cfg(feature = "dimension-3d")]
fn distance_rules_share_listener_changes_between_events_and_raw_voices() {
    for use_public_setter in [false, true] {
        let mut h = Harness::new(32);
        h.clip("tone", 48_000);
        h.audio
            .configure_concurrency(
                "shared",
                settings(ConcurrencyRule::StopFarthestThenPreventNew),
            )
            .unwrap();
        let mut raw = options();
        raw.placement = Some(Placement::At3D(glam::Vec3::X * 12.0));
        let voice = play(&mut h, raw).unwrap();
        let event = create(&mut h, "incoming", &["shared"]);
        h.events
            .set_placement(event, Placement::At3D(glam::Vec3::X * 11.0))
            .unwrap();
        let listener = acacia_audio_spatial::spatial::ListenerState {
            position: glam::Vec3::X * 13.0,
            ..Default::default()
        };
        if use_public_setter {
            h.audio
                .set_listener(
                    0,
                    Some(AudioListener {
                        state: listener,
                        ..Default::default()
                    }),
                )
                .unwrap();
        } else {
            h.audio
                .try_send(AudioCommand::SetListener {
                    index: 0,
                    listener: Some(acacia_audio_spatial::spatial::listeners::AudioListener {
                        state: acacia_audio_spatial::spatial::ListenerState {
                            position: listener.position,
                            forward: listener.forward,
                            up: listener.up,
                            velocity: listener.velocity,
                        },
                        ..Default::default()
                    }),
                })
                .unwrap();
        }
        assert!(h.events.start(event, Quantization::Immediate).is_err());
        h.audio
            .try_send(AudioCommand::SetVoicePosition {
                source_rotation: None,
                voice_id: voice,
                position: glam::Vec3::X * 17.0,
            })
            .unwrap();
        start(&mut h, event);
        h.tick();
        h.render(1);
        assert_eq!(
            h.audio.voice_monitor(voice).unwrap().read().state,
            PlaybackState::Stopped
        );
        let mut far = options();
        far.placement = Some(Placement::At3D(glam::Vec3::X * 17.0));
        assert!(play(&mut h, far.clone()).is_err());
        h.audio
            .try_send(AudioCommand::SetListener {
                index: 0,
                listener: Some(acacia_audio_spatial::spatial::listeners::AudioListener {
                    state: acacia_audio_spatial::spatial::ListenerState {
                        position: glam::Vec3::X * 18.0,
                        forward: listener.forward,
                        up: listener.up,
                        velocity: listener.velocity,
                    },
                    ..Default::default()
                }),
            })
            .unwrap();
        play(&mut h, far).unwrap();
        h.tick();
        assert_eq!(h.events.state(event), EventState::Stopped);
    }
}
