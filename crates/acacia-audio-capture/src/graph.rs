use super::{RecordedGraphClip, RecordedGraphClipSource};
use acacia_audio_clock::Fade;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioClipData, AudioError, VoiceId};
use acacia_audio_mixer::AudioCommand;
use acacia_audio_source_graph::SourceGraphOptions;
use acacia_audio_source_graph::runtime::replacement::GraphReplacementInternal;
use acacia_audio_source_graph::runtime::{
    GraphRenderer, GraphRendererCaptureInternal, GraphRendererControlInternal,
    replacement::GraphReplacement,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub(super) fn prepare_capture(command: &mut AudioCommand) {
    match command {
        AudioCommand::PlaySourceGraph { graph, .. } => {
            for renderer in graph.recording_renderers_mut() {
                renderer.prepare_capture();
            }
        }
        AudioCommand::ReplaceSourceGraph { replacement, .. } => {
            replacement.renderer_mut().prepare_capture();
        }
        AudioCommand::PlayGroup(group) => {
            for command in group.commands.iter_mut().flatten() {
                prepare_capture(command);
            }
        }
        AudioCommand::TransitionGroup(group) => {
            for voice in group.voices.iter_mut().flatten() {
                prepare_voice_capture(voice);
            }
        }
        _ => {}
    }
}

pub(super) fn prepare_voice_capture(voice: &mut acacia_audio_mixer::mixer::state::ActiveVoice) {
    if let acacia_audio_mixer::mixer::state::VoiceSampleSource::Graph(graph) =
        &mut voice.sample_source
    {
        for renderer in graph.recording_renderers_mut() {
            renderer.prepare_capture();
        }
    }
}

type MixerSourceGraphDefinition = acacia_audio_source_graph::definition::SourceGraphDefinition<
    acacia_audio_source_graph::MixerHost,
>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraph<
    D = MixerSourceGraphDefinition,
    C = BTreeMap<String, RecordedGraphClip>,
    N = Vec<(u32, RecordedGraphClipSource)>,
    S = Vec<u8>,
> {
    pub id: u64,
    pub definition: D,
    pub options: SourceGraphOptions,
    pub sample_rate: u32,
    pub clips: C,
    pub clip_nodes: N,
    pub history: Option<S>,
}
test_access! {

pub(super) type BorrowedGraph<'a> = RecordedGraph<
    &'a MixerSourceGraphDefinition,
    super::graph_clips::BorrowedClips<'a>,
    super::graph_clips::BorrowedClipNodes<'a>,
    acacia_audio_mixer::processor_snapshot::BorrowedSnapshot<'a>,
>;
}

impl<'a> BorrowedGraph<'a> {
    test_access! {
        pub(super) fn capture(renderer: &'a GraphRenderer) -> Option<Self> {
            Self::capture_state(renderer, !renderer.is_pristine())
        }
    }

    pub(super) fn checkpoint(renderer: &'a GraphRenderer) -> Option<Self> {
        Self::capture_state(renderer, true)
    }

    pub(super) fn without_pcm(&mut self) {
        self.clips.include_pcm = false;
        self.clip_nodes.include_pcm = false;
        // Checkpoint history precedes the JSON as binary; assets are retained
        // separately. Both are reconstructed when the control thread exports.
        if self.history.is_some() {
            self.history = Some(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::empty());
        }
    }

    fn capture_state(renderer: &'a GraphRenderer, processed: bool) -> Option<Self> {
        if renderer.has_registered_effect() {
            return None;
        }
        let history = if processed {
            Some(acacia_audio_mixer::processor_snapshot::BorrowedSnapshot::graph(renderer).ok()?)
        } else {
            None
        };
        Some(Self {
            id: renderer.id(),
            definition: renderer.capture_definition(),
            options: renderer.options(),
            sample_rate: renderer.sample_rate(),
            clips: super::graph_clips::BorrowedClips::new(renderer.capture_clips()),
            clip_nodes: super::graph_clips::BorrowedClipNodes::new(renderer, processed)?,
            history,
        })
    }
}

impl RecordedGraph {
    pub(super) fn channels(&self) -> Result<u16, AudioError> {
        self.definition
            .audio_output_channels()
            .map_err(AudioError::InvalidGraph)
    }
    test_access! {

        pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            if self.id == 0 || self.sample_rate != rate {
                return Err(super::replay::invalid(
                    "invalid recorded graph identity or sample rate",
                ));
            }
            if self.definition.nodes.iter().any(|node| {
                matches!(
                    &node.kind,
                    acacia_audio_source_graph::definition::SourceGraphNodeKind::Effect { effect, .. }
                        if matches!(effect.effect, acacia_audio_voice::voice::preset::EffectDefinition::Registered { .. })
                )
            }) {
                return Err(super::replay::invalid(
                    "registered processors do not provide replay state",
                ));
            }
            self.definition
                .validate_structure()
                .map_err(AudioError::InvalidGraph)?;
            for clip in self.clips.values() {
                clip.validate()?;
            }
            super::graph_clips::validate_nodes(self)
        }
    }

    test_access! {

        pub(super) fn prepare(
            self,
            rate: u32,
            graphs: &mut super::graph_replay::GraphReplayRegistry,
            streams: &mut super::stream::StreamReplayRegistry,
        ) -> Result<Box<GraphRenderer>, AudioError> {
            let validation = acacia_audio_source_graph::runtime::prepare::storage::Storage::admit(
                &self.definition,
                &graphs.memory,
            )?;
            self.validate(rate)?;
            drop(validation);
            let _names = graphs.memory.reserve(
                acacia_audio_core::AudioMemoryCategory::Dsp,
                self.clips.keys().map(|name| name.capacity() as u64).sum(),
            )?;
            let mut recorded = self.clips.into_iter();
            let clips = acacia_audio_core::memory::buffer::DspBuffer::try_from_fn(
                recorded.len(),
                &graphs.memory,
                |_| {
                    let (name, clip) = recorded.next().expect("counted recorded clips");
                    Ok((name, clip.prepare(&graphs.memory)?))
                },
            )?;
            let graph = self
                .definition
                .prepare(&graphs.memory, None, rate, self.options, |name| {
                    clips
                        .binary_search_by(|(key, _)| key.as_str().cmp(name))
                        .ok()
                        .map(|index| Arc::clone(&clips[index].1))
                })?;
            let mut nodes = self.clip_nodes;
            let mut renderer = graph.instantiate(&graphs.memory, |id, clip, looping, autoplay| {
                        acacia_audio_mixer::mixer::state::MixerGraphClip::with_source(
                            clip,
                            rate,
                            looping,
                            autoplay,
                            &graphs.memory,
                            || {
                                Ok(match &clip.data {
                                    AudioClipData::Buffer(samples) => {
                                        acacia_audio_mixer::mixer::state::VoiceSampleSource::Buffer(Arc::clone(
                                            samples,
                                        ))
                                    }
                                    AudioClipData::Streaming { .. } => {
                                        let index = nodes
                                            .iter()
                                            .position(|(key, _)| *key == id)
                                            .ok_or_else(|| {
                                                super::replay::invalid(
                                                    "missing recorded graph node source",
                                                )
                                            })?;
                                        nodes.swap_remove(index).1.prepare(
                                            streams,
                                            clip,
                                            &graphs.memory,
                                        )?
                                    }
                                })
                            },
                        )
                        .map(|clip| {
                            clip as Box<dyn acacia_audio_source_graph::runtime::clip::GraphClip>
                        })
                    })?;
            if !nodes.is_empty() {
                return Err(super::replay::invalid("unused recorded graph node source"));
            }
            renderer.set_id(self.id);
            let _ = renderer.take_control();
            renderer.install_replay(graphs.take(self.id)?);
            if let Some(history) = self.history {
                renderer
                    .load_snapshot(&history)
                    .map_err(|_| super::replay::invalid("invalid graph processing history"))?;
            }
            Ok(renderer)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraphReplacement<G = RecordedGraph> {
    pub voice_id: VoiceId,
    pub graph: G,
    pub at: u64,
    pub fade: Fade,
}

pub(super) type BorrowedGraphReplacement<'a> = RecordedGraphReplacement<BorrowedGraph<'a>>;

impl<'a> BorrowedGraphReplacement<'a> {
    test_access! {
        pub(super) fn capture(command: &'a AudioCommand) -> Option<Self> {
            let AudioCommand::ReplaceSourceGraph {
                voice_id,
                replacement,
            } = command
            else {
                return None;
            };
            Some(Self {
                voice_id: *voice_id,
                graph: BorrowedGraph::capture(replacement.renderer())?,
                at: replacement.at(),
                fade: replacement.requested_fade(),
            })
        }
    }
}

impl RecordedGraphReplacement {
    test_access! {
        pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
            if !self.fade.seconds.is_finite() || self.fade.seconds < 0.0 {
                return Err(super::replay::invalid(
                    "invalid recorded graph replacement fade",
                ));
            }
            self.graph.validate(rate)
        }
    }

    test_access! {

        pub(super) fn prepare(
            self,
            rate: u32,
            graphs: &mut super::graph_replay::GraphReplayRegistry,
            streams: &mut super::stream::StreamReplayRegistry,
        ) -> Result<AudioCommand, AudioError> {
            self.validate(rate)?;
            Ok(AudioCommand::ReplaceSourceGraph {
                voice_id: self.voice_id,
                replacement: GraphReplacement::new(
                    self.graph.prepare(rate, graphs, streams)?,
                    self.at,
                    self.fade,
                )?,
            })
        }
    }
}
