use acacia_ecs::World;
use acacia_editor_runtime::camera_status::CameraDescriber;
use acacia_render3d::{Camera3D, CameraLens, ProjectionType};

fn camera3d() -> &'static CameraDescriber {
    crate::initialize_editor_registry();
    acacia_editor_protocol::editor_registry()
        .entries::<CameraDescriber>()
        .iter()
        .find(|describer| describer.package == "acacia-rendering3d")
        .expect("the package links its camera describer")
}

#[test]
fn a_world_without_a_camera3d_has_none_to_describe() {
    let world = World::new();
    assert_eq!(camera3d().camera, "Camera3D");
    assert_eq!((camera3d().describe)(&world, 320, 240), None);
    assert_eq!((camera3d().count)(&world), 0);
}

#[test]
fn the_highest_priority_camera3d_is_described_with_its_projection() {
    let mut world = World::new();
    world.register_component::<Camera3D>("Camera3D");
    let perspective = world.spawn();
    world.add_component(perspective, Camera3D::default());
    assert_eq!(
        (camera3d().describe)(&world, 320, 240).as_deref(),
        Some("Camera3D | priority 0 | Perspective fov 60.0 aspect 1.78 near 0.10 far 1000 | viewport 320x240")
    );

    let orthographic = world.spawn();
    world.add_component(
        orthographic,
        Camera3D::default()
            .with_priority(3)
            .with_projection_type(ProjectionType::Orthographic {
                left: -2.0,
                right: 2.0,
                bottom: -1.5,
                top: 1.5,
            })
            .with_lens(CameraLens {
                near_clip: 0.1,
                far_clip: 100.0,
                ..CameraLens::default()
            }),
    );
    assert_eq!((camera3d().count)(&world), 2);
    assert_eq!(
        (camera3d().describe)(&world, 320, 240).as_deref(),
        Some("Camera3D | priority 3 | Orthographic 4.00x3.00 near 0.10 far 100 | viewport 320x240")
    );
}
