//! wgpu pipeline + bind group layout construction for the terrain
//! renderer.
//!
//! Three render pipelines land in this slice (5b):
//!
//! - **GBuffer** (`create_gbuffer_pipeline`): vertex + fragment writing
//!   to a 3-attachment GBuffer (albedo / normal / metallic-roughness).
//!   Uses [`TERRAIN_GBUFFER_WGSL`] from `lib.rs`.
//! - **Shadow** (`create_shadow_pipeline`): depth-only pass. Uses
//!   [`TERRAIN_SHADOW_WGSL`].
//! - **Debug** (`create_debug_pipeline`): renders each ring in a fixed
//!   colour band. Uses [`TERRAIN_DEBUG_WGSL`] — this is the pipeline
//!   the spec §15 "LOD color visualization snapshot" test (slice 5c)
//!   targets.
//!
//! All three share the same three bind group layouts:
//!
//! - Group 0: view uniform (camera view-projection + world position).
//!   Matches the view binding in `acacia-render` / `acacia-sprite`.
//! - Group 1: per-frame + per-ring uniforms ([`TerrainFrameUniform`]
//!   and [`RingUniform`]).
//! - Group 2: heightmap texture array + sampler + splatmap texture
//!   array + sampler + layer textures + sampler. The fragment shader
//!   in particular is the only consumer of group 2 bindings 2..=6;
//!   the shadow pipeline still binds the same layout for source
//!   compatibility but only reads bindings 0 and 1.

use bytemuck::{Pod, Zeroable};
use wgpu::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendState,
    BufferBindingType, ColorTargetState, ColorWrites, CompareFunction, DepthBiasState,
    DepthStencilState, Device, FragmentState, MultisampleState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, PrimitiveState, PrimitiveTopology, RenderPipeline,
    RenderPipelineDescriptor, SamplerBindingType, ShaderModule, ShaderModuleDescriptor,
    ShaderSource, ShaderStages, StencilState, TextureFormat, TextureSampleType,
    TextureViewDimension, VertexState,
};

use crate::{TERRAIN_DEBUG_WGSL, TERRAIN_GBUFFER_WGSL, TERRAIN_SHADOW_WGSL};

// ---------------------------------------------------------------------------
// Uniform layouts (mirror the WGSL structs in terrain_common.wgsl)
// ---------------------------------------------------------------------------

