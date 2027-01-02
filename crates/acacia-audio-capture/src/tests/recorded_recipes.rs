//! What a replay accepts from recipes built by hand: graphs and their clip
//! nodes, bus presets and transitions.

use acacia_audio_core::engine::RawId as _;
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use std::collections::BTreeMap;

use acacia_audio_capture_api::RecordedDecision;
use acacia_audio_clock::AudioFade;
use acacia_audio_core::{AudioBusId, AudioClipMetadata, AudioCodec, AudioError, AudioMemory};
use acacia_audio_mixer::AudioTransitionLatePolicy;
use acacia_audio_source_graph::definition::{AudioSourceGraphDefinition, SourceGraphNodeKind};
use acacia_audio_source_graph::{AudioGraphPin, MixerHost};
use acacia_audio_voice::voice::modulation::MAX_MODULATORS;
use acacia_audio_voice::voice::routing::{MAX_VOICE_SENDS, VoiceSend};

use crate::graph_clips::BorrowedClips;
use crate::{
    RecordedEffectChain, RecordedGraph, RecordedGraphAsset, RecordedGraphClip, RecordedGraphClipSource,
    RecordedPreparedCommand, RecordedTransition,
};

fn reason<T>(result: Result<T, AudioError>) -> &'static str {
    match result {
        Err(AudioError::InvalidParameter { reason, .. }) => reason,
        Err(error) => panic!("refused for another reason: {error:?}"),
        Ok(_) => panic!("the recipe was accepted"),
    }
}

fn clip(data: RecordedGraphAsset) -> RecordedGraphClip {
    RecordedGraphClip {
        metadata: AudioClipMetadata::default(),
        data,
        sample_rate: 48_000,
        channels: 1,
        frames: 4,
        duration: 4.0 / 48_000.0,
    }
}

fn graph(definition: AudioSourceGraphDefinition<MixerHost>) -> RecordedGraph {
    RecordedGraph {
        id: 9,
        definition,
        options: Default::default(),
        sample_rate: 48_000,
        clips: BTreeMap::new(),
        clip_nodes: Vec::new(),
        history: None,
    }
}

fn oscillator() -> RecordedGraph {
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Oscillator {
                options: Default::default(),
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    graph(definition)
}

/// A graph that plays the streaming clip `loop` from node 1.
fn streaming() -> RecordedGraph {
    let mut definition = AudioSourceGraphDefinition::default();
    definition
        .node(
            1,
            SourceGraphNodeKind::Clip {
                clip: "loop".into(),
                channels: 1,
                looping: true,
                autoplay: true,
            },
        )
        .output("audio", AudioGraphPin::new(1, "audio"));
    let mut recorded = graph(definition);
    recorded.clips.insert(
        "loop".into(),
        clip(RecordedGraphAsset::Streaming { codec: AudioCodec::Wav }),
    );
    recorded
        .clip_nodes
        .push((1, RecordedGraphClipSource::Buffer { samples: vec![0.0; 4] }));
    recorded
}

#[test]
fn a_graph_with_an_identity_at_the_replay_rate_is_accepted() {
    let recorded = oscillator();
    recorded.validate(48_000).unwrap();
    assert_eq!(
        reason(recorded.validate(44_100)),
        "invalid recorded graph identity or sample rate"
    );
    let mut anonymous = oscillator();
    anonymous.id = 0;
    assert_eq!(
        reason(anonymous.validate(48_000)),
        "invalid recorded graph identity or sample rate"
    );
}

#[test]
fn each_streaming_clip_node_needs_exactly_one_recorded_source() {
    streaming().validate(48_000).unwrap();
    let mut extra = streaming();
    extra
        .clip_nodes
        .push((2, RecordedGraphClipSource::Buffer { samples: vec![0.0; 4] }));
    assert_eq!(
        reason(extra.validate(48_000)),
        "recorded graph contains an unused clip node"
    );
    let mut missing = streaming();
    missing.clip_nodes.clear();
    assert_eq!(reason(missing.validate(48_000)), "missing recorded graph clip node");
}

#[test]
fn borrowed_clips_leave_out_their_samples_only_when_asked() {
    let memory = AudioMemory::default();
    let samples = vec![0.25, -0.25, 0.5, -0.5];
    let prepared = clip(RecordedGraphAsset::Buffer {
        samples: samples.clone(),
    })
    .prepare(&memory)
    .unwrap();
    let clips = BTreeMap::from([("loop".to_string(), prepared)]);
    let restored_samples = |borrowed: &BorrowedClips<'_>| {
        let restored: BTreeMap<String, RecordedGraphClip> =
            serde_json::from_value(serde_json::to_value(borrowed).unwrap()).unwrap();
        match &restored["loop"].data {
            RecordedGraphAsset::Buffer { samples } => samples.clone(),
            RecordedGraphAsset::Streaming { .. } => panic!("a buffer clip records as a buffer"),
        }
    };
    let mut borrowed = BorrowedClips::new(&clips);
    assert_eq!(restored_samples(&borrowed), samples);
    borrowed.include_pcm = false;
    assert!(restored_samples(&borrowed).is_empty());
}

fn bus_preset(level: f32) -> RecordedPreparedCommand {
    let mut sends = [None; MAX_VOICE_SENDS];
    sends[0] = Some(VoiceSend {
        bus: AudioBusId::from_raw(1),
        level,
        tap: Default::default(),
    });
    RecordedPreparedCommand::SetBusPreset {
        bus: AudioBusId::MASTER,
        effects: Box::new(RecordedEffectChain {
            slots: std::array::from_fn(|_| None),
            order: Vec::new(),
            bypass: [false; acacia_audio_effects::MAX_EFFECTS],
        }),
        sends,
        modulators: Box::new([None; MAX_MODULATORS]),
        send_capacity: 0,
    }
}

#[test]
fn a_bus_preset_takes_only_finite_send_levels_from_silence_up() {
    bus_preset(0.0).validate().unwrap();
    bus_preset(0.5).validate().unwrap();
    for level in [-0.25, f32::NAN, f32::INFINITY] {
        assert_eq!(
            reason(bus_preset(level).validate()),
            "invalid bus preset send level",
            "{level}"
        );
    }
}

fn transition(sample_rate: u32) -> RecordedTransition {
    RecordedTransition {
        voices: Vec::new(),
        old: Vec::new(),
        at: 0,
        fade: AudioFade::IMMEDIATE,
        late_policy: AudioTransitionLatePolicy::default(),
        overlap: false,
        bridge: None,
        sample_rate,
        readiness: RecordedDecision::default(),
        cancellation: RecordedDecision::default(),
        fade_commit: RecordedDecision::default(),
        checkpoint: None,
    }
}

#[test]
fn a_transition_to_no_voice_or_at_another_rate_is_refused() {
    assert_eq!(
        reason(transition(48_000).validate(48_000)),
        "invalid recorded transition shape"
    );
    assert_eq!(
        reason(transition(44_100).validate(48_000)),
        "invalid recorded transition shape"
    );
}
