use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, clip::AudioClip};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;

use acacia_audio_bank::AudioBankAssetKind;
use acacia_audio_clock::BeatClock;
use acacia_audio_core::AudioRenderState;
use acacia_audio_device::{
    AudioBankAsset, AudioMixer, AudioState, source_graph::AudioSourceGraphDefinition, source_graph::SourceGraphNodeKind,
};
use acacia_audio_effects::{
    effects::AudioEffectConfig, effects::AudioEffectKind, effects::AudioEffectParameterShape,
    effects::AudioEffectParameterValue,
};
use acacia_audio_event_model::{AudioEventDefinition, Instrument, StealingMode, Timeline};
use acacia_audio_mixer::{
    config::AudioMixerSettings, event::parameter::AudioEventParameterFlags, event::parameter::AudioEventParameterInfo,
    event::parameter::ParameterKind, state::options::AudioPlayOptions,
};
use acacia_audio_source_graph::{AudioGraphPin, AudioGraphSignal, AudioGraphValue, AudioSourceGraphOptions};
use std::sync::Arc;

use crate::*;

#[test]
fn inspection_owns_values_preserves_effect_order_and_does_not_send_commands() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(64);
    let mut audio = AudioState::new(tx, &config);
    let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let clip = AudioClip::buffered(vec![0.25; 128].into(), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let effect = audio
        .add_custom_effect(voice, |_, _, _| Box::new(crate::test_effect::TypedEffect::new()))
        .unwrap();
    audio.set_effect_param(effect, 3, &[3, 7][..]).unwrap();
    let first = mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    let second = mixer
        .add_effect(AudioBusId::MASTER, &AudioEffectConfig::Pan { pan: 0.0 })
        .unwrap();
    mixer.move_effect(second, 0).unwrap();
    let detector = mixer
        .add_effect(
            AudioBusId::MASTER,
            &AudioEffectConfig::for_kind(AudioEffectKind::MultibandDynamics).unwrap(),
        )
        .unwrap();
    mixer.set_effect_sidechain(detector, Some(AudioBusId::MASTER)).unwrap();
    let bank = audio.banks().create("owned").unwrap();
    let clip_id = "01234567-89ab-cdef-0123-456789abcdef".parse().unwrap();
    let graph_id = "fedcba98-7654-3210-fedc-ba9876543210".parse().unwrap();
    audio
        .banks()
        .insert(bank, "café", AudioBankAsset::Clip(clip_id, Arc::new(clip)))
        .unwrap();
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: clip_id.to_string(),
                channels: 1,
                looping: false,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let definition = Arc::new(definition);
    let lifetime = Arc::downgrade(&definition);
    audio
        .banks()
        .insert(bank, "program", AudioBankAsset::SourceGraph(graph_id, definition))
        .unwrap();
    let count = rx.len();
    let snapshot = AudioInspection::capture(&audio, &mixer, None, None);
    export_fixture("audio-inspection-core.json", &snapshot);
    assert_eq!(rx.len(), count);
    assert_eq!(snapshot.voices[0].id, voice);
    assert_eq!(snapshot.voices[0].status.state, AudioRenderState::Pending);
    assert_eq!(
        snapshot.buses[0]
            .effects
            .iter()
            .map(|effect| effect.handle)
            .collect::<Vec<_>>(),
        [second, first, detector]
    );
    assert_eq!(snapshot.buses[0].effects[2].sidechain, Some(AudioBusId::MASTER));
    let parameters = &snapshot.voices[0].effects[0].parameters;
    assert_eq!(parameters[3].value, AudioEffectParameterValue::Data(vec![3, 7].into()));
    assert!(matches!(
        parameters[3].descriptor.shape,
        AudioEffectParameterShape::Data { max_bytes: 16, .. }
    ));
    audio.set_effect_param(effect, 3, &[9][..]).unwrap();
    audio.banks().unload(bank).unwrap();
    assert!(lifetime.upgrade().is_none());
    assert_eq!(snapshot.banks[0].id, bank);
    assert_eq!(snapshot.banks[0].asset_count, 2);
    assert_eq!(snapshot.bank_assets.len(), 2);
    assert_eq!(snapshot.bank_assets[0].id, clip_id);
    assert_eq!(snapshot.bank_assets[0].kind, AudioBankAssetKind::Clip);
    assert_eq!(snapshot.bank_assets[0].reference, format!("bank:{}/café", bank.raw()));
    assert_eq!(snapshot.bank_assets[1].id, graph_id);
    assert_eq!(snapshot.bank_assets[1].kind, AudioBankAssetKind::SourceGraph);
    assert!(
        AudioInspection::capture(&audio, &mixer, None, None)
            .bank_assets
            .is_empty()
    );
    assert_eq!(parameters[3].value, AudioEffectParameterValue::Data(vec![3, 7].into()));
    let decoded = AudioInspection::from_json(&snapshot.to_json().unwrap()).unwrap();
    assert_eq!(decoded.sample_memory.limit_bytes, u64::MAX);
    assert_eq!(decoded.voices[0].effects[0].handle, effect);
    assert_eq!(decoded.bank_assets[0].id, clip_id);
    assert_eq!(decoded.voices[0].effects[0].parameters[3].value, parameters[3].value);
}