/// Mirrors `TerrainFrameUniform` in `terrain_common.wgsl`. `#[repr(C)]`
/// + `bytemuck::Pod` so it copies straight into a wgpu buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct TerrainFrameUniform {
    /// World-space XZ origin of the terrain (terrain (0, 0) tile corner).
    pub origin: [f32; 2],
    /// Metres per tile edge.
    pub tile_world_size: f32,
    /// Clipmap base resolution (verts per ring edge) as f32 for the shader.
    pub base_resolution: f32,
    /// `(min_height, max_height)` used for R16Unorm decoding.
    pub height_min: f32,
    pub height_max: f32,
    /// 1..=16
    pub num_layers: u32,
    /// 0 = R16Unorm, 1 = R32Float
    pub heightmap_format: u32,
    /// Tile grid size `[width, height]` in tile counts. The vertex
    /// shader uses this to bounds-check `tile_coord = floor((world -
    /// origin) / tile_world_size)` against the slot map before
    /// indexing it.
    pub grid_size: [u32; 2],
    /// Number of `u32` words reserved per tile slot in the hole-mask
    /// storage buffer at group 2 binding 8 — equal to
    /// `HoleMask::word_count(heightmap_resolution)` =
    /// `ceil(resolution * resolution / 32)`. The fragment shader
    /// multiplies this by the per-fragment tile slot to find the
    /// hole-bit word range for the current tile.
    pub hole_mask_words_per_slot: u32,
    /// Runtime flag: triplanar projection enable (0 = off, 1 = on).
    /// When enabled the GBuffer fragment shader projects layer
    /// textures along the world XY / XZ / YZ planes and blends by
    /// the surface normal — keeps texture detail consistent on
    /// steep slopes (spec §5 / §11 Triplanar). Off → fragment falls
    /// back to the XZ planar sample for performance on flat terrain.
    pub enable_triplanar: u32,
    /// `abs(normal.y)` above which the fragment falls back to the
    /// planar XZ sample even when `enable_triplanar` is set.
    /// Default 0.5 — matches the spec's "only triplanar when
    /// normal.y < threshold" guidance.
    pub triplanar_threshold: f32,
    /// `pow(blend, sharpness)` exponent applied to the per-axis
    /// triplanar weights so the dominant plane wins more
    /// aggressively. Spec range 3-8; default 4.
    pub triplanar_sharpness: f32,
    /// Inline LOD-color overlay enable (0 = off, 1 = on). When
    /// on, the GBuffer fragment shader mixes the final albedo with
    /// a per-LOD-ring tint (blue / green / red / yellow / magenta
    /// / cyan / grey) at 30% tint / 70% real shading so geometry
    /// seams between clipmap rings pop out without losing the
    /// underlying terrain colour. Spec §11 `TERRAIN_DEBUG_LOD` and
    /// §15 regression-snapshot complement. Distinct from the
    /// dedicated `terrain_debug.wgsl` pipeline, which replaces the
    /// terrain entirely with the ring colour and is gated by
    /// [`crate::debug::TerrainDebugSettings::lod_overlay`].
    pub debug_lod_overlay: u32,
    /// Width of the LOD transition band as a fraction of the
    /// current ring's full edge length. The vertex shader blends
    /// the height sample between this ring's resolution and the
    /// next-coarser ring's resolution across this band so vertices
    /// near the ring boundary do not pop discontinuously as the
    /// camera moves between LOD levels. Spec §5 "LOD Transition
    /// Blending". Default 0.1 (10% of the ring edge). The
    /// outermost ring (flagged in `RingUniform.is_outermost`) skips
    /// the blend because there is no coarser ring to mix toward.
    pub lod_transition_width: f32,
    /// `TERRAIN_PRECOMPUTED_NORMALS` variant flag (0 = off, 1 = on).
    /// When on, the vertex shader samples the per-tile precomputed
    /// normal map at the same UV as the heightmap and passes the
    /// world-space normal to the fragment as a flat varying; the
    /// fragment shader then skips the central-difference gradient
    /// and uses the precomputed normal instead. Off → the
    /// fragment falls back to its existing per-fragment central
    /// difference. Spec §5 "Normal Computation" / §11
    /// (`TERRAIN_PRECOMPUTED_NORMALS`).
    pub use_precomputed_normals: u32,
    /// Explicit padding to round the struct up to 80 bytes
    /// (multiple of 16) for std140 / WGSL uniform-buffer alignment
    /// compliance. The new `use_precomputed_normals` flag pushed
    /// the struct past the previous 64-byte boundary; the next
    /// std140 cell is 80.
    pub _frame_pad_2: [u32; 3],
}

/// Mirrors `RingPushConstants` in `terrain_common.wgsl`. One per draw
/// call — the render pass binds a different uniform-buffer offset per
/// ring. Padded to 16-byte alignment for std140 conformance.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct RingUniform {
    pub world_offset: [f32; 2],
    pub cell_scale: f32,
    pub lod_level: u32,
    pub heightmap_uv_offset: [f32; 2],
    pub heightmap_uv_scale: [f32; 2],
    pub base_resolution: u32,
    /// Non-zero when this is the outermost (coarsest) ring in the
    /// clipmap. The vertex shader's LOD transition blend has no
    /// next-coarser ring to mix toward at the outermost level, so
    /// it skips the blend and uses the straight height sample. Set
    /// by the render system when packing per-ring uniforms (see
    /// `render.rs` — `is_outermost = (ring_index == last_index)`).
    pub is_outermost: u32,
    pub _padding: [u32; 2],
}

