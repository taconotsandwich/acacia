use acacia_app::{App, MinimalPlugins};
use acacia_core::AssetId;
use acacia_ecs::engine::WorldPlacedComponents;
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_node::NodePlugin;
use glam::{Quat, Vec3};

use super::AnimationPlugin3D;
use crate::components::{Animator3D, SocketAttachment3D};
use crate::root_motion::RootMotionDelta;
use crate::skeleton::BoneTransform;
use acacia_animation_core::ParameterLayout;

mod deformation_bounds;
mod idle_changes;
mod placement;
mod scripted_weights;

fn make_app() -> App {
    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(AnimationPlugin3D);
    app
}

#[test]
fn plugin_builds_without_panic() {
    let _app = make_app();
}

#[test]
fn animator_requires_root_motion_delta() {
    let mut app = make_app();
    let entity = app.world.spawn();
    app.world
        .add_component(entity, Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()));

    assert!(app.world.get_component::<RootMotionDelta>(entity).is_some());
}

#[test]
fn socket_attachment_requires_global_transform() {
    let mut app = make_app();
    let skeleton_entity = app.world.spawn();
    let socket_entity = app.world.spawn();
    app.world.add_component(
        socket_entity,
        SocketAttachment3D {
            skeleton_entity,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );

    assert!(app.world.get_component::<WorldTransform3D>(socket_entity).is_some());
}

#[test]
fn a_disabled_animator_reports_no_root_motion() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin3D);
    let entity = app.world.spawn();
    app.world
        .add_component(entity, Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()));
    app.update();
    *app.world.get_component_mut::<RootMotionDelta>(entity).unwrap() = RootMotionDelta {
        translation: Vec3::X,
        rotation: Quat::from_rotation_y(0.5),
    };

    assert!(app.world.set_component_enabled::<Animator3D>(entity, false));
    app.update();

    let delta = app.world.get_component::<RootMotionDelta>(entity).unwrap();
    assert_eq!(
        delta.translation,
        Vec3::ZERO,
        "a disabled animator must not keep reporting its last root motion"
    );
    assert_eq!(delta.rotation, Quat::IDENTITY);
}

/// The socket systems place a socket's node on its bone, so its stored world
/// transform is its pose whatever its local transform says.
#[test]
fn socket_nodes_are_placed_by_their_socket() {
    let mut app = make_app();
    let skeleton_entity = app.world.spawn();
    let socket = app.world.spawn();
    app.world.add_component(
        socket,
        SocketAttachment3D {
            skeleton_entity,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );

    let placed = app.world.resource::<WorldPlacedComponents>();
    assert!(placed.place(&app.world, socket));
    assert!(!placed.place(&app.world, skeleton_entity));
}
