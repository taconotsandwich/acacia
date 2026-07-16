//! CPU particle billboard rendering.
//!
//! This module mirrors `acacia-render2d`'s instanced renderer
//! (`render_feature.rs` + `render_resources.rs` + `view_uniform.rs` +
//! `pipeline.rs`) as closely as possible — correctness-by-imitation. The
//! proven shape is:
//!
//! * Cached GPU resources ([`VfxRenderResources`]) — pipeline, bind-group
//!   layouts, the shared unit quad VBO/IBO, a default 1x1 white texture, and a
//!   per-emitter instance-buffer cache — built once per device and reused
//!   every frame (`queue.write_buffer`).
//! * A per-frame view uniform ([`VfxViewBuffer`]) holding the active 3D
//!   camera's view-projection plus its world-space `right`/`up` basis (for the
//!   billboard expansion in the shader).
//! * A per-frame prep system that, for every CPU emitter that is playing/paused
//!   with live particles, builds a sorted [`ParticleInstance3D`] list and
//!   uploads it into that emitter's cached GPU buffer.
//! * [`VfxBillboardFeature`] — a [`RenderFeature`] that adds the
//!   `vfx_billboard` pass (alpha-blended, writes a configurable color target —
//!   the swapchain graph output by default, or the `"hdr"` chain via
//!   `with_target` — reads depth) and issues one instanced `draw_indexed` per
//!   emitter.
//!
//! These lazy-init / prep systems are registered by `VfxRenderPlugin`
//! (`plugin.rs`), exactly like `SpriteRenderPlugin` registers the sprite
//! equivalents. The systems are silent no-ops without a `GpuDevice`, so the
//! plugin is safe to bundle into headless / server builds.
//!
//! ## Render modes
//!
//! * [`RenderMode::Billboard`] — fully implemented (camera-facing quad).
//! * [`RenderMode::StretchedBillboard`] — implemented via a cheap uniform
//!   stretch along the camera-up axis (the shader's `params.x`). Full
//!   per-particle velocity stretch needs a velocity vertex attribute and is a
//!   documented follow-up; until then a stretched emitter still renders
//!   (stretched billboards), it just uses a uniform factor.
//! * [`RenderMode::Mesh`] and [`RenderMode::Trail`] — fall back to the
//!   billboard path for this commit (documented). Mesh instancing and trail
//!   ribbon geometry are separate units.
//!
//! ## Soft particles
//!
//! `ParticleEffect::soft_distance` (depth fade) is a documented TODO: it needs
//! the scene depth texture plumbed in as a bound resource. The pass already
//! `read_depth`s for correct depth *testing*; the soft-fade sampling is left
//! out so this commit does not block on depth-texture binding.
//!
//! GPU rendering in this module is **compile-verified only** — it cannot be
//! visually validated in CI (no GPU). The CPU-side pieces (instance building,
//! color packing, uv rect, sort order) are unit-tested in
//! [`crate::instance`] and below.

use std::collections::{HashMap, HashSet};

use acacia_app::App;
use acacia_core::{AssetRef, ComponentTypeId, Entity, Resource};
use acacia_ecs::world::World;
#[cfg(feature = "particles2d")]
use acacia_ecs::GlobalTransform2D;
use acacia_ecs::{GlobalTransform3D, Phase};
use acacia_gpu::GpuDevice;
use acacia_loader::AssetServer;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render::{Camera3D, CurrentRenderCamera};
#[cfg(feature = "particles2d")]
use acacia_render2d::{build_view_projection, Camera2D, PixelsPerUnit, ScreenSize};
use bytemuck::{Pod, Zeroable};
#[cfg(feature = "particles2d")]
use glam::Vec2;
use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::effect::{ParticleEffect, RenderMode};
#[cfg(feature = "particles2d")]
use crate::emitter::ParticleEmitter2D;
use crate::emitter::{EmitterState, ParticleBackend, ParticleEmitter};
use crate::instance::{self, ParticleInstance3D};

/// Default graph color target name for the billboard pass: the always-imported
/// graph output (the swapchain). A pure-2D pipeline (`Plugins2D`) has no
/// `acacia-material` tonemap/composite stage, so there is nothing to read an
/// orphan `"hdr"` texture back to the screen — the billboard pass must write
/// the same presentable target the sprite/tilemap passes do, or particles are
/// never visible. 3D/HDR pipelines opt into the HDR chain via
/// [`VfxBillboardFeature::with_target`]`(`[`VFX_HDR_COLOR_TARGET`]`)`.
pub const VFX_COLOR_TARGET: &str = acacia_render::FRAME_TARGET_GRAPH_OUTPUT;

/// The 3D HDR color target produced/consumed by `acacia-material`'s forward +
/// tonemap chain. Pass to [`VfxBillboardFeature::with_target`] when the
/// billboard pass should composite into the HDR scene (particles drawn after
/// opaque geometry, before tonemap) rather than directly to the swapchain.
pub const VFX_HDR_COLOR_TARGET: &str = "hdr";

/// Graph depth target the billboard pass depth-tests against. Matches the
/// shared `"depth"` resource the 3D geometry passes write.
pub const VFX_DEPTH_TARGET: &str = "depth";

/// Resource recording the graph color target the [`VfxBillboardFeature`] writes
/// this frame, so the cached-resource lazy-init builds the billboard pipeline
/// with the *matching* color format. The pipeline's color-target format must
/// equal the pass attachment's format or wgpu rejects the draw; the feature and
/// the lazy-init must therefore agree on the target. `VfxRenderPlugin` inserts
/// this alongside the feature (both default to the swapchain output).
#[derive(Clone, Debug)]
pub struct VfxBillboardTarget {
    /// Graph resource name the billboard color attachment writes into.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for VfxBillboardTarget {
    fn default() -> Self {
        Self {
            target: VFX_COLOR_TARGET.into(),
        }
    }
}

impl VfxBillboardTarget {
    /// Record `target` as the billboard color target.
    pub fn new(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }
}

impl Resource for VfxBillboardTarget {}

/// Color format for the billboard pipeline / pass given the configured color
/// `target`. When the target is the graph output (swapchain) the format is the
/// active [`FrameTarget`](acacia_render::FrameTarget)'s presentable format
/// (falling back to `hdr_format` in headless builds with no swapchain yet);
/// any other target (e.g. [`VFX_HDR_COLOR_TARGET`]) is an offscreen HDR
/// attachment and uses `hdr_format`. Mirrors the format selection in
/// `acacia_render2d`'s render feature + lazy-init so the cached pipeline always
/// matches the attachment it draws into.
pub(crate) fn billboard_color_format(world: &World, target: &str) -> wgpu::TextureFormat {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|ft| ft.format)
            .unwrap_or(settings.hdr_format)
    } else {
        settings.hdr_format
    }
}

// ---------------------------------------------------------------------------
// View uniform (GPU layout)
// ---------------------------------------------------------------------------

/// GPU view uniform: the active camera's view-projection plus its world-space
/// basis vectors (for billboard expansion) and a small params vector.
///
/// Layout must match `struct ViewUniform` in `shaders/vfx/billboard.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VfxViewUniform {
    /// Column-major view-projection matrix.
    pub view_projection: [[f32; 4]; 4],
    /// Camera3D world-space right vector (`.xyz`; `.w` padding).
    pub camera_right: [f32; 4],
    /// Camera3D world-space up vector (`.xyz`; `.w` padding).
    pub camera_up: [f32; 4],
    /// `x` = stretch factor for StretchedBillboard (0 = plain billboard).
    /// `y`/`z`/`w` reserved.
    pub params: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<VfxViewUniform>() == 64 + 16 + 16 + 16,
    "VfxViewUniform layout must match the WGSL ViewUniform"
);

// ---------------------------------------------------------------------------
// Unit quad
// ---------------------------------------------------------------------------

