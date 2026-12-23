use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use acacia_script_host::test_harness::ScriptHarness;
use glam::{Mat4, Quat, Vec3};

use crate::components::{Animator3D, SkeletonRef};
use crate::graph::parameter::ParameterLayout;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{BoneIndex, BoneTransform, Skeleton, SkeletonLoader};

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
            .set_speed(2.0);
        let speed = ctx.get_on::<Animator3D>(node).map(|animator| animator.speed());
        (speed, Animator3D::of(ctx, bare).is_some())
    });

    assert_eq!(speed, Some(2.0));
    assert!(!bare_has_one);
}

#[test]
fn root_motion_reads_the_delta_or_no_motion_and_nothing_on_a_dead_node() {
    let mut harness = ScriptHarness::new();
    let turn = Quat::from_rotation_y(0.5);
    let moved = harness.spawn();
    harness.add_component(
        moved,
        RootMotionDelta {
            translation: Vec3::X,
            rotation: turn,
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
            (Some(Vec3::X), Some(turn)),
            (Some(Vec3::ZERO), Some(Quat::IDENTITY)),
            (None, None),
        ]
    );
}

fn two_bone_skeleton() -> Skeleton {
    Skeleton::new(
        vec!["root".into(), "hip".into()],
        vec![-1, 0],
        vec![BoneTransform::IDENTITY; 2],
        vec![Mat4::IDENTITY; 2],
    )
}

#[test]
fn bones_resolve_through_the_loaded_skeleton() {
    let mut server = AssetServer::new();
    server.register_loader(SkeletonLoader);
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
