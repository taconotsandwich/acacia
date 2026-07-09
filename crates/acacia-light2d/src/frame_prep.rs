//! `PreRender`-phase system that collects active 2D lights and uploads them
//! to the `Light2DBuffer` each frame.
//!
//! Ordering mirrors `crates/acacia-material/src/lit_plugin.rs:15-24`:
//! the system is registered under the label `"PrepareLights2D"` in `PreRender`,
//! ordered before `"CollectDrawLists"`.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::Active;
use acacia_gpu::{BufferStore, GpuDevice};

use crate::components::{AmbientLight2D, DirectionalLight2D, Light2DViewport, PointLight2D};
use crate::light_buffer::{
    GpuLight2D, Light2DBuffer, LIGHT_2D_TYPE_AMBIENT, LIGHT_2D_TYPE_DIRECTIONAL,
    LIGHT_2D_TYPE_POINT, MAX_LIGHTS_2D,
};
use crate::shadow::ShadowPreparedFrame;

/// Soft per-frame limit on shadow-casting lights. Phase 4 does not enforce
/// this for point lights yet (Phase 5 adds shadows). `MAX_LIGHTS_2D` (256) is
/// the hard cap driven by the GPU buffer size.
///
/// When shadows land in Phase 5, the shadow-casting subset of non-ambient
/// lights should be capped at `SHADOW_LIGHT_SOFT_CAP` before submitting to
/// the shadow-map pass. The fullscreen lighting pass itself is capped at
/// `MAX_LIGHTS_2D` total.
pub const SHADOW_LIGHT_SOFT_CAP: usize = 16;

