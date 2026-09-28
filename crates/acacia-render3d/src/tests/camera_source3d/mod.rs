use super::*;
use acacia_render::camera_source::{collect_camera_sources, CameraSourceProviders};

#[test]
fn collect_camera_sources_sorts_by_target_priority_and_entity() {
    let mut world = World::new();
    world.register_enableable_component::<Camera3D>("Camera3D");
    world.insert_resource(CameraSourceProviders::new());
    world
        .resource_mut::<CameraSourceProviders>()
        .register(camera3d_sources_into);
    let low = world.spawn();
    let high = world.spawn();
    world.add_component(
        low,
        Camera3D {
            priority: -1,
            ..Camera3D::default()
        },
    );
    world.add_component(
        high,
        Camera3D {
            priority: 10,
            ..Camera3D::default()
        },
    );

    let sources = collect_camera_sources(&world);

    assert_eq!(
        sources
            .iter()
            .map(|source| source.entity)
            .collect::<Vec<_>>(),
        vec![low, high]
    );
    assert!(sources
        .iter()
        .all(|source| source.kind == CameraSourceKind::Camera3D));
}

#[test]
fn collect_camera_sources_skips_disabled_camera3d() {
    let mut world = World::new();
    world.register_enableable_component::<Camera3D>("Camera3D");
    world.insert_resource(CameraSourceProviders::new());
    world
        .resource_mut::<CameraSourceProviders>()
        .register(camera3d_sources_into);
    let disabled = world.spawn();
    world.add_component(
        disabled,
        Camera3D {
            ..Camera3D::default()
        },
    );

    world.set_component_enabled::<Camera3D>(disabled, false);
    assert!(collect_camera_sources(&world).is_empty());
}

#[test]
fn collect_camera_sources_skips_inactive_camera3d() {
    let mut world = World::new();
    world.register_enableable_component::<Camera3D>("Camera3D");
    world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
    world.register_component::<acacia_ecs::hierarchy::Children>("Children");
    world.insert_resource(CameraSourceProviders::new());
    world
        .resource_mut::<CameraSourceProviders>()
        .register(camera3d_sources_into);
    let root = world.spawn();
    let camera = world.spawn();
    world.add_component(camera, Camera3D::default());
    world.set_parent(camera, root);
    world.set_active(root, false);

    assert!(collect_camera_sources(&world).is_empty());
}