/// Mirrors the WGSL `ViewUniform`. Re-used across crates (sprite,
/// tilemap, terrain) — keep the layout identical so a single
/// `Buffer` binding can serve all three.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct ViewUniform {
    pub view_projection: [[f32; 4]; 4],
    pub camera_world: [f32; 4],
}

/// Maximum number of material layers per terrain. Matches
/// [`crate::blend::MAX_LAYERS`] and the `array<LayerParams, 16>`
/// declaration in `terrain_common.wgsl`.
pub const MAX_LAYERS: usize = 16;

/// Mirrors the `LayerParams` struct in `terrain_common.wgsl`. One
/// entry per material layer, indexed by splatmap channel — the
/// fragment-shader height-weighted blend reads `height_scale` and
/// `roughness` here per layer.
///
/// The layout is exactly 16 bytes (the std140 minimum alignment for
/// a uniform-array element), so `array<LayerParams, 16>` packs to
/// 256 bytes with no per-element padding required.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct LayerParams {
    /// UV tiling scale in world units per texture repeat. Mirrors
    /// [`crate::TerrainLayer::tiling`].
    pub tiling: [f32; 2],
    /// Default roughness when no roughness map is bound. Mirrors
    /// [`crate::TerrainLayer::roughness`].
    pub roughness: f32,
    /// Height bias used by the height-weighted blend in `[0.0, 1.0]`.
    /// Mirrors [`crate::TerrainLayer::height_scale`]. See
    /// [`crate::blend::height_blend`] for the algorithm.
    pub height_scale: f32,
}

impl Default for LayerParams {
    fn default() -> Self {
        Self {
            tiling: [1.0, 1.0],
            roughness: 0.5,
            height_scale: 0.5,
        }
    }
}

/// Uniform-buffer wrapper holding the per-layer params for a single
/// terrain. The fixed `[LayerParams; MAX_LAYERS]` shape matches the
/// `LayerParamsArray.params: array<LayerParams, 16>` declaration in
/// `terrain_common.wgsl`; entries past `frame.num_layers` are unused
/// and may be left at their `Default` value.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct LayerParamsUniform {
    pub params: [LayerParams; MAX_LAYERS],
}

impl Default for LayerParamsUniform {
    fn default() -> Self {
        Self {
            params: [LayerParams::default(); MAX_LAYERS],
        }
    }
}

// ---------------------------------------------------------------------------
// Shader compilation
// ---------------------------------------------------------------------------

pub fn compile_gbuffer_shader(device: &Device) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some("acacia.terrain.gbuffer.shader"),
        source: ShaderSource::Wgsl(TERRAIN_GBUFFER_WGSL.into()),
    })
}

pub fn compile_shadow_shader(device: &Device) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some("acacia.terrain.shadow.shader"),
        source: ShaderSource::Wgsl(TERRAIN_SHADOW_WGSL.into()),
    })
}

pub fn compile_debug_shader(device: &Device) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some("acacia.terrain.debug.shader"),
        source: ShaderSource::Wgsl(TERRAIN_DEBUG_WGSL.into()),
    })
}

// ---------------------------------------------------------------------------
// Bind group layouts
// ---------------------------------------------------------------------------

/// Group 0: view uniform.
pub fn view_bind_group_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.terrain.view_bgl"),
        entries: &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// Group 1: per-frame uniform (binding 0) + per-ring uniform with