/// One vertex of the shared unit quad. Slot-0 input for the shader:
/// `@location(0) corner: vec2<f32>, @location(1) uv: vec2<f32>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VfxQuadVertex {
    pub corner: [f32; 2],
    pub uv: [f32; 2],
}

/// The four corners of the unit quad in `[0, 1]²` with matching UVs. The
/// shader re-centers each corner to `[-0.5, 0.5]` so the billboard is centered
/// on the particle.
pub const UNIT_QUAD_VERTICES: [VfxQuadVertex; 4] = [
    VfxQuadVertex {
        corner: [0.0, 0.0],
        uv: [0.0, 0.0],
    },
    VfxQuadVertex {
        corner: [1.0, 0.0],
        uv: [1.0, 0.0],
    },
    VfxQuadVertex {
        corner: [1.0, 1.0],
        uv: [1.0, 1.0],
    },
    VfxQuadVertex {
        corner: [0.0, 1.0],
        uv: [0.0, 1.0],
    },
];

/// Six indices for two triangles covering the unit quad.
pub const UNIT_QUAD_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];

pub(crate) fn quad_vertex_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
    const ATTRS: &[wgpu::VertexAttribute] = &[
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 8,
            shader_location: 1,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<VfxQuadVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

// ---------------------------------------------------------------------------
// Pipeline construction
// ---------------------------------------------------------------------------

/// Billboard shader source, embedded at compile time so the pipeline builds
/// without filesystem access (works in headless tests / downstream consumers).
pub const BILLBOARD_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/billboard.wgsl"));

fn compile_billboard_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("acacia.particles.billboard.shader"),
        source: wgpu::ShaderSource::Wgsl(BILLBOARD_SHADER_SRC.into()),
    })
}

