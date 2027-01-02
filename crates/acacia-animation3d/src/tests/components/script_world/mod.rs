use acacia_core::engine::ToGlam;
use acacia_core::{Asset, AssetId, AssetRef, Matrix4x4, Quaternion, Vector3};
use acacia_loader::{AssetServer, Handle};
use acacia_script_host::test_harness::ScriptHarness;

use crate::components::{Animator3D, SkeletonRef};
use crate::graph::descriptor::AnimationGraph3DLoader;
use crate::graph::node::AnimationGraph3D;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{BoneTransform, Skeleton3D, Skeleton3DLoader};
use acacia_animation_core::BoneIndex;
use acacia_animation_core::GraphInstanceError;
use acacia_animation_core::ParameterLayout;
use acacia_animation_core::{AnimationCheckpointError, AnimationCheckpoints};

mod declared;
mod montage;
#[cfg(feature = "physics")]
mod ragdoll;

fn animator() -> Animator3D {
    Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default())
}

#[test]
fn of_finds_the_animator_and_writes_through_to_it() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, animator());
    let bare = harness.spawn();

    let (speed, bare_has_one) = harness.ctx(node, |ctx| {
        Animator3D::of(ctx, node)
            .expect("the node has an animator")
            .set_speed(2.0)
            .unwrap();
        let speed = ctx.get_on::<Animator3D>(node).map(|animator| animator.speed());
        (speed, Animator3D::of(ctx, bare).is_some())
    });

    assert_eq!(speed, Some(2.0));
    assert!(!bare_has_one);
}

#[test]
fn root_motion_reads_the_delta_or_no_motion_and_nothing_on_a_dead_node() {
    let mut harness = ScriptHarness::new();
    let turn = Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.5);
    let moved = harness.spawn();
    harness.add_component(
        moved,
        RootMotionDelta {
            translation: Vector3::UNIT_X.to_glam(),
            rotation: turn.to_glam(),
        },
    );
    let still = harness.spawn();
    let dead = harness.spawn();
    harness.destroy(dead);

    let read = harness.ctx(moved, |ctx| {
        [moved, still, dead].map(|node| {
            (
                Animator3D::delta_position(ctx, node),
                Animator3D::delta_rotation(ctx, node),
            )
        })
    });

    assert_eq!(
        read,
        [
            (Some(Vector3::UNIT_X), Some(turn)),
            (Some(Vector3::ZERO), Some(Quaternion::IDENTITY)),
            (None, None),
        ]
    );
}

fn two_bone_skeleton() -> Skeleton3D {
    Skeleton3D::new(
        vec!["root".into(), "hip".into()],
        vec![-1, 0],
        vec![BoneTransform::IDENTITY; 2],
        vec![Matrix4x4::IDENTITY.to_glam(); 2],
    )
}

#[test]
fn bones_resolve_through_the_loaded_skeleton() {
    let mut server = AssetServer::new();
    server.register_loader(Skeleton3DLoader);
    let loaded = crate::test_assets::load(&mut server, AssetId::new(), &two_bone_skeleton());
    let mut harness = ScriptHarness::new();
    harness.insert_resource(server);
    let node = harness.spawn();
    harness.add_component(node, SkeletonRef { skeleton: loaded });

    let read = harness.ctx(node, |ctx| {
        (
            Animator3D::bone_count(ctx, node),
            Animator3D::get_bone_index(ctx, node, "hip"),
            Animator3D::get_bone_index(ctx, node, "tail"),
        )
    });

    assert_eq!(read, (Some(2), Some(BoneIndex { value: 1 }), None));
}

#[test]
fn bones_are_none_without_a_skeleton_the_catalog_knows() {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(AssetServer::new());
    let unknown = harness.spawn();
    harness.add_component(
        unknown,
        SkeletonRef {
            skeleton: Handle::new(AssetId::new()),
        },
    );
    let bare = harness.spawn();

    let read = harness.ctx(unknown, |ctx| {
        [unknown, bare].map(|node| {
            (
                Animator3D::bone_count(ctx, node),
                Animator3D::get_bone_index(ctx, node, "root"),
            )
        })
    });

    assert_eq!(read, [(None, None), (None, None)]);
}

/// A harness whose server files `graph` as an animation graph, with a node
/// carrying an animator bound to nothing.
fn graph_scene(graph: AssetId) -> (ScriptHarness, acacia_core::Entity) {
    let mut server = AssetServer::new();
    server.register_loader(AnimationGraph3DLoader);
    crate::test_assets::add_asset_catalog(
        &mut server,
        &[("project://graph.acaciadata", graph, AnimationGraph3D::TYPE_NAME)],
    );
    let _handle = server.load::<AnimationGraph3D>(graph);
    let mut harness = ScriptHarness::new();
    harness.insert_resource(server);
    let node = harness.spawn();
    harness.add_component(node, animator());
    (harness, node)
}

#[test]
fn set_graph_instance_binds_the_host_graph_and_resets_the_graph_state() {
    let graph = AssetId::new();
    let (mut harness, node) = graph_scene(graph);

    let bound = harness.ctx(node, |ctx| {
        Animator3D::of(ctx, node).unwrap().graph_instance.state = vec![1, 2, 3];
        Animator3D::set_graph_instance(ctx, node, AssetRef::new(graph)).unwrap();
        let animator = ctx.get_on::<Animator3D>(node).unwrap();
        (animator.graph_instance(), animator.graph_instance.state.is_empty())
    });

    assert_eq!(bound, (AssetRef::new(graph), true));
}

#[test]
fn set_graph_instance_refuses_what_it_cannot_bind() {
    let graph = AssetId::new();
    let (mut harness, node) = graph_scene(graph);
    let bare = harness.spawn();

    let (errors, kept) = harness.ctx(node, |ctx| {
        let errors = [
            Animator3D::set_graph_instance(ctx, bare, AssetRef::new(graph)),
            Animator3D::set_graph_instance(ctx, node, AssetRef::nil()),
            Animator3D::set_graph_instance(ctx, node, AssetRef::new(AssetId::new())),
        ];
        (errors, ctx.get_on::<Animator3D>(node).unwrap().graph_instance())
    });

    assert_eq!(
        errors,
        [
            Err(GraphInstanceError::MissingAnimator),
            Err(GraphInstanceError::EmptyGraph),
            Err(GraphInstanceError::UnresolvedGraph),
        ]
    );
    assert_eq!(kept, AssetRef::nil());
    assert_eq!(
        GraphInstanceError::EmptyGraph.to_string(),
        "the animation graph reference is empty"
    );
}

#[test]
fn capture_checkpoint_queues_a_capture_in_the_store_of_the_world() {
    let mut harness = ScriptHarness::new();
    let node = harness.spawn();
    harness.add_component(node, animator());
    let bare = harness.spawn();

    let unstored = harness.ctx(node, |ctx| Animator3D::capture_checkpoint(ctx, node).map(|_| ()));
    harness.insert_resource(AnimationCheckpoints::new());
    let (missing, queued) = harness.ctx(node, |ctx| {
        (
            Animator3D::capture_checkpoint(ctx, bare).map(|_| ()),
            Animator3D::capture_checkpoint(ctx, node).unwrap().is_ready(),
        )
    });

    assert_eq!(unstored, Err(AnimationCheckpointError::NoCheckpointStore));
    assert_eq!(missing, Err(AnimationCheckpointError::MissingAnimator));
    assert_eq!(queued, Ok(false));
}
