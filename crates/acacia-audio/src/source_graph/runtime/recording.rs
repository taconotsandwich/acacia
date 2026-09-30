use super::{GraphRenderer, NodeState};
use crate::mixer::state::GraphClip;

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
