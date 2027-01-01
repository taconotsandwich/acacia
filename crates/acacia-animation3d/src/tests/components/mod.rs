use super::*;
use crate::montage::{Montage3D, MontagePlayOptions};
use acacia_animation_core::SlotReplacement;
use acacia_core::playback::PlaybackStop;
use acacia_curve::Ease;

fn make_layout() -> ParameterLayout {
    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    acacia_animation_core::engine::parameter_layout_bool_names_mut(&mut layout).insert("grounded".into(), 0);
    acacia_animation_core::engine::parameter_layout_int_names_mut(&mut layout).insert("combo".into(), 0);
    acacia_animation_core::engine::parameter_layout_trigger_names_mut(&mut layout).insert("jump".into(), 0);
    layout
}

fn make_montage() -> Montage3D {
    use crate::montage::{BlendParams, MontageSection3D};

    Montage3D {
        slot: "UpperBody".to_string(),
        sections: vec![MontageSection3D {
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
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_floats(&animator.parameters).len(),
        1
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_bools(&animator.parameters).len(),
        1
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_ints(&animator.parameters).len(),
        1
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_triggers(&animator.parameters).len(),
        1
    );
    assert!(animator.montage_instances.is_empty());
}

#[test]
fn test_animator_from_loaded_graph_handle() {
    let layout = make_layout();
    let graph_id = AssetId::new();
    let graph = AnimationGraph3D {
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
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_floats(&animator.parameters).len(),
        1
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_bools(&animator.parameters).len(),
        1
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_ints(&animator.parameters).len(),
        1
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_triggers(&animator.parameters).len(),
        1
    );
}

#[test]
fn test_animator_from_loading_graph_handle_keeps_handle() {
    let graph_id = AssetId::new();
    let handle = Handle::new(graph_id);
    acacia_loader::engine::handle_set_loading(&handle);

    let animator = Animator3D::from_graph_handle(handle.clone());

    assert_eq!(animator.graph_instance.graph_id(), graph_id);
    assert!(animator.graph_instance.graph.get().is_none());

    let graph = AnimationGraph3D {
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
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), 3.5));
    assert!(animator.set_bool(&acacia_animation_core::engine::animation_bool_named("grounded"), true));
    assert!(animator.set_int(&acacia_animation_core::engine::animation_int_named("combo"), 7));
    assert!(animator.trigger(&acacia_animation_core::engine::animation_trigger_named("jump")));

    let mut new_layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut new_layout).insert("speed".into(), 1);
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut new_layout).insert("weight".into(), 0);
    acacia_animation_core::engine::parameter_layout_bool_names_mut(&mut new_layout).insert("grounded".into(), 0);
    acacia_animation_core::engine::parameter_layout_int_names_mut(&mut new_layout).insert("combo".into(), 0);
    acacia_animation_core::engine::parameter_layout_trigger_names_mut(&mut new_layout).insert("jump".into(), 0);

    let graph = Arc::new(AnimationGraph3D {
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
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_floats(&animator.parameters)[1],
        3.5
    );
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_floats(&animator.parameters)[0],
        0.0
    );
    assert!(acacia_animation_core::engine::animation_parameters_bools(&animator.parameters)[0]);
    assert_eq!(
        acacia_animation_core::engine::animation_parameters_ints(&animator.parameters)[0],
        7
    );
    assert!(acacia_animation_core::engine::animation_parameters_triggers(&animator.parameters)[0]);
}

#[test]
fn typed_parameters_write_and_read_what_the_graph_declares() {
    let mut layout = make_layout();
    acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);

    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), 2.5));
    assert!(animator.set_bool(&acacia_animation_core::engine::animation_bool_named("grounded"), true));
    assert!(animator.set_int(&acacia_animation_core::engine::animation_int_named("combo"), -3));
    assert!(animator.set_vector3(&AnimationVector3::named("aim"), Vector3::new(1.0, 2.0, 3.0)));
    assert!(animator.trigger(&acacia_animation_core::engine::animation_trigger_named("jump")));

    assert_eq!(
        animator.get_float(&acacia_animation_core::engine::animation_float_named("speed")),
        Some(2.5)
    );
    assert_eq!(
        animator.get_bool(&acacia_animation_core::engine::animation_bool_named("grounded")),
        Some(true)
    );
    assert_eq!(
        animator.get_int(&acacia_animation_core::engine::animation_int_named("combo")),
        Some(-3)
    );
    assert_eq!(
        animator.get_vector3(&AnimationVector3::named("aim")),
        Some(Vec3::new(1.0, 2.0, 3.0)).to_script()
    );
    assert!(acacia_animation_core::engine::animation_parameters_triggers(&animator.parameters)[0]);
}

