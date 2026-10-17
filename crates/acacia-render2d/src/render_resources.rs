//! `SpriteRenderResources` — cached GPU pipeline + bind group layouts +
//! shared unit quad VBO/IBO, created once per device.
//!
//! Bootstrapped lazily by `prepare_sprite_render_resources_system` during
//! `Phase::PreRender`. When the system runs without `GpuDevice` present
//! (e.g. headless tests that don't init the GPU) it's a silent no-op, so
//! `RenderPlugin2D` is safe to bundle into every render2d build.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;

use acacia_app::App;
use acacia_ecs::Resource;
use acacia_gpu::{GpuDevice, GpuError, TextureHandle, TextureStore};
#[cfg(feature = "lighting-2d")]
use acacia_gpu::{TextureDescriptor, TextureDimension};
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{FrameTarget, FRAME_TARGET_GRAPH_OUTPUT};
use acacia_render::{PipelineSlot, RenderPipeline};
use acacia_shader::{ShaderError, ShaderLibrary, ShaderVariantCache};
use bytemuck::cast_slice;

use crate::pipeline::{
    atlas_bind_group_layout, compile_sprite_shader, create_sprite_fill_pipeline,
    create_sprite_pipeline, view_bind_group_layout, SpritePipelineDescriptor, UNIT_QUAD_INDICES,
    UNIT_QUAD_VERTICES,
};
#[cfg(feature = "lighting-2d")]
use crate::pipeline::{compile_sprite_lit_shader, normal_bind_group_layout};
use crate::render_feature::SPRITE_COLOR_TARGET;
use crate::sprite_asset::AlphaMode;

/// GPU resources shared across all sprite draws this frame. Cached once at
/// startup (or first frame the GPU is available); reused every frame.
pub struct SpriteRenderResources {
    pub shader_premul: acacia_gpu::api::ShaderModule,
    pub shader_straight: acacia_gpu::api::ShaderModule,
    #[cfg(feature = "lighting-2d")]
    pub shader_premul_lit: acacia_gpu::api::ShaderModule,
    #[cfg(feature = "lighting-2d")]
    pub shader_straight_lit: acacia_gpu::api::ShaderModule,
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    #[cfg(feature = "lighting-2d")]
    pub normal_bgl: acacia_gpu::api::BindGroupLayout,
    pipeline_premul: acacia_gpu::api::RenderPipeline,
    pipeline_straight: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    pipeline_premul_lit: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    pipeline_straight_lit: acacia_gpu::api::RenderPipeline,
    fill_pipeline: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    fill_pipeline_lit: acacia_gpu::api::RenderPipeline,
    /// Unit quad vertex buffer (slot 0). 4 `SpriteQuadVertex`s.
    pub quad_vertex_buffer: acacia_gpu::api::Buffer,
    /// Unit quad index buffer. 6 `u16`s.
    pub quad_index_buffer: acacia_gpu::api::Buffer,
    /// Shared sampler bound at group 1 binding 1 of every atlas bind group.
    /// Linear filtering; per-atlas filter mode selection lands later.
    pub sampler: acacia_gpu::api::Sampler,
    /// Color format the pipelines were built against. Stored so callers can
    /// detect (and refuse) target-format mismatches at render time.
    pub color_format: acacia_gpu::api::TextureFormat,
    /// MSAA sample count the pipelines were built against.
    pub sample_count: u32,
    #[cfg(feature = "lighting-2d")]
    pub default_normal_texture: TextureHandle,
    atlas_bind_groups: Mutex<HashMap<TextureHandle, acacia_gpu::api::BindGroup>>,
    #[cfg(feature = "lighting-2d")]
    normal_bind_groups: Mutex<HashMap<TextureHandle, acacia_gpu::api::BindGroup>>,
}

impl Resource for SpriteRenderResources {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for SpriteRenderResources {}

#[cfg(target_arch = "wasm32")]
unsafe impl Sync for SpriteRenderResources {}

impl SpriteRenderResources {
    /// Build resources for one output color format and register the neutral
    /// normal-map texture in the supplied texture store.
    ///
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
        color_format: acacia_gpu::api::TextureFormat,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        Self::build_inner(gpu, shaders, settings, color_format, textures)
    }

