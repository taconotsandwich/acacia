use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventTransition;
use acacia_audio_event_model::Instrument;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TransitionCondition;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::event::AudioTransitionLatePolicy;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::AudioPlacement;
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
#[path = "transitions/bridge.rs"]
mod bridge;
#[path = "transitions/cancel.rs"]
mod cancel;
#[path = "transitions/crossfade.rs"]
mod crossfade;
#[path = "transitions/destination.rs"]
mod destination;
#[path = "transitions/instrument.rs"]
mod instrument;
#[path = "transitions/late.rs"]
mod late;
#[cfg(feature = "dimension-3d")]
#[path = "transitions/listeners.rs"]
mod listeners;
#[path = "transitions/musical.rs"]
mod musical;
#[path = "transitions/status.rs"]
mod status;
#[path = "transitions/supersede.rs"]
mod supersede;
#[path = "transitions/virtualization.rs"]
mod virtualization;

fn with_transition(layered: bool) -> AudioEventDefinition {
    let mut definition = if layered {
        super::layer_seek::layered()
    } else {
        definition(Instrument::Single { clip: "short".into() })
    };
    definition.timeline.markers = vec![
        Marker {
            name: "intro".into(),
            position_seconds: 0.1,
        },
        Marker {
            name: "chorus".into(),
            position_seconds: 0.75,
        },
        Marker {
            name: "chorus-cue".into(),
            position_seconds: 0.751,
        },
    ];
    definition.timeline.regions = vec![Region {
        name: "verse".into(),
        start: 0.0,
        end: 0.5,
    }];
    definition.timeline.transitions = vec![EventTransition {
        name: "to-chorus".into(),
        instrument: None,
        bridge_seconds: None,
        destination: TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: 0.0,
        },
        source_region: Some("verse".into()),
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::NextBeat,
        fade: AudioFade::linear(0.002),
        late_policy: AudioTransitionLatePolicy::default(),
    }];
    definition
}

fn begin(h: &mut Harness, definition: AudioEventDefinition) -> AudioEventId {
    h.clip("short", 48_000);
    h.clip("long", 48_000);
    let id = h.events.create(Arc::new(definition)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(16);
    h.tick();
    id
}

#[test]
fn named_quantized_jump_preserves_the_old_timeline_and_both_marker_sequences() {
    for layered in [false, true] {
        let mut h = Harness::new(32);
        let id = begin(&mut h, with_transition(layered));
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        h.render(100);
        h.tick();
        assert!((h.events.timeline_position(id) - 116.0 / 48_000.0).abs() < 1e-8);
        h.events.set_volume(id, 0.5).unwrap();
        h.tick();
        let output = h.render(24_048);
        let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * if layered { 1.0 } else { 0.5 };
        assert!((output[0] - expected).abs() < 1e-6);
        assert!((output[output.len() - 1] - expected).abs() < 1e-6);
        h.tick();
        assert!((h.events.timeline_position(id) - (0.75 + 164.0 / 48_000.0)).abs() < 1e-8);
        let markers: Vec<_> = h
            .events
            .drain_notices()
            .filter_map(|notice| match notice {
                PendingNotice::Marker(AudioMarkerNotice {
                    index: marker,
                    dsp_sample,
                    ..
                }) => Some((marker, dsp_sample)),
                _ => None,
            })
            .collect();
        assert_eq!(markers, [(0, 4800), (1, 24000), (2, 24048)]);
        assert!(h.events.trigger_transition(id, "to-chorus", None).is_err());
    }
}

#[test]
fn the_tick_that_takes_a_named_jump_still_follows_the_playing_source() {
    let mut h = Harness::new(32);
    let id = begin(&mut h, with_transition(false));
    h.render(100);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    assert!((h.events.timeline_position(id) - 116.0 / 48_000.0).abs() < 1e-8);
}

#[test]
fn automatic_parameter_transition_triggers_once_per_condition_entry() {
    let mut definition = with_transition(false);
    definition.parameters.push(AudioEventParameterInfo {
        name: "mode".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    });
    let transition = &mut definition.timeline.transitions[0];
    transition.source_region = None;
    transition.quantization = Quantization::Immediate;
    transition.fade = AudioFade::IMMEDIATE;
    transition.automatic = true;
    transition.conditions.push(TransitionCondition {
        parameter: "mode".into(),
        min: 1.0,
        max: 1.0,
    });
    let mut h = Harness::new(16);
    let id = begin(&mut h, definition);
    assert!(h.events.trigger_transition(id, "to-chorus", None).is_err());
    h.events.set_global_parameter("mode", 1.0).unwrap();
    h.tick();
    h.render(48);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.751).abs() < 1e-8);
    h.render(48);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.752).abs() < 1e-8);
    h.events.set_global_parameter("mode", 0.0).unwrap();
    h.tick();
    h.events.set_global_parameter("mode", 1.0).unwrap();
    h.tick();
    h.render(48);
    h.tick();
    assert!((h.events.timeline_position(id) - 0.751).abs() < 1e-8);
}

