use super::*;
use acacia_binary::to_value;
use acacia_core::AssetId;

use crate::instrument::SelectionMode;
use crate::timeline::{Marker, Region};
use acacia_audio_mixer::event::automation::AutomationTarget;
use acacia_audio_mixer::{event::parameter::AudioEventParameterFlags, event::parameter::ParameterKind};

/// The "Footstep" example from the event asset format section of 6a, with
/// the per-surface clip lists flattened into one multi instrument.
fn footstep_event() -> AudioEventDefinition {
    let surfaces = [("concrete", 3), ("wood", 2), ("metal", 2), ("grass", 3), ("gravel", 2)];
    let clips = surfaces
        .iter()
        .flat_map(|(surface, count)| (1..=*count).map(move |index| format!("audio://footstep_{surface}_{index:02}")))
        .collect();
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "Footstep".to_string(),
        bus: "SFX/Footsteps".to_string(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Multi {
            clips,
            selection: SelectionMode::RandomNoRepeat,
            events: Vec::new(),
            sequence: None,
        },
        parameters: vec![
            AudioEventParameterInfo {
                name: "Surface".to_string(),
                kind: ParameterKind::Labeled {
                    labels: ["Concrete", "Wood", "Metal", "Grass", "Gravel"]
                        .map(String::from)
                        .to_vec(),
                    default: 0,
                },
                flags: AudioEventParameterFlags::empty(),
            },
            AudioEventParameterInfo {
                name: "Speed".to_string(),
                kind: ParameterKind::Continuous {
                    min: 0.0,
                    max: 1.0,
                    default: 0.5,
                },
                flags: AudioEventParameterFlags::VELOCITY,
            },
        ],
        automation: vec![
            Automation::new(
                "Speed",
                AutomationTarget::Volume,
                vec![(0.0, 0.5), (0.5, 0.8), (1.0, 1.0)],
            )
            .expect("points are sorted"),
        ],
        timeline: Timeline {
            actions: Vec::new(),
            transitions: Vec::new(),
            markers: vec![Marker {
                name: "Contact".to_string(),
                position_seconds: 0.05,
            }],
            regions: vec![Region {
                name: "Tail".to_string(),
                start: 0.2,
                end: 0.6,
            }],
            loop_region: None,
            ..Default::default()
        },
        fade_in: acacia_audio_clock::AudioFade::default(),
        fade_out: acacia_audio_clock::AudioFade {
            seconds: 0.1,
            shape: acacia_audio_effects::CurveShape::EaseOut,
        },
    }
}

fn invalid_event_text(error: AudioError) -> String {
    assert!(matches!(error, AudioError::InvalidEvent(_)), "{error:?}");
    error.to_string()
}

#[test]
fn custom_modulation_requires_a_registered_effect_in_its_target_slot() {
    let mut event = footstep_event();
    event
        .modulators
        .push(acacia_audio_voice::voice::modulation::AudioModulator::Random {
            min: 1.0,
            max: 1.0,
            rate_hz: 0.0,
            seed: 0,
            target: acacia_audio_voice::voice::modulation::AudioModulationTarget::EffectParameter {
                slot: 0,
                parameter: acacia_audio_effects::engine::effect_parameter(
                    acacia_audio_effects::effects::AudioEffectKind::Custom,
                    0,
                ),
                amount: 1.0,
            },
            combination: acacia_audio_voice::voice::modulation::AudioModulationCombination::Add,
        });
    let error = invalid_event_text(event.validate().unwrap_err());
    assert!(error.contains("modulators[0]"));
    assert!(error.contains("registered effect in its target slot"));
}

#[test]
fn footstep_event_round_trips_through_the_binary_value_form() {
    let definition = footstep_event();
    let value = to_value(&definition).expect("definition serializes");
    let round_tripped = AudioEventDefinition::from_value(value).expect("value decodes");
    assert_eq!(round_tripped, definition);
    insta::assert_debug_snapshot!("footstep_event", round_tripped);
}

