use super::*;
use acacia_audio_clock::Quantization;
use acacia_audio_event_model::AudioEventDefinition;
use acacia_audio_event_model::EventLayer;
use acacia_audio_event_model::Instrument;
use acacia_audio_mixer::event::automation::Automation;
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::event::parameter::ParameterDefinition;
use acacia_audio_mixer::event::parameter::ParameterFlags;
use acacia_audio_mixer::event::parameter::ParameterKind;
#[cfg(feature = "dimension-3d")]
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_voice::voice::time_stretch::TimeStretchQuality;

fn mapped(instrument: Instrument, name: &str, global: bool) -> AudioEventDefinition {
    let mut data = definition(instrument);
    data.parameters.push(ParameterDefinition {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: -1.0,
            max: 1.0,
            default: 0.0,
        },
        flags: if global {
            ParameterFlags::GLOBAL
        } else {
            ParameterFlags::empty()
        },
    });
    data.automation.push(
        Automation::new(
            name,
            AutomationTarget::Transposition,
            vec![(-1.0, -12.0), (0.0, 0.0), (1.0, 12.0)],
        )
        .unwrap(),
    );
    data
}

fn single() -> Instrument {
    Instrument::Single {
        clip: "tone".into(),
    }
}

#[test]
fn parameter_mapping_prepares_live_pitch_atomically_and_preserves_base_and_tempo() {
    let mut h = Harness::new(1);
    h.clip("tone", 48_000);
    let data = mapped(single(), "semitones", false);
    let decoded: AudioEventDefinition = toml::from_str(&toml::to_string(&data).unwrap()).unwrap();
    assert_eq!(decoded, data);
    let id = h
        .events
        .create(Arc::new(
            AudioEventDefinition::from_value(acacia_binary::to_value(&decoded).unwrap()).unwrap(),
        ))
        .unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let voice = h.events.instance(id).unwrap().voices[0].id;
    assert_eq!(h.audio.time_stretch_lookahead_frames(voice).unwrap(), 0);
    h.events.set_parameter(id, "semitones", 1.0).unwrap();
    h.tick();
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().transpose_semitones,
        0.0
    );
    assert_eq!(h.audio.time_stretch_lookahead_frames(voice).unwrap(), 0);
    h.render(64);
    h.tick();
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().transpose_semitones,
        12.0
    );
    assert!(h.audio.time_stretch_lookahead_frames(voice).unwrap() > 0);
    assert_eq!(
        h.events
            .instance(id)
            .unwrap()
            .time_stretch()
            .transpose_semitones,
        0.0
    );
    h.render(64);
    h.events.set_transpose_semitones(id, 5.0).unwrap();
    h.events.set_parameter(id, "semitones", 0.0).unwrap();
    h.tick();
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().transpose_semitones,
        5.0
    );
    assert_eq!(h.audio.time_stretch(voice).unwrap().tempo, 1.0);
    assert_eq!(h.events.instance(id).unwrap().voices[0].playback_rate, 1.0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn builtin_speed_maps_motion_to_pitch_and_named_parameters_can_shadow_it() {
    for shadow in [false, true] {
        let mut h = Harness::new(16);
        h.clip("tone", 48_000);
        let mut data = mapped(single(), "Speed", false);
        if !shadow {
            data.parameters.clear();
        }
        data.automation[0] = Automation::new(
            "Speed",
            AutomationTarget::Transposition,
            vec![(0.0, 0.0), (10.0, 12.0)],
        )
        .unwrap();
        let id = h.events.create(Arc::new(data)).unwrap();
        h.events
            .set_placement(id, Placement::At3D(glam::Vec3::ZERO))
            .unwrap();
        h.events.update_spatial(0.1, |_| Some(glam::Vec3::ZERO));
        h.events.start(id, Quantization::Immediate).unwrap();
        h.tick();
        h.render(64);
        h.events.update_spatial(0.1, |_| Some(glam::Vec3::X));
        h.tick();
        let voice = h.events.instance(id).unwrap().voices[0].id;
        assert_eq!(
            h.audio.time_stretch(voice).unwrap().transpose_semitones,
            if shadow { 0.0 } else { 12.0 }
        );
        assert_eq!(h.events.instance(id).unwrap().voices[0].playback_rate, 1.0);
    }
}

#[test]
fn nested_global_and_local_pitch_curves_compose_before_start_and_react_live() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let mut leaf = mapped(single(), "global_pitch", true);
    leaf.time_stretch.transpose_semitones = 5.0;
    leaf.time_stretch.quality = TimeStretchQuality::LowLatency;
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(leaf);
    h.definitions.insert("leaf".into(), handle);
    let mut parent = mapped(
        Instrument::Nested {
            inherit_bus: false,
            inherit_parameters: false,
            event: "leaf".into(),
            parameters: Default::default(),
        },
        "local_pitch",
        false,
    );
    parent.time_stretch.transpose_semitones = 2.0;
    let root = h.events.create(Arc::new(parent)).unwrap();
    h.events.set_parameter(root, "local_pitch", 1.0).unwrap();
    h.events.start(root, Quantization::Immediate).unwrap();
    h.tick();
    let child = h.events.child(root).unwrap().unwrap();
    let voice = h.events.instance(child).unwrap().voices[0].id;
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().transpose_semitones,
        19.0
    );
    h.render(64);
    h.events.set_global_parameter("global_pitch", 1.0).unwrap();
    h.tick();
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().transpose_semitones,
        24.0
    );
    h.render(64);
    h.events.set_parameter(root, "local_pitch", -1.0).unwrap();
    h.tick();
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().transpose_semitones,
        7.0
    );
    assert_eq!(
        h.audio.time_stretch(voice).unwrap().quality,
        TimeStretchQuality::LowLatency
    );
    assert_eq!(
        h.events
            .instance(child)
            .unwrap()
            .time_stretch()
            .transpose_semitones,
        5.0
    );
}

