use super::*;
use crate::pose::PoseArena;
use crate::skeleton::{BoneTransform, Skeleton3D};
use acacia_animation_core::ParameterLayout;
use acacia_core::engine::EntityBits;
use glam::{Mat4, Quat, Vec3};

mod blend_nodes;
mod blend_spaces;
mod foot_placement;
mod look_at;
#[cfg(feature = "authoring")]
mod motion_matching;
mod playback_channel;

fn make_skeleton(bone_count: u16) -> Skeleton3D {
    Skeleton3D::new(
        (0..bone_count).map(|i| format!("bone_{i}")).collect(),
        (0..bone_count as i16).map(|i| if i == 0 { -1 } else { 0 }).collect(),
        vec![BoneTransform::IDENTITY; bone_count as usize],
        vec![Mat4::IDENTITY; bone_count as usize],
    )
}

fn make_ctx(skeleton: &Skeleton3D) -> EvalContext<'_> {
    EvalContext {
        sampling: Default::default(),
        delta_time: 1.0 / 60.0,
        skeleton,
        asset_server: None,
        physics_world: None,
        entity_global: None,
        active_montages: None,
        motion_match_lod_config: None,
        motion_match_lod_level: 0,
        motion_match_async_queries: None,
        entity: Entity::new(0, 1),
        frames_elapsed: 1,
    }
}

// -----------------------------------------------------------------------
// GraphInstance
// -----------------------------------------------------------------------

#[test]
fn test_graph_instance_creation() {
    let inst = GraphInstance::new(AssetId::default(), 64);
    assert_eq!(inst.state.len(), 64);
    assert!(inst.state.iter().all(|&b| b == 0));

    let inst_zero = GraphInstance::new(AssetId::default(), 0);
    assert!(inst_zero.state.is_empty());
}

// -----------------------------------------------------------------------
// State blob accessors
// -----------------------------------------------------------------------

#[test]
fn test_state_blob_f32_roundtrip() {
    let mut blob = vec![0u8; 8];
    write_f32(&mut blob, 0, 3.125);
    write_f32(&mut blob, 4, -1.5);
    assert!((read_f32(&blob, 0) - 3.125).abs() < 1e-6);
    assert!((read_f32(&blob, 4) - (-1.5)).abs() < 1e-6);
}

#[test]
fn test_state_blob_u16_roundtrip() {
    let mut blob = vec![0u8; 4];
    write_u16(&mut blob, 0, 42);
    write_u16(&mut blob, 2, 65535);
    assert_eq!(read_u16(&blob, 0), 42);
    assert_eq!(read_u16(&blob, 2), 65535);
}

// -----------------------------------------------------------------------
// evaluate()
// -----------------------------------------------------------------------

