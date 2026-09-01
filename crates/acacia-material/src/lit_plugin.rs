use acacia_app::{App, Plugin};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D, Phase};
use acacia_gpu::{BufferStore, FrameUploadBatch};
use acacia_light3d::{luminous_intensity, DirectionalLight3D, PointLight3D, SpotLight3D};
use acacia_render::RenderPipeline;
use glam::Vec3;

use crate::gpu_driven_lit::{build_gpu_driven_lit_batches, GpuDrivenLitConfig, LitGpuCullFeature};
use crate::light_buffer::{GpuLight3D, LightBuffer3D, MAX_LIGHTS_3D};
use crate::shadow_feature::ShadowDepthPipelineRes;

/// Lit rendering plugin. Registers the `prepare_lights` system that uploads
/// active scene lights to the GPU light buffer each frame, plus the GPU-driven
/// LIT forward-pass wiring (slice 5): the `LitGpuCullFeature` and the
/// `BuildGpuDrivenLitBatches` PreRender producer.
pub struct LitPlugin;

impl Plugin for LitPlugin {
    fn build(&self, app: &mut App) {
        // Register the prepare_lights system in PreRender, ordered after
        // transform propagation but before draw list collection.
        app.schedule
            .add_system_to_set(Phase::PreRender, "PrepareLights", prepare_lights);

        // PrepareLights runs before CollectDrawLists
        app.schedule
            .configure_set_order(Phase::PreRender, "PrepareLights", "CollectDrawLists");

        // GPU-driven lit toggle (default on). Standing in for a render-wide
        // config flag, like `GpuDrivenUnlitConfig`. When enabled (and the frame
        // is not Forward+ and the unlit GPU-driven path did not claim the cull),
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
            pipeline.add_feature(Box::new(LitGpuCullFeature));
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

/// Runs in PreRender. Queries all enabled lights, packs them into GpuLight3D
/// array, and uploads to the light buffer resource.
pub fn prepare_lights(
    dir_lights: Query<'_, (&DirectionalLight3D, &GlobalTransform3D), Active>,
    point_lights: Query<'_, (&PointLight3D, &GlobalTransform3D), Active>,
    spot_lights: Query<'_, (&SpotLight3D, &GlobalTransform3D), Active>,
    buffers: Option<Res<BufferStore>>,
    uploads: Option<ResMut<FrameUploadBatch>>,
    light_buf: Option<ResMut<LightBuffer3D>>,
    shadow_pipeline: Option<Res<ShadowDepthPipelineRes>>,
) {
    if shadow_pipeline.is_some() {
        return;
    }

    let (Some(buffers), Some(mut uploads), Some(mut light_buf)) = (buffers, uploads, light_buf)
    else {
        return;
    };

    let mut lights = Vec::with_capacity(MAX_LIGHTS_3D);

    // Directional lights
    for (light, transform) in dir_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        // Forward direction is +Z in local space, rotated by the entity's rotation
        let direction = transform.rotation * Vec3::Z;
        lights.push(GpuLight3D {
            position_range: [0.0, 0.0, 0.0, 0.0],
            direction_type: [direction.x, direction.y, direction.z, 0.0],
            color_intensity: [light.color.x, light.color.y, light.color.z, light.intensity],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Point lights
    for (light, transform) in point_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position;
        lights.push(GpuLight3D {
            position_range: [pos.x, pos.y, pos.z, light.range],
            direction_type: [0.0, 0.0, 0.0, 1.0],
            color_intensity: [
                light.color.x,
                light.color.y,
                light.color.z,
                luminous_intensity(light.intensity, -1.0),
            ],
            spot_angles: [0.0, 0.0, 0.0, 0.0],
        });
    }

    // Spot lights
    for (light, transform) in spot_lights.iter() {
        if !light.enabled {
            continue;
        }
        if lights.len() >= MAX_LIGHTS_3D {
            break;
        }
        let pos = transform.position;
        let direction = transform.rotation * Vec3::Z;
        lights.push(GpuLight3D {
            position_range: [pos.x, pos.y, pos.z, light.range],
            direction_type: [direction.x, direction.y, direction.z, 2.0],
            color_intensity: [
                light.color.x,
                light.color.y,
                light.color.z,
                luminous_intensity(light.intensity, light.outer_angle.cos()),
            ],
            spot_angles: [light.inner_angle.cos(), light.outer_angle.cos(), 0.0, 0.0],
        });
    }

    light_buf.upload_lights(&mut uploads, &buffers, &lights);
}

#[cfg(test)]
#[path = "tests/lit_plugin/mod.rs"]
mod tests;
