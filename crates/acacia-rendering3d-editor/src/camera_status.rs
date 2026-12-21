//! The 3D cameras a session draws with, described for the Game View's status
//! line.

use acacia_ecs::{Active, World};
use acacia_editor_runtime::camera_status::{CameraDescriber, count};
use acacia_render3d::Camera3D;

use crate::projection;

const CAMERA3D: CameraDescriber = CameraDescriber {
    package: "acacia-rendering3d",
    order: 20,
    camera: "Camera3D",
    describe,
    count: count::<Camera3D>,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(CAMERA3D);
}

fn describe(world: &World, width: u32, height: u32) -> Option<String> {
    let mut cameras = Vec::new();
    world.for_each_instance::<Camera3D>(Active, |entity, camera| {
        cameras.push((entity, camera.clone(), ()));
    });
    let (_, camera, ()) = acacia_render3d::select_main_camera_3d(cameras)?;
    let rect = acacia_render::engine::viewport_pixel_rect(camera.viewport(), width, height);
    Some(format!(
        "Camera3D | priority {} | {} | viewport {}x{}",
        camera.priority(),
        projection::status(&camera.projection_type()),
        rect.width,
        rect.height
    ))
}
