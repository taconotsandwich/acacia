use std::sync::{Arc, Mutex, PoisonError};

use acacia_core::{SettingBlock, SettingSchema};
use acacia_gpu::{GpuError, api, api::BindingResource};
use acacia_render::RenderPassEvent;
use acacia_render::config::FeatureSettingError;
use acacia_render::config::settings::{setting_bool, setting_f32, setting_u32};
use acacia_render::{AcaciaRenderFeature, PipelineSlot, RenderResources, VirtualResourceId};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::light_buffer::LightBuffer3D;

mod config;
mod gpu;
mod zone;

pub use config::ContactShadowConfig;
use gpu::{ContactPipeline, PipelineKey};
pub use zone::ContactShadowOverride;

pub(crate) const CONTACT_SHADOW_MASK: &str = "contact_shadow_mask";

/// Computes ordinary/front and thin/back masks for the first 32 contact-enabled lights.
#[derive(Clone)]
pub struct AcaciaContactShadowFeature {
    config: ContactShadowConfig,
    pipeline: Arc<Mutex<Option<Arc<ContactPipeline>>>>,
}

impl AcaciaContactShadowFeature {
    pub fn new() -> Self {
        Self::with_config(ContactShadowConfig::default())
    }

    pub fn with_config(config: ContactShadowConfig) -> Self {
        Self {
            config: config.sanitized(),
            pipeline: Arc::default(),
        }
    }

    pub fn config(&self) -> &ContactShadowConfig {
        &self.config
    }
}

impl Default for AcaciaContactShadowFeature {
    fn default() -> Self {
        Self::new()
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ContactParams {
    length: f32,
    max_distance: f32,
    thickness: f32,
    steps: u32,
    light_count: u32,
    padding: [u32; 3],
    light_indices: [[u32; 4]; 8],
}

impl AcaciaRenderFeature for AcaciaContactShadowFeature {
    fn in_capture(&self) -> bool {
        false
    }
    fn id(&self) -> &'static str {
        "acacia::contact_shadow"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterGBuffer)
    }

    fn order(&self) -> i32 {
        300
    }
    fn name(&self) -> &str {
        "Contact Shadows"
    }
    fn description(&self) -> &str {
        "Traces nearby occluders in the view's resolved depth"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let config = self.config_for_view(world);
            let pipeline = Arc::clone(&self.pipeline);
            let scale = if config.half_resolution { 0.5 } else { 1.0 };
            graph.add_compute_pass("contact_shadows", move |b| {
                let depth_id = b.read("depth_linear");
                let normal_id = b.read("normal");
                let output_id = b.write_color_scaled(CONTACT_SHADOW_MASK, acacia_rhi::TextureFormat::Rg32Uint, scale);
                b.set_compute_execute_with_world(move |ctx, world, res| {
                    let result = (|| {
                        let camera = world.get_resource::<CameraUniformBuffer>()?;
                        let lights = world.get_resource::<LightBuffer3D>()?;
                        let depth = graph_view(res, depth_id)?;
                        let normal = graph_view(res, normal_id)?;
                        let output = graph_view(res, output_id)?;
                        let output_handle = res.allocations.texture_handle(output_id)?;
                        let size = res.textures.size(output_handle).ok()?;
                        let key = PipelineKey {
                            device: res.gpu.id(),
                            layouts: [camera.layout, lights.bind_group_layout],
                        };
                        let cached = {
                            let mut slot = pipeline.lock().unwrap_or_else(PoisonError::into_inner);
                            if slot.as_ref().is_none_or(|cached| cached.key != key) {
                                *slot = match ContactPipeline::build(world, res, key) {
                                    Ok(built) => Some(Arc::new(built)),
                                    Err(GpuError::PipelineNotReady) => return Some(()),
                                    Err(error) => {
                                        tracing::warn!(%error, "contact_shadows: pipeline creation failed");
                                        return Some(());
                                    }
                                };
                            }
                            Arc::clone(slot.as_ref()?)
                        };
                        let params = ContactParams {
                            length: config.length,
                            max_distance: config.max_distance,
                            thickness: config.thickness,
                            steps: config.steps,
                            light_count: lights.contact_count,
                            // Reuse the current opaque profile-usage predicate. The
                            // front mask is unchanged; only thin radiance consumes Y.
                            padding: [u32::from(crate::subsurface::profile_usage(world).diffuse), 0, 0],
                            light_indices: lights.contact_indices,
                        };
                        let uniform = res
                            .gpu
                            .create_buffer_init(&api::BufferInitDescriptor {
                                label: Some("contact_shadow_params"),
                                contents: bytemuck::bytes_of(&params),
                                usage: acacia_rhi::BufferUsages::UNIFORM,
                            })
                            .ok()?;
                        let group = res
                            .gpu
                            .create_bind_group(&api::BindGroupDescriptor {
                                lifetime: acacia_rhi::BindGroupLifetime::Transient,
                                label: Some("contact_shadows"),
                                layout: &cached.layout,
                                entries: &[
                                    api::BindGroupEntry {
                                        binding: 0,
                                        resource: BindingResource::TextureView(depth),
                                    },
                                    api::BindGroupEntry {
                                        binding: 1,
                                        resource: BindingResource::TextureView(normal),
                                    },
                                    api::BindGroupEntry {
                                        binding: 2,
                                        resource: BindingResource::TextureView(output),
                                    },
                                    api::BindGroupEntry {
                                        binding: 3,
                                        resource: uniform.as_entire_binding(),
                                    },
                                ],
                            })
                            .ok()?;
                        let camera_group = res.bind_groups.get_group(camera.bind_group).ok()?;
                        let light_group = res.bind_groups.get_group(lights.bind_group).ok()?;
                        let pass = ctx.pass();
                        pass.set_pipeline(&cached.pipeline);
                        pass.set_bind_group(0, camera_group, &[]);
                        pass.set_bind_group(1, light_group, &[]);
                        pass.set_bind_group(2, &group, &[]);
                        pass.dispatch_workgroups(size.width.div_ceil(8), size.height.div_ceil(8), 1);
                        Some(())
                    })();
                    if result.is_none() {
                        tracing::warn!("contact_shadows: resources unavailable");
                    }
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaContactShadowFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("normal".into()),
        ]
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(CONTACT_SHADOW_MASK.into())]
    }

    fn settings_schema(&self) -> SettingSchema {
        ContactShadowConfig::settings_schema(self.id())
    }

    fn apply_settings(&mut self, settings: &SettingBlock) -> Result<(), FeatureSettingError> {
        *self = Self::with_config(ContactShadowConfig {
            length: setting_f32(settings, "length")?,
            max_distance: setting_f32(settings, "max_distance")?,
            steps: setting_u32(settings, "steps")?,
            thickness: setting_f32(settings, "thickness")?,
            half_resolution: setting_bool(settings, "half_resolution")?,
        });
        Ok(())
    }
}

fn graph_view<'a>(res: &'a RenderResources<'_>, id: VirtualResourceId) -> Option<&'a api::TextureView> {
    let handle = res.allocations.texture_handle(id)?;
    res.textures.view(handle).ok()
}

#[cfg(test)]
#[path = "tests/contact_shadows.rs"]
mod tests;
