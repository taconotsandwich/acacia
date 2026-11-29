//! The 2D cameras a session draws with, described for the Game View's status
//! line.

use acacia_ecs::{Active, GlobalTransform2D, LocalTransform2D, World};
use acacia_editor_runtime::camera_status::{CameraDescriber, count};
use acacia_render2d::Camera2D;

const CAMERA2D: CameraDescriber = CameraDescriber {
    package: "acacia-rendering2d",
    order: 10,
    camera: "Camera2D",
    describe,
    count: count::<Camera2D>,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(CAMERA2D);
}

fn describe(world: &World, _width: u32, _height: u32) -> Option<String> {
    let mut cameras = Vec::new();
    world.for_each_instance::<Camera2D>(Active, |entity, camera| {
        cameras.push((entity, *camera, ()));
    });
    let (entity, camera, ()) = acacia_render2d::select_active_camera2d(cameras)?;
    let position = world
        .get_component::<GlobalTransform2D>(entity)
        .map(|transform| transform.position)
        .or_else(|| {
            world
                .get_component::<LocalTransform2D>(entity)
                .map(|transform| transform.position)
        })
        .unwrap_or_default();
    Some(format!(
        "Camera2D | pos ({:.2}, {:.2}) | priority {} | zoom {:.2}",
        position.x, position.y, camera.priority, camera.zoom
    ))
}
