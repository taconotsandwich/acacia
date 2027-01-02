use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::Validate;
use acacia_audio_device::notices::{AudioMarkerNotice, PendingNotice};
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::Marker;
use acacia_audio_event_model::Region;
use acacia_audio_event_model::TransitionCondition;
use acacia_audio_event_model::TransitionDestination;
use acacia_audio_mixer::event::parameter::AudioEventParameterFlags;
use acacia_audio_mixer::event::parameter::AudioEventParameterInfo;
use acacia_audio_mixer::event::parameter::ParameterKind;

fn start_pcm(h: &mut Harness, data: AudioEventDefinition) -> AudioEventId {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(
        &handle,
        AudioClip::buffered(
            (0..48_000)
                .map(|frame| frame as f32 / 48_000.0)
                .collect::<Vec<_>>()
                .into(),
            48_000,
            1,
            48_000,
            1.0,
        ),
    );
    h.clips.insert("short".into(), handle.clone());
    h.clips.insert("long".into(), handle);
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    h.render(16);
    h.tick();
    id
}

fn with_destination(layered: bool, destination: TransitionDestination) -> AudioEventDefinition {
    let mut data = with_transition(layered);
    data.timeline.regions.push(Region {
        name: "chorus".into(),
        start: 0.5,
        end: 0.75,
    });
    data.timeline.markers.push(Marker {
        name: "offset".into(),
        position_seconds: 0.625,
    });
    let transition = &mut data.timeline.transitions[0];
    transition.destination = destination;
    transition.quantization = Quantization::Immediate;
    transition.fade = AudioFade::IMMEDIATE;
    data
}

#[test]
fn marker_and_region_offsets_seek_pcm_and_rearm_only_destination_markers() {
    for layered in [false, true] {
        for destination in [
            TransitionDestination::Marker {
                name: "chorus".into(),
                offset_seconds: -0.125,
            },
            TransitionDestination::Region {
                name: "chorus".into(),
                offset_seconds: 0.125,
            },
        ] {
            let mut h = Harness::new(16);
            let id = start_pcm(&mut h, with_destination(layered, destination));
            h.events.trigger_transition(id, "to-chorus", None).unwrap();
            h.tick();
            let output = h.render(64);
            let expected = 0.625 * std::f32::consts::FRAC_1_SQRT_2 * if layered { 2.0 } else { 1.0 };
            assert!((output[0] - expected).abs() < 1e-6);
            h.tick();
            assert!((h.events.timeline_position(id) - (0.625 + 64.0 / 48_000.0)).abs() < 1e-8);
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
            assert_eq!(markers, [(3, 16)]);
        }
    }
}

#[test]
fn automatic_region_transitions_resolve_the_same_offset() {
    let mut data = with_destination(
        false,
        TransitionDestination::Region {
            name: "chorus".into(),
            offset_seconds: 0.125,
        },
    );
    data.parameters.push(AudioEventParameterInfo {
        name: "mode".into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.0,
        },
        flags: AudioEventParameterFlags::GLOBAL,
    });
    data.timeline.transitions[0].automatic = true;
    data.timeline.transitions[0].conditions.push(TransitionCondition {
        parameter: "mode".into(),
        min: 1.0,
        max: 1.0,
    });
    let mut h = Harness::new(16);
    let id = start_pcm(&mut h, data);
    h.events.set_global_parameter("mode", 1.0).unwrap();
    h.tick();
    assert!((h.render(64)[0] - 0.625 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    h.tick();
    assert!((h.events.timeline_position(id) - (0.625 + 64.0 / 48_000.0)).abs() < 1e-8);
}

#[test]
fn a_region_offset_preserves_the_clip_loop_and_rearms_its_markers() {
    for layered in [false, true] {
        let mut data = with_destination(
            layered,
            TransitionDestination::Region {
                name: "chorus".into(),
                offset_seconds: 0.125,
            },
        );
        data.timeline.loop_region = Some(Region {
            name: "loop".into(),
            start: 0.5,
            end: 0.75,
        });
        data.timeline.markers.push(Marker {
            name: "loop".into(),
            position_seconds: 0.5,
        });
        let mut h = Harness::new(16);
        let id = start_pcm(&mut h, data);
        h.events.trigger_transition(id, "to-chorus", None).unwrap();
        h.tick();
        let output = h.render(6480);
        let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2 * if layered { 2.0 } else { 1.0 };
        assert!((output[6000 * 2] - expected).abs() < 1e-6);
        h.tick();
        assert!(
            (h.events.timeline_position(id) - 0.51).abs() < 1e-8,
            "layered={layered}, timeline={}",
            h.events.timeline_position(id)
        );
        assert!(h.events.drain_notices().any(|notice| notice
            == PendingNotice::Marker(AudioMarkerNotice {
                event: id,
                index: 4,
                dsp_sample: 6016,
            })));
    }
}

#[test]
fn destination_validation_rejects_invalid_offsets_and_ambiguous_names() {
    for destination in [
        TransitionDestination::Marker {
            name: "absent".into(),
            offset_seconds: 0.0,
        },
        TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: -0.751,
        },
        TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: f64::NAN,
        },
        TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: f64::MAX,
        },
        TransitionDestination::Region {
            name: "absent".into(),
            offset_seconds: 0.0,
        },
        TransitionDestination::Region {
            name: "chorus".into(),
            offset_seconds: -f64::EPSILON,
        },
        TransitionDestination::Region {
            name: "chorus".into(),
            offset_seconds: 0.25,
        },
        TransitionDestination::Region {
            name: "chorus".into(),
            offset_seconds: f64::INFINITY,
        },
    ] {
        assert!(with_destination(false, destination).validate().is_err());
    }
    let mut marker = with_destination(
        false,
        TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: -0.75,
        },
    );
    assert!(marker.validate().is_ok());
    marker.timeline.markers.push(marker.timeline.markers[1].clone());
    assert!(marker.validate().is_err());
    let mut region = with_destination(
        false,
        TransitionDestination::Region {
            name: "chorus".into(),
            offset_seconds: 0.0,
        },
    );
    assert!(region.validate().is_ok());
    region.timeline.regions.push(region.timeline.regions[1].clone());
    assert!(region.validate().is_err());
}

#[test]
fn destination_kind_and_offset_roundtrip_through_both_event_asset_formats() {
    for destination in [
        TransitionDestination::Marker {
            name: "chorus".into(),
            offset_seconds: -0.125,
        },
        TransitionDestination::Region {
            name: "chorus".into(),
            offset_seconds: 0.125,
        },
    ] {
        let data = with_destination(true, destination);
        assert_eq!(
            toml::from_str::<AudioEventDefinition>(&toml::to_string(&data).unwrap()).unwrap(),
            data
        );
        assert_eq!(
            AudioEventDefinition::from_value(acacia_binary::to_value(&data).unwrap()).unwrap(),
            data
        );
    }
}
