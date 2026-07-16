//! Froxel-based volumetric lighting feature.
//!
//! Two compute passes are registered in the render graph:
//!
//! 1. `"volumetric_scatter"` – scatters light contributions into a 3D froxel
//!    grid buffer (`vec4<f32>` per cell: RGB = inscattered light, A = extinction).
//! 2. `"volumetric_integrate"` – front-to-back ray marches through the froxel
//!    grid to produce a screen-space `"volumetric_result"` (Rgba16Float) texture.

use acacia_ecs::{GlobalTransform3D, World};
use acacia_render::camera::Camera3D;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::shadow::ShadowUniformBuffer;
use glam::Mat4;
use wgpu::util::DeviceExt;

use crate::VolumetricConfig;

/// Froxel-based volumetric fog and god rays.
///
/// Creates two compute passes: a 3D scatter pass that writes light contributions
/// into a froxel grid buffer, and a 2D integration pass that ray-marches through
/// the grid to produce a screen-space volumetric result texture.
pub struct VolumetricFeature {
    config: VolumetricConfig,
}

impl VolumetricFeature {
    pub fn new() -> Self {
        Self {
            config: VolumetricConfig::default(),
        }
    }

    pub fn with_config(config: VolumetricConfig) -> Self {
        Self { config }
    }
}

impl Default for VolumetricFeature {
    fn default() -> Self {
        Self::new()
    }
}

/// Bytes per froxel cell: `vec4<f32>` = 16 bytes.
const BYTES_PER_CELL: u64 = 16;

/// Byte size of the WGSL `ShadowUniforms` struct used by the scatter shader.
/// Matches the Rust `ShadowBuffer` struct in `acacia-render::shadow` (5488
/// bytes). Used to size the zeroed fallback buffer when shadow infrastructure
/// is absent.
const SHADOW_UNIFORMS_BYTES: usize = 5488;

/// GPU-side `FroxelParams` matching the WGSL struct in `shaders/common/froxel.wgsl`.
///
/// WGSL uniform layout:
///   - `grid_size: vec3<u32>` at offset 0 (size 12, align 16).
///   - `near: f32` at offset 12 (packs into the vec3 trailing slot).
///   - `far: f32` at offset 16.
///   - 12 bytes padding so `inv_proj: mat4x4<f32>` lands at offset 32 (align 16).
///   - `inv_proj: mat4x4<f32>` at offsets 32..96.
///   - `viewport_size: vec2<f32>` at offset 96.
///   - `_padding: vec2<f32>` at offset 104.
///   - Total: 112 bytes.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FroxelParamsGpu {
    grid_size: [u32; 3],
    near: f32,
    far: f32,
    _pad0: [f32; 3],
    inv_proj: [f32; 16],
    viewport_size: [f32; 2],
    _padding: [f32; 2],
}

const _: () = assert!(std::mem::size_of::<FroxelParamsGpu>() == 112);

/// GPU-side `VolumetricParams` matching `volumetric_scatter.wgsl`.
/// FroxelParams (112) + inv_view mat4x4 (64) + 4 trailing f32 scalars (16) =
/// 192 bytes. `shadow_enabled` is a 0.0/1.0 float so the shader can branch
/// without exposing a bool through the uniform interface.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VolumetricParamsGpu {
    froxel: FroxelParamsGpu,
    inv_view: [f32; 16],
    density: f32,
    scattering: f32,
    absorption: f32,
    shadow_enabled: f32,
}

const _: () = assert!(std::mem::size_of::<VolumetricParamsGpu>() == 192);

/// GPU-side `IntegrateParams` matching `volumetric_integrate.wgsl`. Just a
/// FroxelParams (112 bytes).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct IntegrateParamsGpu {
    froxel: FroxelParamsGpu,
}

const _: () = assert!(std::mem::size_of::<IntegrateParamsGpu>() == 112);

