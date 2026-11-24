use acacia_audio_device::{
    AudioEventDefinition, EventLayer, EventTransition, Instrument, SelectionMode, StealingMode,
    Timeline, TransitionDestination, event::child_options::ChildOptions,
    event::dialogue::DIALOGUE_WILDCARD, event::dialogue::DialogueEntry,
    event::dialogue::DialogueEvent, event::layer_crossfade::LayerCrossfade,
    event::music_switch::MusicRuleMatch, event::music_switch::MusicSwitchContainer,
    event::music_switch::MusicTransitionRule, event::playlist::MusicPlaylist,
    event::playlist::PlaylistItem, event::stinger::MusicSync, event::stinger::Stinger,
    event::stinger::StingerTable, event::switch::SwitchCase, event::switch::SwitchContainer,
};
use acacia_audio_effects::CurveShape;

use acacia_audio_mixer::{
    event::TransitionLatePolicy, event::parameter::ParameterDefinition,
    event::parameter::ParameterFlags, event::parameter::ParameterKind,
};
use std::collections::BTreeMap;
use std::fmt::Debug;

use acacia_binary::{binary_value, from_value, to_value};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::*;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::voice::fade::Fade;

mod automation;
mod compatibility;
mod documents;
mod instruments;
mod references;
mod settings;
mod timeline;

/// One way to break a valid value, and the field its error must name.
type Edits<T, const N: usize> = [(fn(&mut T), &'static str); N];

/// Through the value tree events and settings use, and its binary form.
fn round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) {
    let encoded = to_value(value).unwrap();
    let decoded: T = from_value(encoded.clone()).unwrap();
    assert_eq!(&decoded, value);
    let bytes = binary_value::encode(&encoded).unwrap();
    let decoded: T = from_value(binary_value::decode(&bytes).unwrap()).unwrap();
    assert_eq!(&decoded, value);
}

#[track_caller]
fn assert_invalid(result: Result<(), AudioError>, expected: &str) {
    let text = match result {
        Err(AudioError::InvalidEvent(text)) => text,
        other => panic!("expected an event error naming '{expected}', got {other:?}"),
    };
    assert!(text.contains(expected), "'{expected}' not in: {text}");
    assert!(!text.contains("invalid audio"), "nested error in: {text}");
}

fn event(instrument: Instrument) -> AudioEventDefinition {
    AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        spatializer: None,
        name: "schema".into(),
        bus: "master".into(),
        priority: 128,
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument,
        parameters: Vec::new(),
        automation: Vec::new(),
        modulators: Vec::new(),
        sends: Vec::new(),
        effects: Vec::new(),
        timeline: Timeline::default(),
        fade_in: Fade::default(),
        fade_out: Fade::default(),
    }
}

fn single() -> AudioEventDefinition {
    event(Instrument::Single {
        clip: "audio://clip".into(),
    })
}

fn labeled(name: &str, labels: &[&str]) -> ParameterDefinition {
    ParameterDefinition {
        name: name.into(),
        kind: ParameterKind::Labeled {
            labels: labels.iter().map(|label| label.to_string()).collect(),
            default: 0,
        },
        flags: ParameterFlags::empty(),
    }
}

fn continuous(name: &str, flags: ParameterFlags) -> ParameterDefinition {
    ParameterDefinition {
        name: name.into(),
        kind: ParameterKind::Continuous {
            min: 0.0,
            max: 1.0,
            default: 0.5,
        },
        flags,
    }
}

fn switch_cases() -> Vec<SwitchCase> {
    ["wood", "metal"]
        .into_iter()
        .map(|label| SwitchCase {
            label: label.into(),
            event: format!("audio://{label}"),
        })
        .collect()
}

fn stingers() -> StingerTable {
    StingerTable {
        entries: vec![Stinger {
            trigger: "hit".into(),
            event: "audio://stinger".into(),
            sync: MusicSync::NextBar,
            dont_repeat_seconds: 0.5,
        }],
    }
}