    fn build_inner(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        settings: &RenderTargetSettings,
        color_format: acacia_gpu::api::TextureFormat,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        #[cfg(not(feature = "lighting-2d"))]
        let _ = textures;
        let shader_premul =
            compile_sprite_shader(gpu, shaders, color_format, AlphaMode::Premultiplied)?;
        let shader_straight =
            compile_sprite_shader(gpu, shaders, color_format, AlphaMode::Straight)?;
        #[cfg(feature = "lighting-2d")]
        let shader_premul_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, AlphaMode::Premultiplied)?;
        #[cfg(feature = "lighting-2d")]
        let shader_straight_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, AlphaMode::Straight)?;
        let view_bgl = view_bind_group_layout(gpu)?;
        let atlas_bgl = atlas_bind_group_layout(gpu)?;
        #[cfg(feature = "lighting-2d")]
        let normal_bgl = normal_bind_group_layout(gpu)?;
        let sample_count = settings.sample_count();

        let pipeline_premul = create_sprite_pipeline(
            gpu,
            &shader_premul,
            &view_bgl,
            &atlas_bgl,
            None,
            SpritePipelineDescriptor {
                color_format,
                sample_count,
                alpha_mode: AlphaMode::Premultiplied,
                lit: false,
            },
        )?;
        let pipeline_straight = create_sprite_pipeline(
            gpu,
            &shader_straight,
            &view_bgl,
            &atlas_bgl,
            None,
            SpritePipelineDescriptor {
                color_format,
                sample_count,
                alpha_mode: AlphaMode::Straight,
                lit: false,
            },
        )?;
        #[cfg(feature = "lighting-2d")]
        let pipeline_premul_lit = create_sprite_pipeline(
            gpu,
            &shader_premul_lit,
            &view_bgl,
            &atlas_bgl,
            Some(&normal_bgl),
            SpritePipelineDescriptor {
                color_format,
                sample_count,
                alpha_mode: AlphaMode::Premultiplied,
                lit: true,
            },
        )?;
        #[cfg(feature = "lighting-2d")]
        let pipeline_straight_lit = create_sprite_pipeline(
            gpu,
            &shader_straight_lit,
            &view_bgl,
            &atlas_bgl,
            Some(&normal_bgl),
            SpritePipelineDescriptor {
                color_format,
                sample_count,
                alpha_mode: AlphaMode::Straight,
                lit: true,
            },
        )?;
        let fill_pipeline =
            create_sprite_fill_pipeline(gpu, &shader_premul, color_format, sample_count, false)?;
        #[cfg(feature = "lighting-2d")]
        let fill_pipeline_lit =
            create_sprite_fill_pipeline(gpu, &shader_premul_lit, color_format, sample_count, true)?;

        let quad_vertex_buffer =
            gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
                label: Some("acacia.render2d.unit_quad_vb"),
                contents: cast_slice(&UNIT_QUAD_VERTICES),
                usage: acacia_gpu::api::BufferUsages::VERTEX,
            })?;
        let quad_index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.render2d.unit_quad_ib"),
            contents: cast_slice(&UNIT_QUAD_INDICES),
            usage: acacia_gpu::api::BufferUsages::INDEX,
        })?;

        let sampler = gpu.create_sampler(&acacia_gpu::api::SamplerDescriptor {
            label: Some("acacia.render2d.sampler"),
            mag_filter: acacia_gpu::api::FilterMode::Nearest,
            min_filter: acacia_gpu::api::FilterMode::Nearest,
            mipmap_filter: acacia_gpu::api::MipmapFilterMode::Nearest,
            ..Default::default()
        })?;

        #[cfg(feature = "lighting-2d")]
        let default_normal_texture = create_default_normal_texture(gpu, textures)?;

        Ok(Self {
            shader_premul,
            shader_straight,
            #[cfg(feature = "lighting-2d")]
            shader_premul_lit,
            #[cfg(feature = "lighting-2d")]
            shader_straight_lit,
            view_bgl,
            atlas_bgl,
            #[cfg(feature = "lighting-2d")]
            normal_bgl,
            pipeline_premul,
            pipeline_straight,
            #[cfg(feature = "lighting-2d")]
            pipeline_premul_lit,
            #[cfg(feature = "lighting-2d")]
            pipeline_straight_lit,
            fill_pipeline,
            #[cfg(feature = "lighting-2d")]
            fill_pipeline_lit,
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            color_format,
            sample_count,
            #[cfg(feature = "lighting-2d")]
            default_normal_texture,
            atlas_bind_groups: Mutex::new(HashMap::new()),
            #[cfg(feature = "lighting-2d")]
            normal_bind_groups: Mutex::new(HashMap::new()),
        })
    }

    pub fn atlas_bind_group(
        &self,
        gpu: &GpuDevice,
        atlas_texture: TextureHandle,
        atlas_view: &acacia_gpu::api::TextureView,
    ) -> Result<acacia_gpu::api::BindGroup, GpuError> {
        let mut cache = self
            .atlas_bind_groups
            .lock()
            .expect("sprite atlas bind-group cache poisoned");
        if let Some(bind_group) = cache.get(&atlas_texture) {
            return Ok(bind_group.clone());
        }
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.render2d.atlas_bg"),
            layout: &self.atlas_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(atlas_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&self.sampler),
                },
            ],
        })?;
        cache.insert(atlas_texture, bind_group.clone());
        Ok(bind_group)
    }

    #[cfg(feature = "lighting-2d")]
    pub fn normal_bind_group(
        &self,
        gpu: &GpuDevice,
        normal_texture: TextureHandle,
        normal_view: &acacia_gpu::api::TextureView,
    ) -> Result<acacia_gpu::api::BindGroup, GpuError> {
        let mut cache = self
            .normal_bind_groups
            .lock()
            .expect("sprite normal bind-group cache poisoned");
        if let Some(bind_group) = cache.get(&normal_texture) {
            return Ok(bind_group.clone());
        }
        let bind_group = gpu.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
            label: Some("acacia.render2d.normal_bg"),
            layout: &self.normal_bgl,
            entries: &[
                acacia_gpu::api::BindGroupEntry {
                    binding: 0,
                    resource: acacia_gpu::api::BindingResource::TextureView(normal_view),
                },
                acacia_gpu::api::BindGroupEntry {
                    binding: 1,
                    resource: acacia_gpu::api::BindingResource::Sampler(&self.sampler),
                },
            ],
        })?;
        cache.insert(normal_texture, bind_group.clone());
        Ok(bind_group)
    }

    /// Pick the render pipeline matching the atlas's alpha mode (unlit
    /// single-target variant). Used when `LightPlugin2D` is absent.
    pub fn pipeline_for(&self, alpha_mode: AlphaMode) -> &acacia_gpu::api::RenderPipeline {
        match alpha_mode {
            AlphaMode::Premultiplied => &self.pipeline_premul,
            AlphaMode::Straight => &self.pipeline_straight,
        }
    }

    /// Pick the (alpha-mode, lit?) render pipeline. The lit variants emit a
    /// second `sprite_normal` color attachment and bind a normal-map at
    /// group(2); see [`crate::pipeline::SpritePipelineDescriptor::lit`].
    pub fn pipeline_for_variant(
        &self,
        alpha_mode: AlphaMode,
        lit: bool,
    ) -> &acacia_gpu::api::RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return match alpha_mode {
                AlphaMode::Premultiplied => &self.pipeline_premul_lit,
                AlphaMode::Straight => &self.pipeline_straight_lit,
            };
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        self.pipeline_for(alpha_mode)
    }

    /// The pipeline that fills a camera's viewport with the blend constant.
    pub fn fill_pipeline(&self, lit: bool) -> &acacia_gpu::api::RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return &self.fill_pipeline_lit;
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        &self.fill_pipeline
    }

    /// True if the cached pipelines match `target_format` and the sample
    /// count in `settings`. The lazy-init system uses this to detect a
    /// stale cache after a runtime `RenderTargetSettings` change.
    pub fn matches(
        &self,
        target_format: acacia_gpu::api::TextureFormat,
        settings: &RenderTargetSettings,
    ) -> bool {
        self.color_format == target_format && self.sample_count == settings.sample_count()
    }
}

