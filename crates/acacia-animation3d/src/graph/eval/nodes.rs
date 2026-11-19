use super::*;

mod basic;
mod blend_spaces;
mod constraints;
mod montage;
mod motion_matching;
mod playback_channel;

impl Evaluation<'_, '_, '_, '_> {
    /// Runs the nodes in `range` in order. A playback channel runs the nodes its
    /// states own itself, so they are passed over here.
    pub(super) fn run(&mut self, range: std::ops::Range<usize>) {
        let nodes = self.nodes;
        let mut index = range.start;
        while index < range.end {
            let node = &nodes[index];
            let at = index;
            index += 1;
            if let GraphNode::PlaybackChannel { states, .. } = node {
                self.evaluate_playback_channel(node, index);
                index = states_end(nodes, states, index);
            } else {
                self.evaluate_node(node, at);
            }
        }
    }

    fn evaluate_node(&mut self, node: &GraphNode, index: usize) {
        let handled = self.evaluate_basic(node)
            || self.evaluate_montage(node)
            || self.evaluate_blend_spaces(node)
            || self.evaluate_constraints(node)
            || self.evaluate_motion_matching(node, index);
        debug_assert!(handled, "all graph node variants must be evaluated");
    }
}
