//! Which playback channel state owns each node, and the node order that follows.
//!
//! A state owns a node when every path from the node to the output passes
//! through the state's pose into its channel; the innermost such state wins.
//! The order places the nodes each state owns right after the channel, state
//! by state, so the channel can run and reset a state as one range. Nodes no
//! state owns keep their topological order.

use std::collections::HashMap;
use std::ops::Range;

use super::node_dependencies;
use crate::graph::descriptor::AnimationNodeDescriptor;
use acacia_animation_core::AnimationNodeId;

/// The (channel, state index) pairs a node sits under, outermost first.
type Context = Vec<(AnimationNodeId, usize)>;

pub(super) struct Layout {
    /// Every node, in emission order.
    pub(super) order: Vec<AnimationNodeId>,
    /// For each channel, the index range of the nodes each state owns.
    pub(super) states: HashMap<AnimationNodeId, Vec<Range<u16>>>,
}

/// Lays out `sorted`, a topological order of every node.
pub(super) fn layout(
    sorted: &[AnimationNodeId],
    node_by_id: &HashMap<AnimationNodeId, &AnimationNodeDescriptor>,
    output: AnimationNodeId,
) -> Layout {
    let mut contexts = contexts(sorted, node_by_id, output);
    let mut members: HashMap<Context, Vec<AnimationNodeId>> = HashMap::new();
    for id in sorted {
        let context = contexts.remove(id).unwrap_or_default();
        members.entry(context).or_default().push(*id);
    }
    let mut layout = Layout {
        order: Vec::with_capacity(sorted.len()),
        states: HashMap::new(),
    };
    layout.place(&mut Vec::new(), &members, node_by_id);
    layout
}

/// Each node's context: the longest one all its consumers agree on. The
/// output and nodes nothing consumes sit under no state.
fn contexts(
    sorted: &[AnimationNodeId],
    node_by_id: &HashMap<AnimationNodeId, &AnimationNodeDescriptor>,
    output: AnimationNodeId,
) -> HashMap<AnimationNodeId, Context> {
    let mut agreed = HashMap::from([(output, Context::new())]);
    for id in sorted.iter().rev() {
        let node = node_by_id[id];
        let context = agreed.entry(*id).or_default().clone();
        let channel = matches!(node, AnimationNodeDescriptor::PlaybackChannel { .. });
        for (state, input) in node_dependencies(node).into_iter().enumerate() {
            let mut edge = context.clone();
            if channel {
                edge.push((*id, state));
            }
            match agreed.get_mut(&input) {
                Some(known) => {
                    let common = known.iter().zip(&edge).take_while(|(a, b)| a == b).count();
                    known.truncate(common);
                }
                None => {
                    agreed.insert(input, edge);
                }
            }
        }
    }
    agreed
}

impl Layout {
    fn place(
        &mut self,
        scope: &mut Context,
        members: &HashMap<Context, Vec<AnimationNodeId>>,
        node_by_id: &HashMap<AnimationNodeId, &AnimationNodeDescriptor>,
    ) {
        let Some(ids) = members.get(scope.as_slice()) else {
            return;
        };
        for id in ids {
            self.order.push(*id);
            let AnimationNodeDescriptor::PlaybackChannel { states, .. } = node_by_id[id] else {
                continue;
            };
            let mut ranges = Vec::with_capacity(states.len());
            for state in 0..states.len() {
                let start = self.order.len() as u16;
                scope.push((*id, state));
                self.place(scope, members, node_by_id);
                scope.pop();
                ranges.push(start..self.order.len() as u16);
            }
            self.states.insert(*id, ranges);
        }
    }
}
