use super::*;
use crate::command::transition::ActiveVoiceInternal;
use crate::command::{VoiceTransition, VoiceTransitionStorageInternal};
use crate::mixer::state::ActiveVoice;
use crate::{AudioCommand, VoiceStart};
use acacia_audio_clock::AudioFade;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioMemory, AudioVoiceId};
use acacia_audio_source_graph::engine::SourceGraphDefinitionInternal as _;
use acacia_audio_voice::voice::group::{GroupStart, MAX_GROUP_VOICES};
use acacia_audio_voice::voice::source::VoiceSource;
use std::sync::Arc;

fn engine() -> MixerEngine {
    MixerEngine::new_from_config(&crate::AudioMixerSettings::default())
}

fn play(clip_data: Arc<[f32]>, clip_channels: u16, start: VoiceStart) -> AudioCommand {
    AudioCommand::PlayVoice {
        voice_id: AudioVoiceId::from_raw(1),
        source: VoiceSource::Buffer,
        clip_data,
        clip_sample_rate: 48_000,
        clip_channels,
        start,
    }
}

/// A jump to one voice that retires `old` earlier voices.
fn transition(old: usize) -> AudioCommand {
    let memory = AudioMemory::default();
    let voice = ActiveVoice::from_prepared(play(Arc::from([1.0; 8]), 1, VoiceStart::default()), 48_000).unwrap();
    let start = Arc::new(GroupStart::new([], &memory).unwrap());
    AudioCommand::TransitionGroup(Box::new(VoiceTransition {
        _storage: VoiceTransition::reserve(1, old, &memory).unwrap(),
        voices: Box::new([Some(voice)]),
        old: (0..old as u32).map(|id| AudioVoiceId::from_raw(id + 2)).collect(),
        progress: Arc::new(
            crate::event::transition_status::TransitionProgress::new(Arc::clone(&start), 0, &memory).unwrap(),
        ),
        start,
        at: 0,
        fade_at: None,
        fade_ready: false,
        fade: AudioFade::IMMEDIATE,
        late_policy: crate::AudioTransitionLatePolicy::WaitForReady,
        overlap: false,
        bridge: None,
        rate: 48_000,
        stopping: false,
    }))
}

#[test]
fn a_transition_may_retire_one_more_voice_than_a_group_holds() {
    let engine = engine();
    assert!(!engine.command_group_exceeds_limits(&transition(MAX_GROUP_VOICES + 1)));
    assert!(engine.command_group_exceeds_limits(&transition(MAX_GROUP_VOICES + 2)));
}

#[test]
fn a_granular_seek_goes_forward_from_the_start_only() {
    let engine = engine();
    let seek = |seconds| AudioCommand::SeekGranular {
        voice_id: AudioVoiceId::from_raw(1),
        seconds,
        interpolation_seconds: 0.0,
    };
    assert!(!engine.command_source_exceeds_limits(&seek(1.0)));
    assert!(engine.command_source_exceeds_limits(&seek(-1.0)));
}

#[test]
fn a_loop_region_ends_inside_the_clip_counted_in_frames() {
    let engine = engine();
    let looped = |end| {
        play(
            Arc::from([0.0; 8]),
            2,
            VoiceStart {
                looping: true,
                loop_region: Some(0..end),
                ..Default::default()
            },
        )
    };
    assert!(!engine.command_source_exceeds_limits(&looped(4)));
    assert!(engine.command_source_exceeds_limits(&looped(5)));
}

#[test]
fn a_graph_replacement_at_another_rate_is_refused_without_a_control() {
    use acacia_audio_source_graph::engine::GraphRendererControlInternal;
    use acacia_audio_source_graph::engine::replacement::{GraphReplacement, GraphReplacementInternal};
    use acacia_audio_source_graph::{AudioGraphPin, AudioSourceGraphDefinition, SourceGraphNodeKind};

    let memory = AudioMemory::default();
    let replacement = |rate| {
        let mut definition = AudioSourceGraphDefinition::default();
        definition
            .node(
                1,
                SourceGraphNodeKind::Oscillator {
                    options: Default::default(),
                },
            )
            .output("audio", AudioGraphPin::new(1, "audio"));
        let graph = definition
            .prepare(&memory, None, rate, Default::default(), |_| None)
            .unwrap();
        let mut renderer = crate::graph_runtime::instantiate_source_graph(&graph, None, &memory).unwrap();
        drop(renderer.take_control());
        AudioCommand::ReplaceSourceGraph {
            voice_id: AudioVoiceId::from_raw(1),
            replacement: GraphReplacement::new(renderer, 0, AudioFade::IMMEDIATE).unwrap(),
        }
    };
    let engine = engine();
    assert!(!engine.command_source_exceeds_limits(&replacement(48_000)));
    assert!(engine.command_source_exceeds_limits(&replacement(44_100)));
}
