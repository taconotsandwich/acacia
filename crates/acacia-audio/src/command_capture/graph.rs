use crate::source_graph::runtime::{GraphRenderer, replacement::GraphReplacement};
use crate::{
    AudioClip, AudioClipData, AudioClipMetadata, AudioCommand, AudioError, Fade,
    SourceGraphDefinition, SourceGraphOptions, VoiceId,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraphClip<M = AudioClipMetadata, S = Vec<f32>> {
    pub metadata: M,
    pub samples: S,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraph<D = SourceGraphDefinition, C = RecordedGraphClip> {
    pub id: u64,
    pub definition: D,
    pub options: SourceGraphOptions,
    pub sample_rate: u32,
    pub clips: BTreeMap<String, C>,
}

pub(super) type BorrowedGraph<'a> =
    RecordedGraph<&'a SourceGraphDefinition, RecordedGraphClip<&'a AudioClipMetadata, &'a [f32]>>;

impl<'a> BorrowedGraph<'a> {
    pub(super) fn capture(renderer: &'a GraphRenderer) -> Option<Self> {
        if !renderer.is_pristine() {
            return None;
        }
        let program = &renderer.program;
        let clips = program
            .clips
            .iter()
            .map(|(name, clip)| {
                let AudioClipData::Buffer(samples) = &clip.data else {
                    return None;
                };
                Some((
                    name.clone(),
                    RecordedGraphClip {
                        metadata: clip.metadata.as_ref(),
                        samples: samples.as_ref(),
                        sample_rate: clip.sample_rate,
                        channels: clip.channels,
                        frames: clip.frames,
                        duration: clip.duration,
                    },
                ))
            })
            .collect::<Option<_>>()?;
        Some(Self {
            id: renderer.id,
            definition: &program.definition,
            options: program.options,
            sample_rate: program.rate,
            clips,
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
            super::source::validate_pcm(&clip.samples, clip.sample_rate, clip.channels)?;
        }
        Ok(())
    }

    pub(super) fn prepare(
        self,
        rate: u32,
        graphs: &mut super::graph_replay::GraphReplayRegistry,
    ) -> Result<Box<GraphRenderer>, AudioError> {
        self.validate(rate)?;
        let clips: BTreeMap<_, _> = self
            .clips
            .into_iter()
            .map(|(name, clip)| {
                let mut asset = AudioClip::buffered(
                    clip.samples.into(),
                    clip.sample_rate,
                    clip.channels,
                    clip.frames,
                    clip.duration,
                );
                asset.metadata = Arc::new(clip.metadata);
                (name, Arc::new(asset))
            })
            .collect();
        let graph = self
            .definition
            .prepare(rate, self.options, |name| clips.get(name).cloned())
            .map_err(AudioError::InvalidGraph)?;
        let mut renderer = Box::new(graph.0.instantiate(None)?);
        renderer.id = self.id;
        renderer.control = None;
        renderer.pending.replay = Some(graphs.take(self.id)?);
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
    ) -> Result<AudioCommand, AudioError> {
        self.validate(rate)?;
        Ok(AudioCommand::ReplaceSourceGraph {
            voice_id: self.voice_id,
            replacement: Box::new(GraphReplacement::new(
                self.graph.prepare(rate, graphs)?,
                self.at,
                self.fade,
            )),
        })
    }
}