#[test]
fn transition_definitions_roundtrip_and_reject_broken_routes_and_conditions() {
    let definition = with_transition(true);
    let encoded = toml::to_string(&definition).unwrap();
    assert_eq!(toml::from_str::<AudioEventDefinition>(&encoded).unwrap(), definition);
    assert_eq!(
        AudioEventDefinition::from_value(acacia_binary::to_value(&definition).unwrap()).unwrap(),
        definition
    );
    for change in 0..6 {
        let mut invalid = definition.clone();
        match change {
            0 => {
                invalid.timeline.transitions[0].destination = TransitionDestination::Marker {
                    name: "absent".into(),
                    offset_seconds: 0.0,
                }
            }
            1 => invalid.timeline.transitions[0].source_region = Some("absent".into()),
            2 => invalid.timeline.transitions[0].quantization = Quantization::NextBeatMultiple(0),
            3 => invalid.timeline.transitions[0].conditions.push(TransitionCondition {
                parameter: "absent".into(),
                min: 0.0,
                max: 1.0,
            }),
            4 => invalid.timeline.transitions[0].fade = AudioFade::linear(f32::NAN),
            _ => invalid
                .timeline
                .transitions
                .push(invalid.timeline.transitions[0].clone()),
        }
        assert!(invalid.validate().is_err());
    }
}

#[test]
fn immediate_seek_supersedes_a_quantized_jump_and_stopping_cancels_it() {
    let mut h = Harness::new(16);
    let id = begin(&mut h, with_transition(false));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(32);
    h.events.set_timeline_position(id, 0.125).unwrap();
    h.tick();
    h.render(256);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.125 + 160.0 / 48_000.0)).abs() < 1e-8);
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.events.stop(id, AudioFade::IMMEDIATE).unwrap();
    h.tick();
    h.render(240);
    assert!(h.render(25_000).iter().all(|sample| *sample == 0.0));
    h.tick();
    assert_eq!(h.events.state(id), EventState::Stopped);
}

#[test]
fn a_full_queue_retries_without_requantizing_or_moving_the_visible_cursor() {
    let mut h = Harness::new(1);
    let id = begin(&mut h, with_transition(false));
    h.audio.try_send(AudioCommand::SetMasterVolume { volume: 1.0 }).unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    assert!(
        h.events
            .instance(id)
            .unwrap()
            .transition
            .as_ref()
            .unwrap()
            .start
            .is_none()
    );
    assert!((h.events.timeline_position(id) - 16.0 / 48_000.0).abs() < 1e-8);
    h.render(48);
    h.tick();
    h.render(24_000);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.75 + 64.0 / 48_000.0)).abs() < 1e-8);
}

#[test]
#[cfg(feature = "dimension-3d")]
fn spatial_updates_reach_the_original_voice_while_a_replacement_waits() {
    let mut h = Harness::new(16);
    let id = begin(&mut h, with_transition(false));
    h.events
        .set_placement(id, AudioPlacement::At3D(Vector3::UNIT_Z))
        .unwrap();
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    h.render(16);
    h.events
        .set_placement(id, AudioPlacement::At3D(Vector3::UNIT_X))
        .unwrap();
    h.tick();
    assert!(h.events.instance(id).unwrap().error().is_none());
    h.render(16);
    assert_eq!(
        h.engine
            .active_voices
            .iter()
            .next()
            .unwrap()
            .spatial
            .as_ref()
            .unwrap()
            .position,
        glam::Vec3::X
    );
    h.render(24_100);
    assert_eq!(
        h.engine
            .active_voices
            .iter()
            .next()
            .unwrap()
            .spatial
            .as_ref()
            .unwrap()
            .position,
        glam::Vec3::X
    );
}

#[test]
fn a_rendered_future_start_does_not_publish_the_jump_before_the_output_clock() {
    let mut h = Harness::new(8);
    let id = begin(&mut h, with_transition(true));
    h.events.trigger_transition(id, "to-chorus", None).unwrap();
    h.tick();
    while let Ok(command) = h.receiver.try_recv() {
        h.engine.apply_command(command).unwrap();
    }
    let mut output = vec![0.0; 24_100 * 2];
    h.engine.render(&mut output, 24_100, 2, 48_000);
    h.tick();
    assert!((h.events.timeline_position(id) - 16.0 / 48_000.0).abs() < 1e-8);
    assert!(h.events.instance(id).unwrap().transition.is_some());
    h.engine.advance_clock(24_100);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.75 + 116.0 / 48_000.0)).abs() < 1e-8);
}

#[path = "transitions/storage.rs"]
mod storage;