fn view_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.view_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn texture_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.texture_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// Alpha-blend state for particles. Straight (non-premultiplied) alpha:
/// `(SrcAlpha, OneMinusSrcAlpha)`, the standard transparent blend. The shader
/// emits straight RGB + alpha. (Additive blending is a follow-up driven by the
/// effect's blend mode; this commit uses the alpha-over default, which is
/// correct for the common case and matches sprite's straight-alpha path.)
fn particle_blend_state() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn create_billboard_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    view_bgl: &wgpu::BindGroupLayout,
    texture_bgl: &wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    sample_count: u32,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("acacia.particles.billboard.pipeline_layout"),
        bind_group_layouts: &[view_bgl, texture_bgl],
        immediate_size: 0,
    });

    let vertex_layouts = [
        quad_vertex_buffer_layout(),
        instance::vertex_buffer_layout(),
    ];

    let color_target = wgpu::ColorTargetState {
        format: color_format,
        blend: Some(particle_blend_state()),
        write_mask: wgpu::ColorWrites::ALL,
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("acacia.particles.billboard.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_layouts,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(color_target)],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..wgpu::PrimitiveState::default()
        },
        // Depth-test against the scene depth but do NOT write depth:
        // transparent particles must not occlude each other or later
        // transparent draws. Mirrors a standard transparent pass.
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

// ---------------------------------------------------------------------------
// Cached GPU resources
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum VfxEmitterView {
    ThreeD,
    #[cfg(feature = "particles2d")]
    TwoD,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct EmitterKey {
    entity: Entity,
    view: VfxEmitterView,
}

impl EmitterKey {
    fn three_d(entity: Entity) -> Self {
        Self {
            entity,
            view: VfxEmitterView::ThreeD,
        }
    }

    #[cfg(feature = "particles2d")]
    fn two_d(entity: Entity) -> Self {
        Self {
            entity,
            view: VfxEmitterView::TwoD,
        }
    }
}

/// Per-emitter GPU instance buffer, sized to the emitter's max particles and
/// reused across frames via `queue.write_buffer`.
struct EmitterInstances {
    /// GPU vertex buffer holding `ParticleInstance3D`s at slot 1.
    buffer: wgpu::Buffer,
    /// Capacity in instances (= the emitter's `max_particles` at creation).
    capacity: u32,
    /// Live instance count uploaded this frame (the draw range).
    count: u32,
}

/// Cached GPU resources shared across all particle draws. Created once at
/// startup (or the first frame the GPU is available) and reused every frame.
pub struct VfxRenderResources {
    /// Compiled billboard shader module (kept alive for the pipeline).
    pub shader: wgpu::ShaderModule,
    /// Group-0 (view uniform) bind group layout. Reused by [`VfxViewBuffer`].
    pub view_bgl: wgpu::BindGroupLayout,
    /// Group-1 (texture + sampler) bind group layout. Reused when per-emitter
    /// texture bind groups land (texture resolution is a follow-up).
    pub texture_bgl: wgpu::BindGroupLayout,
    /// The billboard render pipeline.
    pub pipeline: wgpu::RenderPipeline,
    /// Unit quad vertex buffer (slot 0).
    pub quad_vertex_buffer: wgpu::Buffer,
    /// Unit quad index buffer (6 u16).
    pub quad_index_buffer: wgpu::Buffer,
    /// Shared sampler bound at group 1 binding 1.
    pub sampler: wgpu::Sampler,
    /// Default 1x1 white texture view used when an emitter has no resolved
    /// texture. Kept inline (not in a `TextureStore`) so the bind group can be
    /// built without threading the store through the render feature. Owned here
    /// to keep the view alive for `default_texture_bind_group`.
    pub default_texture_view: wgpu::TextureView,
    /// Bind group for the default white texture + sampler (group 1).
    pub default_texture_bind_group: wgpu::BindGroup,
    /// Per-emitter instance buffers, keyed by entity and view dimension. Grown on demand.
    emitter_instances: HashMap<EmitterKey, EmitterInstances>,
    /// Color format the pipeline was built against.
    color_format: wgpu::TextureFormat,
    /// Depth format the pipeline was built against.
    depth_format: wgpu::TextureFormat,
    /// MSAA sample count the pipeline was built against.
    sample_count: u32,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for VfxRenderResources {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for VfxRenderResources {}

impl Resource for VfxRenderResources {}

impl VfxRenderResources {
    /// Build the cached resources against the given formats / sample count.
    pub fn new(
        gpu: &GpuDevice,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let device = gpu.device();
        let shader = compile_billboard_shader(device);
        let view_bgl = view_bind_group_layout(device);
        let texture_bgl = texture_bind_group_layout(device);
        let pipeline = create_billboard_pipeline(
            device,
            &shader,
            &view_bgl,
            &texture_bgl,
            color_format,
            depth_format,
            sample_count,
        );

        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.particles.unit_quad_ib"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("acacia.particles.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let (default_texture_view, default_texture_bind_group) =
            create_default_white_texture(device, gpu.queue(), &texture_bgl, &sampler);

        Self {
            shader,
            view_bgl,
            texture_bgl,
            pipeline,
            quad_vertex_buffer,
            quad_index_buffer,
            sampler,
            default_texture_view,
            default_texture_bind_group,
            emitter_instances: HashMap::new(),
            color_format,
            depth_format,
            sample_count,
        }
    }

    /// True if the cached pipeline still matches the requested formats /
    /// sample count. The lazy-init system rebuilds when this is false.
    pub fn matches(
        &self,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }

    /// Ensure a per-emitter instance buffer of at least `capacity` exists for
    /// `key`, (re)allocating if absent or too small. Returns a mutable
    /// reference to the entry.
    fn ensure_emitter_buffer(
        &mut self,
        device: &wgpu::Device,
        key: EmitterKey,
        capacity: u32,
    ) -> &mut EmitterInstances {
        let cap = capacity.max(1);
        let needs_new = match self.emitter_instances.get(&key) {
            Some(existing) => existing.capacity < cap,
            None => true,
        };
        if needs_new {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("acacia.particles.instance_buffer"),
                size: cap as u64 * std::mem::size_of::<ParticleInstance3D>() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.emitter_instances.insert(
                key,
                EmitterInstances {
                    buffer,
                    capacity: cap,
                    count: 0,
                },
            );
        }
        self.emitter_instances
            .get_mut(&key)
            .expect("entry just inserted/confirmed")
    }

    /// Reconcile cached per-emitter draw counts at the end of a prep frame so
    /// the draw loop never replays a stale instance buffer (ghost particles).
    ///
    /// * `live` — emitters that uploaded instances this frame (playing/paused,
    ///   with particles). Their `count` was just written and is kept as-is.
    /// * `existing` — emitters whose `ParticleEmitter` still exists in the
    ///   world this frame (any state).
    ///
    /// A cached entry **not** in `live` has its draw count zeroed: the emitter
    /// stopped or drained to zero particles, so nothing should be drawn for it,
    /// but its buffer is retained for cheap reuse if it plays again. A cached
    /// entry **not** in `existing` is dropped entirely: its entity despawned or
    /// lost its emitter component, so the buffer would otherwise leak forever.
    fn reconcile_draw_counts(
        &mut self,
        live: &HashSet<EmitterKey>,
        existing: &HashSet<EmitterKey>,
    ) {
        // Drop buffers for emitters that no longer exist (despawned / removed).
        self.emitter_instances
            .retain(|key, _| keep_cache_entry(*key, existing));
        // Zero the draw count for surviving emitters that produced no instances
        // this frame (stopped or drained) so the draw loop skips them.
        for (key, entry) in self.emitter_instances.iter_mut() {
            entry.count = reconciled_draw_count(*key, entry.count, live);
        }
    }
}

/// Whether a cached emitter entry should be retained: keep it iff its emitter
/// still exists in the world. Despawned / component-removed emitters are
/// dropped so their GPU buffers do not leak. Factored out (pure, no GPU) so the
/// reconcile decision is unit-testable without a device.
fn keep_cache_entry(key: EmitterKey, existing: &HashSet<EmitterKey>) -> bool {
    existing.contains(&key)
}

/// The draw count a surviving cached entry should carry after reconcile: its
/// freshly-uploaded `current` count if the emitter produced instances this
/// frame (`live`), otherwise `0` so the draw loop skips its stale buffer.
/// Factored out (pure, no GPU) so the reconcile decision is unit-testable.
fn reconciled_draw_count(key: EmitterKey, current: u32, live: &HashSet<EmitterKey>) -> u32 {
    if live.contains(&key) {
        current
    } else {
        0
    }
}

struct VfxInstanceUpload {
    key: EmitterKey,
    max_particles: u32,
    instances: Vec<ParticleInstance3D>,
}

impl Default for VfxInstanceUpload {
    fn default() -> Self {
        Self {
            key: EmitterKey::three_d(Entity::new(0, 0)),
            max_particles: 0,
            instances: Vec::new(),
        }
    }
}

#[derive(Default)]
struct VfxInstancePrepScratch {
    uploads: Vec<VfxInstanceUpload>,
    upload_count: usize,
    existing: HashSet<EmitterKey>,
    live: HashSet<EmitterKey>,
}

impl Resource for VfxInstancePrepScratch {}

impl VfxInstancePrepScratch {
    fn begin_frame(&mut self) {
        self.upload_count = 0;
        self.existing.clear();
        self.live.clear();
        for upload in &mut self.uploads {
            upload.instances.clear();
            upload.max_particles = 0;
        }
    }

    fn next_upload(&mut self, key: EmitterKey) -> &mut VfxInstanceUpload {
        let index = self.upload_count;
        self.upload_count += 1;
        if index == self.uploads.len() {
            self.uploads.push(VfxInstanceUpload::default());
        }
        let upload = &mut self.uploads[index];
        upload.key = key;
        upload.max_particles = 0;
        upload.instances.clear();
        upload
    }

    fn active_uploads(&self) -> &[VfxInstanceUpload] {
        &self.uploads[..self.upload_count]
    }

    fn active_uploads_empty(&self) -> bool {
        self.upload_count == 0
    }
}

/// Create a 1x1 white texture + a bind group for it (the default particle
/// texture). Returns `(view, bind_group)`. The view is kept alive by being
/// owned in [`VfxRenderResources`]; the bind group references it.
///
/// `Rgba8UnormSrgb` so the sampled value decodes to linear `1.0` white — the
/// shader multiplies it by the (linear) instance color, so colored billboards
/// come out at their authored color.
fn create_default_white_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture_bgl: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> (wgpu::TextureView, wgpu::BindGroup) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("acacia.particles.default_white"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &[255u8, 255, 255, 255],
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("acacia.particles.default_white_bg"),
        layout: texture_bgl,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    (view, bind_group)
}

// ---------------------------------------------------------------------------
// View buffer (per-frame uniform + bind group)
// ---------------------------------------------------------------------------

/// GPU uniform buffers + bind groups for the active 3D and 2D cameras'
/// view-projection and basis. Created once; contents rewritten each frame.
pub struct VfxViewBuffer {
    buffer_3d: wgpu::Buffer,
    bind_group_3d: wgpu::BindGroup,
    #[cfg(feature = "particles2d")]
    buffer_2d: wgpu::Buffer,
    #[cfg(feature = "particles2d")]
    bind_group_2d: wgpu::BindGroup,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for VfxViewBuffer {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for VfxViewBuffer {}

impl Resource for VfxViewBuffer {}

impl VfxViewBuffer {
    fn new(gpu: &GpuDevice, layout: &wgpu::BindGroupLayout) -> Self {
        let buffer_3d = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.particles.view_uniform"),
            size: std::mem::size_of::<VfxViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group_3d = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.particles.view_bg"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer_3d.as_entire_binding(),
            }],
        });
        #[cfg(feature = "particles2d")]
        let buffer_2d = gpu.device().create_buffer(&wgpu::BufferDescriptor {
            label: Some("acacia.particles.view_uniform_2d"),
            size: std::mem::size_of::<VfxViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        #[cfg(feature = "particles2d")]
        let bind_group_2d = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.particles.view_bg_2d"),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer_2d.as_entire_binding(),
            }],
        });
        Self {
            buffer_3d,
            bind_group_3d,
            #[cfg(feature = "particles2d")]
            buffer_2d,
            #[cfg(feature = "particles2d")]
            bind_group_2d,
        }
    }

    /// The underlying view-uniform GPU buffer (view-projection + camera basis,
    /// rewritten each frame by [`prepare_vfx_view_uniform_system`]). Exposed so
    /// the GPU indirect particle feature
    /// ([`crate::render_gpu::VfxGpuRenderFeature`]) can bind the SAME buffer at
    /// its own `@group(0)`, guaranteeing CPU and GPU billboards share one camera
    /// basis (one buffer, written once per frame).
    pub fn buffer(&self) -> &wgpu::Buffer {
        &self.buffer_3d
    }

    /// The `@group(0)` bind group over the shared view uniform. The GPU indirect
    /// particle feature ([`crate::render_gpu::VfxGpuRenderFeature`]) binds this
    /// SAME bind group at draw time: its GPU billboard pipeline's `@group(0)`
    /// layout is byte-identical to the CPU billboard's, so the two backends share
    /// one camera buffer + bind group (written once per frame) and face the
    /// camera identically.
    pub(crate) fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group_3d
    }

    #[cfg(feature = "particles2d")]
    pub(crate) fn bind_group_2d(&self) -> &wgpu::BindGroup {
        &self.bind_group_2d
    }
}

// ---------------------------------------------------------------------------
// Camera3D selection + view uniform math
// ---------------------------------------------------------------------------

