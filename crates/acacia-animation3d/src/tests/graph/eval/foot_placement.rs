use super::*;
use crate::graph::descriptor::AnimationGraph3DLoader;
use crate::graph::descriptor::AnimationGraphDescriptor;
use crate::graph::descriptor::AnimationNodeDescriptor;
use crate::graph::descriptor::compile_descriptor;
use crate::graph::descriptor::encode_animation_graph_descriptor;
use acacia_animation_core::AnimationNodeId;
use acacia_loader::{AssetLoader, LoadContext};

#[cfg(feature = "physics")]
mod ground;
#[cfg(feature = "physics")]
mod placement;

/// Where the node keeps its state; the bytes before it belong to no node and
/// must stay untouched.
const OFFSET: u32 = 4;
const STATE_BYTES: usize = OFFSET as usize + FOOT_PLACEMENT_STATE_BYTES as usize;

/// A root, hips a metre above it and two legs of two 0.45 m bones with the
/// knees slightly forward, which puts both feet 0.1 above the root.
fn skeleton() -> Skeleton3D {
    let bone = |x: f32, y: f32, z: f32| BoneTransform {
        translation: Vec3::new(x, y, z),
        ..BoneTransform::IDENTITY
    };
    Skeleton3D::new(
        [
            "root",
            "hips",
            "left_thigh",
            "left_shin",
            "left_foot",
            "right_thigh",
            "right_shin",
            "right_foot",
        ]
        .map(String::from)
        .to_vec(),
        vec![-1, 0, 1, 2, 3, 1, 5, 6],
        vec![
            bone(0.0, 0.0, 0.0),
            bone(0.0, 1.0, 0.0),
            bone(-0.2, 0.0, 0.0),
            bone(0.0, -0.45, 0.05),
            bone(0.0, -0.45, -0.05),
            bone(0.2, 0.0, 0.0),
            bone(0.0, -0.45, 0.05),
            bone(0.0, -0.45, -0.05),
        ],
        vec![Mat4::IDENTITY; 8],
    )
}

fn config() -> AnimationFootPlacementSettings {
    AnimationFootPlacementSettings {
        left_foot_bone: 4,
        right_foot_bone: 7,
        left_ik_chain: [2, 3, 4],
        right_ik_chain: [5, 6, 7],
        hip_bone: 1,
        raycast_height: 0.5,
        raycast_distance: 0.5,
        foot_offset: 0.1,
        hip_adjustment_speed: 5.0,
        max_correction: 0.3,
    }
}

fn descriptor() -> AnimationGraphDescriptor {
    let rest_pose = AnimationNodeId(1);
    let foot_placement = AnimationNodeId(2);
    AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: AssetId::new(),
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::RestPose { id: rest_pose },
            AnimationNodeDescriptor::FootPlacement {
                id: foot_placement,
                input: rest_pose,
                config: config(),
            },
        ],
        output: foot_placement,
    }
}

/// Evaluates one frame of `input` through foot placement with `config`.
fn place(
    config: &AnimationFootPlacementSettings,
    input: &[BoneTransform],
    state: &mut [u8],
    ctx: &EvalContext<'_>,
) -> (Vec<BoneTransform>, EvalResult) {
    let nodes = [
        GraphNode::FootPlacement {
            input: 0,
            config: config.clone(),
            state_offset: OFFSET,
            out: 1,
        },
        GraphNode::Output { input: 1 },
    ];
    let mut arena = PoseArena::new(2, ctx.skeleton.bone_count);
    arena.slot_mut(0).transforms.copy_from_slice(input);
    let params = AnimationParameters::new(&ParameterLayout::default());
    let result = evaluate_detailed(&nodes, state, &params, &mut arena, ctx);
    assert_eq!(result.output_slot, Some(1));
    (arena.slot(1).transforms.clone(), result)
}

/// Without the ground to place the feet on, a frame reports once and changes
/// neither the pose nor the node state.
fn assert_unplaced(ctx: &EvalContext<'_>) {
    let mut state = vec![0; STATE_BYTES];

    let (pose, result) = place(&config(), &ctx.skeleton.rest_pose, &mut state, ctx);

    assert!(
        matches!(
            result.diagnostics.as_slice(),
            [ClipSampleDiagnostic {
                clip: None,
                error: ClipSampleError::FootPlacementWithoutWorld,
            }]
        ),
        "{:?}",
        result.diagnostics
    );
    assert_eq!(pose, ctx.skeleton.rest_pose);
    assert_eq!(state, [0; STATE_BYTES]);
}

#[test]
fn foot_placement_without_a_physics_world_reports_and_leaves_the_pose() {
    let skeleton = skeleton();

    assert_unplaced(&EvalContext {
        entity_global: Some(Mat4::IDENTITY),
        ..make_ctx(&skeleton)
    });
}

#[test]
fn only_a_runtime_with_physics_loads_foot_placement() {
    let descriptor = descriptor();
    let compiled = compile_descriptor(&descriptor).expect("compile foot placement");
    assert_eq!(compiled.state_size, FOOT_PLACEMENT_STATE_BYTES);

    let loaded = AnimationGraph3DLoader.load(
        &encode_animation_graph_descriptor(&descriptor),
        &mut LoadContext::new(AssetId::new()),
    );

    #[cfg(feature = "physics")]
    assert_eq!(loaded.expect("load foot placement").state_size, compiled.state_size);
    #[cfg(not(feature = "physics"))]
    assert_eq!(
        loaded.err().map(|error| error.to_string()).as_deref(),
        Some(
            "deserialization error: FootPlacement node 2 needs acacia-animation3d built with \
             the `physics` feature"
        )
    );
}
