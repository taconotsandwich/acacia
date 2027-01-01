use acacia_app::SortLayer;
use acacia_core::engine::ToGlam;
use acacia_core::{Color, Entity, TextureRef};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, World};
use acacia_gpu::GpuDevice;

use crate::components::{AmbientLight, DirectionalLight2D, PointLight2D, SpotLight2D};
use crate::cookies::LightCookies2D;
use crate::light_buffer::{
    GpuLight2D, LIGHT_2D_TYPE_AMBIENT, LIGHT_2D_TYPE_DIRECTIONAL, LIGHT_2D_TYPE_POINT, LIGHT_2D_TYPE_SPOT,
    LightBuffer2D, MAX_LIGHTS_2D,
};
use crate::shadow::{ShadowLightKind, ShadowPreparedFrame};
use crate::viewport::LightViewport2D;

pub const SHADOW_LIGHT_SOFT_CAP: usize = 16;

/// Collect and upload the lights visible in the prepared 2D camera viewport.
/// Called for each output after its sprite view has been selected. A world
/// view supplies no 2D viewport, since its camera projects the sprite plane.
pub fn prepare_lights_2d(world: &mut World, viewport: Option<LightViewport2D>) {
    let (Some(gpu), Some(mut light_buf)) = (
        world.get_resource::<GpuDevice>(),
        world.resources().borrow_mut::<LightBuffer2D>(),
    ) else {
        return;
    };
    if let Err(error) = light_buf.upload(&gpu, &visible_lights(world, viewport.as_ref())) {
        tracing::warn!("light2d: light upload failed: {error}");
    }
}

/// The records of the world's lights, less the point and spot lights that miss
/// the viewport.
fn visible_lights(world: &World, viewport: Option<&LightViewport2D>) -> Vec<GpuLight2D> {
    let mut lights = Vec::with_capacity(MAX_LIGHTS_2D);
    world.query_each::<&AmbientLight, Active, ()>(|light| {
        if lights.len() < MAX_LIGHTS_2D {
            let (target_layers_lo, target_layers_hi) = target_layer_masks(light.target_sort_layers());
            lights.push(GpuLight2D {
                position_range: [0.0; 4],
                direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_AMBIENT],
                color_intensity: color_intensity(light.color(), light.intensity),
                spot_angles: [0.0; 4],
                shadow_cone: [0.0; 4],
                target_layers_lo,
                target_layers_hi,
                cookie_axis: [0.0; 4],
                cookie_uv_rect: [0.0; 4],
            });
        }
    });
    world.query_each::<(&WorldTransform2D, &DirectionalLight2D), Active, ()>(|(_, light)| {
        if lights.len() < MAX_LIGHTS_2D {
            let direction = light.direction.to_glam().normalize_or_zero();
            let (target_layers_lo, target_layers_hi) = target_layer_masks(light.target_sort_layers());
            lights.push(GpuLight2D {
                position_range: [0.0; 4],
                direction_type: [direction.x, direction.y, 0.0, LIGHT_2D_TYPE_DIRECTIONAL],
                color_intensity: color_intensity(light.color(), light.intensity),
                spot_angles: [0.0; 4],
                shadow_cone: [0.0; 4],
                target_layers_lo,
                target_layers_hi,
                cookie_axis: [0.0; 4],
                cookie_uv_rect: [0.0; 4],
            });
        }
    });
    let shadow = world.get_resource::<ShadowPreparedFrame>();
    let cookies = world.get_resource::<LightCookies2D>();
    let cookie = |transform: &WorldTransform2D, radius: f32, texture: TextureRef| {
        cookie_fields(cookies.as_deref(), transform, radius, texture)
    };
    world.query_each::<(Entity, &WorldTransform2D, &PointLight2D), Active, ()>(|(entity, transform, light)| {
        if lights.len() >= MAX_LIGHTS_2D {
            return;
        }
        let position = transform.position();
        if viewport
            .is_some_and(|viewport| !point_light_intersects_viewport(position.x, position.y, light.radius, viewport))
        {
            return;
        }
        let shadow_slot = if light.casts_shadows {
            shadow
                .as_deref()
                .map_or(-1.0, |shadow| shadow.slot_index_for(entity, ShadowLightKind::Point))
        } else {
            -1.0
        };
        let (target_layers_lo, target_layers_hi) = target_layer_masks(light.target_sort_layers());
        let (cookie_axis, cookie_uv_rect) = cookie(transform, light.radius, light.cookie());
        lights.push(GpuLight2D {
            position_range: [position.x, position.y, 0.0, light.radius],
            direction_type: [0.0, 0.0, 0.0, LIGHT_2D_TYPE_POINT],
            color_intensity: color_intensity(light.color(), light.intensity),
            spot_angles: [light.falloff, shadow_slot, light.falloff_bands as f32, light.dither],
            shadow_cone: [light.shadow_strength, light.shadow_softness, 0.0, 0.0],
            target_layers_lo,
            target_layers_hi,
            cookie_axis,
            cookie_uv_rect,
        });
    });
    world.query_each::<(Entity, &WorldTransform2D, &SpotLight2D), Active, ()>(|(entity, transform, light)| {
        if lights.len() >= MAX_LIGHTS_2D {
            return;
        }
        let position = transform.position();
        if viewport
            .is_some_and(|viewport| !point_light_intersects_viewport(position.x, position.y, light.radius, viewport))
        {
            return;
        }
        let direction = transform.right();
        let shadow_slot = if light.casts_shadows {
            shadow
                .as_deref()
                .map_or(-1.0, |shadow| shadow.slot_index_for(entity, ShadowLightKind::Spot))
        } else {
            -1.0
        };
        let (target_layers_lo, target_layers_hi) = target_layer_masks(light.target_sort_layers());
        let (cookie_axis, cookie_uv_rect) = cookie(transform, light.radius, light.cookie());
        lights.push(GpuLight2D {
            position_range: [position.x, position.y, 0.0, light.radius],
            direction_type: [direction.x, direction.y, 0.0, LIGHT_2D_TYPE_SPOT],
            color_intensity: color_intensity(light.color(), light.intensity),
            spot_angles: [light.falloff, shadow_slot, light.falloff_bands as f32, light.dither],
            shadow_cone: [
                light.shadow_strength,
                light.shadow_softness,
                light.inner_angle.cos(),
                light.outer_angle.cos(),
            ],
            target_layers_lo,
            target_layers_hi,
            cookie_axis,
            cookie_uv_rect,
        });
    });
    lights
}

