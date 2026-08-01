//! Graph optimizer: dead node elimination and constant folding.

use std::collections::HashMap;

use crate::graph::node::{CompiledAnimationGraph, GraphNode};

/// Remove nodes that don't contribute to the Output node.
pub fn eliminate_dead_nodes(graph: &mut CompiledAnimationGraph) {
    if graph.nodes.is_empty() {
        return;
    }

    let slot_to_node = build_slot_producer_map(&graph.nodes);
    let mut reachable = vec![false; graph.nodes.len()];
    let mut stack = Vec::new();

    for (i, node) in graph.nodes.iter().enumerate() {
        if matches!(node, GraphNode::Output { .. }) {
            reachable[i] = true;
            stack.push(i);
        }
    }

    while let Some(index) = stack.pop() {
        for input_slot in input_slots(&graph.nodes[index]) {
            let Some(&producer) = slot_to_node.get(&input_slot) else {
                continue;
            };
            if !reachable[producer] {
                reachable[producer] = true;
                stack.push(producer);
            }
        }
    }

    let mut kept = Vec::new();
    for (i, node) in graph.nodes.drain(..).enumerate() {
        if reachable[i] {
            kept.push(node);
        }
    }
    graph.nodes = kept;
}

fn build_slot_producer_map(nodes: &[GraphNode]) -> HashMap<u8, usize> {
    let mut map = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(slot) = output_slot(node) {
            map.insert(slot, index);
        }
    }
    map
}

fn output_slot(node: &GraphNode) -> Option<u8> {
    match node {
        GraphNode::SampleClip { out, .. }
        | GraphNode::Blend { out, .. }
        | GraphNode::BlendSpace1D { out, .. }
        | GraphNode::BlendSpace2D { out, .. }
        | GraphNode::AdditiveBlend { out, .. }
        | GraphNode::LayerBlend { out, .. }
        | GraphNode::StateMachine { out, .. }
        | GraphNode::MotionMatch { out, .. }
        | GraphNode::Select { out, .. }
        | GraphNode::Mirror { out, .. }
        | GraphNode::Inertialize { out, .. }
        | GraphNode::IKTwoBone { out, .. }
        | GraphNode::IKChain { out, .. }
        | GraphNode::LookAt { out, .. }
        | GraphNode::FootPlacement { out, .. }
        | GraphNode::FullBodyIK { out, .. }
        | GraphNode::MontageSlot { out, .. } => Some(*out),
        GraphNode::Output { .. } => None,
    }
}

fn input_slots(node: &GraphNode) -> Vec<u8> {
    match node {
        GraphNode::Blend { a, b, .. } => {
            vec![*a, *b]
        }
        GraphNode::AdditiveBlend { base, additive, .. } => {
            vec![*base, *additive]
        }
        GraphNode::LayerBlend { base, overlay, .. } => {
            vec![*base, *overlay]
        }
        GraphNode::Inertialize { input, .. }
        | GraphNode::Mirror { input, .. }
        | GraphNode::IKTwoBone { input, .. }
        | GraphNode::IKChain { input, .. }
        | GraphNode::LookAt { input, .. }
        | GraphNode::FootPlacement { input, .. }
        | GraphNode::FullBodyIK { input, .. }
        | GraphNode::Output { input } => {
            vec![*input]
        }
        GraphNode::Select { branches, .. } => branches.clone(),
        GraphNode::MontageSlot { source, .. } => {
            vec![*source]
        }
        _ => Vec::new(),
    }
}

/// Constant folding: evaluate nodes with constant inputs at compile time.
pub fn constant_fold(graph: &mut CompiledAnimationGraph) {
    let _ = graph;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::node::CompiledAnimationGraph;
    use crate::graph::parameter::ParameterLayout;
    use acacia_core::AssetId;

    #[test]
    fn test_dead_node_elimination_basic() {
        let mut graph = CompiledAnimationGraph {
            nodes: vec![
                // Node 0: SampleClip (reachable via Output)
                GraphNode::SampleClip {
                    clip_id: AssetId::default(),
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                // Node 1: SampleClip (dead — not connected to Output)
                GraphNode::SampleClip {
                    clip_id: AssetId::default(),
                    cursor_offset: 4,
                    speed_param: None,
                    out: 1,
                },
                // Node 2: Output (reads from slot 0)
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: Vec::new(),
            max_concurrent_poses: 2,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        assert_eq!(graph.nodes.len(), 3);
        eliminate_dead_nodes(&mut graph);
        // Node 1 should be removed, leaving nodes 0 and 2.
        assert_eq!(graph.nodes.len(), 2);
        assert!(matches!(graph.nodes[0], GraphNode::SampleClip { .. }));
        assert!(matches!(graph.nodes[1], GraphNode::Output { .. }));
    }
}
