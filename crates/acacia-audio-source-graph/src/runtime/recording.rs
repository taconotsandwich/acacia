use super::clip::{GraphClip, GraphClipSource};
use super::{GraphRenderer, NodeState};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes, buffer::DspBuffer};
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;
test_access! {

/// Immutable data retained by a capture with one reference per graph. The
/// cached stream buffers are collected during preparation, off the callback.
#[derive(Debug)]
pub struct GraphAssets {
    pub(crate) program: Arc<super::prepare::Program>,
    pub(crate) buffers: DspBuffer<(u32, Arc<[f32]>)>,
    pub(crate) sample_bytes: Option<usize>,
    _storage: MemoryReservation,
}
}

impl GraphAssets {
    pub(super) fn new(
        program: &Arc<super::prepare::Program>,
        nodes: &[super::Node],
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let storage =
            memory.reserve(AudioMemoryCategory::Dsp, arc_storage_bytes::<Self>() as u64)?;
        let mut sources =
            program
                .definition
                .nodes
                .iter()
                .zip(nodes)
                .filter_map(|(definition, node)| {
                    let crate::SourceGraphNodeKind::Clip { clip: name, .. } = &definition.kind
                    else {
                        return None;
                    };
                    if !matches!(
                        program.clips[name].data,
                        acacia_audio_core::AudioClipData::Streaming { .. }
                    ) {
                        return None;
                    }
                    let NodeState::Clip(clip) = &node.state else {
                        return None;
                    };
                    let GraphClipSource::Buffer(samples) = clip.source() else {
                        return None;
                    };
                    Some((definition.id, samples))
                });
        let mut buffers = DspBuffer::try_from_fn(sources.clone().count(), memory, |_| {
            let (id, samples) = sources.next().expect("counted graph recording sources");
            Ok((id, Arc::clone(samples)))
        })?;
        buffers.sort_unstable_by_key(|(id, _)| *id);
        let sample_bytes = program
            .clips
            .values()
            .filter_map(|clip| match &clip.data {
                acacia_audio_core::AudioClipData::Buffer(samples) => Some(samples),
                _ => None,
            })
            .chain(buffers.iter().map(|(_, samples)| samples))
            .try_fold(0usize, |bytes, samples| {
                bytes.checked_add(samples.len().checked_mul(size_of::<f32>())?)
            });
        Ok(Arc::new(Self {
            program: Arc::clone(program),
            buffers,
            sample_bytes,
            _storage: storage,
        }))
    }

    pub fn sample_bytes(&self) -> Option<usize> {
        self.sample_bytes
    }

    pub fn clips_len(&self) -> usize {
        self.program.clips.len()
    }

    pub fn clip(&self, name: &str) -> Option<&AudioClip> {
        self.program.clips.get(name).map(AsRef::as_ref)
    }

    pub fn buffer(&self, id: u32) -> Option<&Arc<[f32]>> {
        self.buffers
            .binary_search_by_key(&id, |(id, _)| *id)
            .ok()
            .map(|index| &self.buffers[index].1)
    }

    pub fn buffers_len(&self) -> usize {
        self.buffers.len()
    }
}

impl GraphRenderer {
    pub fn capture_definition(&self) -> &crate::SourceGraphDefinition {
        &self.program.definition
    }

    pub fn capture_clips(&self) -> &std::collections::BTreeMap<String, Arc<AudioClip>> {
        &self.program.clips
    }

    pub fn has_registered_effect(&self) -> bool {
        self.program.definition.nodes.iter().any(|node| {
            matches!(
                &node.kind,
                crate::definition::SourceGraphNodeKind::Effect { effect, .. }
                    if matches!(effect.effect, acacia_audio_voice::voice::preset::EffectDefinition::Registered { .. })
            )
        })
    }

    pub fn recording_assets(&self) -> &Arc<GraphAssets> {
        &self.recording_assets
    }

    pub fn recording_clip_name(&self, id: u32) -> Option<&str> {
        self.program.definition.nodes.iter().find_map(|definition| {
            (definition.id == id)
                .then_some(definition)
                .and_then(|definition| {
                    let crate::SourceGraphNodeKind::Clip { clip, .. } = &definition.kind else {
                        return None;
                    };
                    Some(clip.as_str())
                })
        })
    }

    pub fn recording_clip(&self, name: &str) -> Option<&AudioClip> {
        self.program.clips.get(name).map(AsRef::as_ref)
    }

    pub fn recording_clips<'a>(
        &'a self,
    ) -> impl Iterator<Item = (u32, &'a (dyn GraphClip + 'static))> + 'a {
        self.program
            .definition
            .nodes
            .iter()
            .zip(&self.nodes)
            .filter_map(move |(definition, node)| {
                if let NodeState::Clip(clip) = &node.state {
                    Some((definition.id, clip.as_ref()))
                } else {
                    None
                }
            })
    }

    pub fn recording_clips_mut<'a>(
        &'a mut self,
    ) -> impl Iterator<Item = (u32, &'a mut (dyn GraphClip + 'static))> + 'a {
        self.program
            .definition
            .nodes
            .iter()
            .zip(&mut self.nodes)
            .filter_map(move |(definition, node)| {
                if let NodeState::Clip(clip) = &mut node.state {
                    Some((definition.id, clip.as_mut()))
                } else {
                    None
                }
            })
    }
}
