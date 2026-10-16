use acacia_core::Entity;
use acacia_ecs::{Active, World};
use acacia_render::camera_source::{CameraRenderSource, CameraSourceKind};

use crate::camera3d::Camera3D;
use crate::camera_selection3d::ExclusiveCamera3D;

/// Describe an authored 3D camera as the neutral compositor source contract.
///
/// `CameraRenderSource` is owned by the dimension-neutral render core, so the
/// 3D conversion is a free function here rather than an inherent constructor.
pub fn camera3d_render_source(entity: Entity, camera: &Camera3D) -> CameraRenderSource {
    CameraRenderSource {
        entity,
        kind: CameraSourceKind::Camera3D,
        priority: camera.priority,
        render_type: camera.render_type,
        clear_mode: camera.clear_mode,
        viewport: camera.viewport.sanitized(),
        culling_mask: camera.culling_mask,
        target_texture: (camera.target_texture != 0).then_some(camera.target_texture),
    }
}

pub fn camera3d_sources_into(world: &World, sources: &mut Vec<CameraRenderSource>) {
    let exclusive = ExclusiveCamera3D::of(world);
    world.query_each::<(Entity, &Camera3D), Active, ()>(|(entity, camera)| {
        if ExclusiveCamera3D::admits(exclusive.as_ref(), entity) {
            sources.push(camera3d_render_source(entity, camera));
        }
    });
}

#[cfg(test)]
#[path = "tests/camera_source3d/mod.rs"]
mod tests;
