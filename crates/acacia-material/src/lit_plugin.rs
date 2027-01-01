use acacia_app::{App, Plugin};
use acacia_core::Color;
use acacia_core::engine::ToGlam;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Entity, Phase, WorldTransform3D};
use acacia_gpu::{BufferStore, FrameUploadBatch};
use acacia_light3d::{
    AtmosphereLight, CloudShadowSun, DirectionalLight3D, DiscLight, LightBakeMode, PointLight3D, RectLight,
    ShadowState, SpotLight3D, luminous_intensity,
};
use glam::{Vec2, Vec3};

use crate::light_buffer::{
    GpuLight3D, LIGHT_FLAG_CASTS_SHADOWS, LIGHT_FLAG_CLOUD_SHADOW, LIGHT_FLAG_CONTACT_SHADOWS, LIGHT_PARAM_NONE,
    LightBuffer3D, MAX_LIGHTS_3D,
};
use crate::light_cookies::{LightCookies3D, prepare_light_cookies};

/// Lit rendering plugin. Registers the `prepare_lights` system that uploads
/// active scene lights to the GPU light buffer each frame.
pub struct LitPlugin;

impl Plugin for LitPlugin {
    fn build(&self, app: &mut App) {
        // Register the prepare_lights system in PreRender. It is the only
        // system that uploads the 3D lights, and it writes the shadow slots
        // the shadow pass reserved this frame into them, so it runs after
        // PrepareShadows.
        app.add_resource(LightCookies3D::new());
        app.schedule
            .add_exclusive_system_to_set(Phase::PreRender, "PrepareLightCookies", prepare_light_cookies);
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareLights", prepare_lights);
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareShadows", "PrepareLightCookies");
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareLightCookies", "PrepareLights");
    }
}

/// `GpuLight3D::params` for a light's authored shadow settings, cloud-shadow
/// ownership, and atmosphere role.
fn light_params(casts_shadows: bool, contact_shadows: bool, cloud_shadow: bool, atmosphere_role: u32) -> [u32; 4] {
    let mut flags = 0;
    if casts_shadows {
        flags |= LIGHT_FLAG_CASTS_SHADOWS;
    }
    if contact_shadows {
        flags |= LIGHT_FLAG_CONTACT_SHADOWS;
    }
    if cloud_shadow {
        flags |= LIGHT_FLAG_CLOUD_SHADOW;
    }
    [flags, LIGHT_PARAM_NONE, atmosphere_role, 0]
}

/// `GpuLight3D::extra` for a light's render-layer mask, optional cookie slot,
/// optional IES slot, and volumetric fog intensity multiplier.
fn light_extra(layer_mask: u32, cookie: u32, ies: u32, volumetric_intensity: f32) -> [u32; 4] {
    let volumetric = if volumetric_intensity.is_finite() {
        volumetric_intensity.max(0.0)
    } else {
        0.0
    };
    [layer_mask, cookie, ies, volumetric.to_bits()]
}

fn atmosphere_role(role: AtmosphereLight) -> u32 {
    match role {
        AtmosphereLight::None => 0,
        AtmosphereLight::Primary => 1,
        AtmosphereLight::Secondary => 2,
    }
}

/// A light's sRGB `color` as the linear light the shaders sum (tinted by its
/// black-body temperature when enabled), with its intensity.
fn color_intensity(color: Color, use_color_temperature: bool, color_temperature: f32, intensity: f32) -> [f32; 4] {
    acacia_light3d::engine::linear_light_color(color, use_color_temperature, color_temperature)
        .extend(intensity)
        .to_array()
}

/// An area light facing the transform's +Z, with `half_extents.x` spanning
/// its local +X axis and `half_extents.y` its local +Y axis, lighting
/// nothing farther than `range` from its centre.
#[allow(clippy::too_many_arguments)]
fn area_light(
    light_type: f32,
    transform: &WorldTransform3D,
    color_intensity: [f32; 4],
    half_extents: Vec2,
    range: f32,
    params: [u32; 4],
    extra: [u32; 4],
) -> GpuLight3D {
    let pos = transform.position();
    let normal = transform.rotation().to_glam() * Vec3::Z;
    let axis_x = transform.rotation().to_glam() * Vec3::X * half_extents.x;
    GpuLight3D {
        position_range: [pos.x, pos.y, pos.z, range],
        direction_type: [normal.x, normal.y, normal.z, light_type],
        color_intensity,
        spot_angles: [0.0; 4],
        shape: [axis_x.x, axis_x.y, axis_x.z, half_extents.y],
        params,
        extra,
    }
}

