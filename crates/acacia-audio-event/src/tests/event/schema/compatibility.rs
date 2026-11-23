use acacia_audio_mixer::voice::fade::Fade;
use std::sync::Arc;

use serde_json::json;

use super::*;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::config::AudioConfig;

/// A document written before the schema gained any of the new fields.
fn existing_document() -> serde_json::Value {
    json!({
        "name": "old",
        "bus": "master",
        "priority": 128,
        "max_instances": 4,
        "stealing": "oldest",
        "instrument": {
            "type": "layered",
            "layers": [{ "clip": "audio://a", "volume": 0.5, "playback_rate": 2.0 }]
        },
        "parameters": [{
            "name": "level",
            "kind": { "type": "continuous", "min": 0.0, "max": 1.0, "default": 0.5 }
        }],
        "automation": [{
            "parameter": "level",
            "target": "volume",
            "points": [[0.0, 0.0], [1.0, 1.0]]
        }],
        "timeline": {
            "markers": [{ "name": "next", "position_seconds": 1.0 }],
            "regions": [],
            "loop_region": null,
            "transitions": [{
                "name": "jump",
                "destination": { "type": "marker", "name": "next" }
            }]
        }
    })
}

#[test]
fn existing_documents_parse_and_create_as_before() {
    let definition: AudioEventDefinition = serde_json::from_value(existing_document()).unwrap();
    definition.validate().unwrap();
    assert_eq!(definition.automation[0].shape, CurveShape::Linear);
    assert_eq!(definition.timeline.tempo, None);
    assert_eq!(definition.timeline.cues, None);
    assert!(definition.timeline.stingers.is_empty());
    assert!(definition.timeline.virtualization.is_default());
    let Instrument::Layered { layers } = &definition.instrument else {
        panic!("{:?}", definition.instrument);
    };
    assert_eq!(layers[0].event, None);
    assert_eq!(layers[0].crossfade, None);

    let config = AudioConfig::default();
    let (sender, _receiver) = crossbeam_channel::bounded(16);
    let audio = AudioState::new(sender, &config);
    let mut runtime = AudioEvents::new(&audio, 8, 1).unwrap();
    runtime.create(Arc::new(definition)).unwrap();
}

fn keys(object: &serde_json::Value) -> Vec<&str> {
    let mut keys: Vec<&str> = object
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    keys
}

#[test]
fn defaulted_fields_stay_out_of_saved_documents() {
    let definition: AudioEventDefinition = serde_json::from_value(existing_document()).unwrap();
    let saved = serde_json::to_value(&definition).unwrap();
    assert_eq!(
        keys(&saved["instrument"]["layers"][0]),
        ["clip", "playback_rate", "volume"]
    );
    assert_eq!(
        keys(&saved["automation"][0]),
        ["parameter", "points", "target"]
    );
    assert_eq!(
        keys(&saved["timeline"]),
        ["loop_region", "markers", "regions", "transitions"]
    );
    assert_eq!(
        keys(&saved["timeline"]["transitions"][0]["destination"]),
        ["name", "offset_seconds", "type"]
    );

    let multi = Instrument::Multi {
        clips: vec!["audio://clip".into()],
        selection: SelectionMode::Random,
        events: Vec::new(),
        sequence: None,
    };
    assert_eq!(
        serde_json::to_value(&multi).unwrap(),
        json!({ "type": "multi", "clips": ["audio://clip"], "selection": "random" })
    );
}

#[test]
fn authored_toml_reaches_each_container() {
    let definition: AudioEventDefinition = toml::from_str(
        r#"
        name = "steps"
        bus = "sfx"
        priority = 128
        max_instances = 4
        stealing = "oldest"

        [[parameters]]
        name = "surface"
        kind = { type = "labeled", labels = ["wood", "metal"], default = 0 }

        [instrument]
        type = "switch"
        parameter = "surface"
        default_event = "audio://default"

        [[instrument.cases]]
        label = "wood"
        event = "audio://wood"

        [[instrument.cases]]
        label = "metal"
        event = "audio://metal"
        "#,
    )
    .unwrap();
    definition.validate().unwrap();
    let Instrument::Switch(switch) = &definition.instrument else {
        panic!("{:?}", definition.instrument);
    };
    assert_eq!(switch.cases.len(), 2);
    assert_eq!(switch.crossfade, Fade::default());
    assert_eq!(switch.child, ChildOptions::default());

    let saved = toml::to_string(&definition).unwrap();
    let reloaded: AudioEventDefinition = toml::from_str(&saved).unwrap();
    assert_eq!(reloaded, definition);
}
