use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::concurrency::AudioConcurrencyRule;
use acacia_audio_mixer::event::concurrency::AudioConcurrencySettings;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
#[cfg(feature = "dimension-3d")]
use acacia_audio_spatial::spatial::listeners::AudioListener;
#[cfg(feature = "dimension-3d")]
use acacia_core::engine::ToScript;

#[path = "concurrency_lifecycle.rs"]
mod lifecycle;
#[path = "concurrency_notices.rs"]
mod notices;
#[path = "concurrency_shared.rs"]
mod shared;
#[path = "concurrency_storage.rs"]
mod storage;
#[path = "concurrency_voices.rs"]
mod voices;

fn event(name: &str, groups: &[&str]) -> AudioEventDefinition {
    let mut definition = definition(Instrument::Programmer { name: "pending".into() });
    definition.name = name.into();
    definition.concurrency = groups.iter().map(|name| (*name).into()).collect();
    definition
}

fn create(h: &mut Harness, name: &str, groups: &[&str]) -> AudioEventId {
    h.events.create(Arc::new(event(name, groups))).unwrap()
}

fn start(h: &mut Harness, id: AudioEventId) {
    h.events.start(id, Quantization::Immediate).unwrap();
}

fn settings(rule: AudioConcurrencyRule) -> AudioConcurrencySettings {
    AudioConcurrencySettings {
        rule,
        ..Default::default()
    }
}

#[test]
fn shared_groups_count_pending_paused_scheduled_and_released_instances() {
    for mode in 0..4 {
        let mut h = Harness::new(8);
        h.audio
            .configure_concurrency("dialogue", AudioConcurrencySettings::default())
            .unwrap();
        let first = create(&mut h, "line-a", &["dialogue"]);
        let second = create(&mut h, "line-b", &["dialogue"]);
        h.events.start(first, Quantization::NextBar).unwrap();
        match mode {
            0 => (),
            1 => {
                h.tick();
            }
            2 => {
                h.events.pause(first).unwrap();
            }
            _ => {
                h.events.release(first).unwrap();
            }
        }
        assert!(h.events.start(second, Quantization::Immediate).is_err());
        assert_eq!(h.events.state(second), EventState::Created);
        h.events.stop_all(AudioFade::IMMEDIATE).unwrap();
        h.tick();
        start(&mut h, second);
        assert_eq!(h.events.state(second), EventState::Playing);
    }
}

#[test]
fn oldest_uses_admission_order_and_quietest_refreshes_live_volume() {
    for rule in [AudioConcurrencyRule::StopOldest, AudioConcurrencyRule::StopQuietest] {
        let mut h = Harness::new(8);
        h.audio
            .configure_concurrency(
                "shared",
                AudioConcurrencySettings {
                    max_count: 2,
                    ..settings(rule)
                },
            )
            .unwrap();
        let a = create(&mut h, "a", &["shared"]);
        let b = create(&mut h, "b", &["shared"]);
        let c = create(&mut h, "c", &["shared"]);
        start(&mut h, b);
        start(&mut h, a);
        h.events.set_volume(b, 0.01).unwrap();
        start(&mut h, c);
        assert_eq!(h.events.state(b), EventState::Stopping);
        assert_eq!(h.events.state(a), EventState::Playing);
        h.events.stop(c, AudioFade::IMMEDIATE).unwrap();
        h.tick();
        start(&mut h, b);
        let d = create(&mut h, "d", &["shared"]);
        h.events.set_volume(a, 0.0).unwrap();
        start(&mut h, d);
        assert_eq!(h.events.state(a), EventState::Stopping);
        assert_eq!(h.events.state(b), EventState::Playing);
    }
}

#[test]
fn priority_rules_reject_lower_priority_and_resolve_equal_priorities() {
    for rule in [
        AudioConcurrencyRule::StopLowestPriority,
        AudioConcurrencyRule::StopLowestPriorityThenPreventNew,
    ] {
        for priority in [127, 128, 129] {
            let mut h = Harness::new(8);
            h.audio.configure_concurrency("shared", settings(rule)).unwrap();
            let a = create(&mut h, "a", &["shared"]);
            start(&mut h, a);
            let mut definition = event("b", &["shared"]);
            definition.priority = acacia_audio_core::AudioPriority::new(priority);
            let b = h.events.create(Arc::new(definition)).unwrap();
            let accepted = priority > 128 || priority == 128 && rule == AudioConcurrencyRule::StopLowestPriority;
            assert_eq!(h.events.start(b, Quantization::Immediate).is_ok(), accepted);
            assert_eq!(
                h.events.state(a),
                if accepted {
                    EventState::Stopping
                } else {
                    EventState::Playing
                }
            );
        }
    }
}

