use super::*;

#[test]
fn test_graph_node_sample_clip() {
    let node = GraphNode::SampleClip {
        clip: (AssetId::default()).into(),
        cursor_offset: 0,
        speed_param: Some(3),
        out: 0,
    };
    match &node {
        GraphNode::SampleClip {
            speed_param, out, ..
        } => {
            assert_eq!(*speed_param, Some(3));
            assert_eq!(*out, 0);
        }
        _ => panic!("expected SampleClip"),
    }
}

#[test]
fn test_compiled_graph_default() {
    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 4,
        state_size: 0,
        state_metadata: Vec::new(),
    };
    assert!(graph.nodes.is_empty());
    assert_eq!(graph.max_concurrent_poses, 4);
    assert_eq!(graph.state_size, 0);
}

#[test]
fn test_transition_condition_and() {
    let cond = TransitionCondition::And(vec![
        TransitionCondition::BoolParam {
            index: 0,
            expected: true,
        },
        TransitionCondition::FloatCompare {
            index: 1,
            op: CompareOp::Greater,
            threshold: 0.5,
        },
    ]);
    match &cond {
        TransitionCondition::And(children) => {
            assert_eq!(children.len(), 2);
        }
        _ => panic!("expected And condition"),
    }
}