#[test]
fn typed_parameters_refuse_unknown_names_kinds_and_non_finite_values() {
    let mut layout = make_layout();
    acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);

    assert!(!animator.set_float(&acacia_animation_core::engine::animation_float_named("grounded"), 1.0));
    assert!(!animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), f32::NAN));
    assert!(!animator.set_bool(&acacia_animation_core::engine::animation_bool_named("speed"), true));
    assert!(!animator.set_int(&acacia_animation_core::engine::animation_int_named("missing"), 1));
    assert!(!animator.set_vector3(&AnimationVector3::named("aim"), Vector3::splat(f32::INFINITY)));
    assert!(!animator.trigger(&acacia_animation_core::engine::animation_trigger_named("speed")));

    assert_eq!(
        animator.get_float(&acacia_animation_core::engine::animation_float_named("speed")),
        Some(0.0)
    );
    assert_eq!(
        animator.get_float(&acacia_animation_core::engine::animation_float_named("grounded")),
        None
    );
    assert_eq!(
        animator.get_bool(&acacia_animation_core::engine::animation_bool_named("speed")),
        None
    );
    assert_eq!(
        animator.get_int(&acacia_animation_core::engine::animation_int_named("speed")),
        None
    );
    assert_eq!(animator.get_vector3(&AnimationVector3::named("speed")), None);
    assert_eq!(
        animator.get_vector3(&AnimationVector3::named("aim")),
        Some(Vec3::ZERO).to_script()
    );
}

#[test]
fn owned_typed_parameters_leave_with_their_owner() {
    let owner = acacia_core::engine::playback_owner_from_raw(9);
    let mut layout = make_layout();
    acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout).insert("aim".into(), 0);
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);
    assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("speed"), 1.0));

    assert!(animator.set_owned_float(
        owner,
        &acacia_animation_core::engine::animation_float_named("speed"),
        4.0
    ));
    assert!(animator.set_owned_bool(
        owner,
        &acacia_animation_core::engine::animation_bool_named("grounded"),
        true
    ));
    assert!(animator.set_owned_int(owner, &acacia_animation_core::engine::animation_int_named("combo"), 6));
    assert!(animator.set_owned_vector3(owner, &AnimationVector3::named("aim"), Vector3::UNIT_Y));
    assert!(!animator.set_owned_float(
        PlaybackOwner::NONE,
        &acacia_animation_core::engine::animation_float_named("speed"),
        2.0
    ));
    assert!(!animator.set_owned_int(owner, &acacia_animation_core::engine::animation_int_named("speed"), 2));
    assert_eq!(
        animator.get_float(&acacia_animation_core::engine::animation_float_named("speed")),
        Some(4.0)
    );
    assert_eq!(
        animator.get_vector3(&AnimationVector3::named("aim")),
        Some(Vec3::Y).to_script()
    );

    animator.release_owner(owner);
    assert_eq!(
        animator.get_float(&acacia_animation_core::engine::animation_float_named("speed")),
        Some(1.0)
    );
    assert_eq!(
        animator.get_bool(&acacia_animation_core::engine::animation_bool_named("grounded")),
        Some(false)
    );
    assert_eq!(
        animator.get_int(&acacia_animation_core::engine::animation_int_named("combo")),
        Some(0)
    );
    assert_eq!(
        animator.get_vector3(&AnimationVector3::named("aim")),
        Some(Vec3::ZERO).to_script()
    );
}

#[test]
fn test_animator_montage_play_stop() {
    let layout = make_layout();
    let mut animator = Animator3D::new(AssetId::NIL, 0, &layout);
    let montage = make_montage();

    let slot = |id, name: &str| acacia_animation_core::AnimationSlot {
        id: acacia_animation_core::AnimationSlotId(id),
        name: name.to_string(),
    };
    assert!(!animator.is_montage_active(&slot(1, "UpperBody")));
    assert!(!crate::engine::animator_is_montage_active(&animator, "UpperBody"));

    let handle = animator.play_loaded_montage(&montage, AssetId::NIL, MontagePlayOptions::new(SlotReplacement::Reject));
    assert!(animator.is_montage_active(&slot(1, "UpperBody")));
    assert!(!animator.is_montage_active(&slot(2, "LowerBody")));
    assert!(crate::engine::animator_is_montage_active(&animator, "UpperBody"));
    assert!(!crate::engine::animator_is_montage_active(&animator, "LowerBody"));

    animator.stop_playback(handle, PlaybackStop::BlendOut);
    assert!(!animator.is_montage_active(&slot(1, "UpperBody")));
    assert!(!crate::engine::animator_is_montage_active(&animator, "UpperBody"));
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
    let tags = vec![acacia_animation_core::engine::animation_tag_new(
        "attack".to_string(),
        0.0,
        2.0,
        acacia_animation_core::TagPayload::None,
    )];
    animator
        .tag_tracker_mut()
        .update_many([acacia_animation_core::AnimationTagSample {
            tags: &tags,
            previous_cursor: 0.0,
            cursor: 0.5,
            duration: 2.0,
            loop_mode: acacia_animation_core::LoopMode::Once,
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
mod parameter_layout;