#[test]
fn layered_starts_and_transition_replacements_use_current_parameter_mapping() {
    let mut h = Harness::new(16);
    h.clip("tone", 48_000);
    let data = mapped(
        Instrument::Layered {
            layers: vec![
                EventLayer {
                    clip: "tone".into(),
                    volume: 1.0,
                    playback_rate: 1.0,
                    ..Default::default()
                },
                EventLayer {
                    clip: "tone".into(),
                    volume: 1.0,
                    playback_rate: 0.5,
                    ..Default::default()
                },
            ],
        },
        "pitch",
        false,
    );
    let id = h.events.create(Arc::new(data)).unwrap();
    h.events.set_parameter(id, "pitch", 1.0).unwrap();
    h.events.start(id, Quantization::Immediate).unwrap();
    h.tick();
    let old: Vec<_> = h
        .events
        .instance(id)
        .unwrap()
        .voices
        .iter()
        .map(|v| v.id)
        .collect();
    for &voice in &old {
        assert_eq!(
            h.audio.time_stretch(voice).unwrap().transpose_semitones,
            12.0
        );
    }
    h.render(64);
    h.events.set_parameter(id, "pitch", -1.0).unwrap();
    h.events.set_timeline_position(id, 0.2).unwrap();
    h.tick();
    h.render(64);
    h.tick();
    let current = &h.events.instance(id).unwrap().voices;
    assert_eq!(current.len(), 2);
    for voice in current {
        assert!(!old.contains(&voice.id));
        assert_eq!(
            h.audio.time_stretch(voice.id).unwrap().transpose_semitones,
            -12.0
        );
        assert_eq!(h.audio.time_stretch(voice.id).unwrap().tempo, 1.0);
    }
}

#[test]
fn pitch_mapping_rejects_instruments_without_audio() {
    let data = mapped(
        Instrument::Command {
            command: acacia_audio_event_model::EventCommand::StartEvent {
                event: "child".into(),
                parameters: Default::default(),
            },
        },
        "pitch",
        false,
    );
    assert!(
        data.validate()
            .unwrap_err()
            .to_string()
            .contains("no audio to transpose")
    );
}
