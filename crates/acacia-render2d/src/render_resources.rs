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
    create_sprite_pipeline, view_bind_group_layout, SpritePipelineDescriptor, SpriteTargetSpace,
    UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES,
};
#[cfg(feature = "lighting-2d")]
use crate::pipeline::{compile_sprite_lit_shader, normal_bind_group_layout};
use crate::render_feature::SPRITE_COLOR_TARGET;
use crate::sprite_asset::AlphaMode;

/// A colour format, the depth format, if any, the sample count and the light
/// of the target sprites are drawn into.
type SpritePipelineTarget = (
    acacia_gpu::api::TextureFormat,
    Option<acacia_gpu::api::TextureFormat>,
    u32,
    SpriteTargetSpace,
);

/// The sprite pipelines that draw into one colour format.
#[derive(Clone)]
pub struct SpritePipelines {
    premul: acacia_gpu::api::RenderPipeline,
    straight: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    premul_lit: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    straight_lit: acacia_gpu::api::RenderPipeline,
    fill: acacia_gpu::api::RenderPipeline,
    #[cfg(feature = "lighting-2d")]
    fill_lit: acacia_gpu::api::RenderPipeline,
}

#[derive(Clone, Copy)]
struct SpritePipelineLayouts<'a> {
    view: &'a acacia_gpu::api::BindGroupLayout,
    atlas: &'a acacia_gpu::api::BindGroupLayout,
    #[cfg(feature = "lighting-2d")]
    normal: &'a acacia_gpu::api::BindGroupLayout,
}

impl SpritePipelines {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        layouts: SpritePipelineLayouts<'_>,
        color_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
        depth_format: Option<acacia_gpu::api::TextureFormat>,
        space: SpriteTargetSpace,
    ) -> Result<Self, ShaderError> {
        let pipeline = |shader: &acacia_gpu::api::ShaderModule,
                        normal: Option<&acacia_gpu::api::BindGroupLayout>,
                        alpha_mode: AlphaMode,
                        lit: bool| {
            create_sprite_pipeline(
                gpu,
                shader,
                layouts.view,
                layouts.atlas,
                normal,
                SpritePipelineDescriptor {
                    color_format,
                    sample_count,
                    depth_format,
                    alpha_mode,
                    lit,
                },
            )
        };
        let shader_premul =
            compile_sprite_shader(gpu, shaders, color_format, AlphaMode::Premultiplied, space)?;
        let shader_straight =
            compile_sprite_shader(gpu, shaders, color_format, AlphaMode::Straight, space)?;
        #[cfg(feature = "lighting-2d")]
        let shader_premul_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, AlphaMode::Premultiplied)?;
        #[cfg(feature = "lighting-2d")]
        let shader_straight_lit =
            compile_sprite_lit_shader(gpu, shaders, color_format, AlphaMode::Straight)?;
        Ok(Self {
            premul: pipeline(&shader_premul, None, AlphaMode::Premultiplied, false)?,
            straight: pipeline(&shader_straight, None, AlphaMode::Straight, false)?,
            #[cfg(feature = "lighting-2d")]
            premul_lit: pipeline(
                &shader_premul_lit,
                Some(layouts.normal),
                AlphaMode::Premultiplied,
                true,
            )?,
            #[cfg(feature = "lighting-2d")]
            straight_lit: pipeline(
                &shader_straight_lit,
                Some(layouts.normal),
                AlphaMode::Straight,
                true,
            )?,
            fill: create_sprite_fill_pipeline(
                gpu,
                &shader_premul,
                color_format,
                sample_count,
                depth_format,
                false,
            )?,
            #[cfg(feature = "lighting-2d")]
            fill_lit: create_sprite_fill_pipeline(
                gpu,
                &shader_premul_lit,
                color_format,
                sample_count,
                depth_format,
                true,
            )?,
        })
    }

    /// Pick the (alpha-mode, lit?) render pipeline. The lit variants emit a
    /// second `sprite_normal` color attachment and bind a normal-map at
    /// group(2); see [`crate::pipeline::SpritePipelineDescriptor::lit`].
    pub fn sprite(&self, alpha_mode: AlphaMode, lit: bool) -> &acacia_gpu::api::RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return match alpha_mode {
                AlphaMode::Premultiplied => &self.premul_lit,
                AlphaMode::Straight => &self.straight_lit,
            };
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        match alpha_mode {
            AlphaMode::Premultiplied => &self.premul,
            AlphaMode::Straight => &self.straight,
        }
    }

    /// The pipeline that fills a camera's viewport with the blend constant.
    pub fn fill(&self, lit: bool) -> &acacia_gpu::api::RenderPipeline {
        #[cfg(feature = "lighting-2d")]
        if lit {
            return &self.fill_lit;
        }
        #[cfg(not(feature = "lighting-2d"))]
        assert!(
            !lit,
            "lit sprite pipeline requires the acacia-light2d package"
        );
        &self.fill
    }
}

