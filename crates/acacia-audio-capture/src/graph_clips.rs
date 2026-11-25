use super::{RecordedStream, replay::invalid};
use acacia_audio_core::AudioClipMetadataInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioClip, AudioClipData, AudioClipMetadata, AudioCodec, AudioError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[cfg(feature = "test-support")]
pub mod borrowed;
#[cfg(not(feature = "test-support"))]
mod borrowed;
pub(super) use borrowed::{BorrowedClipNodes, BorrowedClips};

#[cfg(test)]
#[path = "tests/graph_assets_memory.rs"]
mod memory_tests;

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
    test_access! {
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
}

impl RecordedGraphClip {
    test_access! {
        pub(super) fn validate(&self) -> Result<(), AudioError> {
            let samples = match &self.data {
                RecordedGraphAsset::Buffer { samples } => samples.as_slice(),
                RecordedGraphAsset::Streaming { .. } => &[],
            };
            super::source::validate_pcm(samples, self.sample_rate, self.channels)
        }
    }

    pub(super) fn prepare(
        self,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Arc<AudioClip>, AudioError> {
        memory.allocate_clip_owner(|| {
            let metadata =
                memory.allocate_metadata(self.metadata.storage_bytes()?, || Ok(self.metadata))?;
            let make = |data: AudioClipData| AudioClip {
                load_type: data.load_type(),
                data,
                metadata,
                sample_rate: self.sample_rate,
                channels: self.channels,
                frames: self.frames,
                duration: self.duration,
            };
            match self.data {
                RecordedGraphAsset::Buffer { samples } => {
                    let working = (samples.capacity() as u64 + samples.len() as u64) * 4;
                    memory.allocate_clip(working, None, || {
                        Ok(make(AudioClipData::Buffer(samples.into())))
                    })
                }
                RecordedGraphAsset::Streaming { codec } => {
                    // Replay uses recorded PCM, never opens this empty path.
                    let _path = memory.reserve(
                        acacia_audio_core::AudioMemoryCategory::Dsp,
                        size_of::<[usize; 2]>() as u64,
                    )?;
                    let clip = make(AudioClipData::Streaming {
                        path: Arc::from(std::path::Path::new("")),
                        codec,
                        encoded: None,
                    });
                    memory.admit([&clip])?;
                    Ok(clip)
                }
            }
        })
    }
}

pub(super) fn validate_nodes(graph: &super::RecordedGraph) -> Result<(), AudioError> {
    let mut expected = 0;
    for node in &graph.definition.nodes {
        let acacia_audio_source_graph::definition::SourceGraphNodeKind::Clip { clip: name, .. } =
            &node.kind
        else {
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
        clip: &AudioClip,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<acacia_audio_mixer::mixer::state::VoiceSampleSource, AudioError> {
        use acacia_audio_mixer::mixer::state::VoiceSampleSource;
        Ok(match self {
            Self::Buffer { samples } => {
                let working = (samples.capacity() as u64 + samples.len() as u64) * 4;
                let restored = memory.allocate_clip(working, None, || {
                    Ok(AudioClip {
                        data: AudioClipData::Buffer(samples.into()),
                        load_type: acacia_audio_core::AudioClipLoadType::Buffer,
                        ..clip.clone()
                    })
                })?;
                let AudioClipData::Buffer(samples) = restored.data else {
                    unreachable!("restored recorded PCM")
                };
                VoiceSampleSource::Buffer(samples)
            }
            Self::Stream { stream } => VoiceSampleSource::Stream(streams.prepare(stream)?.claim()),
        })
    }
}