/// PreRender system: if `SpriteRenderResources` is missing or stale (the
/// cached color format or sample count no longer matches the current frame
/// target / `RenderTargetSettings`), rebuild it. Idempotent and cheap once
/// the cache is fresh — a single `matches()` check after the initial probe.
///
/// Format selection: prefers the active `FrameTarget` format (the swapchain
/// on a windowed runtime) so a 2D-only pipeline whose `RenderFeature2D`
/// writes to `"swapchain"` ends up with a pipeline matching the actual color
/// attachment. Falls back to `RenderTargetSettings.hdr_format` for headless
/// builds (tests, server, editor offscreen) where no swapchain exists yet.
pub fn prepare_sprite_render_resources_system(world: &mut acacia_ecs::world::World) {
    let Some(settings) = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
    else {
        // Without target settings we can't know the format; defer until
        // `RenderCorePlugin` (which inserts `RenderTargetSettings`) is
        // available.
        return;
    };
    let target_format = sprite_target_format(world, &settings);

    if let Some(existing) = world.get_resource::<SpriteRenderResources>() {
        if existing.matches(target_format, &settings) {
            return;
        }
    }

    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };

    let Some(mut textures) = world.remove_resource::<TextureStore>() else {
        return;
    };
    let resources = {
        let gpu = world.get_resource::<GpuDevice>().unwrap();
        SpriteRenderResources::new(&gpu, &shaders, &settings, target_format, &mut textures)
    };
    world.insert_resource(textures);
    match resources {
        Ok(resources) => world.insert_resource(resources),
        Err(error) => tracing::error!(%error, "failed to initialize sprite render resources"),
    }
}