/// Runs in PreRender. Queries all enabled lights, packs them into GpuLight3D
/// array, and uploads to the light buffer resource. A light the shadow pass
/// reserved shadow slots for this frame carries them; every other light is
/// unshadowed. Area lights follow the punctual lights, whose indices the
/// shadow pass relies on.
#[allow(clippy::too_many_arguments)]
pub fn prepare_lights(
    dir_lights: Query<'_, (Entity, &DirectionalLight3D, &WorldTransform3D), Active>,
    point_lights: Query<'_, (Entity, &PointLight3D, &WorldTransform3D), Active>,
    spot_lights: Query<'_, (Entity, &SpotLight3D, &WorldTransform3D), Active>,
    rect_lights: Query<'_, (Entity, &RectLight, &WorldTransform3D), Active>,
    disc_lights: Query<'_, (Entity, &DiscLight, &WorldTransform3D), Active>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
    light_buf: Option<ResMut<LightBuffer3D>>,
    shadows: Option<Res<ShadowState>>,
    cloud_sun: Option<Res<CloudShadowSun>>,
    light_cookies: Option<Res<LightCookies3D>>,
) {
    let (Some(buffers), Some(mut uploads), Some(mut light_buf)) = (buffers, uploads, light_buf) else {
        return;
    };
    let cookie_slot = |entity: Entity| {
        light_cookies
            .as_deref()
            .map_or(LIGHT_PARAM_NONE, |cookies| cookies.cookie_slot(entity))
    };
    let ies_slot = |entity: Entity| {
        light_cookies
            .as_deref()
            .map_or(LIGHT_PARAM_NONE, |cookies| cookies.ies_slot(entity))
    };

    let with_shadow = |light: Entity, light_index: u32, record: GpuLight3D| {
        if record.params[0] & LIGHT_FLAG_CASTS_SHADOWS == 0 {
            return record.without_shadow();
        }
        match shadows.as_deref().and_then(|state| state.slots_of(light, light_index)) {
            Some(slots) => record.with_shadow_slot(slots.start, slots.count),
            None => record.without_shadow(),
        }
    };
    let mut lights = Vec::with_capacity(MAX_LIGHTS_3D);

    // Directional lights
    for (entity, light, transform) in dir_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        // Forward direction is +Z in local space, rotated by the entity's rotation
        let direction = transform.rotation().to_glam() * Vec3::Z;
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            GpuLight3D {
                position_range: [0.0, 0.0, 0.0, 0.0],
                direction_type: [direction.x, direction.y, direction.z, 0.0],
                color_intensity: color_intensity(
                    light.color(),
                    light.use_color_temperature(),
                    light.color_temperature(),
                    light.intensity(),
                ),
                spot_angles: [0.0, 0.0, 0.0, 0.0],
                shape: [0.0, 0.0, 0.0, light.angular_diameter() * 0.5],
                params: light_params(
                    light.casts_shadows(),
                    light.contact_shadows(),
                    cloud_sun.as_deref().is_some_and(|sun| sun.entity == entity),
                    atmosphere_role(light.atmosphere_light()),
                ),
                extra: light_extra(
                    light.layer_mask().value(),
                    cookie_slot(entity),
                    LIGHT_PARAM_NONE,
                    light.volumetric_intensity(),
                ),
            },
        ));
    }

    // Point lights
    for (entity, light, transform) in point_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position();
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            GpuLight3D {
                position_range: [pos.x, pos.y, pos.z, light.range()],
                direction_type: [0.0, 0.0, 0.0, 1.0],
                color_intensity: color_intensity(
                    light.color(),
                    light.use_color_temperature(),
                    light.color_temperature(),
                    luminous_intensity(light.intensity(), -1.0),
                ),
                spot_angles: [0.0, 0.0, 0.0, 0.0],
                shape: [0.0, 0.0, 0.0, light.source_radius()],
                params: light_params(light.casts_shadows(), light.contact_shadows(), false, 0),
                extra: light_extra(
                    light.layer_mask().value(),
                    cookie_slot(entity),
                    ies_slot(entity),
                    light.volumetric_intensity(),
                ),
            },
        ));
    }

    // Spot lights
    for (entity, light, transform) in spot_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position();
        let direction = transform.rotation().to_glam() * Vec3::Z;
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            GpuLight3D {
                position_range: [pos.x, pos.y, pos.z, light.range()],
                direction_type: [direction.x, direction.y, direction.z, 2.0],
                color_intensity: color_intensity(
                    light.color(),
                    light.use_color_temperature(),
                    light.color_temperature(),
                    luminous_intensity(light.intensity(), light.outer_angle().cos()),
                ),
                spot_angles: [light.inner_angle().cos(), light.outer_angle().cos(), 0.0, 0.0],
                shape: [0.0, 0.0, 0.0, light.source_radius()],
                params: light_params(light.casts_shadows(), light.contact_shadows(), false, 0),
                extra: light_extra(
                    light.layer_mask().value(),
                    cookie_slot(entity),
                    ies_slot(entity),
                    light.volumetric_intensity(),
                ),
            },
        ));
    }

    // Area lights share the projected local shadow layers with spots.
    for (entity, light, transform) in rect_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            area_light(
                3.0,
                transform,
                color_intensity(
                    light.color(),
                    light.use_color_temperature(),
                    light.color_temperature(),
                    light.luminance(),
                ),
                (light.size() * 0.5).to_glam(),
                light.range(),
                light_params(light.casts_shadows(), light.contact_shadows(), false, 0),
                light_extra(light.layer_mask().value(), cookie_slot(entity), LIGHT_PARAM_NONE, 1.0),
            ),
        ));
    }
    for (entity, light, transform) in disc_lights.iter() {
        if light.bake_mode() == LightBakeMode::Baked {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            area_light(
                4.0,
                transform,
                color_intensity(
                    light.color(),
                    light.use_color_temperature(),
                    light.color_temperature(),
                    light.luminance(),
                ),
                Vec2::splat(light.radius()),
                light.range(),
                light_params(light.casts_shadows(), light.contact_shadows(), false, 0),
                light_extra(light.layer_mask().value(), LIGHT_PARAM_NONE, LIGHT_PARAM_NONE, 1.0),
            ),
        ));
    }

    light_buf.assign_contact_bits(&mut lights);
    light_buf.upload_lights(&mut uploads, &buffers, &lights);
}

#[cfg(test)]
#[path = "tests/lit_plugin/mod.rs"]
mod tests;
