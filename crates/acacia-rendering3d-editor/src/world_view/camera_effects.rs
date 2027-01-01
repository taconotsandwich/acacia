//! The editor camera following the lens and render overrides of the camera the
//! runtime would draw from.

use acacia_core::Entity;
use acacia_ecs::{Active, World};
use acacia_post::CameraEffectAvailability;
use acacia_render::CameraRenderOverrides;
use acacia_render::engine::camera_render_overrides_bit_eq;
use acacia_render3d::{Camera3D, CameraLens};

use super::runtime_camera;

#[derive(Clone)]
pub(super) struct FollowedCameraEffects {
    source: Option<Entity>,
    lens: [u32; 6],
    overrides: CameraRenderOverrides,
}

impl PartialEq for FollowedCameraEffects {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
            && self.lens == other.lens
            && camera_render_overrides_bit_eq(&self.overrides, &other.overrides)
    }
}

impl Eq for FollowedCameraEffects {}

/// Copy the active camera's lens and render overrides onto the editor camera, or
/// drop them when `follow` is off; whether the followed state changed.
pub(super) fn sync(
    world: &mut World,
    camera: Entity,
    followed: &mut Option<FollowedCameraEffects>,
    follow: bool,
) -> bool {
    let source = follow.then(|| runtime_camera::active(world, camera)).flatten();
    let (source, lens, overrides) = source.map_or(
        (None, CameraLens::default(), CameraRenderOverrides::default()),
        |(entity, camera)| {
            let overrides = world
                .query_one::<&CameraRenderOverrides, Active, ()>(entity)
                .map(|overrides| overrides.get().clone())
                .unwrap_or_default();
            (Some(entity), camera.lens(), overrides)
        },
    );
    let state = FollowedCameraEffects {
        source,
        lens: [
            lens.sensor_height.to_bits(),
            lens.aperture.to_bits(),
            lens.focus_distance.to_bits(),
            lens.blade_count,
            lens.blade_rotation.to_bits(),
            lens.blade_curvature.to_bits(),
        ],
        overrides: overrides.clone(),
    };
    let changed = *followed != Some(state.clone());
    if changed {
        *followed = Some(state);
    }
    // The editor view keeps its own field of view and clip planes; only the
    // optics follow the runtime camera.
    if let Some(mut editor) = world.get_component_mut::<Camera3D>(camera) {
        let framed = super::camera::with_framing(lens, editor.lens());
        editor.set_lens(framed).expect("both lenses come from a camera");
    }
    if overrides.is_empty() {
        world.remove_component::<CameraRenderOverrides>(camera);
    } else {
        world.add_component(camera, overrides);
    }
    world.insert_resource(CameraEffectAvailability {
        camera,
        enabled: source.is_some(),
    });
    changed
}
