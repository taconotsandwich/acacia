use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, Entity, Resource};
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_loader::AssetServer;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec3;

use crate::effect::{ParticleEffect, SortMode};
use crate::events::ParticleDimension;

use super::targets::{VFX_COLOR_TARGET, VfxBillboardTarget, VfxViewUniform, billboard_color_format};

/// Create a 1x1 white texture + a bind group for it (the default particle
/// texture). Returns `(view, bind_group)`. The view is kept alive by being
/// owned in [`VfxRenderResources`]; the bind group references it.
///
/// `Rgba8UnormSrgb` so the sampled value decodes to linear `1.0` white — the
/// shader multiplies it by the (linear) instance color, so colored billboards
/// come out at their authored color.
pub(super) fn create_default_white_texture(
    gpu: &GpuDevice,
    texture_bgl: &acacia_gpu::api::BindGroupLayout,
    sampler: &acacia_gpu::api::Sampler,
) -> Result<(acacia_gpu::api::TextureView, acacia_gpu::api::BindGroup), GpuError> {
    let desc = acacia_rhi::TextureDescriptor::new(
        acacia_rhi::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        acacia_rhi::TextureDimension::D2,
        acacia_rhi::TextureFormat::Rgba8UnormSrgb,
        acacia_rhi::TextureUsages::TEXTURE_BINDING | acacia_rhi::TextureUsages::COPY_DST,
    )
    .with_label("acacia.particles.default_white");
    let texture = gpu.create_texture(&desc)?;
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &[255u8, 255, 255, 255],
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_rhi::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )?;
    let view = texture.create_view(&acacia_rhi::TextureViewDescriptor::default());
    let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
        label: Some("acacia.particles.default_white_bg"),
        layout: texture_bgl,
        lifetime: acacia_rhi::BindGroupLifetime::Persistent,
        entries: &[
            acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: acacia_gpu::api::BindingResource::TextureView(&view),
            },
            acacia_gpu::api::BindGroupEntry {
                binding: 1,
                resource: acacia_gpu::api::BindingResource::Sampler(sampler),
            },
        ],
    })?;
    Ok((view, bind_group))
}

// ---------------------------------------------------------------------------
// View buffer (per-frame uniform + bind group)
// ---------------------------------------------------------------------------

/// GPU uniform buffers + bind groups for the particle passes'
/// view-projection and basis, streamed through idle copies for each output
/// and recreated when their layout changes.
pub struct VfxViewBuffer {
    pub(super) layout: acacia_gpu::api::BindGroupLayout,
    pub(super) entries: HashMap<ParticleDimension, VfxViewEntry>,
}

pub(super) struct VfxViewEntry {
    pub(super) buffer: acacia_gpu::StreamedBuffer,
    pub(super) output_buffer: acacia_gpu::StreamedBuffer,
    pub(super) uniform: VfxViewUniform,
    pub(super) bind_group: Option<acacia_gpu::api::BindGroup>,
}

impl Resource for VfxViewBuffer {}

impl VfxViewBuffer {
    pub(super) fn new(layout: &acacia_gpu::api::BindGroupLayout) -> Self {
        Self {
            layout: layout.clone(),
            entries: HashMap::new(),
        }
    }

    pub(super) fn bind_group_for_pass(
        &self,
        gpu: &GpuDevice,
        dimension: ParticleDimension,
        output_upscale: Option<acacia_render::engine::OutputUpscale>,
    ) -> Option<acacia_gpu::api::BindGroup> {
        let entry = self.entries.get(&dimension)?;
        if let Some(upscale) = output_upscale
            && upscale.has_custom_source_uv()
        {
            let mut cropped = entry.uniform;
            let vp = glam::Mat4::from_cols_array_2d(&cropped.view_projection);
            cropped.view_projection = upscale.crop_view_projection(vp).to_cols_array_2d();
            return upload_view(gpu, &entry.output_buffer, &self.layout, &cropped).ok();
        }
        entry.bind_group.clone()
    }
}