#[test]
fn test_evaluate_simple_blend() {
    let skel = make_skeleton(2);
    let ctx = make_ctx(&skel);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("alpha".into(), 0);
    let mut params = AnimationParameters::new(&layout);
    params.set_float(&layout, "alpha", 0.5);

    // Set up arena with 3 slots (a=0, b=1, out=2).
    let mut arena = PoseArena::new(3, 2);

    // Fill slot 0 with known pose A.
    arena.slot_mut(0).transforms[0] = BoneTransform {
        translation: Vec3::new(0.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    arena.slot_mut(0).transforms[1] = BoneTransform {
        translation: Vec3::new(2.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    // Fill slot 1 with known pose B.
    arena.slot_mut(1).transforms[0] = BoneTransform {
        translation: Vec3::new(10.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };
    arena.slot_mut(1).transforms[1] = BoneTransform {
        translation: Vec3::new(8.0, 0.0, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    };

    let nodes = vec![
        GraphNode::Blend {
            a: 0,
            b: 1,
            alpha_param: 0,
            out: 2,
        },
        GraphNode::Output { input: 2 },
    ];

    let mut state = Vec::new();
    let result = evaluate(&nodes, &mut state, &params, &mut arena, &ctx);

    assert_eq!(result, Some(2));

    // Bone 0: lerp(0, 10, 0.5) = 5
    let out = arena.slot(2);
    assert!((out.transforms[0].translation.x - 5.0).abs() < 1e-5);
    // Bone 1: lerp(2, 8, 0.5) = 5
    assert!((out.transforms[1].translation.x - 5.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_select() {
    let skel = make_skeleton(1);
    let ctx = make_ctx(&skel);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_int_names_mut(&mut layout).insert("branch".into(), 0);
    let mut params = AnimationParameters::new(&layout);

    // Arena: slots 0, 1, 2 are branches; slot 3 is output.
    let mut arena = PoseArena::new(4, 1);
    arena.slot_mut(0).transforms[0].translation = Vec3::new(10.0, 0.0, 0.0);
    arena.slot_mut(1).transforms[0].translation = Vec3::new(20.0, 0.0, 0.0);
    arena.slot_mut(2).transforms[0].translation = Vec3::new(30.0, 0.0, 0.0);

    let nodes = vec![
        GraphNode::Select {
            condition_param: 0,
            branches: vec![0, 1, 2],
            out: 3,
        },
        GraphNode::Output { input: 3 },
    ];

    let mut state = Vec::new();

    // Select branch 0 (int param defaults to 0).
    let result = evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
    assert_eq!(result, Some(3));
    assert!((arena.slot(3).transforms[0].translation.x - 10.0).abs() < 1e-5);

    // Select branch 1.
    params.set_int(&layout, "branch", 1);
    evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
    assert!((arena.slot(3).transforms[0].translation.x - 20.0).abs() < 1e-5);

    // Select branch 2.
    params.set_int(&layout, "branch", 2);
    evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
    assert!((arena.slot(3).transforms[0].translation.x - 30.0).abs() < 1e-5);

    // Out-of-range clamps to last branch.
    params.set_int(&layout, "branch", 99);
    evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
    assert!((arena.slot(3).transforms[0].translation.x - 30.0).abs() < 1e-5);

    // Negative clamps to first branch.
    params.set_int(&layout, "branch", -5);
    evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
    assert!((arena.slot(3).transforms[0].translation.x - 10.0).abs() < 1e-5);
}

#[test]
fn test_evaluate_no_output_returns_none() {
    let skel = make_skeleton(1);
    let ctx = make_ctx(&skel);
    let layout = ParameterLayout::default();
    let params = AnimationParameters::new(&layout);
    let mut arena = PoseArena::new(1, 1);
    let mut state = Vec::new();

    // Empty graph.
    let result = evaluate(&[], &mut state, &params, &mut arena, &ctx);
    assert_eq!(result, None);
}

#[test]
fn test_evaluate_sample_clip_advances_cursor() {
    let skel = make_skeleton(1);
    let clip_id = AssetId::new();
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(crate::clip::AnimationClip3DLoader);
    let clip = crate::clip::AnimationClip3D::new(AssetId::NIL, 1.0, 30.0);
    let handle =
        server.load_from_bytes::<crate::clip::AnimationClip3D>(clip_id, &crate::asset_codec::encode(&clip).unwrap());
    assert_eq!(handle.state(), acacia_core::AssetState::Loaded);
    let mut ctx = make_ctx(&skel);
    ctx.asset_server = Some(&server);
    let layout = ParameterLayout::default();
    let params = AnimationParameters::new(&layout);
    let mut arena = PoseArena::new(1, 1);

    let nodes = vec![
        GraphNode::SampleClip {
            clip: clip_id.into(),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ];

    let mut state = vec![0u8; 4];
    evaluate(&nodes, &mut state, &params, &mut arena, &ctx);

    // Cursor should have advanced by delta_time * speed (1.0).
    let cursor = read_f32(&state, 0);
    assert!((cursor - ctx.delta_time).abs() < 1e-6);

    // Evaluate again — cursor accumulates.
    evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
    let cursor = read_f32(&state, 0);
    assert!((cursor - 2.0 * ctx.delta_time).abs() < 1e-6);
}

#[test]
fn test_evaluate_sample_clip_rest_pose_fallback_is_explicit() {
    let mut skel = make_skeleton(2);
    skel.rest_pose[0].translation = Vec3::new(1.0, 2.0, 3.0);
    skel.rest_pose[1].translation = Vec3::new(4.0, 5.0, 6.0);
    let ctx = make_ctx(&skel);
    let layout = ParameterLayout::default();
    let params = AnimationParameters::new(&layout);
    let mut arena = PoseArena::new(1, 2);

    let nodes = vec![
        GraphNode::SampleClip {
            clip: (AssetId::default()).into(),
            cursor_offset: 0,
            speed_param: None,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ];

    let mut state = vec![0u8; 4];
    let output = evaluate(&nodes, &mut state, &params, &mut arena, &ctx);

    assert_eq!(output, Some(0));
    assert_eq!(arena.slot(0).transforms, skel.rest_pose);
}

#[test]
fn test_evaluate_rest_pose_writes_skeleton_rest_pose_without_clip_state() {
    let mut skel = make_skeleton(2);
    skel.rest_pose[0].translation = Vec3::new(1.0, 2.0, 3.0);
    skel.rest_pose[1].translation = Vec3::new(4.0, 5.0, 6.0);
    let ctx = make_ctx(&skel);
    let layout = ParameterLayout::default();
    let params = AnimationParameters::new(&layout);
    let mut arena = PoseArena::new(1, 2);
    let nodes = vec![GraphNode::RestPose { out: 0 }, GraphNode::Output { input: 0 }];

    let output = evaluate(&nodes, &mut [], &params, &mut arena, &ctx);

    assert_eq!(output, Some(0));
    assert_eq!(arena.slot(0).transforms, skel.rest_pose);
}
