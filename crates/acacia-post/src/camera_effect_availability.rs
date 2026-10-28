use acacia_ecs::{Entity, Resource, World};
use acacia_render::camera::CurrentRenderCamera;

/// Availability of camera lens effects for one view camera. Other cameras
/// keep their authored effects and normal zone evaluation.
#[derive(Clone, Copy, Debug)]
pub struct CameraEffectAvailability {
    pub camera: Entity,
    pub enabled: bool,
}

impl Resource for CameraEffectAvailability {}

pub(crate) fn available_in_view(world: &World) -> bool {
    let camera = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|camera| camera.entity);
    world
        .get_resource::<CameraEffectAvailability>()
        .is_none_or(|availability| Some(availability.camera) != camera || availability.enabled)
}