/// dynamic offset (binding 1) + per-terrain layer params uniform
/// (binding 2, fragment-only). The render pass changes the dynamic
/// offset for each ring draw to point at that ring's `RingUniform`;
/// the frame and layer-params bindings are constant for the whole
/// terrain so they're bound once per terrain.
pub fn frame_ring_bind_group_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.terrain.frame_ring_bgl"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Group 2: heightmap (binding 0) + sampler (1) + splatmap (2) +
/// sampler (3) + layer albedo array (4) + layer normal array (5) +
/// layer sampler (6) + tile slot map storage buffer (7) + hole-mask
/// storage buffer (8). The shadow pipeline only reads bindings
/// 0, 1, 7 but binds the same layout for cross-pipeline compatibility.
///
/// Visibility is split per stage based on what the WGSL actually
/// samples (verified against `terrain_vertex.wgsl` and
/// `terrain_fragment.wgsl`):
/// - Bindings 0-1 (heightmap + sampler) are read by the vertex stage
///   for displacement and by the fragment stage for the
///   heightmap-gradient normal (central-difference around the
///   fragment world XZ).
/// - Bindings 2-6 (splatmap + layer textures + samplers) are
///   fragment-only — the splatmap blend lives in `fs_main` /
///   `fs_debug`. Tightening visibility means a future regression that
///   accidentally adds a vertex-side sample on these bindings fails
///   at pipeline-creation time instead of silently working with
///   relaxed permissions.
/// - Binding 7 (tile slot map) is the lookup table the shader uses
///   to translate `(tile_x, tile_y) -> array layer slot in
///   heightmap_tex`. Without it, multi-tile terrains sample the same
///   heightmap slot for every vertex, producing garbage past the
///   first tile. Visible to both stages because the fragment-stage
///   normal computation reuses `sample_height_multitile`, which
///   indexes the slot map per fragment.
/// - Binding 8 (hole-mask buffer) is the packed per-vertex hole bits
///   the fragment shader reads to `discard` over hole cells (spec §3
///   "Hole Mask" + §11 `TERRAIN_HOLES`). Fragment-only — the vertex
///   stage falls back to `frame.height_min` for hole vertices via
///   the existing collider sentinel, which keeps geometry stable
///   even when the discard path is skipped.
/// - Binding 9 (precomputed normal map array) is sampled by the
///   vertex stage when `frame.use_precomputed_normals == 1u`. Same
///   per-tile array-layer layout as the heightmap (one slot per
///   resident tile, indexed by `tile_slot_map`). The vertex stage
///   reads the world-space normal at the vertex's tile-UV and
///   passes it as a flat varying to the fragment, which uses it
///   instead of running the central-difference gradient. Vertex-only
///   visibility — the fragment reads the varying, not the texture
///   directly. Spec §5 / §11 `TERRAIN_PRECOMPUTED_NORMALS`. In the
///   current shader-only sub-commit the render pass binds the
///   heightmap view as a placeholder for binding 9; the upload-side
///   sub-commit (2b) replaces the placeholder with the per-tile
///   normal texture decoded from the tile blob's `TNRM` chunk.
pub fn terrain_texture_bind_group_layout(device: &Device) -> BindGroupLayout {
    let array_texture_entry = |binding: u32, visibility: ShaderStages| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    };
    let sampler_entry = |binding: u32, visibility: ShaderStages| BindGroupLayoutEntry {
        binding,
        visibility,
        ty: BindingType::Sampler(SamplerBindingType::Filtering),
        count: None,
    };

    let vs_fs = ShaderStages::VERTEX | ShaderStages::FRAGMENT;
    let vs = ShaderStages::VERTEX;
    let fs = ShaderStages::FRAGMENT;

    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.terrain.texture_bgl"),
        entries: &[
            array_texture_entry(0, vs_fs),
            sampler_entry(1, vs_fs),
            array_texture_entry(2, fs),
            sampler_entry(3, fs),
            array_texture_entry(4, fs),
            array_texture_entry(5, fs),
            sampler_entry(6, fs),
            BindGroupLayoutEntry {
                binding: 7,
                visibility: vs_fs,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 8,
                visibility: fs,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            array_texture_entry(9, vs),
        ],
    })
}

// ---------------------------------------------------------------------------
// Render pipelines
// ---------------------------------------------------------------------------

