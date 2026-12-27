//! State-owned node layout for [`super::AnimationNode2DDescriptor::PlaybackChannel`].
//!
//! A state owns a node when every path from that node to the graph output passes
//! through the state's pose into its channel; the innermost such state wins.
//! Nodes owned by a state are placed contiguously immediately after the channel
//! node so the channel can evaluate and reset a state as one range.

use std::collections::HashMap;
use std::ops::Range;

use acacia_animation_core::AnimationNodeId;

use super::AnimationNode2DDescriptor;
use super::compile::node_dependencies;

type Context = Vec<(AnimationNodeId, usize)>;

pub(super) struct Layout2D {
    pub(super) order: Vec<AnimationNodeId>,
    pub(super) states: HashMap<AnimationNodeId, Vec<Range<u16>>>,
}

pub(super) fn layout(
    sorted: &[AnimationNodeId],
    node_by_id: &HashMap<AnimationNodeId, &AnimationNode2DDescriptor>,
    output: AnimationNodeId,
) -> Layout2D {
    let mut contexts = contexts(sorted, node_by_id, output);
    let mut members: HashMap<Context, Vec<AnimationNodeId>> = HashMap::new();
    for id in sorted {
        let context = contexts.remove(id).unwrap_or_default();
        members.entry(context).or_default().push(*id);
    }
    let mut layout = Layout2D {
        order: Vec::with_capacity(sorted.len()),
        states: HashMap::new(),
    };
    layout.place(&mut Vec::new(), &members, node_by_id);
    layout
}

fn contexts(
    sorted: &[AnimationNodeId],
    node_by_id: &HashMap<AnimationNodeId, &AnimationNode2DDescriptor>,
    output: AnimationNodeId,
) -> HashMap<AnimationNodeId, Context> {
    let mut agreed = HashMap::from([(output, Context::new())]);
    for id in sorted.iter().rev() {
        let node = node_by_id[id];
        let context = agreed.entry(*id).or_default().clone();
        let is_channel = matches!(node, AnimationNode2DDescriptor::PlaybackChannel { .. });
        for (state, input) in node_dependencies(node).into_iter().enumerate() {
            let mut edge = context.clone();
            if is_channel {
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

impl Layout2D {
    fn place(
        &mut self,
        scope: &mut Context,
        members: &HashMap<Context, Vec<AnimationNodeId>>,
        node_by_id: &HashMap<AnimationNodeId, &AnimationNode2DDescriptor>,
    ) {
        let Some(ids) = members.get(scope.as_slice()) else {
            return;
        };
        for id in ids {
            self.order.push(*id);
            let AnimationNode2DDescriptor::PlaybackChannel { states, .. } = node_by_id[id] else {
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