pub(super) fn upload_view(
    gpu: &GpuDevice,
    buffer: &acacia_gpu::StreamedBuffer,
    layout: &acacia_gpu::api::BindGroupLayout,
    uniform: &VfxViewUniform,
) -> Result<acacia_gpu::api::BindGroup, GpuError> {
    buffer.upload_bound(gpu, bytemuck::bytes_of(uniform), |buffer| {
        gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.particles.view_bg"),
            layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[acacia_gpu::api::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        })
    })
}

// ---------------------------------------------------------------------------
// Camera3D selection + view uniform math
// ---------------------------------------------------------------------------

/// Whether an emitter on `entity` shows through a camera whose culling mask is
/// `mask`. An entity without a [`RenderLayers`](acacia_ecs::RenderLayers)
/// component sits on the default layer, exactly like a mesh renderer.
pub(crate) fn emitter_on_camera_layers(world: &World, entity: Entity, mask: u32) -> bool {
    world
        .get_component::<acacia_ecs::RenderLayers>(entity)
        .map(|layers| *layers)
        .unwrap_or_default()
        .intersects(mask)
}

/// The squared camera distance an emitter sorts by against other emitters, or
/// `None` when its effect sorts nothing.
pub(super) fn emitter_sort_depth(sorting: SortMode, emitter_pos: Vec3, camera_pos: Vec3) -> Option<f32> {
    match sorting {
        SortMode::None => None,
        SortMode::ByDistance | SortMode::OldestFirst | SortMode::YoungestFirst => {
            Some(emitter_pos.distance_squared(camera_pos))
        }
    }
}

// ---------------------------------------------------------------------------
// Effect resolution helpers
// ---------------------------------------------------------------------------

/// Pull the particle texture an effect authored, if any.
pub(super) fn effect_texture(effect: &ParticleEffect) -> Option<AssetId> {
    let texture = effect.render.texture;
    (!texture.is_nil()).then(|| texture.id())
}

/// Resolve an effect reference through the asset server, `None` when the
/// reference is nil, unknown, or still loading.
pub(crate) fn try_resolve_effect_ref(
    world: &World,
    effect_ref: AssetRef<ParticleEffect>,
) -> Option<Arc<ParticleEffect>> {
    if effect_ref.is_nil() {
        return None;
    }
    let id = effect_ref.id();
    let server = world.get_resource::<AssetServer>()?;
    let handle = server
        .get_handle::<ParticleEffect>(id)
        .or_else(|| server.has_catalog_entry(id).then(|| server.load(id)))?;
    handle.get()
}

/// The particle texture an effect *reference* authored, resolved through the
/// same canonical asset handle as [`try_resolve_effect_ref`] but without cloning the
/// whole effect. `None` when the reference is nil, the effect has not resolved
/// yet, or it authored no texture — all of which mean "draw the default white".
/// Used by the texture upload prep and by the GPU indirect draw, which has no
/// per-emitter CPU prep to piggyback on.
pub(crate) fn resolve_effect_texture(world: &World, effect_ref: AssetRef<ParticleEffect>) -> Option<AssetId> {
    if effect_ref.is_nil() {
        return None;
    }
    let server = world.get_resource::<AssetServer>()?;
    let id = effect_ref.id();
    let handle = server
        .get_handle::<ParticleEffect>(id)
        .or_else(|| server.has_catalog_entry(id).then(|| server.load(id)))?;
    let effect = handle.get()?;
    effect_texture(&effect)
}

// ---------------------------------------------------------------------------
// Prepare systems (lazy init + per-frame uploads)
// ---------------------------------------------------------------------------

/// Selected color/depth/sample formats for the billboard pipeline. The color
/// format follows the configured [`VfxBillboardTarget`] (default: the swapchain
/// graph output) via [`billboard_color_format`], so the cached pipeline matches
/// whatever attachment the pass writes. Depth format follows the settings;
/// intermediate targets retain scene MSAA while the frame is single-sampled.
pub(super) fn target_formats(world: &World) -> (acacia_rhi::TextureFormat, acacia_rhi::TextureFormat, u32) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = world
        .get_resource::<VfxBillboardTarget>()
        .map(|t| t.target.clone())
        .unwrap_or_else(|| VFX_COLOR_TARGET.into());
    (
        billboard_color_format(world, &target),
        settings.depth_format,
        if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
            1
        } else {
            settings.sample_count()
        },
    )
}
