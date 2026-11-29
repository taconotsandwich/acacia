use acacia_ecs::{LocalTransform2D, World};
use acacia_editor_runtime::camera_status::CameraDescriber;
use acacia_render2d::Camera2D;

fn camera2d() -> &'static CameraDescriber {
    crate::initialize_editor_registry();
    acacia_editor_protocol::editor_registry()
        .entries::<CameraDescriber>()
        .iter()
        .find(|describer| describer.package == "acacia-rendering2d")
        .expect("the package links its camera describer")
}

#[test]
fn a_world_without_a_camera2d_has_none_to_describe() {
    let world = World::new();
    assert_eq!(camera2d().camera, "Camera2D");
    assert_eq!((camera2d().describe)(&world, 320, 240), None);
    assert_eq!((camera2d().count)(&world), 0);
}

#[test]
fn the_highest_priority_camera2d_is_described_where_it_stands() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let placed = world.spawn();
    world.add_component(placed, Camera2D::default());
    world.add_component(
        placed,
        LocalTransform2D {
            position: [1.5, -2.0].into(),
            ..LocalTransform2D::identity()
        },
    );
    assert_eq!(
        (camera2d().describe)(&world, 320, 240).as_deref(),
        Some("Camera2D | pos (1.50, -2.00) | priority 0 | zoom 1.00")
    );

    // A camera without a transform stands at the origin.
    let unplaced = world.spawn();
    world.add_component(
        unplaced,
        Camera2D {
            priority: 3,
            zoom: 2.0,
            ..Camera2D::default()
        },
    );
    assert_eq!((camera2d().count)(&world), 2);
    assert_eq!(
        (camera2d().describe)(&world, 320, 240).as_deref(),
        Some("Camera2D | pos (0.00, 0.00) | priority 3 | zoom 2.00")
    );
}
