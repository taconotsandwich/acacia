//! The authored 3D cameras the runtime would draw the world from.

use acacia_core::Entity;
use acacia_ecs::{Active, IncludeInactive, World};
use acacia_render3d::Camera3D;

use crate::projection;

/// The Camera3D the runtime would draw, by the runtime main-camera rule,
/// ignoring the editor's own camera.
pub(super) fn active(world: &World, editor_camera: Entity) -> Option<(Entity, Camera3D)> {
    let mut cameras = Vec::new();
    world.for_each_instance::<Camera3D>(Active, |entity, camera| {
        if entity != editor_camera {
            cameras.push((entity, camera.clone(), ()));
        }
    });
    acacia_render3d::select_main_camera_3d(cameras).map(|(entity, camera, ())| (entity, camera))
}

pub(super) fn status(world: &World, editor_camera: Entity, [width, height]: [u32; 2], output: &str) -> Option<String> {
    let (_entity, camera) = active(world, editor_camera)?;
    let rect = acacia_render::engine::viewport_pixel_rect(camera.viewport(), width, height);
    Some(format!(
        "Camera3D | priority {} | {} | viewport {}x{} | output {output}",
        camera.priority(),
        projection::status(&camera.projection_type()),
        rect.width,
        rect.height
    ))
}

pub(super) fn count(world: &World, editor_camera: Entity) -> usize {
    let mut count = 0;
    world.for_each_instance::<Camera3D>(IncludeInactive, |entity, _| {
        if entity != editor_camera {
            count += 1;
        }
    });
    count
}

pub(super) fn viewport(world: &World, entity: Entity, [width, height]: [u32; 2]) -> Option<[u32; 4]> {
    let camera = world.get_component::<Camera3D>(entity)?;
    let rect = acacia_render::engine::viewport_pixel_rect(camera.viewport(), width, height);
    Some([rect.x, rect.y, rect.width, rect.height])
}