/// Per-attachment output formats for the GBuffer pipeline. Defaults
/// match spec §5 ("Render Passes").
#[derive(Debug, Clone, Copy)]
pub struct GBufferTargets {
    pub albedo_format: TextureFormat,
    pub normal_format: TextureFormat,
    pub metallic_roughness_format: TextureFormat,
    pub depth_format: TextureFormat,
}

impl Default for GBufferTargets {
    fn default() -> Self {
        Self {
            albedo_format: TextureFormat::Rgba8UnormSrgb,
            normal_format: TextureFormat::Rgba16Float,
            metallic_roughness_format: TextureFormat::Rg8Unorm,
            depth_format: TextureFormat::Depth32Float,
        }
    }
}

pub fn create_gbuffer_pipeline(
    device: &Device,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    frame_ring_bgl: &BindGroupLayout,
    texture_bgl: &BindGroupLayout,
    targets: GBufferTargets,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.terrain.gbuffer.pipeline_layout"),
        bind_group_layouts: &[view_bgl, frame_ring_bgl, texture_bgl],
        push_constant_ranges: &[],
    });

    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("acacia.terrain.gbuffer.pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[
                Some(ColorTargetState {
                    format: targets.albedo_format,
                    blend: Some(BlendState::REPLACE),
                    write_mask: ColorWrites::ALL,
                }),
                Some(ColorTargetState {
                    format: targets.normal_format,
                    blend: Some(BlendState::REPLACE),
                    write_mask: ColorWrites::ALL,
                }),
                Some(ColorTargetState {
                    format: targets.metallic_roughness_format,
                    blend: Some(BlendState::REPLACE),
                    write_mask: ColorWrites::ALL,
                }),
            ],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: Some(DepthStencilState {
            format: targets.depth_format,
            depth_write_enabled: true,
            depth_compare: CompareFunction::Less,
            stencil: StencilState::default(),
            bias: DepthBiasState::default(),
        }),
        multisample: MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