/// Pick the camera to render particles against: the `CurrentRenderCamera` if
/// the render pipeline set one, otherwise the highest-priority enabled
/// `Camera3D` with a `GlobalTransform3D`. Returns `(Camera3D, GlobalTransform3D)`.
fn active_camera(world: &World) -> Option<(Camera3D, GlobalTransform3D)> {
    // Prefer the camera the pipeline is actively rendering (set by the
    // material/render systems each frame), matching how decals resolve it.
    if let Some(entity) = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|c| c.entity)
    {
        let cam = world.get_component::<Camera3D>(entity).cloned();
        let xf = world.get_component::<GlobalTransform3D>(entity).copied();
        if let (Some(cam), Some(xf)) = (cam, xf) {
            return Some((cam, xf));
        }
    }

    // Fallback: highest-priority enabled camera (used by standalone / test
    // setups that haven't run the camera-stack systems).
    let camera_tid = ComponentTypeId::of::<Camera3D>();
    let transform_tid = ComponentTypeId::of::<GlobalTransform3D>();
    let mut best: Option<(Camera3D, GlobalTransform3D)> = None;
    for table in world.archetypes().tables_iter() {
        if !(table.has_component(camera_tid) && table.has_component(transform_tid)) {
            continue;
        }
        for &entity in table.entities() {
            let Some(cam) = world.get_component::<Camera3D>(entity).cloned() else {
                continue;
            };
            if !cam.enabled {
                continue;
            }
            let Some(xf) = world.get_component::<GlobalTransform3D>(entity).copied() else {
                continue;
            };
            if best
                .as_ref()
                .map(|(c, _)| cam.priority > c.priority)
                .unwrap_or(true)
            {
                best = Some((cam, xf));
            }
        }
    }
    best
}

/// Pick the active 2D camera using the same highest-priority rule as the sprite
/// renderer.
#[cfg(feature = "particles2d")]
fn active_camera_2d(world: &World) -> Option<(Camera2D, Vec2)> {
    let camera_tid = ComponentTypeId::of::<Camera2D>();
    let transform_tid = ComponentTypeId::of::<GlobalTransform2D>();
    let mut best: Option<(Camera2D, Vec2)> = None;
    for table in world.archetypes().tables_iter() {
        if !(table.has_component(camera_tid) && table.has_component(transform_tid)) {
            continue;
        }
        for &entity in table.entities() {
            let Some(cam) = world.get_component::<Camera2D>(entity).copied() else {
                continue;
            };
            if !cam.enabled {
                continue;
            }
            let Some(xf) = world.get_component::<GlobalTransform2D>(entity).copied() else {
                continue;
            };
            if best
                .as_ref()
                .map(|(c, _)| cam.priority > c.priority)
                .unwrap_or(true)
            {
                best = Some((cam, xf.position));
            }
        }
    }
    best
}

/// Build the [`VfxViewUniform`] for a camera. Extracts the camera's world-space
/// `right`/`up` basis from its rotation (the proven billboard basis: the quad
/// faces the camera by spanning these axes).
pub fn build_view_uniform(
    camera: &Camera3D,
    transform: &GlobalTransform3D,
    stretch: f32,
) -> VfxViewUniform {
    let vp = camera.projection_matrix() * camera.view_matrix(transform);
    let right = (transform.rotation * Vec3::X).normalize_or_zero();
    let up = (transform.rotation * Vec3::Y).normalize_or_zero();
    VfxViewUniform {
        view_projection: vp.to_cols_array_2d(),
        camera_right: [right.x, right.y, right.z, 0.0],
        camera_up: [up.x, up.y, up.z, 0.0],
        params: [stretch.max(0.0), 0.0, 0.0, 0.0],
    }
}

/// Build the VFX view uniform for the active 2D camera. 2D particles are
/// widened onto the z=0 plane, so fixed +X/+Y billboard axes match sprite
/// coordinates and the camera contributes only an orthographic VP matrix.
#[cfg(feature = "particles2d")]
pub fn build_view_uniform_2d(
    camera: &Camera2D,
    camera_pos: Vec2,
    screen: &ScreenSize,
    ppu: &PixelsPerUnit,
    stretch: f32,
) -> VfxViewUniform {
    let vp = build_view_projection(camera, camera_pos, screen, ppu);
    VfxViewUniform {
        view_projection: vp.to_cols_array_2d(),
        camera_right: [1.0, 0.0, 0.0, 0.0],
        camera_up: [0.0, 1.0, 0.0, 0.0],
        params: [stretch.max(0.0), 0.0, 0.0, 0.0],
    }
}

/// Extract the camera world-space position for back-to-front sorting.
fn camera_world_position(transform: &GlobalTransform3D) -> Vec3 {
    transform.position
}

#[cfg(feature = "particles2d")]
fn camera2d_world_position(position: Vec2) -> Vec3 {
    Vec3::new(position.x, position.y, 0.0)
}

// ---------------------------------------------------------------------------
// Effect resolution helpers
// ---------------------------------------------------------------------------

/// Resolve a [`ParticleEffect`] for an emitter's effect reference via the
/// asset server, returning a default effect if unresolved (so the emitter
/// still renders with sensible billboard defaults rather than vanishing).
fn resolve_effect_ref(world: &World, effect_ref: AssetRef<ParticleEffect>) -> ParticleEffect {
    let id = effect_ref.id();
    if !effect_ref.is_nil() {
        if let Some(server) = world.get_resource::<AssetServer>() {
            let handle = server
                .get_handle::<ParticleEffect>(id)
                .or_else(|| server.has_catalog_entry(id).then(|| server.load(id)));
            if let Some(handle) = handle {
                if let Some(effect) = handle.get() {
                    return (*effect).clone();
                }
            }
        }
    }
    ParticleEffect::default()
}

fn resolve_effect(world: &World, emitter: &ParticleEmitter) -> ParticleEffect {
    resolve_effect_ref(world, emitter.effect)
}

#[cfg(feature = "particles2d")]
fn resolve_effect_2d(world: &World, emitter: &ParticleEmitter2D) -> ParticleEffect {
    resolve_effect_ref(world, emitter.effect)
}

/// Pull the `(columns, rows)` sprite-sheet grid out of an effect's
/// `TextureSheetAnimation` modifier, if any.
fn sheet_grid(effect: &ParticleEffect) -> Option<(u32, u32)> {
    effect.modifiers.iter().find_map(|m| match m {
        crate::effect::ModifierDesc::TextureSheetAnimation { grid, .. } => Some((grid.x, grid.y)),
        _ => None,
    })
}

/// Stretch factor for the view uniform given an effect's render mode. Only
/// `StretchedBillboard` enables the (uniform) stretch; everything else uses 0.0
/// (plain billboard) — including `Mesh`/`Trail`, which fall back to billboard.
fn stretch_for_mode(mode: RenderMode) -> f32 {
    match mode {
        RenderMode::StretchedBillboard => 2.0,
        _ => 0.0,
    }
}

/// Largest [`stretch_for_mode`] across all active 3D CPU emitters this frame.
fn max_active_stretch_3d(world: &World) -> f32 {
    let emitter_tid = ComponentTypeId::of::<ParticleEmitter>();
    let mut stretch = 0.0f32;
    for table in world.archetypes().tables_iter() {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for &entity in table.entities() {
            let Some(emitter) = world.get_component::<ParticleEmitter>(entity) else {
                continue;
            };
            if emitter.backend != ParticleBackend::Cpu
                || emitter.state() == EmitterState::Stopped
                || emitter.particle_count() == 0
            {
                continue;
            }
            let effect = resolve_effect(world, emitter);
            stretch = stretch.max(stretch_for_mode(effect.render_mode));
        }
    }
    stretch
}