fn child_options() -> ChildOptions {
    ChildOptions {
        parameters: BTreeMap::from([("speed".to_string(), 0.5)]),
        inherit_parameters: true,
        inherit_bus: true,
    }
}

fn switch() -> SwitchContainer {
    SwitchContainer {
        parameter: "surface".into(),
        cases: switch_cases(),
        default_event: Some("audio://default".into()),
        crossfade: Fade::linear(0.1),
        child: child_options(),
    }
}

fn segment(event: &str, loop_count: u32, weight: f32) -> PlaylistItem {
    PlaylistItem::Segment {
        event: event.into(),
        loop_count,
        weight,
    }
}

fn playlist() -> MusicPlaylist {
    MusicPlaylist {
        root: PlaylistItem::Group {
            selection: SelectionMode::Sequential,
            children: vec![
                segment("audio://intro", 1, 1.0),
                PlaylistItem::Group {
                    selection: SelectionMode::Random,
                    children: vec![segment("audio://a", 2, 0.5), segment("audio://b", 0, 1.5)],
                    loop_count: 0,
                    weight: 1.0,
                },
            ],
            loop_count: 1,
            weight: 1.0,
        },
        stingers: stingers(),
        child: child_options(),
    }
}

fn music_rule() -> MusicTransitionRule {
    MusicTransitionRule {
        from: MusicRuleMatch::Any,
        to: MusicRuleMatch::Case {
            label: "metal".into(),
        },
        sync: MusicSync::ExitCue,
        fade_out: Fade::linear(0.25),
        fade_in: Fade::linear(0.5),
        bridge: Some("audio://bridge".into()),
        destination_marker: Some("entry".into()),
    }
}

fn music_switch() -> MusicSwitchContainer {
    MusicSwitchContainer {
        parameter: "surface".into(),
        cases: switch_cases(),
        default_event: Some("audio://default".into()),
        rules: vec![music_rule()],
        stingers: stingers(),
        child: child_options(),
    }
}

fn dialogue() -> DialogueEvent {
    DialogueEvent {
        arguments: vec!["speaker".into(), "mood".into()],
        entries: vec![
            DialogueEntry {
                path: vec!["hero".into(), DIALOGUE_WILDCARD.into()],
                event: "audio://hero".into(),
                weight: 1.0,
            },
            DialogueEntry {
                path: vec!["villain".into(), "angry".into()],
                event: "audio://villain".into(),
                weight: 2.0,
            },
        ],
        fallback: Some("audio://fallback".into()),
        child: child_options(),
    }
}

fn surface_event(instrument: Instrument) -> AudioEventDefinition {
    let mut definition = event(instrument);
    definition.parameters = vec![labeled("surface", &["wood", "metal", "grass"])];
    definition
}

fn dialogue_event(instrument: Instrument) -> AudioEventDefinition {
    let mut definition = event(instrument);
    definition.parameters = vec![
        labeled("speaker", &["hero", "villain"]),
        labeled("mood", &["calm", "angry"]),
    ];
    definition
}

fn layer(clip: &str) -> EventLayer {
    EventLayer {
        clip: clip.into(),
        ..Default::default()
    }
}

fn crossfade(parameter: &str) -> LayerCrossfade {
    LayerCrossfade {
        parameter: parameter.into(),
        start: 0.0,
        end: 1.0,
        fade_in: 0.25,
        fade_out: 0.25,
        shape: CurveShape::SCurve,
    }
}

fn event_destination() -> TransitionDestination {
    TransitionDestination::Event {
        event: "audio://next".into(),
        marker: Some("entry".into()),
        offset_seconds: 0.5,
        sync: MusicSync::default(),
    }
}

fn transition(destination: TransitionDestination) -> EventTransition {
    EventTransition {
        name: "next".into(),
        destination,
        instrument: None,
        bridge_seconds: None,
        source_region: None,
        conditions: Vec::new(),
        automatic: false,
        quantization: acacia_audio_mixer::clock::Quantization::Immediate,
        fade: Fade::linear(0.1),
        late_policy: TransitionLatePolicy::default(),
    }
}