fn sprite_target_format(
    world: &acacia_ecs::world::World,
    settings: &RenderTargetSettings,
) -> acacia_gpu::api::TextureFormat {
    if let Some(pipeline) = world.get_resource::<RenderPipeline>() {
        if let Some(feature) = pipeline
            .feature_info()
            .into_iter()
            .find(|feature| feature.id == "acacia::render2d")
        {
            if feature
                .produces
                .iter()
                .any(|slot| matches!(slot, PipelineSlot::Color(name) if name == "ldr"))
            {
                return settings.ldr_format;
            }
            if feature
                .produces
                .iter()
                .any(|slot| matches!(slot, PipelineSlot::Color(name) if name == "hdr"))
            {
                return settings.hdr_format;
            }
            if feature.produces.iter().any(
                |slot| matches!(slot, PipelineSlot::Color(name) if name == SPRITE_COLOR_TARGET),
            ) {
                return settings.hdr_format;
            }
            if feature.produces.iter().any(
                |slot| matches!(slot, PipelineSlot::Color(name) if name == FRAME_TARGET_GRAPH_OUTPUT),
            ) {
                return world
                    .get_resource::<FrameTarget>()
                    .map(|ft| ft.format)
                    .unwrap_or(settings.hdr_format);
            }
        }
    }

    world
        .get_resource::<FrameTarget>()
        .map(|ft| ft.format)
        .unwrap_or(settings.hdr_format)
}

/// Allocate a 1×1 neutral normal texture in `textures` and return its
/// handle. Texel `(128, 128, 255, 255)` decodes to tangent-space normal
/// `(0, 0, 1)` after the shader's `(c * 2 - 1)` unpack.
///
/// `Rgba8Unorm` (not sRGB): normals encode linearly. Setting the texture as
/// `Rgba8UnormSrgb` would gamma-decode the bytes and produce a non-unit
/// normal.
#[cfg(feature = "lighting-2d")]
fn create_default_normal_texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
) -> Result<TextureHandle, GpuError> {
    let handle = textures.create(
        gpu,
        &TextureDescriptor {
            label: "acacia.render2d.default_normal",
            size: acacia_gpu::api::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
            usage: acacia_gpu::api::TextureUsages::TEXTURE_BINDING
                | acacia_gpu::api::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    textures.write(
        gpu,
        handle,
        &[128u8, 128, 255, 255],
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        acacia_gpu::api::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    )?;
    Ok(handle)
}

/// Helper to register the lazy-init system. Called from `RenderPlugin2D`.
///
/// The current drawable is only available during rendering. Prepare before
/// the sprite view and frame data, not during simulation where FrameTarget
/// can be absent while a surface acquisition is pending.
pub(crate) fn register_lazy_init_system(app: &mut App) {
    app.add_exclusive_system(
        acacia_ecs::Phase::PreRender,
        prepare_sprite_render_resources_system,
    );
}

#[cfg(test)]
#[path = "tests/render_resources/mod.rs"]
mod tests;