/// Largest [`stretch_for_mode`] across all active 2D CPU emitters this frame.
#[cfg(feature = "particles2d")]
fn max_active_stretch_2d(world: &World) -> f32 {
    let emitter_tid = ComponentTypeId::of::<ParticleEmitter2D>();
    let mut stretch = 0.0f32;
    for table in world.archetypes().tables_iter() {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for &entity in table.entities() {
            let Some(emitter) = world.get_component::<ParticleEmitter2D>(entity) else {
                continue;
            };
            if emitter.backend != ParticleBackend::Cpu
                || emitter.state() == EmitterState::Stopped
                || emitter.particle_count() == 0
            {
                continue;
            }
            let effect = resolve_effect_2d(world, emitter);
            stretch = stretch.max(stretch_for_mode(effect.render_mode));
        }
    }
    stretch
}

/// Back-to-front sort of an instance list by squared distance to the camera
/// (farthest first), for correct alpha blending. Used for `PerParticle`.
///
/// Ordering uses [`f32::total_cmp`], a *total* order over all `f32` values
/// (including NaN and signed zeros), so the comparator is always well-defined.
/// A `partial_cmp(...).unwrap_or(Equal)` comparator is non-total in the
/// presence of NaN, which scrambles the result and can even panic under some
/// `slice::sort` implementations; `total_cmp` makes the order deterministic and
/// NaN-safe. NaN distances (e.g. an emitter that produced a non-finite
/// position) sort as the largest magnitude under `total_cmp`, i.e. drawn first.
pub fn sort_back_to_front(instances: &mut [ParticleInstance3D], camera_pos: Vec3) {
    instances.sort_by(|a, b| {
        let da = dist2(a.position, camera_pos);
        let db = dist2(b.position, camera_pos);
        // Farthest first: compare db vs da using the total order on f32.
        db.total_cmp(&da)
    });
}

#[inline]
fn dist2(p: [f32; 3], c: Vec3) -> f32 {
    let dx = p[0] - c.x;
    let dy = p[1] - c.y;
    let dz = p[2] - c.z;
    dx * dx + dy * dy + dz * dz
}

// ---------------------------------------------------------------------------
// Prepare systems (lazy init + per-frame uploads)
// ---------------------------------------------------------------------------

/// Selected color/depth/sample formats for the billboard pipeline. The color
/// format follows the configured [`VfxBillboardTarget`] (default: the swapchain
/// graph output) via [`billboard_color_format`], so the cached pipeline matches
/// whatever attachment the pass writes; depth + sample count come from
/// `RenderTargetSettings` (the pass always depth-tests the shared `"depth"`).
fn target_formats(world: &World) -> (wgpu::TextureFormat, wgpu::TextureFormat, u32) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let target = world
        .get_resource::<VfxBillboardTarget>()
        .map(|t| t.target.clone())
        .unwrap_or_else(|| VFX_COLOR_TARGET.into());
    (
        billboard_color_format(world, &target),
        settings.depth_format,
        settings.valid_sample_count(),
    )
}

/// `PreRender`: build (or rebuild on format change) [`VfxRenderResources`].
/// Silent no-op without a `GpuDevice`. Runs before the view-uniform and
/// instance-upload prep systems (which depend on these resources) and before
/// the `Render` phase that executes the billboard pass.
pub fn prepare_vfx_render_resources_system(world: &mut World) {
    let (color_format, depth_format, sample_count) = target_formats(world);

    if let Some(existing) = world.get_resource::<VfxRenderResources>() {
        if existing.matches(color_format, depth_format, sample_count) {
            return;
        }
    }
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    let resources = {
        let gpu = world.get_resource::<GpuDevice>().unwrap();
        VfxRenderResources::new(gpu, color_format, depth_format, sample_count)
    };
    world.insert_resource(resources);
}

/// `PreRender`: pick the active 3D camera and write the view uniform.
/// Creates [`VfxViewBuffer`] lazily once [`VfxRenderResources`] exists. Runs
/// in `PreRender` (after `Update`-phase simulation) so the per-frame stretch
/// factor reflects this frame's live particle state.
pub fn prepare_vfx_view_uniform_system(world: &mut World) {
    if world.get_resource::<VfxViewBuffer>().is_none() {
        let Some(gpu) = world.get_resource::<GpuDevice>() else {
            return;
        };
        let Some(resources) = world.get_resource::<VfxRenderResources>() else {
            return;
        };
        let buffer = VfxViewBuffer::new(gpu, &resources.view_bgl);
        world.insert_resource(buffer);
    }

    let Some(gpu) = world.get_resource::<GpuDevice>() else {
        return;
    };
    let Some(view) = world.get_resource::<VfxViewBuffer>() else {
        return;
    };

    if let Some((camera, transform)) = active_camera(world) {
        let uniform = build_view_uniform(&camera, &transform, max_active_stretch_3d(world));
        gpu.queue()
            .write_buffer(&view.buffer_3d, 0, bytemuck::bytes_of(&uniform));
    }

    #[cfg(feature = "particles2d")]
    {
        if let Some((camera, camera_pos)) = active_camera_2d(world) {
            let screen = world
                .get_resource::<ScreenSize>()
                .copied()
                .unwrap_or_default();
            let ppu = world
                .get_resource::<PixelsPerUnit>()
                .copied()
                .unwrap_or_default();
            let uniform = build_view_uniform_2d(
                &camera,
                camera_pos,
                &screen,
                &ppu,
                max_active_stretch_2d(world),
            );
            gpu.queue()
                .write_buffer(&view.buffer_2d, 0, bytemuck::bytes_of(&uniform));
        }
    }
}