pub fn create_shadow_pipeline(
    device: &Device,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    frame_ring_bgl: &BindGroupLayout,
    texture_bgl: &BindGroupLayout,
    depth_format: TextureFormat,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.terrain.shadow.pipeline_layout"),
        bind_group_layouts: &[view_bgl, frame_ring_bgl, texture_bgl],
        push_constant_ranges: &[],
    });

    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("acacia.terrain.shadow.pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_shadow"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_shadow"),
            targets: &[],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: Some(DepthStencilState {
            format: depth_format,
            depth_write_enabled: true,
            depth_compare: CompareFunction::Less,
            stencil: StencilState::default(),
            bias: DepthBiasState::default(),
        }),
        multisample: MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

pub fn create_debug_pipeline(
    device: &Device,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    frame_ring_bgl: &BindGroupLayout,
    texture_bgl: &BindGroupLayout,
    color_format: TextureFormat,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.terrain.debug.pipeline_layout"),
        bind_group_layouts: &[view_bgl, frame_ring_bgl, texture_bgl],
        push_constant_ranges: &[],
    });

    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("acacia.terrain.debug.pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_debug"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_debug"),
            targets: &[Some(ColorTargetState {
                format: color_format,
                blend: Some(BlendState::REPLACE),
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn terrain_frame_uniform_size_matches_wgsl_layout() {
        // origin (8) + 4 scalars (16) + 2 u32 (8) + grid_size (8)
        // + hole_mask_words_per_slot (4) + triplanar trio
        // (enable + threshold + sharpness = 12) +
        // debug_lod_overlay (4) + lod_transition_width (4) +
        // use_precomputed_normals (4) + pad (12) = 80 bytes.
        // Multiple of 16 keeps the uniform-buffer std140-compliant
        // on every backend.
        assert_eq!(size_of::<TerrainFrameUniform>(), 80);
    }

    #[test]
    fn ring_uniform_is_dynamic_offset_aligned() {
        // wgpu requires dynamic uniform offsets to be aligned to
        // `Limits::min_uniform_buffer_offset_alignment` (commonly 256).
        // The struct itself is 16-byte aligned (Pod requires this for
        // vec2/vec4 fields); the alignment-to-256 padding happens at
        // the bind-group descriptor layer, not the type itself.
        assert!(size_of::<RingUniform>() >= 36);
        assert_eq!(size_of::<RingUniform>() % 16, 0);
    }

    #[test]
    fn view_uniform_matches_shared_layout() {
        // 4x4 matrix + vec4 = 64 + 16 = 80 bytes.
        assert_eq!(size_of::<ViewUniform>(), 80);
    }

    #[test]
    fn layer_params_size_matches_wgsl_layout() {
        // tiling (vec2<f32> = 8) + roughness (4) + height_scale (4) = 16.
        // Exactly the std140 minimum alignment for an array element so
        // `array<LayerParams, 16>` packs with no per-entry padding.
        assert_eq!(size_of::<LayerParams>(), 16);
    }

    #[test]
    fn layer_params_uniform_size_matches_max_layers() {
        // 16 layers * 16 bytes = 256 bytes; the whole uniform buffer
        // is exactly one std140 alignment unit, so no trailing pad
        // is required.
        assert_eq!(size_of::<LayerParamsUniform>(), 16 * MAX_LAYERS);
        assert_eq!(size_of::<LayerParamsUniform>() % 16, 0);
    }

    #[test]
    fn gbuffer_targets_default_matches_spec() {
        let t = GBufferTargets::default();
        assert_eq!(t.albedo_format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(t.normal_format, TextureFormat::Rgba16Float);
        assert_eq!(t.depth_format, TextureFormat::Depth32Float);
    }

    // -----------------------------------------------------------------
    // Real-adapter tests (skip-on-no-adapter)
    // -----------------------------------------------------------------
    //
    // These actually instantiate a wgpu Device, compile every shader,
    // build every BGL, and create every pipeline. If wgpu picks a
    // hardware adapter, this verifies the WGSL bindings match the BGLs
    // bit-for-bit. If no adapter is available the test prints a notice
    // and returns Ok — non-GPU CI must not fail.

    fn try_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))?;
        if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("acacia.terrain.test.device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            },
            None,
        ))
        .ok()?;
        Some((device, queue))
    }

    #[test]
    fn gbuffer_pipeline_builds_on_real_adapter() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping terrain GPU pipeline test: no adapter available");
            return;
        };
        let shader = compile_gbuffer_shader(&device);
        let view_bgl = view_bind_group_layout(&device);
        let frame_ring_bgl = frame_ring_bind_group_layout(&device);
        let texture_bgl = terrain_texture_bind_group_layout(&device);
        let _pipeline = create_gbuffer_pipeline(
            &device,
            &shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            GBufferTargets::default(),
        );
    }

    #[test]
    fn shadow_pipeline_builds_on_real_adapter() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping terrain GPU pipeline test: no adapter available");
            return;
        };
        let shader = compile_shadow_shader(&device);
        let view_bgl = view_bind_group_layout(&device);
        let frame_ring_bgl = frame_ring_bind_group_layout(&device);
        let texture_bgl = terrain_texture_bind_group_layout(&device);
        let _pipeline = create_shadow_pipeline(
            &device,
            &shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            TextureFormat::Depth32Float,
        );
    }

    #[test]
    fn debug_pipeline_builds_on_real_adapter() {
        let Some((device, _queue)) = try_device() else {
            eprintln!("skipping terrain GPU pipeline test: no adapter available");
            return;
        };
        let shader = compile_debug_shader(&device);
        let view_bgl = view_bind_group_layout(&device);
        let frame_ring_bgl = frame_ring_bind_group_layout(&device);
        let texture_bgl = terrain_texture_bind_group_layout(&device);
        let _pipeline = create_debug_pipeline(
            &device,
            &shader,
            &view_bgl,
            &frame_ring_bgl,
            &texture_bgl,
            TextureFormat::Rgba8UnormSrgb,
        );
    }
}
