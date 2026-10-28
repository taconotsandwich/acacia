use acacia_app::{App, Plugin};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Entity, GlobalTransform3D, Phase};
use acacia_gpu::{BufferStore, FrameUploadBatch};
use acacia_light3d::{
    luminous_intensity, AtmosphereLight, CloudShadowSun, DirectionalLight3D, DiscLight,
    PointLight3D, RectLight, ShadowState, SpotLight3D, CLOUD_SHADOW_COOKIE_SLOT,
};
use acacia_render::RenderPipeline;
use glam::{Vec2, Vec3};

use crate::gpu_driven_lit::{build_gpu_driven_lit_batches, GpuDrivenLitConfig, LitGpuCullFeature};
use crate::light_buffer::{
    GpuLight3D, LightBuffer3D, LIGHT_FLAG_CASTS_SHADOWS, LIGHT_FLAG_CONTACT_SHADOWS,
    LIGHT_PARAM_NONE, MAX_LIGHTS_3D,
};

/// Lit rendering plugin. Registers the `prepare_lights` system that uploads
/// active scene lights to the GPU light buffer each frame, plus the GPU-driven
/// LIT forward-pass wiring (slice 5): the `LitGpuCullFeature` and the
/// `BuildGpuDrivenLitBatches` PreRender producer.
pub struct LitPlugin;

impl Plugin for LitPlugin {
    fn build(&self, app: &mut App) {
        // Register the prepare_lights system in PreRender. It is the only
        // system that uploads the 3D lights, and it writes the shadow slots
        // the shadow pass reserved this frame into them, so it runs after
        // PrepareShadows.
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareLights", prepare_lights);
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareShadows", "PrepareLights");

        // GPU-driven lit toggle (default on). Standing in for a render-wide
        // config flag, like `GpuDrivenUnlitConfig`. When enabled (and the unlit
        // GPU-driven path did not claim the cull),
        // the producer routes eligible visible lit opaque/cutoff draws through
        // the GPU-driven batch path; otherwise the legacy lit loop runs
        // byte-identically.
        if app.world.get_resource::<GpuDrivenLitConfig>().is_none() {
            app.add_resource(GpuDrivenLitConfig::default());
        }

        // Frustum-only multi-batch GPU cull for the lit forward pass. Like
        // `UnlitGpuCullFeature`, it adds the `gpu_cull` passes only when the
        // producer published a `LitGpuDrivenState` this frame (which it never
        // does on a frame the unlit GPU-driven path claimed, so the two cull
        // features never both build the identically-named cull buffers). The
        // render graph topologically orders these compute passes before the
        // `unlit_forward` draw pass (which reads their output buffers), so adding
        // this feature after `OpaqueUnlitFeature` in registration order is fine.
        if let Some(pipeline) = app.world.get_resource_mut::<RenderPipeline>() {
            pipeline.add_feature(Box::new(LitGpuCullFeature::default()));
        }

        // Build the GPU-driven lit batch resources (or clear them). Exclusive so
        // it observes the PreRender output (draw lists, instance buffer) and runs
        // before the Render-phase graph build. Registered AFTER
        // `UnlitPlugin`'s `build_gpu_driven_unlit_batches` (UnlitPlugin is always
        // added before LitPlugin) so it observes whether the unlit GPU-driven
        // path claimed the shared cull buffers this frame and yields if so.
        app.schedule
            .add_exclusive_system(Phase::PreRender, build_gpu_driven_lit_batches);
    }
}

/// `GpuLight3D::params` for a light's authored shadow settings and
/// atmosphere role. The upload assigns the selected sun its cloud cookie.
fn light_params(casts_shadows: bool, contact_shadows: bool, atmosphere_role: u32) -> [u32; 4] {
    let mut flags = 0;
    if casts_shadows {
        flags |= LIGHT_FLAG_CASTS_SHADOWS;
    }
    if contact_shadows {
        flags |= LIGHT_FLAG_CONTACT_SHADOWS;
    }
    [flags, LIGHT_PARAM_NONE, atmosphere_role, LIGHT_PARAM_NONE]
}

fn atmosphere_role(role: AtmosphereLight) -> u32 {
    match role {
        AtmosphereLight::None => 0,
        AtmosphereLight::Primary => 1,
        AtmosphereLight::Secondary => 2,
    }
}

/// An area light facing the transform's +Z, with `half_extents.x` spanning
/// its local +X axis and `half_extents.y` its local +Y axis, lighting
/// nothing farther than `range` from its centre.
fn area_light(
    light_type: f32,
    transform: &GlobalTransform3D,
    color: Vec3,
    luminance: f32,
    half_extents: Vec2,
    range: f32,
    params: [u32; 4],
) -> GpuLight3D {
    let pos = transform.position;
    let normal = transform.rotation * Vec3::Z;
    let axis_x = transform.rotation * Vec3::X * half_extents.x;
    GpuLight3D {
        position_range: [pos.x, pos.y, pos.z, range],
        direction_type: [normal.x, normal.y, normal.z, light_type],
        color_intensity: [color.x, color.y, color.z, luminance],
        spot_angles: [0.0; 4],
        shape: [axis_x.x, axis_x.y, axis_x.z, half_extents.y],
        params,
    }
}