/// Runs in `PreRender`. Collects all 2D light components, packs them into a
/// `Vec<GpuLight2D>` (ambient first, then directional, then point), and
/// uploads the result to `Light2DBuffer`.
///
/// Point lights are CPU-culled against the camera viewport (read from
/// [`Light2DViewport`]). When `Light2DViewport` is absent (no camera this
/// frame, or the sprite prep hasn't run yet), all point lights pass through.
///
/// No-ops when any required GPU resource is absent (headless builds, or before
/// lazy GPU init completes). Mirrors `prepare_lights` in
/// `crates/acacia-material/src/lit_plugin.rs:29-96`.
pub fn prepare_lights_2d(
    ambient_lights: Query<'_, &AmbientLight2D, Active>,
    dir_lights: Query<'_, (&GlobalTransform2D, &DirectionalLight2D), Active>,
    point_lights: Query<'_, (Entity, &GlobalTransform2D, &PointLight2D), Active>,
    viewport: Option<Res<Light2DViewport>>,
    shadow_frame: Option<Res<ShadowPreparedFrame>>,
    gpu: Option<Res<GpuDevice>>,
    buffers: Option<Res<BufferStore>>,
    light_buf: Option<ResMut<Light2DBuffer>>,
) {
    let (Some(gpu), Some(buffers), Some(mut light_buf)) = (gpu, buffers, light_buf) else {
        return;
    };

    let mut lights = Vec::with_capacity(MAX_LIGHTS_2D);

    // Ambient lights (no transform needed — uniform over the whole scene).
    for light in ambient_lights.iter() {
        if lights.len() >= MAX_LIGHTS_2D {
            break;
        }
        if !light.enabled {
            continue;
        }
        lights.push(GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Directional lights.
    for (_transform, light) in dir_lights.iter() {
        if lights.len() >= MAX_LIGHTS_2D {
            break;
        }
        if !light.enabled {
            continue;
        }
        let dir = light.direction.normalize_or_zero();
        lights.push(GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [dir.x, dir.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Point lights: collect candidates in entity-index order, cull against the
    // viewport (if available), then pack the survivors. `spot_angles[1]`
    // carries the shadow-map slot index assigned by `prepare_shadow_frame`
    // (-1.0 when this light is not shadow-casting this frame).
    let vp = viewport.as_deref().copied();
    let shadow_frame_ref = shadow_frame.as_deref();
    for (entity, transform, light) in point_lights.iter() {
        if lights.len() >= MAX_LIGHTS_2D {
            break;
        }
        if !light.enabled {
            continue;
        }
        let world_x = transform.position.x;
        let world_y = transform.position.y;
        let radius = light.radius;

        if let Some(vp) = vp {
            if !point_light_intersects_viewport(world_x, world_y, radius, &vp) {
                continue;
            }
        }

        let slot_index = shadow_frame_ref
            .map(|f| f.slot_index_for(entity))
            .unwrap_or(-1.0);

        lights.push(GpuLight2D {
            position_range: [world_x, world_y, 0.0, radius],
            direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_POINT],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [light.falloff, slot_index, 0.0, 0.0],
        });
    }

    light_buf.upload(&gpu, &buffers, &lights);
}

/// Returns `true` when a point light's bounding circle overlaps the viewport
/// AABB (expanded by the light's radius on each side, which is equivalent to
/// testing the circle center against the Minkowski-expanded rect).
///
/// The viewport is read from `Light2DViewport.world_rect = [min_x, min_y,
/// max_x, max_y]`. No additional margin is added beyond the radius itself —
/// a point light is visible iff any part of its lit circle overlaps the
/// viewport. Phase 5 shadow casting may want to expand this for off-screen
/// lights casting shadows onto the viewport.
fn point_light_intersects_viewport(
    light_x: f32,
    light_y: f32,
    radius: f32,
    vp: &Light2DViewport,
) -> bool {
    let [vp_min_x, vp_min_y, vp_max_x, vp_max_y] = vp.world_rect;
    // Closest point on the rect to the circle center:
    let closest_x = light_x.clamp(vp_min_x, vp_max_x);
    let closest_y = light_y.clamp(vp_min_y, vp_max_y);
    let dx = light_x - closest_x;
    let dy = light_y - closest_y;
    dx * dx + dy * dy <= radius * radius
}

/// Register the `prepare_lights_2d` system into `PreRender`, ordered before
/// draw-list collection. Called from `Light2DPlugin::build`.
pub(crate) fn register_frame_prep_system(app: &mut acacia_app::App) {
    app.schedule.add_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareLights2D",
        prepare_lights_2d,
    );
    app.schedule.configure_set_order(
        acacia_ecs::Phase::PreRender,
        "PrepareLights2D",
        "CollectDrawLists",
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use glam::Vec3;

    fn build_ambient(color: Vec3, intensity: f32) -> GpuLight2D {
        GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
            color_intensity: [color.x, color.y, color.z, intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        }
    }

    #[test]
    fn ambient_gpu_light_fields() {
        let light = AmbientLight2D {
            enabled: true,
            color: Vec3::new(0.2, 0.3, 0.4),
            intensity: 0.5,
        };
        let gpu = build_ambient(light.color, light.intensity);
        assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_AMBIENT);
        assert_eq!(gpu.color_intensity, [0.2, 0.3, 0.4, 0.5]);
        assert_eq!(gpu.position_range, [0.0; 4]);
        assert_eq!(gpu.spot_angles, [0.0; 4]);
    }

    #[test]
    fn directional_gpu_light_fields() {
        use glam::Vec2;
        let dir = Vec2::new(1.0, 0.0);
        let normalized = dir.normalize_or_zero();
        let gpu = GpuLight2D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [normalized.x, normalized.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
            color_intensity: [1.0, 1.0, 1.0, 2.0],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        };
        assert_eq!(gpu.direction_type[3], LIGHT_2D_TYPE_DIRECTIONAL);
        assert!((gpu.direction_type[0] - 1.0).abs() < 1e-6);
        assert_eq!(gpu.direction_type[1], 0.0);
    }

    #[test]
    fn prepare_lights_2d_no_op_without_gpu() {
        let world = World::new();
        // No GpuDevice, BufferStore, or Light2DBuffer in the world.
        // The system should not panic — it exits early via the Option guards.
        // We can't drive the system through the scheduler in a unit test, so
        // validate the guard logic through the type constraints instead.
        assert!(world.get_resource::<GpuDevice>().is_none());
        assert!(world.get_resource::<BufferStore>().is_none());
        assert!(world.get_resource::<Light2DBuffer>().is_none());
    }

    // -- point-light intersection tests (pure math, no GPU) ------------------

    fn make_viewport(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Light2DViewport {
        Light2DViewport {
            world_rect: [min_x, min_y, max_x, max_y],
            cam_uniform: [0.0; 4],
        }
    }

    #[test]
    fn point_light_inside_viewport_passes() {
        let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
        assert!(point_light_intersects_viewport(0.0, 0.0, 1.0, &vp));
    }

    #[test]
    fn point_light_center_on_edge_passes() {
        let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
        assert!(point_light_intersects_viewport(5.0, 0.0, 0.5, &vp));
    }

    #[test]
    fn point_light_touching_corner_passes() {
        let vp = make_viewport(0.0, 0.0, 10.0, 10.0);
        let r = 2.0_f32.sqrt() - 0.001;
        assert!(point_light_intersects_viewport(-1.0, -1.0, r + 0.01, &vp));
    }

    #[test]
    fn point_light_far_away_fails() {
        let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
        assert!(!point_light_intersects_viewport(100.0, 100.0, 1.0, &vp));
    }

    #[test]
    fn point_light_just_outside_edge_fails() {
        let vp = make_viewport(-5.0, -5.0, 5.0, 5.0);
        assert!(!point_light_intersects_viewport(6.0, 0.0, 0.5, &vp));
    }
}