#[test]
fn optional_sections_default_when_absent() {
    let mut value = to_value(footstep_event()).expect("definition serializes");
    let table = value.as_table_mut().expect("definition is a table");
    for key in ["parameters", "automation", "timeline", "fade_in", "fade_out"] {
        table.remove(key);
    }
    let definition = AudioEventDefinition::from_value(value).expect("defaults fill in");
    assert!(definition.parameters.is_empty());
    assert!(definition.automation.is_empty());
    assert_eq!(definition.timeline, Timeline::default());
    assert_eq!(definition.fade_in, acacia_audio_clock::AudioFade::default());
    assert_eq!(definition.fade_out, acacia_audio_clock::AudioFade::default());
}

#[test]
fn event_loader_decodes_a_binary_value_blob() {
    let definition = footstep_event();
    let bytes = binary_value::encode(&to_value(&definition).expect("definition serializes")).unwrap();
    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = AudioEventLoader
        .load(&bytes, &mut ctx)
        .expect("should load AudioEventDefinition");
    assert_eq!(loaded, definition.into());
    assert_eq!(AudioEventLoader.extensions(), &["acaciadata"]);
    assert_eq!(AudioEvent::TYPE_NAME, "acacia.audio.audioevent");
}

#[test]
fn event_loader_rejects_bytes_that_are_not_a_binary_value() {
    let mut ctx = LoadContext::new(AssetId::new());
    assert!(AudioEventLoader.load(b"not a value", &mut ctx).is_err());
}

#[test]
fn unknown_instrument_type_names_the_field() {
    let mut value = to_value(footstep_event()).expect("definition serializes");
    value["instrument"]["type"] = Value::from("granular");
    let text = invalid_event_text(AudioEventDefinition::from_value(value).unwrap_err());
    assert!(text.contains("instrument.type"), "{text}");
    assert!(text.contains("granular"), "{text}");
}

#[test]
fn automation_of_an_unknown_parameter_names_the_field() {
    let mut definition = footstep_event();
    definition.automation.push(
        Automation::new("Altitude", AutomationTarget::PlaybackRate, vec![(0.0, 1.0)]).expect("one point is valid"),
    );
    let text = invalid_event_text(definition.validate().unwrap_err());
    assert!(text.contains("automation[1].parameter"), "{text}");
    assert!(text.contains("Altitude"), "{text}");
}

#[test]
fn automation_may_drive_a_built_in_parameter() {
    let mut definition = footstep_event();
    definition.automation.push(
        Automation::new("Distance", AutomationTarget::Volume, vec![(0.0, 1.0), (30.0, 0.0)])
            .expect("points are sorted"),
    );
    definition.validate().expect("built-ins need no definition");
}

#[test]
fn nested_errors_are_prefixed_with_their_section() {
    let mut definition = footstep_event();
    definition.timeline.regions[0].end = 0.1;
    let text = invalid_event_text(definition.validate().unwrap_err());
    assert!(text.contains("timeline.regions[0].end"), "{text}");

    let mut definition = footstep_event();
    definition.parameters[1].kind = ParameterKind::Continuous {
        min: 0.0,
        max: 1.0,
        default: 2.0,
    };
    let text = invalid_event_text(definition.validate().unwrap_err());
    assert!(text.contains("parameters[1].kind.default"), "{text}");

    let mut definition = footstep_event();
    definition.instrument = Instrument::Multi {
        clips: vec![],
        selection: SelectionMode::Random,
        events: Vec::new(),
        sequence: None,
    };
    let text = invalid_event_text(definition.validate().unwrap_err());
    assert!(text.contains("instrument.clips"), "{text}");
}

#[test]
fn duplicate_parameter_names_are_rejected() {
    let mut definition = footstep_event();
    definition.parameters[1].name = "Surface".to_string();
    let text = invalid_event_text(definition.validate().unwrap_err());
    assert!(text.contains("parameters[1].name"), "{text}");
}