#[test]
#[cfg(feature = "dimension-3d")]
fn distance_rules_use_current_positions_and_reject_more_distant_incoming_sounds() {
    for rule in [
        AudioConcurrencyRule::StopFarthestThenOldest,
        AudioConcurrencyRule::StopFarthestThenPreventNew,
    ] {
        for distance in [1.0, 2.0, 3.0] {
            let mut h = Harness::new(8);
            h.audio.configure_concurrency("shared", settings(rule)).unwrap();
            let a = create(&mut h, "a", &["shared"]);
            start(&mut h, a);
            let b = create(&mut h, "b", &["shared"]);
            h.events
                .set_placement(a, AudioPlacement::At3D((glam::Vec3::X * 12.0).to_script()))
                .unwrap();
            h.events
                .set_placement(b, AudioPlacement::At3D((glam::Vec3::X * (10.0 + distance)).to_script()))
                .unwrap();
            h.audio
                .set_listener(
                    0,
                    Some(AudioListener {
                        position: (glam::Vec3::X * 10.0).to_script(),
                        ..Default::default()
                    }),
                )
                .unwrap();
            h.events.update_spatial(0.01, |_| None);
            let accepted = distance < 2.0 || distance == 2.0 && rule == AudioConcurrencyRule::StopFarthestThenOldest;
            assert_eq!(h.events.start(b, Quantization::Immediate).is_ok(), accepted);
            assert_eq!(
                h.events.state(a),
                if accepted {
                    EventState::Stopping
                } else {
                    EventState::Playing
                }
            );
        }
    }
}

#[test]
fn rejection_by_a_later_group_does_not_steal_from_earlier_groups_or_reset_cooldown() {
    let mut h = Harness::new(8);
    h.audio
        .configure_concurrency("steal", settings(AudioConcurrencyRule::StopOldest))
        .unwrap();
    h.audio
        .configure_concurrency("reject", AudioConcurrencySettings::default())
        .unwrap();
    h.audio
        .configure_concurrency(
            "cooldown",
            AudioConcurrencySettings {
                retrigger_seconds: 1.0,
                ..Default::default()
            },
        )
        .unwrap();
    let a = create(&mut h, "a", &["steal"]);
    let b = create(&mut h, "b", &["reject"]);
    start(&mut h, a);
    start(&mut h, b);
    let c = create(&mut h, "c", &["cooldown", "steal", "reject"]);
    assert!(h.events.start(c, Quantization::Immediate).is_err());
    assert_eq!(h.events.state(a), EventState::Playing);
    assert_eq!(h.events.state(b), EventState::Playing);
    h.events.stop(b, AudioFade::IMMEDIATE).unwrap();
    start(&mut h, c);
    assert_eq!(h.events.state(a), EventState::Stopping);
}

#[test]
fn several_groups_can_steal_distinct_victims_in_one_admission() {
    let mut h = Harness::new(8);
    for name in ["a", "b"] {
        h.audio
            .configure_concurrency(name, settings(AudioConcurrencyRule::StopOldest))
            .unwrap();
    }
    let a = create(&mut h, "a", &["a"]);
    let b = create(&mut h, "b", &["b"]);
    start(&mut h, a);
    start(&mut h, b);
    let c = create(&mut h, "c", &["a", "b"]);
    start(&mut h, c);
    assert_eq!(h.events.state(a), EventState::Stopping);
    assert_eq!(h.events.state(b), EventState::Stopping);
    let d = create(&mut h, "d", &["a", "b"]);
    start(&mut h, d);
    assert_eq!(h.events.state(c), EventState::Stopping);
}

