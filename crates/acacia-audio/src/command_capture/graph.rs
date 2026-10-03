use super::{RecordedGraphClip, RecordedGraphClipSource};
use crate::source_graph::runtime::{GraphRenderer, replacement::GraphReplacement};
use crate::{
    AudioClipData, AudioClipMetadata, AudioCommand, AudioError, Fade, SourceGraphDefinition,
    SourceGraphOptions, VoiceId,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraph<
    D = SourceGraphDefinition,
    C = RecordedGraphClip,
    N = RecordedGraphClipSource,
    S = Vec<u8>,
> {
    pub id: u64,
    pub definition: D,
    pub options: SourceGraphOptions,
    pub sample_rate: u32,
    pub clips: BTreeMap<String, C>,
    pub clip_nodes: Vec<(u32, N)>,
    pub history: Option<S>,
}

pub(super) type BorrowedGraph<'a> = RecordedGraph<
    &'a SourceGraphDefinition,
    RecordedGraphClip<&'a AudioClipMetadata, &'a [f32]>,
    RecordedGraphClipSource<&'a [f32]>,
    super::processor_snapshot::BorrowedSnapshot<'a>,
>;

impl<'a> BorrowedGraph<'a> {
    pub(super) fn capture(renderer: &'a GraphRenderer) -> Option<Self> {
        let history = if renderer.is_pristine() {
            None
        } else {
            Some(super::processor_snapshot::BorrowedSnapshot::graph(renderer).ok()?)
        };
        let program = &renderer.program;
        let clips = program
            .clips
            .iter()
            .map(|(name, clip)| (name.clone(), RecordedGraphClip::capture(clip)))
            .collect();
        Some(Self {
            id: renderer.id,
            definition: &program.definition,
            options: program.options,
            sample_rate: program.rate,
            clips,
            clip_nodes: super::graph_clips::capture_nodes(renderer, history.is_some())?,
            history,
        })
    }
}

impl RecordedGraph {
    pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
        if self.id == 0 || self.sample_rate != rate {
            return Err(super::replay::invalid(
                "invalid recorded graph identity or sample rate",
            ));
        }
        self.definition
            .validate()
            .map_err(AudioError::InvalidGraph)?;
        for clip in self.clips.values() {
            clip.validate()?;
        }
        super::graph_clips::validate_nodes(self)
    }

    pub(super) fn prepare(
        self,
        rate: u32,
        graphs: &mut super::graph_replay::GraphReplayRegistry,
        streams: &mut super::stream::StreamReplayRegistry,
    ) -> Result<Box<GraphRenderer>, AudioError> {
        self.validate(rate)?;
        let clips: BTreeMap<_, _> = self
            .clips
            .into_iter()
            .map(|(name, clip)| (name, Arc::new(clip.prepare())))
            .collect();
        let graph = self
            .definition
            .prepare(rate, self.options, |name| clips.get(name).cloned())
            .map_err(AudioError::InvalidGraph)?;
        let mut nodes: BTreeMap<_, _> = self.clip_nodes.into_iter().collect();
        let mut renderer = Box::new(graph.0.instantiate_clips(
            &mut |id, clip, looping, autoplay| {
                crate::mixer::state::GraphClip::with_source(clip, rate, looping, autoplay, || {
                    Ok(match &clip.data {
                        AudioClipData::Buffer(samples) => {
                            crate::mixer::state::VoiceSampleSource::Buffer(Arc::clone(samples))
                        }
                        AudioClipData::Streaming { .. } => nodes
                            .remove(&id)
                            .ok_or_else(|| {
                                super::replay::invalid("missing recorded graph node source")
                            })?
                            .prepare(streams)?,
                    })
                })
            },
        )?);
        if !nodes.is_empty() {
            return Err(super::replay::invalid("unused recorded graph node source"));
        }
        renderer.id = self.id;
        renderer.control = None;
        renderer.pending.replay = Some(graphs.take(self.id)?);
        if let Some(history) = self.history {
            renderer
                .load_snapshot(&history)
                .map_err(|_| super::replay::invalid("invalid graph processing history"))?;
        }
        Ok(renderer)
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
            graph: BorrowedGraph::capture(&replacement.renderer)?,
            at: replacement.at,
            fade: replacement.requested_fade,
        })
    }
}

impl RecordedGraphReplacement {
    pub(super) fn validate(&self, rate: u32) -> Result<(), AudioError> {
        if !self.fade.seconds.is_finite() || self.fade.seconds < 0.0 {
            return Err(super::replay::invalid(
                "invalid recorded graph replacement fade",
            ));
        }
        self.graph.validate(rate)
    }

    pub(super) fn prepare(
        self,
        rate: u32,
        graphs: &mut super::graph_replay::GraphReplayRegistry,
        streams: &mut super::stream::StreamReplayRegistry,
    ) -> Result<AudioCommand, AudioError> {
        self.validate(rate)?;
        Ok(AudioCommand::ReplaceSourceGraph {
            voice_id: self.voice_id,
            replacement: Box::new(GraphReplacement::new(
                self.graph.prepare(rate, graphs, streams)?,
                self.at,
                self.fade,
            )),
        })
    }
}
