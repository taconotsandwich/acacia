use super::*;
use crate::montage::{Montage, MontagePlayOptions, SlotReplacement};
use acacia_core::playback::PlaybackStop;
use acacia_curve::Ease;

fn make_layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("speed".into(), 0);
    layout.bool_names.insert("grounded".into(), 0);
    layout.int_names.insert("combo".into(), 0);
    layout.trigger_names.insert("jump".into(), 0);
    layout
}

fn make_montage() -> Montage {
    use crate::montage::{BlendParams, MontageSection};

    Montage {
        slot: "UpperBody".to_string(),
        sections: vec![MontageSection {
            name: "Main".to_string(),
            clip: (AssetId::NIL).into(),
            clip_start: 0.0,
            clip_end: 2.0,
            next_section: None,
            speed: 1.0,
            tags: Vec::new(),
        }],
        duration: 2.0,
        blend_in: BlendParams {
            duration: 0.0,
            curve: Ease::Linear,
        },
        blend_out: BlendParams {
            duration: 0.0,
            curve: Ease::Linear,
        },
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    }
}

#[test]
fn test_animator_creation() {
    let layout = make_layout();
    let animator = Animator3D::new(AssetId::NIL, 64, &layout);

    assert_eq!(animator.graph_instance.graph_id(), AssetId::NIL);
    assert_eq!(animator.speed, 1.0);
    assert_eq!(animator.lod_level, 0);
    assert_eq!(animator.root_motion_mode, RootMotionMode::None);
    assert_eq!(animator.graph_instance.state.len(), 64);
    assert_eq!(animator.parameters.floats.len(), 1);
    assert_eq!(animator.parameters.bools.len(), 1);
    assert_eq!(animator.parameters.ints.len(), 1);
    assert_eq!(animator.parameters.triggers.len(), 1);
    assert!(animator.montage_instances.is_empty());
}

#[test]
fn test_animator_from_loaded_graph_handle() {
    let layout = make_layout();
    let graph_id = AssetId::new();
    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout: layout.clone(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 12,
        state_metadata: Vec::new(),
    };
    let handle = Handle::new(graph_id);
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));

    let animator = Animator3D::from_graph_handle(handle);

    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert_eq!(animator.graph_instance.state.len(), 12);
    assert_eq!(animator.parameter_layout, layout);
    assert_eq!(animator.parameters.floats.len(), 1);
    assert_eq!(animator.parameters.bools.len(), 1);
    assert_eq!(animator.parameters.ints.len(), 1);
    assert_eq!(animator.parameters.triggers.len(), 1);
}

#[test]
fn test_animator_from_loading_graph_handle_keeps_handle() {
    let graph_id = AssetId::new();
    let handle = Handle::new(graph_id);
    acacia_loader::engine::handle_set_loading(&handle);

    let animator = Animator3D::from_graph_handle(handle.clone());

    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert!(animator.graph_instance.graph.get().is_none());

    let graph = AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout: make_layout(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 8,
        state_metadata: Vec::new(),
    };
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph.clone()));

    let loaded = animator
        .graph_instance
        .graph
        .get()
        .expect("animator should retain the caller's handle");
    assert_eq!(loaded.state_size, graph.state_size);
}

#[test]
fn test_sync_to_graph_remaps_parameters_by_name() {
    let old_layout = make_layout();
    let mut animator = Animator3D::new(AssetId::NIL, 4, &old_layout);
    assert!(animator.set_float(&old_layout, "speed", 3.5));
    assert!(animator.set_bool(&old_layout, "grounded", true));
    assert!(animator.set_int(&old_layout, "combo", 7));
    assert!(animator.set_trigger(&old_layout, "jump"));

    let mut new_layout = ParameterLayout::default();
    new_layout.float_names.insert("speed".into(), 1);
    new_layout.float_names.insert("weight".into(), 0);
    new_layout.bool_names.insert("grounded".into(), 0);
    new_layout.int_names.insert("combo".into(), 0);
    new_layout.trigger_names.insert("jump".into(), 0);

    let graph = Arc::new(AnimationGraph {
        skeleton_id: AssetId::NIL,
        nodes: Vec::new(),
        parameter_layout: new_layout.clone(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 16,
        state_metadata: Vec::new(),
    });

    animator.sync_to_graph(&graph);

    assert_eq!(animator.graph_instance.state.len(), 16);
    assert_eq!(animator.parameter_layout, new_layout);
    assert_eq!(animator.parameters.floats[1], 3.5);
    assert_eq!(animator.parameters.floats[0], 0.0);
    assert!(animator.parameters.bools[0]);
    assert_eq!(animator.parameters.ints[0], 7);
    assert!(animator.parameters.triggers[0]);
}

#[test]
fn test_animator_montage_play_stop() {
    let layout = make_layout();
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);
    let montage = make_montage();

    assert!(!animator.is_montage_active("UpperBody"));

    let handle = animator.play_montage(&montage, AssetId::NIL, MontagePlayOptions::new(SlotReplacement::Reject));
    assert!(animator.is_montage_active("UpperBody"));
    assert!(!animator.is_montage_active("LowerBody"));

    animator.stop_playback(handle, PlaybackStop::BlendOut);
    assert!(!animator.is_montage_active("UpperBody"));
    let outgoing = &animator.outgoing_montages()[0];
    assert_eq!(outgoing.slot, "UpperBody");
    assert_eq!(outgoing.instance.phase, crate::montage::MontagePhase::BlendOut);
}

#[test]
fn test_animator_tag_active() {
    let layout = make_layout();
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);

    assert!(!animator.is_tag_active("attack"));

    // Manually inject an active tag via the tracker for testing.
    let tags = vec![crate::tags::AnimationTag {
        name: "attack".to_string(),
        start_time: 0.0,
        end_time: 2.0,
        payload: crate::tags::TagPayload::None,
    }];
    animator
        .tag_tracker_mut()
        .update_many([crate::tags::AnimationTagSample {
            tags: &tags,
            previous_cursor: 0.0,
            cursor: 0.5,
            duration: 2.0,
            loop_mode: crate::clip::LoopMode::Once,
            lands: true,
        }]);

    assert!(animator.is_tag_active("attack"));
}

#[test]
fn test_pose_output_new() {
    let pose = PoseOutput::new(10);
    assert_eq!(pose.local_transforms.len(), 10);
    for bt in &pose.local_transforms {
        assert_eq!(bt.translation, glam::Vec3::ZERO);
        assert_eq!(bt.rotation, glam::Quat::IDENTITY);
        assert_eq!(bt.scale, glam::Vec3::ONE);
    }

    let pose_zero = PoseOutput::new(0);
    assert!(pose_zero.local_transforms.is_empty());
}

mod clone;