/// `PreRender`: for every CPU 3D or 2D particle emitter that is playing/paused with
/// live particles, build a (optionally sorted) instance list and upload it
/// into that emitter's cached GPU buffer.
///
/// Runs in `PreRender`, after the `Update`-phase simulation systems, so the
/// uploaded instance buffers reflect *this* frame's particle state (positions,
/// counts) rather than the previous frame's — particles spawned this frame are
/// visible the same frame instead of one frame late.
///
/// Sorting:
/// * [`crate::effect::SortMode::PerParticle`] → back-to-front by camera
///   distance (correct alpha blending).
/// * `PerEmitter` / `None` → no per-particle reorder (emitter-vs-emitter
///   ordering is a follow-up; particle insertion order is used).
pub fn prepare_vfx_instances_system(world: &mut World) {
    if world.get_resource::<VfxRenderResources>().is_none() {
        return;
    }
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }

    let camera_pos_3d = active_camera(world)
        .map(|(_, xf)| camera_world_position(&xf))
        .unwrap_or(Vec3::ZERO);
    #[cfg(feature = "particles2d")]
    let camera_pos_2d = active_camera_2d(world)
        .map(|(_, pos)| camera2d_world_position(pos))
        .unwrap_or(Vec3::ZERO);

    let mut scratch = world
        .remove_resource::<VfxInstancePrepScratch>()
        .unwrap_or_default();
    scratch.begin_frame();

    // Collect the work first (immutable world borrow), then upload (needs the
    // resources mutably + the queue). Two-phase to satisfy the borrow checker
    // and keep the world reads cheap. The scratch resource keeps the upload
    // lists and per-emitter instance vectors allocated across frames.
    // Every CPU emitter that still exists this frame (any state). Used to drop
    // cache entries for despawned / component-removed emitters so their GPU
    // buffers don't leak.
    // Emitters that produced instances this frame (the only ones that should
    // be drawn). Everything cached but absent here gets its draw count zeroed.

    let emitter_tid = ComponentTypeId::of::<ParticleEmitter>();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for &entity in table.entities() {
            let Some(emitter) = world.get_component::<ParticleEmitter>(entity) else {
                continue;
            };
            if emitter.backend != ParticleBackend::Cpu {
                continue;
            }
            let key = EmitterKey::three_d(entity);
            // The emitter exists (it's a CPU emitter we track), so it must not
            // be dropped from the cache even if it has nothing to draw.
            scratch.existing.insert(key);
            if emitter.state() == EmitterState::Stopped {
                continue;
            }
            if emitter.particle_count() == 0 {
                continue;
            }

            let effect = resolve_effect(world, emitter);
            let grid = sheet_grid(&effect);
            {
                let upload = scratch.next_upload(key);
                instance::build_instances_into(emitter.particles(), grid, &mut upload.instances);
                if matches!(effect.sorting, crate::effect::SortMode::PerParticle) {
                    sort_back_to_front(&mut upload.instances, camera_pos_3d);
                }

                // Buffer capacity tracks the emitter's max_particles (its buffer
                // capacity), so a single allocation serves the emitter's lifetime.
                upload.max_particles = emitter
                    .particles()
                    .capacity()
                    .max(emitter.max_particles)
                    .max(upload.instances.len() as u32);
            }
            scratch.live.insert(key);
        }
    }

    #[cfg(feature = "particles2d")]
    {
        let emitter2d_tid = ComponentTypeId::of::<ParticleEmitter2D>();
        for table in world.archetypes().tables_iter() {
            if !table.has_component(emitter2d_tid) {
                continue;
            }
            for &entity in table.entities() {
                let Some(emitter) = world.get_component::<ParticleEmitter2D>(entity) else {
                    continue;
                };
                if emitter.backend != ParticleBackend::Cpu {
                    continue;
                }
                let key = EmitterKey::two_d(entity);
                scratch.existing.insert(key);
                if emitter.state() == EmitterState::Stopped {
                    continue;
                }
                if emitter.particle_count() == 0 {
                    continue;
                }

                let effect = resolve_effect_2d(world, emitter);
                let grid = sheet_grid(&effect);
                {
                    let upload = scratch.next_upload(key);
                    instance::build_instances_into(
                        emitter.particles(),
                        grid,
                        &mut upload.instances,
                    );
                    if matches!(effect.sorting, crate::effect::SortMode::PerParticle) {
                        sort_back_to_front(&mut upload.instances, camera_pos_2d);
                    }

                    upload.max_particles = emitter
                        .particles()
                        .capacity()
                        .max(emitter.max_particles)
                        .max(upload.instances.len() as u32);
                }
                scratch.live.insert(key);
            }
        }
    }

    // Upload phase: take the resources out, write buffers, reconcile stale
    // draw counts, put them back. We must run even when `uploads` is empty:
    // an emitter that just stopped or drained this frame leaves a non-zero
    // cached count whose buffer the draw loop would otherwise replay forever
    // (ghost particles). Skip only when there is genuinely nothing cached and
    // nothing to upload.
    let mut resources = world
        .remove_resource::<VfxRenderResources>()
        .expect("VfxRenderResources confirmed present above");
    if scratch.active_uploads_empty() && resources.emitter_instances.is_empty() {
        world.insert_resource(resources);
        world.insert_resource(scratch);
        return;
    }
    {
        let gpu = world
            .get_resource::<GpuDevice>()
            .expect("GpuDevice confirmed present above");
        let device = gpu.device();
        let queue = gpu.queue();
        for up in scratch.active_uploads() {
            let entry = resources.ensure_emitter_buffer(device, up.key, up.max_particles);
            queue.write_buffer(&entry.buffer, 0, bytemuck::cast_slice(&up.instances));
            entry.count = up.instances.len() as u32;
        }
    }
    // Zero draw counts for stopped/drained emitters and drop entries for
    // emitters that no longer exist, so the draw loop only ever issues draws
    // for buffers uploaded this frame.
    resources.reconcile_draw_counts(&scratch.live, &scratch.existing);
    world.insert_resource(resources);
    world.insert_resource(scratch);
}

// ---------------------------------------------------------------------------
// Render feature
// ---------------------------------------------------------------------------

/// The CPU particle billboard render feature. Registered into the active
/// `RenderPipeline` by `VfxRenderPlugin`. Adds the `vfx_billboard` pass which
/// composites alpha-blended billboards into the configured color target,
/// depth-tested against the scene depth.
///
/// By default the pass writes the always-imported graph output (the swapchain,
/// [`VFX_COLOR_TARGET`]) so particles are visible in a pure-2D pipeline
/// (`Plugins2D`) that has no `acacia-material` tonemap/composite stage to read
/// an `"hdr"` texture back to the screen. Use [`Self::with_target`] with
/// [`VFX_HDR_COLOR_TARGET`] to slot the pass into a 3D HDR chain instead.
///
/// The configured target must be recorded in a [`VfxBillboardTarget`] resource
/// so the cached-pipeline lazy-init builds a pipeline whose color format
/// matches the attachment; `VfxRenderPlugin` keeps the two in sync.
pub struct VfxBillboardFeature {
    /// Graph resource the `vfx_billboard` pass writes its color attachment into.
    target: std::borrow::Cow<'static, str>,
}

impl Default for VfxBillboardFeature {
    fn default() -> Self {
        Self {
            target: VFX_COLOR_TARGET.into(),
        }
    }
}

impl VfxBillboardFeature {
    /// Construct the feature writing the default swapchain graph output.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct the feature writing a specific graph color target (e.g.
    /// [`VFX_HDR_COLOR_TARGET`] for a 3D HDR pipeline). Insert a matching
    /// [`VfxBillboardTarget`] so the cached pipeline's color format agrees.
    pub fn with_target(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self {
            target: target.into(),
        }
    }

    /// The graph color target this feature writes.
    pub fn target(&self) -> &str {
        &self.target
    }
}

