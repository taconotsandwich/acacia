//! The editor camera following the lens and effects of the camera the
//! runtime would draw from.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_post::CameraEffectAvailability;
use acacia_render3d::{Camera3D, CameraEffects, CameraLens};

use super::runtime_camera;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct FollowedCameraEffects {
    source: Option<Entity>,
    lens: [u32; 5],
    effects: CameraEffects,
}

/// Copy the active camera's lens and effects onto the editor camera, or
/// drop them when `follow` is off; whether the followed state changed.
pub(super) fn sync(
    world: &mut World,
    camera: Entity,
    followed: &mut Option<FollowedCameraEffects>,
    follow: bool,
) -> bool {
    let source = follow
        .then(|| runtime_camera::active(world, camera))
        .flatten();
    let (source, lens, effects) = source.map_or(
        (None, CameraLens::default(), CameraEffects::NONE),
        |(entity, camera)| (Some(entity), camera.lens, camera.effects),
    );
    let state = FollowedCameraEffects {
        source,
        lens: [
            lens.sensor_height.to_bits(),
            lens.aperture.to_bits(),
            lens.focus_distance.to_bits(),
            lens.blade_count,
            lens.blade_rotation.to_bits(),
        ],
        effects,
    };
    let changed = *followed != Some(state);
    if changed {
        *followed = Some(state);
    }
    if let Some(editor) = world.get_component_mut::<Camera3D>(camera) {
        editor.lens = lens;
        editor.effects = effects;
    }
    world.insert_resource(CameraEffectAvailability {
        camera,
        enabled: source.is_some(),
    });
    changed
}