#[test]
fn owner_limits_and_cooldowns_use_the_dsp_clock_even_after_stop_and_release() {
    let mut h = Harness::new(8);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                limit_to_owner: true,
                retrigger_seconds: 0.5,
                ..settings(AudioConcurrencyRule::StopOldest)
            },
        )
        .unwrap();
    let a = create(&mut h, "a", &["shared"]);
    let b = create(&mut h, "b", &["shared"]);
    let c = create(&mut h, "c", &["shared"]);
    h.events
        .set_concurrency_owner(a, acacia_audio_core::engine::owner_from_code(u64::MAX))
        .unwrap();
    h.events
        .set_concurrency_owner(b, acacia_audio_core::engine::owner_from_code(u64::MAX))
        .unwrap();
    h.engine.advance_clock(96_000);
    start(&mut h, a);
    start(&mut h, c);
    assert_eq!(
        h.events.instance(a).unwrap().concurrency_owner(),
        acacia_audio_core::engine::owner_from_code(u64::MAX)
    );
    assert!(
        h.events
            .set_concurrency_owner(a, acacia_audio_core::engine::owner_from_code(1))
            .is_err()
    );
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    h.events.stop(a, AudioFade::IMMEDIATE).unwrap();
    h.events.release(a).unwrap();
    h.tick();
    assert!(h.events.instance(a).is_none());
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    h.engine.clock_handle().set_paused(true);
    h.render(24_000);
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    h.engine.clock_handle().set_paused(false);
    h.render(23_999);
    assert!(h.events.start(b, Quantization::Immediate).is_err());
    h.render(1);
    start(&mut h, b);
    assert_eq!(h.events.state(c), EventState::Playing);
}

#[test]
fn stealing_fades_survive_command_backpressure_and_release_the_reservation_immediately() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    h.audio
        .configure_concurrency(
            "shared",
            AudioConcurrencySettings {
                steal_fade: AudioFade::linear(0.01),
                ..settings(AudioConcurrencyRule::StopOldest)
            },
        )
        .unwrap();
    let mut a = event("a", &["shared"]);
    a.instrument = Instrument::Single { clip: "tone".into() };
    let a = h.events.create(Arc::new(a)).unwrap();
    start(&mut h, a);
    h.tick();
    let b = create(&mut h, "b", &["shared"]);
    start(&mut h, b);
    h.tick();
    assert_eq!(h.events.state(a), EventState::Stopping);
    assert!(h.render(1)[0] > 0.3);
    h.tick();
    let fading = h.render(240);
    assert!(fading[0] > fading[478]);
    assert!(fading[478] > 0.1);
    h.render(241);
    h.tick();
    assert_eq!(h.events.state(a), EventState::Stopped);
    assert!(h.render(8).iter().all(|sample| *sample == 0.0));
    assert_eq!(h.events.state(b), EventState::Playing);
}

#[test]
fn configuration_and_authored_groups_validate_before_mutation() {
    let mut h = Harness::new(8);
    let a = create(&mut h, "a", &["shared"]);
    assert!(h.events.start(a, Quantization::Immediate).is_err());
    for invalid in [
        AudioConcurrencySettings {
            max_count: 0,
            ..Default::default()
        },
        AudioConcurrencySettings {
            max_count: 4097,
            ..Default::default()
        },
        AudioConcurrencySettings {
            retrigger_seconds: f32::NAN,
            ..Default::default()
        },
        AudioConcurrencySettings {
            steal_fade: AudioFade::linear(-1.0),
            ..Default::default()
        },
    ] {
        assert!(h.audio.configure_concurrency("shared", invalid).is_err());
        assert!(h.audio.get_concurrency("shared").is_none());
    }
    assert!(
        h.audio
            .configure_concurrency(" ", AudioConcurrencySettings::default())
            .is_err()
    );
    assert!(
        h.events
            .create(Arc::new(event("duplicate", &["shared", "shared"])))
            .is_err()
    );
    h.audio
        .configure_concurrency("shared", AudioConcurrencySettings::default())
        .unwrap();
    start(&mut h, a);
    h.audio
        .configure_concurrency("shared", AudioConcurrencySettings::default())
        .unwrap();
    assert!(
        h.audio
            .configure_concurrency("shared", settings(AudioConcurrencyRule::StopOldest))
            .is_err()
    );
    assert!(h.audio.remove_concurrency("shared").is_err());
    h.events.stop(a, AudioFade::IMMEDIATE).unwrap();
    h.audio.remove_concurrency("shared").unwrap();
    assert!(h.audio.get_concurrency("shared").is_none());
    let definition = event("roundtrip", &["dialogue", "ambience"]);
    assert_eq!(
        toml::from_str::<AudioEventDefinition>(&toml::to_string(&definition).unwrap()).unwrap(),
        definition
    );
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
}