#[test]
fn zero_max_instances_is_rejected() {
    let mut definition = footstep_event();
    definition.max_instances = 0;
    let text = invalid_event_text(definition.validate().unwrap_err());
    assert!(text.contains("max_instances"), "{text}");
}

#[test]
fn asset_reference_walks_agree_on_every_instrument() {
    use crate::timeline::TimelineAction;
    use crate::{EventCommand, EventTransition, TransitionDestination};
    use acacia_audio_clock::AudioFade;
    use acacia_audio_clock::Quantization;
    use acacia_audio_mixer::event::AudioTransitionLatePolicy;

    let clips = || vec!["first".to_string(), "second".to_string()];
    let layer = |clip: &str| EventLayer {
        clip: clip.into(),
        volume: 1.0,
        playback_rate: 1.0,
        ..Default::default()
    };
    let stop = |event: &str| EventCommand::StopEvent {
        event: event.into(),
        fade: AudioFade::IMMEDIATE,
    };
    let global = || EventCommand::SetGlobalParameter {
        parameter: "gain".into(),
        value: 0.5,
    };
    let transition = |name: &str, instrument| EventTransition {
        name: name.into(),
        destination: TransitionDestination::Marker {
            name: "Contact".into(),
            offset_seconds: 0.0,
        },
        instrument,
        bridge_seconds: None,
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: Quantization::Immediate,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::default(),
    };
    let cases = [
        (
            Instrument::Command {
                command: stop("target"),
            },
            vec!["target"],
        ),
        (Instrument::Command { command: global() }, vec![]),
        (
            Instrument::Snapshot {
                snapshot: "mix".into(),
                duration_seconds: None,
            },
            vec!["mix"],
        ),
        (
            Instrument::Nested {
                event: "child".into(),
                parameters: Default::default(),
                inherit_parameters: false,
                inherit_bus: false,
            },
            vec!["child"],
        ),
        (
            Instrument::Layered {
                layers: vec![layer("first"), layer("second")],
            },
            vec!["first", "second"],
        ),
        (Instrument::Single { clip: "tone".into() }, vec!["tone"]),
        (
            Instrument::Multi {
                clips: clips(),
                selection: SelectionMode::Random,
                events: Vec::new(),
                sequence: None,
            },
            vec!["first", "second"],
        ),
        (
            Instrument::Scatterer {
                clips: clips(),
                interval_seconds: (0.0, 1.0),
                spread: 1.0,
                count: 2,
            },
            vec!["first", "second"],
        ),
        (Instrument::Programmer { name: "speech".into() }, vec![]),
    ];
    for (instrument, mut expected) in cases {
        let mut definition = footstep_event();
        definition.instrument = instrument;
        definition.timeline.actions = [stop("action"), global()]
            .map(|command| TimelineAction {
                position_seconds: 0.0,
                command,
            })
            .to_vec();
        definition.timeline.transitions = vec![transition("sting", Some(layer("sting"))), transition("plain", None)];
        expected.extend(["action", "sting"]);
        #[cfg(feature = "convolution")]
        {
            definition.effects.push(
                acacia_audio_effects::effects::AudioEffectConfig::ConvolutionReverb {
                    ir: "room".into(),
                    mix: 0.5,
                    gain_db: 0.0,
                }
                .into(),
            );
            expected.push("room");
        }
        assert_eq!(definition.asset_references().collect::<Vec<_>>(), expected);
        assert_eq!(
            definition
                .asset_references_mut()
                .iter()
                .map(|reference| reference.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn asset_reference_walks_agree_on_every_container_and_stinger() {
    use crate::{
        ChildOptions, DialogueEntry, DialogueEvent, MusicPlaylist, MusicRuleMatch, MusicSwitchContainer, MusicSync,
        MusicTransitionRule, PlaylistItem, Stinger, StingerTable, SwitchCase, SwitchContainer,
    };
    use acacia_audio_clock::AudioFade;

    let stingers = |events: &[&str]| StingerTable {
        entries: events
            .iter()
            .map(|event| Stinger {
                trigger: format!("{event} trigger"),
                event: (*event).into(),
                sync: MusicSync::Immediate,
                dont_repeat_seconds: 0.0,
            })
            .collect(),
    };
    let case = |label: &str| SwitchCase {
        label: label.into(),
        event: format!("{label} event"),
    };
    let segment = |event: &str| PlaylistItem::Segment {
        event: event.into(),
        loop_count: 1,
        weight: 1.0,
    };
    let rule = |bridge: Option<&str>| MusicTransitionRule {
        from: MusicRuleMatch::Any,
        to: MusicRuleMatch::Any,
        sync: MusicSync::Immediate,
        fade_out: AudioFade::IMMEDIATE,
        fade_in: AudioFade::IMMEDIATE,
        bridge: bridge.map(str::to_owned),
        destination_marker: None,
    };
    let cases = [
        (
            Instrument::Switch(SwitchContainer {
                parameter: "surface".into(),
                cases: vec![case("grass"), case("stone")],
                default_event: Some("default".into()),
                crossfade: AudioFade::IMMEDIATE,
                child: ChildOptions::default(),
            }),
            vec!["grass event", "stone event", "default"],
        ),
        (
            Instrument::Playlist(MusicPlaylist {
                root: PlaylistItem::Group {
                    selection: SelectionMode::Sequential,
                    children: vec![segment("intro"), segment("verse")],
                    loop_count: 1,
                    weight: 1.0,
                },
                stingers: stingers(&["playlist sting"]),
                child: ChildOptions::default(),
            }),
            vec!["intro", "verse", "playlist sting"],
        ),
        (
            Instrument::MusicSwitch(MusicSwitchContainer {
                parameter: "intensity".into(),
                cases: vec![case("calm")],
                default_event: None,
                rules: vec![rule(Some("bridge")), rule(None)],
                stingers: stingers(&["music sting"]),
                child: ChildOptions::default(),
            }),
            vec!["calm event", "bridge", "music sting"],
        ),
        (
            Instrument::Dialogue(DialogueEvent {
                arguments: vec!["who".into()],
                entries: vec![DialogueEntry {
                    path: vec!["*".into()],
                    event: "line".into(),
                    weight: 1.0,
                }],
                fallback: Some("fallback".into()),
                child: ChildOptions::default(),
            }),
            vec!["line", "fallback"],
        ),
    ];
    for (instrument, mut expected) in cases {
        let mut definition = footstep_event();
        definition.instrument = instrument;
        definition.timeline.stingers = stingers(&["first sting", "second sting"]);
        expected.extend(["first sting", "second sting"]);
        assert_eq!(definition.asset_references().collect::<Vec<_>>(), expected);
        assert_eq!(
            definition
                .asset_references_mut()
                .iter()
                .map(|reference| reference.as_str())
                .collect::<Vec<_>>(),
            expected
        );
    }
}

/// Readers report an unset impulse response and importers have nothing to
/// rewrite in it. Both resolve it to no asset.
#[cfg(feature = "convolution")]
#[test]
fn only_the_read_walk_reports_an_unset_impulse_response() {
    let mut definition = footstep_event();
    definition.instrument = Instrument::Programmer { name: "speech".into() };
    definition.effects.push(
        acacia_audio_effects::effects::AudioEffectConfig::ConvolutionReverb {
            ir: String::new(),
            mix: 0.5,
            gain_db: 0.0,
        }
        .into(),
    );
    assert_eq!(definition.asset_references().collect::<Vec<_>>(), [""]);
    assert!(definition.asset_references_mut().is_empty());
}