#[test]
fn inspection_discovers_event_definitions_globals_readonly_and_clock_without_consuming() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(64);
    let audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut events = AudioEvents::new(&audio, 8, 42).unwrap();
    let mut definition = AudioEventDefinition {
        listeners: None,
        time_stretch: Default::default(),
        concurrency: Vec::new(),
        effects: Vec::new(),
        sends: Vec::new(),
        modulators: Vec::new(),
        spatializer: None,
        name: "music".into(),
        bus: "Master".into(),
        priority: acacia_audio_core::AudioPriority::new(128),
        max_instances: 4,
        stealing: StealingMode::Oldest,
        instrument: Instrument::Single { clip: "tone".into() },
        parameters: Vec::new(),
        automation: Vec::new(),
        timeline: Timeline::default(),
        fade_in: AudioFade::IMMEDIATE,
        fade_out: AudioFade::IMMEDIATE,
    };
    definition.parameters = vec![
        AudioEventParameterInfo {
            name: "mood".into(),
            kind: ParameterKind::Labeled {
                labels: vec!["quiet".into(), "loud".into()],
                default: 0,
            },
            flags: AudioEventParameterFlags::GLOBAL,
        },
        AudioEventParameterInfo {
            name: "fixed".into(),
            kind: ParameterKind::Continuous {
                min: 0.0,
                max: 1.0,
                default: 0.75,
            },
            flags: AudioEventParameterFlags::READ_ONLY,
        },
    ];
    let id = events.create(Arc::new(definition)).unwrap();
    events.set_parameter_label(id, "mood", "loud").unwrap();
    let beat = BeatClock::new(audio.clock_handle());
    audio.clock_handle().advance(u64::MAX - 1024);
    let snapshot = AudioInspection::capture(&audio, &mixer, Some(&events), Some(&beat));
    export_fixture("audio-inspection-events.json", &snapshot);
    let decoded = AudioInspection::from_json(&snapshot.to_json().unwrap()).unwrap();
    assert_eq!(decoded.dsp_sample, u64::MAX - 1024);
    let inspected = decoded.events.unwrap();
    assert_eq!(inspected.instances[0].id, id);
    assert_eq!(inspected.instances[0].parameters[1].value, 0.75);
    assert!(
        inspected.instances[0].parameters[1]
            .definition
            .flags
            .contains(AudioEventParameterFlags::READ_ONLY)
    );
    assert_eq!(inspected.globals[0].value, 1.0);
    assert_eq!(
        decoded.beat.unwrap().ticks_per_quarter_note,
        beat.ticks_per_quarter_note()
    );
    assert!(AudioInspection::from_json(b"{}").is_err());
    assert!(AudioInspection::from_json(&vec![0; MAX_AUDIO_INSPECTION_BYTES + 1]).is_err());
}

fn export_fixture(name: &str, snapshot: &AudioInspection) {
    if let Some(directory) = std::env::var_os("ACACIA_UPDATE_AUDIO_INSPECTION_FIXTURES") {
        std::fs::write(std::path::Path::new(&directory).join(name), snapshot.to_json().unwrap()).unwrap();
    }
}

#[test]
fn inspection_encoding_rejects_oversized_snapshots_and_nonfinite_meter_data() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut snapshot = AudioInspection::capture(&audio, &mixer, None, None);
    snapshot.buses[0].meter.peak[0] = f32::INFINITY;
    assert!(snapshot.to_json().is_err());
    snapshot.buses[0].meter.peak[0] = 0.0;
    snapshot.buses[0].path = "a".repeat(MAX_AUDIO_INSPECTION_BYTES);
    assert!(snapshot.to_json().is_err());
}

#[test]
fn inspection_json_holds_snapshots_up_to_sixteen_mebibytes() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut snapshot = AudioInspection::capture(&audio, &mixer, None, None);
    snapshot.buses[0].path = "a".repeat(15 * 1024 * 1024);

    let json = snapshot.to_json().unwrap();

    assert!(json.len() < 16 * 1024 * 1024);
    let decoded = AudioInspection::from_json(&json).unwrap();
    assert_eq!(decoded.buses[0].path, snapshot.buses[0].path);
}

#[test]
fn inspection_discovers_graph_controls_without_consuming_queue_capacity() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(64);
    let mut audio = AudioState::new(tx, &config);
    let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
    let mut graph = AudioSourceGraphDefinition::default();
    graph
        .node(
            1,
            SourceGraphNodeKind::Input {
                name: "value".into(),
                signal: AudioGraphSignal::Float,
                default: Some(AudioGraphValue::Float(0.25)),
            },
        )
        .node(2, SourceGraphNodeKind::Gain { channels: 1, gain: 1.0 })
        .connect(AudioGraphPin::new(1, "out"), AudioGraphPin::new(2, "gain"));
    graph
        .node(
            3,
            SourceGraphNodeKind::Clip {
                clip: "tone".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .connect(AudioGraphPin::new(3, "audio"), AudioGraphPin::new(2, "audio"))
        .output("audio", AudioGraphPin::new(2, "audio"));
    let clip = Arc::new(AudioClip::buffered(
        vec![0.5; 16].into(),
        48_000,
        1,
        16,
        16.0 / 48_000.0,
    ));
    let graph = graph
        .prepare(
            &acacia_audio_core::AudioMemory::default(),
            None,
            48_000,
            AudioSourceGraphOptions::default(),
            |_| Some(clip.clone()),
        )
        .unwrap();
    let voice = audio.play(&graph, &AudioPlayOptions::default()).unwrap();
    let pending = rx.len();
    let snapshot = AudioInspection::capture(&audio, &mixer, None, None);
    assert_eq!(pending, rx.len());
    let inputs = snapshot
        .voices
        .iter()
        .find(|item| item.id == voice)
        .unwrap()
        .graph_inputs
        .as_ref()
        .unwrap();
    assert_eq!(inputs[0].name, "value");
    assert_eq!(inputs[0].signal, AudioGraphSignal::Float);
    assert_eq!(inputs[0].source, AudioGraphPin::new(1, "out"));
    export_fixture("audio-inspection-graph.json", &snapshot);
}