/// GPU resources shared across all sprite draws this frame. Cached once at
/// startup (or first frame the GPU is available); reused every frame.
pub struct SpriteRenderResources {
    pub view_bgl: acacia_gpu::api::BindGroupLayout,
    pub atlas_bgl: acacia_gpu::api::BindGroupLayout,
    #[cfg(feature = "lighting-2d")]
    pub normal_bgl: acacia_gpu::api::BindGroupLayout,
    /// The pipelines for a single-sampled [`Self::color_format`] target with
    /// no depth.
    pipelines: SpritePipelines,
    /// Pipelines for the other targets cameras render into, by colour and
    /// depth format and sample count, built on first use. `None` keeps
    /// targets they failed to build for.
    other_targets: Mutex<HashMap<SpritePipelineTarget, Option<SpritePipelines>>>,
    /// Unit quad vertex buffer (slot 0). 4 `SpriteQuadVertex`s.
    pub quad_vertex_buffer: acacia_gpu::api::Buffer,
    /// Unit quad index buffer. 6 `u16`s.
    pub quad_index_buffer: acacia_gpu::api::Buffer,
    /// Shared sampler bound at group 1 binding 1 of every atlas bind group.
    /// Linear filtering; per-atlas filter mode selection lands later.
    pub sampler: acacia_gpu::api::Sampler,
    /// Color format the frame's pipelines were built against. The lazy-init
    /// system rebuilds the resources when the frame target's format changes.
    pub color_format: acacia_gpu::api::TextureFormat,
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
        color_format: acacia_gpu::api::TextureFormat,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        Self::build_inner(gpu, shaders, color_format, textures)
    }

    fn build_inner(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        color_format: acacia_gpu::api::TextureFormat,
        textures: &mut TextureStore,
    ) -> Result<Self, ShaderError> {
        #[cfg(not(feature = "lighting-2d"))]
        let _ = textures;
        let view_bgl = view_bind_group_layout(gpu)?;
        let atlas_bgl = atlas_bind_group_layout(gpu)?;
        #[cfg(feature = "lighting-2d")]
        let normal_bgl = normal_bind_group_layout(gpu)?;
        let pipelines = SpritePipelines::new(
            gpu,
            shaders,
            SpritePipelineLayouts {
                view: &view_bgl,
                atlas: &atlas_bgl,
                #[cfg(feature = "lighting-2d")]
                normal: &normal_bgl,
            },
            color_format,
            1,
            None,
            SpriteTargetSpace::Display,
        )?;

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
            view_bgl,
            atlas_bgl,
            #[cfg(feature = "lighting-2d")]
            normal_bgl,
            pipelines,
            other_targets: Mutex::new(HashMap::new()),
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            color_format,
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

    /// The pipelines that draw into a `color_format` target of
    /// `sample_count` samples holding `space`'s light, tested against a
    /// `depth_format` depth when one is given. Those for other targets than a
    /// single-sampled display [`Self::color_format`] with no depth, such as a
    /// camera's target texture or a multisampled 3D colour, are built from
    /// `shaders` on first use; `None` when they cannot be built.
    pub fn pipelines(
        &self,
        gpu: &GpuDevice,
        shaders: Option<&ShaderLibrary>,
        color_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
        depth_format: Option<acacia_gpu::api::TextureFormat>,
        space: SpriteTargetSpace,
    ) -> Option<SpritePipelines> {
        let target = (color_format, depth_format, sample_count, space);
        if target == (self.color_format, None, 1, SpriteTargetSpace::Display) {
            return Some(self.pipelines.clone());
        }
        let mut targets = self
            .other_targets
            .lock()
            .expect("sprite pipeline cache poisoned");
        if let Some(pipelines) = targets.get(&target) {
            return pipelines.clone();
        }
        let layouts = SpritePipelineLayouts {
            view: &self.view_bgl,
            atlas: &self.atlas_bgl,
            #[cfg(feature = "lighting-2d")]
            normal: &self.normal_bgl,
        };
        let pipelines = SpritePipelines::new(
            gpu,
            shaders?,
            layouts,
            color_format,
            sample_count,
            depth_format,
            space,
        )
        .inspect_err(|error| {
            tracing::error!(
                %error,
                ?color_format,
                sample_count,
                "failed to build sprite pipelines"
            );
        })
        .ok();
        targets.insert(target, pipelines.clone());
        pipelines
    }

    /// True if the cached pipelines match `target_format`. The lazy-init
    /// system uses this to detect a stale cache after the frame target's
    /// format changed.
    pub fn matches(&self, target_format: acacia_gpu::api::TextureFormat) -> bool {
        self.color_format == target_format
    }
}

/// PreRender system: if `SpriteRenderResources` is missing or stale (the
/// cached color format no longer matches the current frame target /
/// `RenderTargetSettings`), rebuild it. Idempotent and cheap once the cache
/// is fresh — a single `matches()` check after the initial probe.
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
        if existing.matches(target_format) {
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
        SpriteRenderResources::new(&gpu, &shaders, target_format, &mut textures)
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
