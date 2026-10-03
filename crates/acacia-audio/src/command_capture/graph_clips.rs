use super::{RecordedStream, replay::invalid};
use crate::{AudioClip, AudioClipData, AudioClipMetadata, AudioCodec, AudioError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedGraphAsset<S = Vec<f32>> {
    Buffer { samples: S },
    Streaming { codec: AudioCodec },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedGraphClip<M = AudioClipMetadata, S = Vec<f32>> {
    pub metadata: M,
    pub data: RecordedGraphAsset<S>,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub duration: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecordedGraphClipSource<S = Vec<f32>> {
    Buffer { samples: S },
    Stream { stream: RecordedStream },
}

impl<'a> RecordedGraphClip<&'a AudioClipMetadata, &'a [f32]> {
    pub(super) fn capture(clip: &'a AudioClip) -> Self {
        Self {
            metadata: clip.metadata.as_ref(),
            data: match &clip.data {
                AudioClipData::Buffer(samples) => RecordedGraphAsset::Buffer { samples },
                AudioClipData::Streaming { codec, .. } => {
                    RecordedGraphAsset::Streaming { codec: *codec }
                }
            },
            sample_rate: clip.sample_rate,
            channels: clip.channels,
            frames: clip.frames,
            duration: clip.duration,
        }
    }
}

impl RecordedGraphClip {
    pub(super) fn validate(&self) -> Result<(), AudioError> {
        let samples = match &self.data {
            RecordedGraphAsset::Buffer { samples } => samples.as_slice(),
            RecordedGraphAsset::Streaming { .. } => &[],
        };
        super::source::validate_pcm(samples, self.sample_rate, self.channels)
    }

    pub(super) fn prepare(self) -> AudioClip {
        let mut clip = match self.data {
            RecordedGraphAsset::Buffer { samples } => AudioClip::buffered(
                samples.into(),
                self.sample_rate,
                self.channels,
                self.frames,
                self.duration,
            ),
            // Only the asset's format and metadata enter graph validation.
            // Its prepared node receives captured PCM; no path is opened.
            RecordedGraphAsset::Streaming { codec } => AudioClip::streaming(
                Default::default(),
                codec,
                self.sample_rate,
                self.channels,
                self.frames,
                self.duration,
            ),
        };
        clip.metadata = Arc::new(self.metadata);
        clip
    }
}

type BorrowedGraphClipNodes<'a> = Vec<(u32, RecordedGraphClipSource<&'a [f32]>)>;

pub(super) fn capture_nodes(
    renderer: &crate::source_graph::runtime::GraphRenderer,
    history: bool,
) -> Option<BorrowedGraphClipNodes<'_>> {
    let mut nodes = Vec::new();
    for (id, clip) in renderer.recording_clips() {
        let definition = renderer
            .program
            .definition
            .nodes
            .iter()
            .find(|node| node.id == id)?;
        let crate::SourceGraphNodeKind::Clip { clip: name, .. } = &definition.kind else {
            return None;
        };
        if !matches!(
            renderer.program.clips[name].data,
            AudioClipData::Streaming { .. }
        ) {
            continue;
        }
        let source = match clip.recording_source() {
            crate::mixer::state::VoiceSampleSource::Buffer(samples) => {
                RecordedGraphClipSource::Buffer {
                    samples: samples.as_ref(),
                }
            }
            crate::mixer::state::VoiceSampleSource::Stream(stream) => {
                RecordedGraphClipSource::Stream {
                    stream: if history {
                        stream.recorded_stream()?
                    } else {
                        stream.recorded_initial_stream()?
                    },
                }
            }
            _ => return None,
        };
        nodes.push((id, source));
    }
    Some(nodes)
}

pub(super) fn validate_nodes(graph: &super::RecordedGraph) -> Result<(), AudioError> {
    let mut expected = 0;
    for node in &graph.definition.nodes {
        let crate::SourceGraphNodeKind::Clip { clip: name, .. } = &node.kind else {
            continue;
        };
        let clip = graph
            .clips
            .get(name)
            .ok_or_else(|| invalid("missing recorded graph clip"))?;
        if !matches!(clip.data, RecordedGraphAsset::Streaming { .. }) {
            continue;
        }
        expected += 1;
        match graph
            .clip_nodes
            .iter()
            .find(|(id, _)| *id == node.id)
            .map(|(_, source)| source)
            .ok_or_else(|| invalid("missing recorded graph clip node"))?
        {
            RecordedGraphClipSource::Buffer { samples } => {
                super::source::validate_pcm(samples, clip.sample_rate, clip.channels)?;
            }
            RecordedGraphClipSource::Stream { stream } => {
                stream.validate()?;
                if stream.claimed_cursor.is_none()
                    || stream.sample_rate != clip.sample_rate
                    || stream.channels != clip.channels
                {
                    return Err(invalid("invalid recorded graph stream format"));
                }
            }
        }
    }
    if expected != graph.clip_nodes.len() {
        return Err(invalid("recorded graph contains an unused clip node"));
    }
    Ok(())
}

impl RecordedGraphClipSource {
    pub(super) fn prepare(
        self,
        streams: &mut super::stream::StreamReplayRegistry,
    ) -> Result<crate::mixer::state::VoiceSampleSource, AudioError> {
        use crate::mixer::state::VoiceSampleSource;
        Ok(match self {
            Self::Buffer { samples } => VoiceSampleSource::Buffer(samples.into()),
            Self::Stream { stream } => VoiceSampleSource::Stream(streams.prepare(stream)?.claim()),
        })
    }
}