/// `GpuLight2D::cookie_axis` and `cookie_uv_rect` for a local light of
/// `radius` with `texture` as its cookie: zero unless the texture is resident
/// in the cookie atlas this frame.
fn cookie_fields(
    cookies: Option<&LightCookies2D>,
    transform: &WorldTransform2D,
    radius: f32,
    texture: TextureRef,
) -> ([f32; 4], [f32; 4]) {
    match cookies.and_then(|cookies| cookies.uv_rect(texture)) {
        Some(uv_rect) if radius > 0.0 => {
            let axis = transform.right() / (2.0 * radius);
            ([axis.x, axis.y, 0.0, 0.0], uv_rect)
        }
        _ => ([0.0; 4], [0.0; 4]),
    }
}

/// Convert a light's target sort layer list into the GPU 256-bit mask.
/// An empty list lights every sort layer and uploads all bits set.
fn target_layer_masks(layers: &[SortLayer]) -> ([u32; 4], [u32; 4]) {
    if layers.is_empty() {
        return ([u32::MAX; 4], [u32::MAX; 4]);
    }
    let bits = crate::engine::sort_layers_to_bitset(layers);
    (
        [bits[0], bits[1], bits[2], bits[3]],
        [bits[4], bits[5], bits[6], bits[7]],
    )
}

/// A light's sRGB `color` as the linear light the shaders sum, with its
/// intensity.
fn color_intensity(color: Color, intensity: f32) -> [f32; 4] {
    color.to_linear().to_glam().truncate().extend(intensity).to_array()
}

/// Returns `true` when a point light's bounding circle overlaps the viewport
/// AABB (expanded by the light's radius on each side, which is equivalent to
/// testing the circle center against the Minkowski-expanded rect).
///
/// The viewport is read from `LightViewport2D.world_rect = [min_x, min_y,
/// max_x, max_y]`. No additional margin is added beyond the radius itself —
/// a point light is visible iff any part of its lit circle overlaps the
/// viewport. Consequently, an off-screen light is culled even when its shadow
/// could reach the viewport.
fn point_light_intersects_viewport(light_x: f32, light_y: f32, radius: f32, vp: &LightViewport2D) -> bool {
    let [vp_min_x, vp_min_y, vp_max_x, vp_max_y] = vp.world_rect;
    // Closest point on the rect to the circle center:
    let closest_x = light_x.clamp(vp_min_x, vp_max_x);
    let closest_y = light_y.clamp(vp_min_y, vp_max_y);
    let dx = light_x - closest_x;
    let dy = light_y - closest_y;
    dx * dx + dy * dy <= radius * radius
}

#[cfg(test)]
#[path = "tests/frame_prep/mod.rs"]
mod tests;