/// Runs in PreRender. Queries all enabled lights, packs them into GpuLight3D
/// array, and uploads to the light buffer resource. A light the shadow pass
/// reserved shadow slots for this frame carries them; every other light is
/// unshadowed. Area lights follow the punctual lights, whose indices the
/// shadow pass relies on.
#[allow(clippy::too_many_arguments)]
pub fn prepare_lights(
    dir_lights: Query<'_, (Entity, &DirectionalLight3D, &GlobalTransform3D), Active>,
    point_lights: Query<'_, (Entity, &PointLight3D, &GlobalTransform3D), Active>,
    spot_lights: Query<'_, (Entity, &SpotLight3D, &GlobalTransform3D), Active>,
    rect_lights: Query<'_, (Entity, &RectLight, &GlobalTransform3D), Active>,
    disc_lights: Query<'_, (Entity, &DiscLight, &GlobalTransform3D), Active>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
    light_buf: Option<ResMut<LightBuffer3D>>,
    shadows: Option<Res<ShadowState>>,
    cloud_sun: Option<Res<CloudShadowSun>>,
) {
    let (Some(buffers), Some(mut uploads), Some(mut light_buf)) = (buffers, uploads, light_buf)
    else {
        return;
    };

    let with_shadow = |light: Entity, light_index: u32, record: GpuLight3D| {
        if record.params[0] & LIGHT_FLAG_CASTS_SHADOWS == 0 {
            return record.without_shadow();
        }
        match shadows
            .as_deref()
            .and_then(|state| state.slots_of(light, light_index))
        {
            Some(slots) => record.with_shadow_slot(slots.start, slots.count),
            None => record.without_shadow(),
        }
    };
    let mut lights = Vec::with_capacity(MAX_LIGHTS_3D);

    // Directional lights
    for (entity, light, transform) in dir_lights.iter() {
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        // Forward direction is +Z in local space, rotated by the entity's rotation
        let direction = transform.rotation * Vec3::Z;
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            GpuLight3D {
                position_range: [0.0, 0.0, 0.0, 0.0],
                direction_type: [direction.x, direction.y, direction.z, 0.0],
                color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
                spot_angles: [0.0, 0.0, 0.0, 0.0],
                shape: [0.0, 0.0, 0.0, (light.angular_diameter * 0.5).to_radians()],
                params: {
                    let mut params = light_params(
                        light.casts_shadows,
                        light.contact_shadows,
                        atmosphere_role(light.atmosphere_light),
                    );
                    if cloud_sun.as_deref().is_some_and(|sun| sun.entity == entity) {
                        params[3] = CLOUD_SHADOW_COOKIE_SLOT;
                    }
                    params
                },
            },
        ));
    }

    // Point lights
    for (entity, light, transform) in point_lights.iter() {
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position;
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            GpuLight3D {
                position_range: [pos.x, pos.y, pos.z, light.range],
                direction_type: [0.0, 0.0, 0.0, 1.0],
                color_intensity: [
                    light.color.x,
                    light.color.y,
                    light.color.z,
                    luminous_intensity(light.intensity, -1.0),
                ],
                spot_angles: [0.0, 0.0, 0.0, 0.0],
                shape: [0.0, 0.0, 0.0, light.source_radius],
                params: light_params(light.casts_shadows, light.contact_shadows, 0),
            },
        ));
    }

    // Spot lights
    for (entity, light, transform) in spot_lights.iter() {
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position;
        let direction = transform.rotation * Vec3::Z;
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            GpuLight3D {
                position_range: [pos.x, pos.y, pos.z, light.range],
                direction_type: [direction.x, direction.y, direction.z, 2.0],
                color_intensity: [
                    light.color.x,
                    light.color.y,
                    light.color.z,
                    luminous_intensity(light.intensity, light.outer_angle.cos()),
                ],
                spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
                shape: [0.0, 0.0, 0.0, light.source_radius],
                params: light_params(light.casts_shadows, light.contact_shadows, 0),
            },
        ));
    }

    // Area lights share the projected local shadow layers with spots.
    for (entity, light, transform) in rect_lights.iter() {
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            area_light(
                3.0,
                transform,
                light.color,
                light.luminance(),
                light.size * 0.5,
                light.range(),
                light_params(light.casts_shadows, light.contact_shadows, 0),
            ),
        ));
    }
    for (entity, light, transform) in disc_lights.iter() {
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        lights.push(with_shadow(
            entity,
            lights.len() as u32,
            area_light(
                4.0,
                transform,
                light.color,
                light.luminance(),
                Vec2::splat(light.radius),
                light.range(),
                light_params(light.casts_shadows, light.contact_shadows, 0),
            ),
        ));
    }

    light_buf.assign_contact_bits(&mut lights);
    light_buf.upload_lights(&mut uploads, &buffers, &lights);
}

#[cfg(test)]
#[path = "tests/lit_plugin/mod.rs"]
mod tests;
