use super::*;
use crate::graph::node::AnimationGraph;
use crate::graph::parameter::ParameterLayout;
use acacia_core::AssetId;

#[test]
fn test_dead_node_elimination_basic() {
    let mut graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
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
