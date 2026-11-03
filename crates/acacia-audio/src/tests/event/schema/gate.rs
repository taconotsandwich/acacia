use std::sync::Arc;

use super::*;
use crate::{
    AmbisonicOrder, AudioConfig, AudioConversionProfile, AudioDiffractionSettings,
    AudioLanguageVariants, AudioObjectConfig, AudioPortal, AudioReflectSettings, AudioRoom,
    AudioState, AudioStateGroup, AudioSurfaceMaterial, HdrConfig, MultiPositionEmitter,
    SecondaryOutputConfig,
};

fn automated(target: AutomationTarget) -> AudioEventDefinition {
    let mut definition = match target {
        AutomationTarget::LayerVolume { .. } | AutomationTarget::LayerPlaybackRate { .. } => {
            event(Instrument::Layered {
                layers: vec![layer("audio://clip")],
            })
        }
        _ => single(),
    };
    definition.parameters = vec![continuous("level", ParameterFlags::GLOBAL)];
    definition.automation =
        vec![Automation::new("level", target, vec![(0.0, 0.0), (1.0, 1.0)]).unwrap()];
    definition
}

fn single_with(edit: impl FnOnce(&mut Timeline)) -> AudioEventDefinition {
    let mut definition = single();
    edit(&mut definition.timeline);
    definition
}

/// Every event feature the runtime cannot play yet, with the name it refuses by.
fn gated() -> Vec<(&'static str, AudioEventDefinition)> {
    let mut owner = single();
    owner.parameters = vec![continuous("level", ParameterFlags::OWNER)];
    let mut shaped = automated(AutomationTarget::Volume);
    shaped.automation[0].shape = CurveShape::Exponential;
    vec![
        ("owner parameter scope", owner),
        ("automation curve shape", shaped),
        (
            "bus automation target",
            automated(AutomationTarget::BusVolume { bus: "sfx".into() }),
        ),
        (
            "bus automation target",
            automated(AutomationTarget::BusSendLevel {
                bus: "sfx".into(),
                target_bus: "reverb".into(),
            }),
        ),
        (
            "bus automation target",
            automated(AutomationTarget::BusEffectParam {
                bus: "sfx".into(),
                slot: 0,
                index: 0,
            }),
        ),
        (
            "switch container",
            surface_event(Instrument::Switch(switch())),
        ),
        (
            "multi entry naming an event",
            event(Instrument::Multi {
                clips: Vec::new(),
                selection: SelectionMode::Random,
                events: vec!["audio://event".into()],
                sequence: None,
            }),
        ),
        (
            "sequence settings",
            event(Instrument::Multi {
                clips: vec!["audio://clip".into()],
                selection: SelectionMode::Sequential,
                events: Vec::new(),
                sequence: Some(SequenceSettings::default()),
            }),
        ),
        (
            "layer naming an event",
            event(Instrument::Layered {
                layers: vec![EventLayer {
                    event: Some("audio://event".into()),
                    ..Default::default()
                }],
            }),
        ),
        (
            "layer crossfade",
            event(Instrument::Layered {
                layers: vec![EventLayer {
                    crossfade: Some(crossfade("Distance")),
                    ..layer("audio://clip")
                }],
            }),
        ),
        (
            "layer automation target",
            automated(AutomationTarget::LayerVolume { layer: 0 }),
        ),
        (
            "layer automation target",
            automated(AutomationTarget::LayerPlaybackRate { layer: 0 }),
        ),
        (
            "virtual behavior",
            single_with(|timeline| timeline.virtualization.behavior = VirtualBehavior::Kill),
        ),
        (
            "virtual behavior",
            single_with(|timeline| timeline.virtualization.volume_threshold_db = Some(-60.0)),
        ),
        ("music playlist", event(Instrument::Playlist(playlist()))),
        (
            "music switch container",
            surface_event(Instrument::MusicSwitch(music_switch())),
        ),
        (
            "timeline tempo",
            single_with(|timeline| timeline.tempo = Some(TimelineTempo::default())),
        ),
        (
            "segment cues",
            single_with(|timeline| timeline.cues = Some(SegmentCues::default())),
        ),
        (
            "stinger table",
            single_with(|timeline| timeline.stingers = stingers()),
        ),
        (
            "event transition destination",
            single_with(|timeline| timeline.transitions = vec![transition(event_destination())]),
        ),
        (
            "dynamic dialogue",
            dialogue_event(Instrument::Dialogue(dialogue())),
        ),
    ]
}

fn events() -> (
    AudioEvents,
    crossbeam_channel::Receiver<crate::AudioCommand>,
) {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(sender, &config);
    (AudioEvents::new(&audio, 8, 1).unwrap(), receiver)
}

#[test]
fn create_refuses_each_gated_feature_by_name() {
    let (mut runtime, _receiver) = events();
    for (feature, definition) in gated() {
        definition.validate().unwrap_or_else(|error| {
            panic!("validate must accept {feature}: {error}");
        });
        let error = runtime.create(Arc::new(definition)).unwrap_err();
        let text = error.to_string();
        assert!(text.contains(feature), "{feature} not in: {text}");
        assert!(text.contains("not supported"), "{text}");
    }
}

#[test]
fn create_still_accepts_ungated_definitions() {
    let (mut runtime, _receiver) = events();
    runtime.create(Arc::new(single())).unwrap();
    let mut linear = automated(AutomationTarget::Volume);
    linear.automation[0].shape = CurveShape::Linear;
    runtime.create(Arc::new(linear)).unwrap();
    runtime
        .create(Arc::new(event(Instrument::Multi {
            clips: vec!["audio://clip".into()],
            selection: SelectionMode::Sequential,
            events: Vec::new(),
            sequence: None,
        })))
        .unwrap();
}

#[test]
fn settings_types_refuse_by_name_until_their_runtime_lands() {
    for (feature, result) in [
        (
            "audio state group",
            AudioStateGroup::require_runtime_support(),
        ),
        (
            "audio surface material",
            AudioSurfaceMaterial::require_runtime_support(),
        ),
        (
            "audio conversion profile",
            AudioConversionProfile::require_runtime_support(),
        ),
        ("HDR bus", HdrConfig::require_runtime_support()),
        ("audio room", AudioRoom::require_runtime_support()),
        ("audio portal", AudioPortal::require_runtime_support()),
        (
            "audio diffraction",
            AudioDiffractionSettings::require_runtime_support(),
        ),
        (
            "early reflections",
            AudioReflectSettings::require_runtime_support(),
        ),
        (
            "multi-position emitter",
            MultiPositionEmitter::require_runtime_support(),
        ),
        (
            "secondary output",
            SecondaryOutputConfig::require_runtime_support(),
        ),
        (
            "higher-order ambisonics",
            AmbisonicOrder::require_runtime_support(),
        ),
        (
            "audio objects",
            AudioObjectConfig::require_runtime_support(),
        ),
        (
            "audio language variants",
            AudioLanguageVariants::require_runtime_support(),
        ),
    ] {
        assert_invalid(result, feature);
    }
}
