use super::{GraphRenderer, NodeState};
use crate::mixer::state::GraphClip;
use std::{collections::BTreeMap, sync::Arc};

/// Immutable data retained by a capture with one reference per graph. The
/// cached stream buffers are collected during preparation, off the callback.
#[derive(Debug)]
pub(crate) struct GraphAssets {
    pub(crate) program: Arc<super::prepare::Program>,
    pub(crate) buffers: BTreeMap<u32, Arc<[f32]>>,
    pub(crate) sample_bytes: Option<usize>,
}

impl GraphAssets {
    pub(super) fn new(program: &Arc<super::prepare::Program>, nodes: &[super::Node]) -> Self {
        let buffers: BTreeMap<_, _> = program
            .definition
            .nodes
            .iter()
            .zip(nodes)
            .filter_map(|(definition, node)| {
                let crate::SourceGraphNodeKind::Clip { clip: name, .. } = &definition.kind else {
                    return None;
                };
                if !matches!(
                    program.clips[name].data,
                    crate::AudioClipData::Streaming { .. }
                ) {
                    return None;
                }
                let NodeState::Clip(clip) = &node.state else {
                    return None;
                };
                let crate::mixer::state::VoiceSampleSource::Buffer(samples) =
                    clip.recording_source()
                else {
                    return None;
                };
                Some((definition.id, Arc::clone(samples)))
            })
            .collect();
        let sample_bytes = program
            .clips
            .values()
            .filter_map(|clip| match &clip.data {
                crate::AudioClipData::Buffer(samples) => Some(samples),
                _ => None,
            })
            .chain(buffers.values())
            .try_fold(0usize, |bytes, samples| {
                bytes.checked_add(samples.len().checked_mul(std::mem::size_of::<f32>())?)
            });
        Self {
            program: Arc::clone(program),
            buffers,
            sample_bytes,
        }
    }
}

impl GraphRenderer {
    pub(crate) fn recording_clips(&self) -> impl Iterator<Item = (u32, &GraphClip)> {
        self.program
            .definition
            .nodes
            .iter()
            .zip(&self.nodes)
            .filter_map(|(definition, node)| {
                if let NodeState::Clip(clip) = &node.state {
                    Some((definition.id, clip.as_ref()))
                } else {
                    None
                }
            })
    }

    pub(crate) fn recording_clips_mut(&mut self) -> impl Iterator<Item = (u32, &mut GraphClip)> {
        self.program
            .definition
            .nodes
            .iter()
            .zip(&mut self.nodes)
            .filter_map(|(definition, node)| {
                if let NodeState::Clip(clip) = &mut node.state {
                    Some((definition.id, clip.as_mut()))
                } else {
                    None
                }
            })
    }
}
