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
        GraphNode::SampleClip { speed_param, out, .. } => {
            assert_eq!(*speed_param, Some(3));
            assert_eq!(*out, 0);
        }
        _ => panic!("expected SampleClip"),
    }
}

#[test]
fn test_compiled_graph_default() {
    let graph = AnimationGraph3D {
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
fn a_graph_names_a_parameter_only_with_the_kind_it_declares() {
    let mut parameter_layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut parameter_layout).insert("speed".into(), 0);
    acacia_animation_core::engine::parameter_layout_bool_names_mut(&mut parameter_layout).insert("armed".into(), 0);
    acacia_animation_core::engine::parameter_layout_int_names_mut(&mut parameter_layout).insert("combo".into(), 0);
    acacia_animation_core::engine::parameter_layout_trigger_names_mut(&mut parameter_layout).insert("jump".into(), 0);
    acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut parameter_layout).insert("aim".into(), 0);
    let graph = AnimationGraph3D {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout,
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    };

    assert_eq!(graph.float("speed").as_ref().map(AnimationFloat::name), Some("speed"));
    assert_eq!(graph.bool("armed").as_ref().map(AnimationBool::name), Some("armed"));
    assert_eq!(graph.int("combo").as_ref().map(AnimationInt::name), Some("combo"));
    assert_eq!(graph.trigger("jump").as_ref().map(AnimationTrigger::name), Some("jump"));
    assert_eq!(graph.vector3("aim").as_ref().map(AnimationVector3::name), Some("aim"));

    assert_eq!(graph.float("armed"), None);
    assert_eq!(graph.bool("speed"), None);
    assert_eq!(graph.int("jump"), None);
    assert_eq!(graph.trigger("combo"), None);
    assert_eq!(graph.vector3("missing"), None);
}