impl RenderFeature for VfxBillboardFeature {
    fn id(&self) -> &'static str {
        "acacia::vfx_billboard"
    }

    fn name(&self) -> &str {
        "VFX Billboard Renderer"
    }

    fn description(&self) -> &str {
        "Draws CPU particle emitters as camera-facing billboards"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        // Depth-test against the scene depth produced by the geometry passes.
        vec![PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(self.target.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Color format follows the configured target so the pass attachment
        // matches the cached pipeline the lazy-init built (keyed off the same
        // target via `VfxBillboardTarget`). Depth always tracks settings.
        let color_format = billboard_color_format(world, &self.target);
        let depth_format = world
            .get_resource::<RenderTargetSettings>()
            .copied()
            .unwrap_or_default()
            .depth_format;
        let target = self.target.clone();

        graph.add_pass("vfx_billboard", move |b| {
            // Composite over whatever earlier features wrote into the color
            // target (LoadOp::Load). If no earlier pass created it (pure-
            // particle pipeline), we create it here.
            b.write_color(&target, color_format);
            // Depth-test (read) when an earlier pass already produced depth;
            // otherwise create it so the pass has a depth attachment that
            // matches the pipeline's depth-stencil state.
            if b.has_resource(VFX_DEPTH_TARGET) {
                b.read_depth(VFX_DEPTH_TARGET);
            } else {
                b.write_depth(VFX_DEPTH_TARGET, depth_format);
            }

            b.set_execute_with_world(move |ctx, world, res| {
                // Required resources — silently no-op if any are missing
                // (lazy init not complete, no camera, etc.).
                let Some(resources) = world.get_resource::<VfxRenderResources>() else {
                    return;
                };
                let Some(view) = world.get_resource::<VfxViewBuffer>() else {
                    return;
                };
                if resources.emitter_instances.is_empty() {
                    return;
                }

                let _ = res; // RenderResources unused: all GPU state is cached.
                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&resources.pipeline);
                pass.set_vertex_buffer(0, resources.quad_vertex_buffer.slice(..));
                pass.set_index_buffer(
                    resources.quad_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                // Default white texture for every emitter (texture resolution
                // from `ParticleEffect::texture` is a documented follow-up; the
                // shader multiplies white * instance color so colored
                // billboards render correctly today).
                pass.set_bind_group(1, &resources.default_texture_bind_group, &[]);

                for (key, entry) in &resources.emitter_instances {
                    if entry.count == 0 {
                        continue;
                    }
                    let view_bind_group = match key.view {
                        VfxEmitterView::ThreeD => view.bind_group(),
                        #[cfg(feature = "particles2d")]
                        VfxEmitterView::TwoD => view.bind_group_2d(),
                    };
                    pass.set_bind_group(0, view_bind_group, &[]);
                    pass.set_vertex_buffer(1, entry.buffer.slice(..));
                    pass.draw_indexed(0..6, 0, 0..entry.count);
                }
            });
        });
    }
}

// ---------------------------------------------------------------------------
// System registration helpers (called by VfxRenderPlugin)
// ---------------------------------------------------------------------------

/// Register the lazy-init + per-frame prep systems in `PreRender`. Insertion
/// order matters: resources first, then the view uniform (needs the bgl), then
/// the instance uploads (need the resources + camera). Exclusive systems run in
/// registration order within a phase, so this ordering holds.
///
/// `PreRender` (not `EarlyUpdate`) is essential: the particle simulation runs
/// in `Update`, and phases execute in order `EarlyUpdate < Update < ... <
/// PreRender < Render`. Preparing in `EarlyUpdate` uploaded the *previous*
/// frame's particle state (a one-frame render latency — particles spawned this
/// frame were invisible for a frame). Preparing in `PreRender` runs after the
/// simulation and before the `Render` phase that executes the billboard pass,
/// so the instance buffers reflect this frame's state. This mirrors the sibling
/// GPU prep (`render_gpu::prepare_gpu_particles_system`) and the sprite
/// renderer (`prepare_sprite_frame_system`), which both prep in `PreRender`.
pub(crate) fn register_vfx_render_systems(app: &mut App) {
    if app.world.get_resource::<VfxInstancePrepScratch>().is_none() {
        app.add_resource(VfxInstancePrepScratch::default());
    }
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_render_resources_system);
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_view_uniform_system);
    app.add_exclusive_system(Phase::PreRender, prepare_vfx_instances_system);
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render::Projection;
    use glam::Quat;

    fn test_camera() -> Camera3D {
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            ..Default::default()
        }
    }

    #[test]
    fn view_uniform_layout_matches_shader() {
        // 4x4 mat (64) + right (16) + up (16) + params (16).
        assert_eq!(std::mem::size_of::<VfxViewUniform>(), 112);
        assert_eq!(std::mem::align_of::<VfxViewUniform>() % 4, 0);
    }

    #[test]
    fn build_view_uniform_identity_camera_basis() {
        // Identity transform: right = +X, up = +Y.
        let cam = test_camera();
        let xf = GlobalTransform3D::identity();
        let u = build_view_uniform(&cam, &xf, 0.0);
        assert!((u.camera_right[0] - 1.0).abs() < 1e-5);
        assert!(u.camera_right[1].abs() < 1e-5);
        assert!(u.camera_up[1] - 1.0 < 1e-5);
        assert!(u.camera_up[0].abs() < 1e-5);
    }

    #[test]
    fn build_view_uniform_rotated_camera_basis() {
        // Rotate the camera 90 deg about +Y: world right (+X) maps to -Z.
        let cam = test_camera();
        let xf = GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: Vec3::ONE,
        };
        let u = build_view_uniform(&cam, &xf, 0.0);
        // right = rot * X = (0, 0, -1).
        assert!(u.camera_right[0].abs() < 1e-5, "right.x");
        assert!((u.camera_right[2] + 1.0).abs() < 1e-5, "right.z");
        // up unchanged (still +Y).
        assert!((u.camera_up[1] - 1.0).abs() < 1e-5, "up.y");
    }

    #[test]
    fn build_view_uniform_passes_stretch_param() {
        let cam = test_camera();
        let xf = GlobalTransform3D::identity();
        let u = build_view_uniform(&cam, &xf, 2.5);
        assert_eq!(u.params[0], 2.5);
        // Negative clamps to 0.
        let u2 = build_view_uniform(&cam, &xf, -1.0);
        assert_eq!(u2.params[0], 0.0);
    }

    #[test]
    fn stretch_only_for_stretched_billboard() {
        assert_eq!(stretch_for_mode(RenderMode::Billboard), 0.0);
        assert!(stretch_for_mode(RenderMode::StretchedBillboard) > 0.0);
        // Mesh/Trail fall back to billboard => no stretch.
        assert_eq!(stretch_for_mode(RenderMode::Mesh), 0.0);
        assert_eq!(stretch_for_mode(RenderMode::Trail), 0.0);
    }

    #[test]
    fn sort_back_to_front_orders_farthest_first() {
        let cam = Vec3::new(0.0, 0.0, 0.0);
        let mut instances = vec![
            ParticleInstance3D {
                position: [0.0, 0.0, -1.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            },
            ParticleInstance3D {
                position: [0.0, 0.0, -10.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            },
            ParticleInstance3D {
                position: [0.0, 0.0, -5.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            },
        ];
        sort_back_to_front(&mut instances, cam);
        // Farthest (z = -10) first, nearest (z = -1) last.
        assert_eq!(instances[0].position[2], -10.0);
        assert_eq!(instances[1].position[2], -5.0);
        assert_eq!(instances[2].position[2], -1.0);
    }

    #[test]
    fn sort_back_to_front_handles_empty_and_single() {
        let cam = Vec3::ZERO;
        let mut empty: Vec<ParticleInstance3D> = Vec::new();
        sort_back_to_front(&mut empty, cam);
        assert!(empty.is_empty());

        let mut one = vec![ParticleInstance3D {
            position: [1.0, 2.0, 3.0],
            size: 1.0,
            color: 0,
            rotation: 0.0,
            uv_rect: instance::FULL_UV_RECT,
        }];
        sort_back_to_front(&mut one, cam);
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn sort_back_to_front_is_nan_safe_and_deterministic() {
        // A particle whose position is NaN yields a NaN squared distance. With
        // the old `partial_cmp(...).unwrap_or(Equal)` comparator the order is
        // non-total and can scramble (or panic on some std sorts); with
        // `total_cmp` it is well-defined. This must not panic, must keep every
        // element, and the finite elements must retain their back-to-front
        // (farthest-first) order relative to each other.
        let cam = Vec3::ZERO;
        let make = |z: f32| ParticleInstance3D {
            position: [0.0, 0.0, z],
            size: 1.0,
            color: 0,
            rotation: 0.0,
            uv_rect: instance::FULL_UV_RECT,
        };
        let mut instances = vec![make(-1.0), make(f32::NAN), make(-10.0), make(-5.0)];
        sort_back_to_front(&mut instances, cam);
        assert_eq!(instances.len(), 4, "no elements dropped");

        // The finite distances, in the order they ended up, must be descending
        // (farthest first). NaN sorts to one end under total_cmp; filter it out
        // and check the remaining finite ones are monotonically non-increasing.
        let finite_d2: Vec<f32> = instances
            .iter()
            .map(|i| dist2(i.position, cam))
            .filter(|d| d.is_finite())
            .collect();
        assert_eq!(finite_d2, vec![100.0, 25.0, 1.0], "finite order preserved");
    }

    #[test]
    fn sheet_grid_extracts_from_modifier() {
        use crate::curve::Curve;
        use glam::UVec2;
        let mut effect = ParticleEffect::default();
        effect
            .modifiers
            .push(crate::effect::ModifierDesc::TextureSheetAnimation {
                grid: UVec2::new(4, 2),
                frame_curve: Curve::constant(0.0),
                cycles: 1,
            });
        assert_eq!(sheet_grid(&effect), Some((4, 2)));
    }

    #[test]
    fn sheet_grid_none_without_modifier() {
        let effect = ParticleEffect::default();
        assert_eq!(sheet_grid(&effect), None);
    }

    #[test]
    fn lazy_init_no_op_without_gpu() {
        let mut world = World::new();
        prepare_vfx_render_resources_system(&mut world);
        assert!(world.get_resource::<VfxRenderResources>().is_none());
    }

    #[test]
    fn view_uniform_no_op_without_gpu_or_resources() {
        let mut world = World::new();
        prepare_vfx_view_uniform_system(&mut world);
        assert!(world.get_resource::<VfxViewBuffer>().is_none());
    }

    #[test]
    fn instances_system_no_op_without_resources() {
        let mut world = World::new();
        // No VfxRenderResources, no GpuDevice: must not panic.
        prepare_vfx_instances_system(&mut world);
    }

    #[test]
    fn drained_or_stopped_emitter_draw_count_resets_to_zero() {
        // The crux of the ghost-particle fix: an emitter that had N instances
        // last frame and produces none this frame (stopped or drained to zero
        // particles) must end up with a draw count of 0 so the billboard loop
        // does not replay its stale buffer. `reconciled_draw_count` is the
        // per-emitter decision the prep system applies to each cached entry.
        let drained = EmitterKey::three_d(Entity::new(1, 0));
        let mut existing = HashSet::new();
        existing.insert(drained);
        // Not live this frame (no upload) -> count forced to 0 even though the
        // cached buffer still holds last frame's N instances.
        let live: HashSet<EmitterKey> = HashSet::new();
        assert_eq!(
            reconciled_draw_count(drained, 64, &live),
            0,
            "a stopped/drained emitter must draw nothing"
        );
        // It still exists, so its buffer is retained for cheap reuse.
        assert!(
            keep_cache_entry(drained, &existing),
            "an existing emitter's buffer is retained for reuse"
        );
    }

    #[test]
    fn live_emitter_keeps_its_uploaded_count() {
        // An emitter that uploaded instances this frame keeps its fresh count.
        let live_e = EmitterKey::three_d(Entity::new(2, 0));
        let mut live = HashSet::new();
        live.insert(live_e);
        assert_eq!(reconciled_draw_count(live_e, 32, &live), 32);
    }

    #[test]
    fn despawned_emitter_cache_entry_is_dropped() {
        // An emitter whose entity despawned / lost its component is no longer
        // in `existing`, so its cache entry is dropped (buffer freed, no leak).
        let gone = EmitterKey::three_d(Entity::new(3, 0));
        let existing: HashSet<EmitterKey> = HashSet::new();
        assert!(
            !keep_cache_entry(gone, &existing),
            "a despawned emitter's cache entry must be dropped"
        );
    }

    #[test]
    fn emitter_cache_key_separates_2d_and_3d_components_on_same_entity() {
        let entity = Entity::new(4, 0);
        let key_3d = EmitterKey::three_d(entity);
        let key_2d = EmitterKey::two_d(entity);
        assert_ne!(key_3d, key_2d);

        let mut existing = HashSet::new();
        existing.insert(key_2d);
        assert!(!keep_cache_entry(key_3d, &existing));
        assert!(keep_cache_entry(key_2d, &existing));
    }

    #[test]
    fn instance_prep_scratch_reuses_upload_slots_and_capacity() {
        let key = EmitterKey::three_d(Entity::new(5, 0));
        let mut scratch = VfxInstancePrepScratch::default();

        scratch.begin_frame();
        {
            let upload = scratch.next_upload(key);
            upload.instances.reserve(16);
            upload.instances.push(ParticleInstance3D {
                position: [0.0, 0.0, 0.0],
                size: 1.0,
                color: 0,
                rotation: 0.0,
                uv_rect: instance::FULL_UV_RECT,
            });
            upload.max_particles = 16;
        }
        scratch.existing.insert(key);
        scratch.live.insert(key);
        let capacity = scratch.uploads[0].instances.capacity();

        scratch.begin_frame();
        assert_eq!(scratch.upload_count, 0);
        assert!(scratch.existing.is_empty());
        assert!(scratch.live.is_empty());

        let upload = scratch.next_upload(key);
        assert_eq!(upload.instances.len(), 0);
        assert_eq!(upload.instances.capacity(), capacity);
        assert_eq!(upload.max_particles, 0);
    }

    #[test]
    fn register_vfx_render_systems_installs_instance_prep_scratch() {
        let mut app = App::new();
        register_vfx_render_systems(&mut app);
        assert!(app.world.get_resource::<VfxInstancePrepScratch>().is_some());
    }

    #[test]
    fn feature_ids_and_slots() {
        let f = VfxBillboardFeature::new();
        assert_eq!(f.id(), "acacia::vfx_billboard");
        assert!(f
            .produces()
            .contains(&PipelineSlot::Color(VFX_COLOR_TARGET.to_string())));
        assert!(f
            .requires()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())));
    }

    #[test]
    fn feature_defaults_to_swapchain_target() {
        // The default target is the graph output (swapchain), NOT "hdr": under
        // Plugins2D nothing composites an "hdr" texture to the screen, so the
        // billboard pass must write the presentable target like the sprite /
        // tilemap passes or particles are never visible.
        let f = VfxBillboardFeature::new();
        assert_eq!(f.target(), acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
        assert_eq!(VFX_COLOR_TARGET, acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
        assert!(f.produces().contains(&PipelineSlot::Color(
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT.to_string()
        )));
    }

    #[test]
    fn feature_with_target_overrides_color_slot() {
        // The 3D/HDR path opts into the material tonemap chain via with_target.
        let f = VfxBillboardFeature::with_target(VFX_HDR_COLOR_TARGET);
        assert_eq!(f.target(), "hdr");
        assert!(f
            .produces()
            .contains(&PipelineSlot::Color(VFX_HDR_COLOR_TARGET.to_string())));
        // Depth requirement is unchanged regardless of color target.
        assert!(f
            .requires()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())));
    }

    #[test]
    fn billboard_target_resource_defaults_to_swapchain() {
        assert_eq!(
            VfxBillboardTarget::default().target,
            acacia_render::FRAME_TARGET_GRAPH_OUTPUT
        );
        assert_eq!(VfxBillboardTarget::new("hdr").target, "hdr");
    }

    #[test]
    fn billboard_color_format_follows_target() {
        // Headless world (no FrameTarget): swapchain target falls back to the
        // settings hdr_format; an explicit offscreen target also uses hdr_format.
        let world = World::new();
        let settings = RenderTargetSettings::default();
        assert_eq!(
            billboard_color_format(&world, acacia_render::FRAME_TARGET_GRAPH_OUTPUT),
            settings.hdr_format,
            "no FrameTarget -> fall back to hdr_format for the swapchain target"
        );
        assert_eq!(
            billboard_color_format(&world, VFX_HDR_COLOR_TARGET),
            settings.hdr_format,
            "an offscreen HDR target uses hdr_format"
        );
    }

    #[test]
    fn active_camera_picks_highest_priority() {
        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");

        let low = world.spawn();
        world.add_component(
            low,
            Camera3D {
                priority: 0,
                ..test_camera()
            },
        );
        world.add_component(low, GlobalTransform3D::identity());

        let high = world.spawn();
        world.add_component(
            high,
            Camera3D {
                priority: 10,
                ..test_camera()
            },
        );
        world.add_component(high, GlobalTransform3D::identity());

        let (cam, _) = active_camera(&world).expect("a camera");
        assert_eq!(cam.priority, 10);
    }

    #[test]
    fn active_camera_skips_disabled() {
        let mut world = World::new();
        world.register_component::<Camera3D>("Camera3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        let e = world.spawn();
        world.add_component(
            e,
            Camera3D {
                enabled: false,
                ..test_camera()
            },
        );
        world.add_component(e, GlobalTransform3D::identity());
        assert!(active_camera(&world).is_none());
    }
}