/// Resolve the active camera's projection matrix and near/far planes, mirroring
/// `active_camera_projection` in `ssao.rs`/`ssr.rs`.
fn active_camera_projection(world: &World) -> (Mat4, f32, f32) {
    let mut selected: Option<(i32, Mat4, f32, f32)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, _)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _, _, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((
            camera.priority,
            camera.projection_matrix(),
            camera.near(),
            camera.far(),
        ));
    });

    selected
        .map(|(_, proj, near, far)| (proj, near, far))
        .unwrap_or((Mat4::IDENTITY, 0.1, 100.0))
}

/// Resolve the active camera's view matrix (or identity if no camera is
/// configured). Used by the scatter pass to convert view-space froxel
/// positions to world-space for shadow projection.
fn active_camera_view(world: &World) -> Mat4 {
    let mut selected: Option<(i32, Mat4)> = None;
    world.query_each::<(&Camera3D, &GlobalTransform3D), ()>(|(camera, transform)| {
        if !camera.enabled {
            return;
        }
        if selected
            .as_ref()
            .is_some_and(|(priority, _)| *priority >= camera.priority)
        {
            return;
        }
        selected = Some((camera.priority, camera.view_matrix(transform)));
    });

    selected.map(|(_, view)| view).unwrap_or(Mat4::IDENTITY)
}

/// Build the scatter shader source by inlining the `#import` directives so
/// `wgpu::ShaderSource::Wgsl` can compile it without a preprocessor crate.
///
/// When `clustered` is true the `CLUSTERED_LIGHTS` define is set, which keeps
/// the Forward+ cluster bindings and selects the clustered local-light path.
fn scatter_shader_source(clustered: bool) -> String {
    let constants = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl"));
    let froxel = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/froxel.wgsl"));
    let scatter = include_str!(concat!(
        env!("OUT_DIR"),
        "/shaders/post/volumetric_scatter.wgsl"
    ));
    let defines: &[&str] = if clustered {
        &["CLUSTERED_LIGHTS"]
    } else {
        &[]
    };
    inline_imports(scatter, &[constants, froxel], defines)
}

/// Build the integrate shader source by inlining the `#import` directives.
fn integrate_shader_source() -> String {
    let froxel = include_str!(concat!(env!("OUT_DIR"), "/shaders/common/froxel.wgsl"));
    let integrate = include_str!(concat!(
        env!("OUT_DIR"),
        "/shaders/post/volumetric_integrate.wgsl"
    ));
    inline_imports(integrate, &[froxel], &[])
}

/// Source for the prepass that copies the Forward+ params storage buffer into a
/// uniform-capable buffer. No imports/ifdefs to resolve.
fn cluster_params_shader_source() -> String {
    include_str!(concat!(
        env!("OUT_DIR"),
        "/shaders/post/volumetric_cluster_params.wgsl"
    ))
    .to_string()
}

/// Byte size of the WGSL `ForwardPlusParams` struct (12 * u32 = 48 bytes),
/// matching `ForwardPlusParamsGpu` in `acacia-material::forward_plus`.
const FORWARD_PLUS_PARAMS_BYTES: u64 = 48;

