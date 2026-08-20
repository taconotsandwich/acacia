use acacia_app::App;
use acacia_core::AssetId;
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_node::NodePlugin;
use glam::{Quat, Vec3};

use super::AnimationPlugin3D;
use crate::components::{Animator3D, SocketAttachment};
use crate::graph::parameter::ParameterLayout;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::BoneTransform;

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
    app.world.add_component(
        entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );

    assert!(app.world.get_component::<RootMotionDelta>(entity).is_some());
}

#[test]
fn socket_attachment_requires_global_transform() {
    let mut app = make_app();
    let skeleton_entity = app.world.spawn();
    let socket_entity = app.world.spawn();
    app.world.add_component(
        socket_entity,
        SocketAttachment {
            skeleton_entity,
            bone_index: 0,
            local_offset: BoneTransform {
                translation: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        },
    );

    assert!(app
        .world
        .get_component::<GlobalTransform3D>(socket_entity)
        .is_some());
}