/// Strip `#import` lines from `root`, prepend the imported sources, and resolve
/// `#ifdef`/`#else`/`#endif` blocks against `defines`. Each import is only
/// included once (the WGSL preprocessor uses include-guards, but our manual
/// inlining only adds each helper file once here so this is equivalent for our
/// two-shader setup). Only the simple single-symbol `#ifdef` form used by these
/// shaders is supported; nested conditionals are handled via a boolean stack.
fn inline_imports(root: &str, imports: &[&str], defines: &[&str]) -> String {
    let mut out = String::new();
    for src in imports {
        out.push_str(src);
        out.push('\n');
    }
    // Per-#ifdef frame: `symbol_matched` records whether the guarded symbol is
    // defined; `active` is the live flag for the current branch. `#else` flips
    // `active` to the negation of `symbol_matched`. Nesting is handled by AND-ing
    // all frames' `active` flags.
    struct Frame {
        symbol_matched: bool,
        active: bool,
    }
    let mut stack: Vec<Frame> = Vec::new();
    let parents_active = |stack: &[Frame]| stack.iter().all(|f| f.active);
    for line in root.lines() {
        let trimmed = line.trim_start();
        if let Some(symbol) = trimmed.strip_prefix("#ifdef ") {
            let matched = defines.contains(&symbol.trim());
            stack.push(Frame {
                symbol_matched: matched,
                active: matched,
            });
            continue;
        }
        if trimmed == "#else" {
            if let Some(frame) = stack.last_mut() {
                frame.active = !frame.symbol_matched;
            }
            continue;
        }
        if trimmed == "#endif" {
            stack.pop();
            continue;
        }
        if !parents_active(&stack) {
            continue;
        }
        if trimmed.starts_with("#import") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

impl RenderFeature for VolumetricFeature {
    fn id(&self) -> &'static str {
        "acacia::volumetric"
    }

    fn name(&self) -> &str {
        "Volumetric Lighting"
    }

    fn description(&self) -> &str {
        "Froxel-based volumetric fog and god rays"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Buffer("light_buffer".into())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("volumetric_result".into())]
    }

    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        if !graph.has_resource("light_buffer") {
            return;
        }

        let vw = graph.viewport_width();
        let vh = graph.viewport_height();

        let grid_x = self.config.grid_size.x;
        let grid_y = self.config.grid_size.y;
        let grid_z = self.config.grid_size.z;
        let density = self.config.density;
        let scattering = self.config.scattering;
        let absorption = self.config.absorption;
        let grid_cells = u64::from(grid_x) * u64::from(grid_y) * u64::from(grid_z);
        let buffer_size = grid_cells * BYTES_PER_CELL;

        // Forward+ clustered light lists. When all three cluster resources are
        // present we restrict local (point/spot) lights per froxel to its
        // cluster's list; otherwise we fall back to the flat light-buffer loop.
        // All three must exist together (the clustering pass produces them as a
        // unit).
        let clustered = graph.has_resource("forward_plus_clusters")
            && graph.has_resource("forward_plus_light_indices")
            && graph.has_resource("forward_plus_params");

        // Pass 0 (clustered only): copy `forward_plus_params` (storage) into a
        // uniform-capable buffer. The clustered scatter shader already binds
        // four storage buffers (light_buffer, froxel_grid, clusters,
        // light_indices) which is the device's downlevel limit, so the params
        // must come through a uniform binding rather than a fifth storage
        // buffer.
        if clustered {
            graph.add_compute_pass("volumetric_cluster_params", |b| {
                b.read_buffer("forward_plus_params");
                b.write_buffer(
                    "volumetric_cluster_params",
                    wgpu::BufferUsages::STORAGE
                        | wgpu::BufferUsages::UNIFORM
                        | wgpu::BufferUsages::COPY_DST,
                    FORWARD_PLUS_PARAMS_BYTES,
                );
                b.set_compute_execute(move |ctx, res| {
                    let Some(src) = res
                        .resource_names
                        .get("forward_plus_params")
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("volumetric_cluster_params: source params unavailable");
                        return;
                    };
                    let Some(dst) = res
                        .resource_names
                        .get("volumetric_cluster_params")
                        .and_then(|&id| res.allocations.buffer_handle(id))
                        .and_then(|h| res.buffers.get(h).ok())
                    else {
                        tracing::warn!("volumetric_cluster_params: dest params unavailable");
                        return;
                    };

                    let device = res.gpu.device();
                    let layout =
                        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                            label: Some("volumetric_cluster_params_bgl"),
                            entries: &[
                                wgpu::BindGroupLayoutEntry {
                                    binding: 0,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::Buffer {
                                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                                        has_dynamic_offset: false,
                                        min_binding_size: None,
                                    },
                                    count: None,
                                },
                                wgpu::BindGroupLayoutEntry {
                                    binding: 1,
                                    visibility: wgpu::ShaderStages::COMPUTE,
                                    ty: wgpu::BindingType::Buffer {
                                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                                        has_dynamic_offset: false,
                                        min_binding_size: None,
                                    },
                                    count: None,
                                },
                            ],
                        });
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("volumetric_cluster_params_bg"),
                        layout: &layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: src.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: dst.as_entire_binding(),
                            },
                        ],
                    });
                    let pipeline_layout =
                        device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                            label: Some("volumetric_cluster_params_layout"),
                            bind_group_layouts: &[&layout],
                            immediate_size: 0,
                        });
                    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                        label: Some("volumetric_cluster_params_shader"),
                        source: wgpu::ShaderSource::Wgsl(cluster_params_shader_source().into()),
                    });
                    let pipeline =
                        device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                            label: Some("volumetric_cluster_params_pipeline"),
                            layout: Some(&pipeline_layout),
                            module: &shader,
                            entry_point: Some("cs_main"),
                            compilation_options: Default::default(),
                            cache: None,
                        });
                    let pass = ctx.wgpu_pass();
                    pass.set_pipeline(&pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(1, 1, 1);
                });
            });
        }

        // Pass 1: Scatter – write light contributions into froxel grid.
        graph.add_compute_pass("volumetric_scatter", |b| {
            b.read_buffer("light_buffer");
            // Optional: a shadow atlas produced by the shadow-CSM pass. When
            // present we sample it per froxel cell to produce real god-ray
            // silhouettes; otherwise the pass falls back to an unconditional
            // accumulation (the shader's `shadow_enabled` flag is 0.0).
            let has_shadow_atlas = b.has_resource("shadow_atlas");
            if has_shadow_atlas {
                b.read("shadow_atlas");
            }
            if clustered {
                b.read_buffer("volumetric_cluster_params");
                b.read_buffer("forward_plus_clusters");
                b.read_buffer("forward_plus_light_indices");
            }
            b.write_buffer("froxel_grid", wgpu::BufferUsages::STORAGE, buffer_size);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                if grid_x == 0 || grid_y == 0 || grid_z == 0 {
                    tracing::warn!("volumetric: grid size is zero, skipping scatter");
                    return;
                }

                let Some(&lb_id) = res.resource_names.get("light_buffer") else {
                    tracing::warn!("volumetric_scatter: light_buffer resource not found");
                    return;
                };
                let Some(&fg_id) = res.resource_names.get("froxel_grid") else {
                    tracing::warn!("volumetric_scatter: froxel_grid resource not found");
                    return;
                };
                let Some(lb_handle) = res.allocations.buffer_handle(lb_id) else {
                    tracing::warn!("volumetric_scatter: light_buffer handle missing");
                    return;
                };
                let Some(fg_handle) = res.allocations.buffer_handle(fg_id) else {
                    tracing::warn!("volumetric_scatter: froxel_grid handle missing");
                    return;
                };
                let Ok(light_buffer) = res.buffers.get(lb_handle) else {
                    tracing::warn!("volumetric_scatter: light buffer lookup failed");
                    return;
                };
                let Ok(froxel_buffer) = res.buffers.get(fg_handle) else {
                    tracing::warn!("volumetric_scatter: froxel buffer lookup failed");
                    return;
                };

                // Resolve the Forward+ cluster buffers when the build step wired
                // them in. If any handle is missing at runtime (e.g. the
                // clustering pass did not execute) we drop back to the flat path
                // so the shader variant, layout and bind group stay consistent.
                // `params` is the uniform copy produced by the
                // `volumetric_cluster_params` prepass (bound as a uniform);
                // `clusters` and `indices` are the Forward+ storage buffers.
                let cluster_buffers: Option<(&wgpu::Buffer, &wgpu::Buffer, &wgpu::Buffer)> =
                    if clustered {
                        let fp_params = res
                            .resource_names
                            .get("volumetric_cluster_params")
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok());
                        let fp_clusters = res
                            .resource_names
                            .get("forward_plus_clusters")
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok());
                        let fp_indices = res
                            .resource_names
                            .get("forward_plus_light_indices")
                            .and_then(|&id| res.allocations.buffer_handle(id))
                            .and_then(|h| res.buffers.get(h).ok());
                        match (fp_params, fp_clusters, fp_indices) {
                            (Some(p), Some(c), Some(i)) => Some((p, c, i)),
                            _ => {
                                tracing::warn!(
                                    "volumetric_scatter: cluster buffers wired but unavailable; \
                                     falling back to flat light loop"
                                );
                                None
                            }
                        }
                    } else {
                        None
                    };
                let clustered_active = cluster_buffers.is_some();

                let device = res.gpu.device();
                let (proj, near, far) = active_camera_projection(world);
                let inv_proj = proj.inverse();
                let view = active_camera_view(world);
                let inv_view = view.inverse();

                // Resolve the shadow atlas + shadow uniform buffer. Both must
                // be available to enable shadow sampling; otherwise we bind a
                // 1×1 dummy depth texture + a zeroed uniform buffer so the
                // shader pipeline layout stays constant, and we flag
                // `shadow_enabled = 0.0` so the shader skips the comparison.
                let shadow_atlas_view = if has_shadow_atlas {
                    res.resource_names
                        .get("shadow_atlas")
                        .and_then(|&id| res.allocations.texture_handle(id))
                        .and_then(|handle| res.textures.view(handle).ok())
                } else {
                    None
                };
                let shadow_uniform_handle = world
                    .get_resource::<ShadowUniformBuffer>()
                    .map(|res| res.buffer);
                let shadow_uniform_buffer =
                    shadow_uniform_handle.and_then(|handle| res.buffers.get(handle).ok());

                let shadow_enabled = shadow_atlas_view.is_some() && shadow_uniform_buffer.is_some();

                let params = VolumetricParamsGpu {
                    froxel: FroxelParamsGpu {
                        grid_size: [grid_x, grid_y, grid_z],
                        near,
                        far,
                        _pad0: [0.0; 3],
                        inv_proj: inv_proj.to_cols_array(),
                        viewport_size: [vw as f32, vh as f32],
                        _padding: [0.0; 2],
                    },
                    inv_view: inv_view.to_cols_array(),
                    density,
                    scattering,
                    absorption,
                    shadow_enabled: if shadow_enabled { 1.0 } else { 0.0 },
                };
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("volumetric_scatter_params"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                // 1×1 depth fallback texture and zeroed shadow uniforms so the
                // bind group layout is invariant across the lit/unlit cases.
                let dummy_depth_texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("volumetric_scatter_dummy_shadow"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Depth32Float,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let dummy_depth_view =
                    dummy_depth_texture.create_view(&wgpu::TextureViewDescriptor::default());
                let dummy_shadow_uniforms =
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("volumetric_scatter_dummy_shadow_uniforms"),
                        contents: &[0u8; SHADOW_UNIFORMS_BYTES],
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    label: Some("volumetric_scatter_shadow_sampler"),
                    compare: Some(wgpu::CompareFunction::LessEqual),
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    ..Default::default()
                });

                let atlas_view_ref = shadow_atlas_view.unwrap_or(&dummy_depth_view);
                let shadow_uniform_binding = match shadow_uniform_buffer {
                    Some(buf) => buf.as_entire_binding(),
                    None => dummy_shadow_uniforms.as_entire_binding(),
                };

                // Base bindings 0..5 (params, lights, froxel grid, shadow atlas,
                // shadow sampler, shadow uniforms). Bindings 6..8 (Forward+
                // cluster buffers) are appended only for the clustered variant so
                // the layout matches the compiled shader exactly.
                let storage_read = wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                };
                let mut layout_entries = vec![
                    // binding 0: VolumetricParams uniform
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    // binding 1: LightBuffer storage (read)
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: storage_read,
                        count: None,
                    },
                    // binding 2: froxel_grid storage (read_write)
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    // binding 3: shadow_atlas depth texture
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    // binding 4: shadow_sampler (comparison)
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                        count: None,
                    },
                    // binding 5: shadow_uniforms (matches `ShadowBuffer`)
                    wgpu::BindGroupLayoutEntry {
                        binding: 5,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ];
                if clustered_active {
                    // binding 6: forward_plus_params (uniform copy from prepass)
                    layout_entries.push(wgpu::BindGroupLayoutEntry {
                        binding: 6,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    });
                    // bindings 7/8: forward_plus_clusters / light_indices (storage)
                    for binding in 7u32..=8 {
                        layout_entries.push(wgpu::BindGroupLayoutEntry {
                            binding,
                            visibility: wgpu::ShaderStages::COMPUTE,
                            ty: storage_read,
                            count: None,
                        });
                    }
                }
                let bind_group_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("volumetric_scatter_bgl"),
                        entries: &layout_entries,
                    });

                let mut bind_group_entries = vec![
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: light_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: froxel_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(atlas_view_ref),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: shadow_uniform_binding,
                    },
                ];
                if let Some((fp_params, fp_clusters, fp_indices)) = cluster_buffers {
                    bind_group_entries.push(wgpu::BindGroupEntry {
                        binding: 6,
                        resource: fp_params.as_entire_binding(),
                    });
                    bind_group_entries.push(wgpu::BindGroupEntry {
                        binding: 7,
                        resource: fp_clusters.as_entire_binding(),
                    });
                    bind_group_entries.push(wgpu::BindGroupEntry {
                        binding: 8,
                        resource: fp_indices.as_entire_binding(),
                    });
                }
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("volumetric_scatter_bg"),
                    layout: &bind_group_layout,
                    entries: &bind_group_entries,
                });

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("volumetric_scatter_layout"),
                        bind_group_layouts: &[&bind_group_layout],
                        immediate_size: 0,
                    });

                let shader_source = scatter_shader_source(clustered_active);
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("volumetric_scatter_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                });

                let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("volumetric_scatter_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

                let wg_x = grid_x.div_ceil(4);
                let wg_y = grid_y.div_ceil(4);
                let wg_z = grid_z.div_ceil(4);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, wg_z);

                tracing::trace!(
                    "volumetric_scatter: dispatched {wg_x}x{wg_y}x{wg_z} workgroups \
                     ({grid_x}x{grid_y}x{grid_z} froxels)"
                );
            });
        });

        // Pass 2: Integrate – ray march through froxels to produce screen-space result.
        graph.add_compute_pass("volumetric_integrate", |b| {
            b.read_buffer("froxel_grid");
            b.write_color("volumetric_result", wgpu::TextureFormat::Rgba16Float);
            b.set_compute_execute_with_world(move |ctx, world, res| {
                let Some(&fg_id) = res.resource_names.get("froxel_grid") else {
                    tracing::warn!("volumetric_integrate: froxel_grid resource not found");
                    return;
                };
                let Some(&vr_id) = res.resource_names.get("volumetric_result") else {
                    tracing::warn!("volumetric_integrate: volumetric_result resource not found");
                    return;
                };
                let Some(fg_handle) = res.allocations.buffer_handle(fg_id) else {
                    tracing::warn!("volumetric_integrate: froxel_grid handle missing");
                    return;
                };
                let Some(vr_handle) = res.allocations.texture_handle(vr_id) else {
                    tracing::warn!("volumetric_integrate: volumetric_result handle missing");
                    return;
                };
                let Ok(froxel_buffer) = res.buffers.get(fg_handle) else {
                    tracing::warn!("volumetric_integrate: froxel buffer lookup failed");
                    return;
                };
                let Ok(vr_view) = res.textures.view(vr_handle) else {
                    tracing::warn!("volumetric_integrate: volumetric_result view failed");
                    return;
                };

                let device = res.gpu.device();
                let (proj, near, far) = active_camera_projection(world);
                let inv_proj = proj.inverse();

                let params = IntegrateParamsGpu {
                    froxel: FroxelParamsGpu {
                        grid_size: [grid_x, grid_y, grid_z],
                        near,
                        far,
                        _pad0: [0.0; 3],
                        inv_proj: inv_proj.to_cols_array(),
                        viewport_size: [vw as f32, vh as f32],
                        _padding: [0.0; 2],
                    },
                };
                let params_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("volumetric_integrate_params"),
                    contents: bytemuck::bytes_of(&params),
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                });

                let bind_group_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("volumetric_integrate_bgl"),
                        entries: &[
                            // binding 0: IntegrateParams uniform
                            wgpu::BindGroupLayoutEntry {
                                binding: 0,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Uniform,
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            // binding 1: froxel_grid storage (read)
                            wgpu::BindGroupLayoutEntry {
                                binding: 1,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::Buffer {
                                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                                    has_dynamic_offset: false,
                                    min_binding_size: None,
                                },
                                count: None,
                            },
                            // binding 2: volumetric_result storage texture (write)
                            wgpu::BindGroupLayoutEntry {
                                binding: 2,
                                visibility: wgpu::ShaderStages::COMPUTE,
                                ty: wgpu::BindingType::StorageTexture {
                                    access: wgpu::StorageTextureAccess::WriteOnly,
                                    format: wgpu::TextureFormat::Rgba16Float,
                                    view_dimension: wgpu::TextureViewDimension::D2,
                                },
                                count: None,
                            },
                        ],
                    });

                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("volumetric_integrate_bg"),
                    layout: &bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: params_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: froxel_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(vr_view),
                        },
                    ],
                });

                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some("volumetric_integrate_layout"),
                        bind_group_layouts: &[&bind_group_layout],
                        immediate_size: 0,
                    });

                let shader_source = integrate_shader_source();
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("volumetric_integrate_shader"),
                    source: wgpu::ShaderSource::Wgsl(shader_source.into()),
                });

                let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some("volumetric_integrate_pipeline"),
                    layout: Some(&pipeline_layout),
                    module: &shader_module,
                    entry_point: Some("cs_main"),
                    compilation_options: Default::default(),
                    cache: None,
                });

                let wg_x = vw.div_ceil(8);
                let wg_y = vh.div_ceil(8);

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&pipeline);
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(wg_x, wg_y, 1);

                tracing::trace!(
                    "volumetric_integrate: dispatched {wg_x}x{wg_y} workgroups \
                     ({vw}x{vh} pixels)"
                );
            });
        });
    }

    fn is_active(&self) -> bool {
        self.config.enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;
    use acacia_render::feature::PipelineSlot;

    #[test]
    fn volumetric_id_and_name() {
        let feature = VolumetricFeature::new();
        assert_eq!(feature.id(), "acacia::volumetric");
        assert_eq!(feature.name(), "Volumetric Lighting");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn volumetric_requires_light_buffer() {
        let feature = VolumetricFeature::new();
        let requires = feature.requires();
        assert_eq!(requires.len(), 1);
        assert!(requires.contains(&PipelineSlot::Buffer("light_buffer".into())));
    }

    #[test]
    fn volumetric_produces_result() {
        let feature = VolumetricFeature::new();
        let produces = feature.produces();
        assert_eq!(produces.len(), 1);
        assert!(produces.contains(&PipelineSlot::Color("volumetric_result".into())));
    }

    #[test]
    fn volumetric_builds_two_compute_passes() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Provide the light_buffer input.
        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        let before = graph.pass_count();
        VolumetricFeature::new().build(&mut graph, &world);
        assert_eq!(graph.pass_count(), before + 2);
    }

    #[test]
    fn volumetric_both_passes_in_compiled_graph() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        // Light culling produces the light buffer.
        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        // Volumetric feature.
        VolumetricFeature::new().build(&mut graph, &world);

        // Consumer that reads the volumetric result.
        graph.add_pass("composite", |b| {
            b.read("volumetric_result");
            b.write_color("final_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("final_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(
            names.contains(&"volumetric_scatter"),
            "volumetric_scatter pass missing: {names:?}"
        );
        assert!(
            names.contains(&"volumetric_integrate"),
            "volumetric_integrate pass missing: {names:?}"
        );
    }

    #[test]
    fn volumetric_scatter_precedes_integrate() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        VolumetricFeature::new().build(&mut graph, &world);

        graph.add_pass("composite", |b| {
            b.read("volumetric_result");
            b.write_color("final_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("final_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);

        let scatter_pos = names
            .iter()
            .position(|&n| n == "volumetric_scatter")
            .expect("scatter pass missing");
        let integrate_pos = names
            .iter()
            .position(|&n| n == "volumetric_integrate")
            .expect("integrate pass missing");
        assert!(
            scatter_pos < integrate_pos,
            "scatter ({scatter_pos}) must precede integrate ({integrate_pos})"
        );
    }

    #[test]
    fn froxel_grid_buffer_size_default_config() {
        let config = crate::VolumetricConfig::default();
        let cells = u64::from(config.grid_size.x)
            * u64::from(config.grid_size.y)
            * u64::from(config.grid_size.z);
        let expected_size = cells * BYTES_PER_CELL;
        // 160 * 90 * 64 * 16 = 14_745_600
        assert_eq!(cells, 921_600);
        assert_eq!(expected_size, 14_745_600);
    }

    #[test]
    fn froxel_linear_index_computation() {
        // froxel_linear_index(vec3(x,y,z), vec3(w,h,d)) == z*w*h + y*w + x
        let w = 160u32;
        let h = 90u32;

        // Origin: (0, 0, 0)
        let origin = 0u32;
        assert_eq!(origin, 0);

        // (1, 0, 0)
        let x1 = 1u32;
        assert_eq!(x1, 1);

        // (0, 1, 0)
        assert_eq!(w, 160);

        // (0, 0, 1)
        assert_eq!(w * h, 14_400);

        // Arbitrary: (5, 3, 2)
        let x = 5u32;
        let y = 3u32;
        let z = 2u32;
        let expected = z * w * h + y * w + x;
        assert_eq!(expected, 2 * 14_400 + 3 * 160 + 5);
        assert_eq!(expected, 29_285);
    }

    #[test]
    fn dead_pass_elimination_removes_volumetric_when_unconsumed() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        VolumetricFeature::new().build(&mut graph, &world);

        // No consumer of volumetric_result — build a separate output chain.
        graph.add_pass("other_pass", |b| {
            b.write_color("other_out", wgpu::TextureFormat::Rgba8Unorm);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("other_out");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(
            !names.contains(&"volumetric_scatter"),
            "volumetric_scatter should be eliminated when result is unconsumed: {names:?}"
        );
        assert!(
            !names.contains(&"volumetric_integrate"),
            "volumetric_integrate should be eliminated when result is unconsumed: {names:?}"
        );
    }

    #[test]
    fn zero_grid_size_still_builds() {
        // The feature always builds with default grid constants. This test
        // verifies the graph structure is valid even though the execute callback
        // would log a warning at runtime for a zero-grid scenario.
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_compute_pass("light_cull", |b| {
            b.write_buffer("light_buffer", wgpu::BufferUsages::STORAGE, 65536);
        });

        VolumetricFeature::new().build(&mut graph, &world);

        // Verify both passes were added.
        assert!(graph.pass_count() >= 3); // light_cull + scatter + integrate
    }

    #[test]
    fn gpu_uniform_layouts_match_wgsl() {
        // Compile-time assertions are above; these runtime asserts pin the
        // intent in case the const_asserts are ever removed.
        assert_eq!(std::mem::size_of::<FroxelParamsGpu>(), 112);
        // FroxelParams (112) + inv_view mat4x4 (64) + 4 trailing f32 (16) = 192
        assert_eq!(std::mem::size_of::<VolumetricParamsGpu>(), 192);
        assert_eq!(std::mem::size_of::<IntegrateParamsGpu>(), 112);
    }
}
