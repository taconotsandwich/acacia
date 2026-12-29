mod composite;
mod ssr;
mod volumetric;

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, Waker};

use acacia_core::ShaderBackend;
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, Buffer, ComputePipelineDescriptor,
    PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor, TexelCopyTextureInfo, Texture,
};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuBufferId, GpuDevice, PipelineCache, SamplerCache, TexturePool,
    TextureStore,
};
use acacia_render::{CurrentPipelineWarmTarget, PassKind, PipelineWarmPass, engine::RhiRenderGraph};
use acacia_render3d::SceneCameraBuffer;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDataLayout,
    BufferDescriptor, BufferUsages, Extent3d, Origin3d, ShaderStages, TextureAspect, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};

use crate::atmosphere_apply::AtmosphereApplyPipelines;
use crate::exposure::{LUMINANCE_HISTOGRAM_BINS, LUMINANCE_READBACK_FRAMES, LuminanceMeter};
use crate::fullscreen::FullscreenPipelineRes;

const COPY_F32_BUFFER_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read> src: array<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if i < arrayLength(&dst) {
        dst[i] = src[i];
    }
}
"#;

const COPY_TEXTURE_VEC4_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> dst: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(src);
    if gid.x < dims.x && gid.y < dims.y {
        dst[gid.y * dims.x + gid.x] = textureLoad(src, vec2<i32>(gid.xy), 0);
    }
}
"#;

const READBACK_SHADER_VARIANTS: &[ShaderVariantSet] = &[
    ShaderVariantSet {
        name: "test_copy_f32_buffer",
        root_path: "generated/test_copy_f32_buffer.wgsl",
        root_source: COPY_F32_BUFFER_WGSL,
        includes: &[],
        define_sets: &[&[]],
    },
    ShaderVariantSet {
        name: "test_copy_texture_vec4",
        root_path: "generated/test_copy_texture_vec4.wgsl",
        root_source: COPY_TEXTURE_VEC4_WGSL,
        includes: &[],
        define_sets: &[&[]],
    },
];

pub(super) fn post_shader_library() -> Arc<ShaderLibrary> {
    static LIBRARY: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(LIBRARY.get_or_init(|| {
        let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
        Arc::new(
            acacia_shader_aot::build_shader_library(
                &[("acacia-post", crate::shader_registry::VARIANT_SETS)],
                &[backend],
            )
            .expect("build baked post shader library"),
        )
    }))
}

fn readback_shader_library() -> Arc<ShaderLibrary> {
    static LIBRARY: OnceLock<Arc<ShaderLibrary>> = OnceLock::new();
    Arc::clone(LIBRARY.get_or_init(|| {
        let backend = ShaderBackend::native_for_target_os(std::env::consts::OS);
        Arc::new(
            acacia_shader_aot::build_shader_library(&[("acacia-post-test", READBACK_SHADER_VARIANTS)], &[backend])
                .expect("build readback shader library"),
        )
    }))
}

pub(super) fn block_on<F: Future>(gpu: &GpuDevice, future: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => {
                gpu.poll().expect("poll GPU device");
                std::thread::yield_now();
            }
        }
    }
}

/// Write `bytes`, rows of `width` pixels of `bytes_per_pixel` each, to the
/// first mip of the 2D `texture`.
pub(super) fn upload_texture_2d(
    gpu: &GpuDevice,
    texture: &Texture,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    bytes: &[u8],
) {
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        bytes,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(width * bytes_per_pixel),
            rows_per_image: Some(height),
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    )
    .expect("upload GPU test texture");
}

pub(super) fn create_readback_buffer(gpu: &GpuDevice, label: &str, bytes: u64) -> Arc<Buffer> {
    Arc::new(
        gpu.create_buffer(
            &BufferDescriptor::new(bytes, BufferUsages::STORAGE | BufferUsages::COPY_SRC).with_label(label),
        )
        .expect("create readback buffer"),
    )
}

pub(super) fn read_f32_buffer(gpu: &GpuDevice, buffer: &Buffer) -> Vec<f32> {
    let bytes = block_on(gpu, gpu.read_buffer(buffer, 0..buffer.size(), None)).expect("read GPU buffer");
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect()
}

pub(super) fn read_vec4_buffer(gpu: &GpuDevice, buffer: &Buffer) -> Vec<[f32; 4]> {
    read_f32_buffer(gpu, buffer).as_chunks::<4>().0.to_vec()
}

pub(super) fn add_f32_buffer_readback_pass(graph: &mut RhiRenderGraph, src_name: &str, dst: Arc<Buffer>, count: u32) {
    let shaders = readback_shader_library();
    graph.add_compute_pass("test_readback_f32_buffer", move |b| {
        b.set_side_effect();
        let src_id = b.read_buffer(src_name);
        b.write_color("test_readback_sink", TextureFormat::Rgba16Float);
        b.set_compute_execute(move |ctx, res| {
            let src = res
                .allocations
                .buffer(src_id, res.buffers)
                .expect("readback source buffer present");
            let package = shaders
                .package(&VariantKey::new("test_copy_f32_buffer", BTreeSet::new()))
                .expect("copy_f32_buffer package");
            let bgl = res
                .gpu
                .create_bind_group_layout(
                    &BindGroupLayoutDescriptor::new(vec![
                        BindGroupLayoutEntry {
                            binding: 0,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        BindGroupLayoutEntry {
                            binding: 1,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: false },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ])
                    .with_label("test_copy_f32_bgl"),
                )
                .expect("copy_f32 bgl");
            let layout = res
                .gpu
                .create_pipeline_layout(&PipelineLayoutDescriptor {
                    label: Some("test_copy_f32_pl"),
                    bind_group_layouts: &[Some(&bgl)],
                    immediate_size: 0,
                })
                .expect("copy_f32 pl");
            let module = res
                .gpu
                .create_shader_module(&ShaderModuleDescriptor {
                    label: Some("test_copy_f32_sm"),
                    package,
                })
                .expect("copy_f32 sm");
            let pipeline = res
                .gpu
                .create_compute_pipeline(&ComputePipelineDescriptor {
                    label: Some("test_copy_f32_cp"),
                    layout: Some(&layout),
                    module: &module,
                    entry_point: Some("cs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    cache: None,
                })
                .expect("copy_f32 cp");
            let bg = res
                .gpu
                .create_bind_group(&BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("test_copy_f32_bg"),
                    layout: &bgl,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: src.as_entire_binding(),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: dst.as_entire_binding(),
                        },
                    ],
                })
                .expect("copy_f32 bg");
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(count.div_ceil(64), 1, 1);
        });
    });
}

pub(super) fn add_texture_readback_pass(
    graph: &mut RhiRenderGraph,
    src_name: &str,
    dst: Arc<Buffer>,
    width: u32,
    height: u32,
) {
    let shaders = readback_shader_library();
    graph.add_compute_pass("test_readback_texture", move |b| {
        let src_id = b.read(src_name);
        b.write_color("test_readback_sink", TextureFormat::Rgba16Float);
        b.set_compute_execute(move |ctx, res| {
            let src_handle = res.allocations.texture_handle(src_id).expect("readback texture handle");
            let src_view = res.textures.view(src_handle).expect("readback texture view");
            let package = shaders
                .package(&VariantKey::new("test_copy_texture_vec4", BTreeSet::new()))
                .expect("copy_texture_vec4 package");
            let bgl = res
                .gpu
                .create_bind_group_layout(
                    &BindGroupLayoutDescriptor::new(vec![
                        BindGroupLayoutEntry {
                            binding: 0,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Texture {
                                sample_type: TextureSampleType::Float { filterable: false },
                                view_dimension: TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        BindGroupLayoutEntry {
                            binding: 1,
                            visibility: ShaderStages::COMPUTE,
                            ty: BindingType::Buffer {
                                ty: BufferBindingType::Storage { read_only: false },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ])
                    .with_label("test_copy_tex_bgl"),
                )
                .expect("copy_tex bgl");
            let layout = res
                .gpu
                .create_pipeline_layout(&PipelineLayoutDescriptor {
                    label: Some("test_copy_tex_pl"),
                    bind_group_layouts: &[Some(&bgl)],
                    immediate_size: 0,
                })
                .expect("copy_tex pl");
            let module = res
                .gpu
                .create_shader_module(&ShaderModuleDescriptor {
                    label: Some("test_copy_tex_sm"),
                    package,
                })
                .expect("copy_tex sm");
            let pipeline = res
                .gpu
                .create_compute_pipeline(&ComputePipelineDescriptor {
                    label: Some("test_copy_tex_cp"),
                    layout: Some(&layout),
                    module: &module,
                    entry_point: Some("cs_main"),
                    compilation_options: PipelineCompilationOptions::default(),
                    cache: None,
                })
                .expect("copy_tex cp");
            let bg = res
                .gpu
                .create_bind_group(&BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("test_copy_tex_bg"),
                    layout: &bgl,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(src_view),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: dst.as_entire_binding(),
                        },
                    ],
                })
                .expect("copy_tex bg");
            let pass = ctx.pass();
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(width.div_ceil(8), height.div_ceil(8), 1);
        });
    });
}

pub(super) struct GpuGraphContext {
    pub textures: TextureStore,
    pub buffers: BufferStore,
    pub pool: TexturePool,
    pub buffer_pool: BufferPool,
    pub pipeline_cache: PipelineCache,
    pub bind_groups: BindGroupStore,
    pub samplers: SamplerCache,
}

impl GpuGraphContext {
    pub fn new() -> Self {
        Self {
            textures: TextureStore::new(),
            buffers: BufferStore::new(),
            pool: TexturePool::new(),
            buffer_pool: BufferPool::new(),
            pipeline_cache: PipelineCache::new(),
            bind_groups: BindGroupStore::new(),
            samplers: SamplerCache::new(),
        }
    }

    pub fn execute(&mut self, gpu: &GpuDevice, graph: &mut RhiRenderGraph, world: &World) {
        graph
            .execute_with_world(
                gpu,
                &mut self.pool,
                &mut self.buffer_pool,
                &mut self.textures,
                &mut self.buffers,
                &self.pipeline_cache,
                &self.bind_groups,
                &self.samplers,
                world,
            )
            .expect("execute post render graph");
    }
}

#[test]
fn warm_atmosphere_apply_warms_fog_only_pass() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = World::new();
    world.insert_resource(gpu);
    world.insert_resource(SceneCameraBuffer(GpuBufferId::PLACEHOLDER));
    AtmosphereApplyPipelines::install(&mut world);
    world.insert_resource(ShaderVariantCache::new(post_shader_library()));
    world.insert_resource(CurrentPipelineWarmTarget {
        format: TextureFormat::Rgba16Float,
        sample_count: 1,
        passes: vec![PipelineWarmPass {
            name: "atmosphere_apply".into(),
            kind: PassKind::Render,
            reads: vec!["volumetric_volume".into()],
            colors: vec![(TextureFormat::Rgba16Float, 1)],
            depth: Some((TextureFormat::Depth32Float, 1)),
        }],
    });

    crate::atmosphere_apply::warm_atmosphere_apply(&world).expect("warm fog-only atmosphere_apply");
    let cache = world
        .get_resource::<AtmosphereApplyPipelines>()
        .expect("atmosphere apply cache");
    assert_eq!(
        cache.cache.lock().expect("cache lock").pipelines.len(),
        1,
        "fog-only pass must build an atmosphere_apply pipeline"
    );
}

#[test]
fn dof_depth_view_returns_view_for_imported_depth_texture() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut ctx = GpuGraphContext::new();
    let depth = ctx.textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Depth32Float,
            TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
        )
        .with_label("post.gpu_test.dof_depth"),
    );

    let found = Arc::new(AtomicBool::new(false));
    let found_in_pass = Arc::clone(&found);
    let mut graph = RhiRenderGraph::new(8, 8);
    graph.import_texture("depth", depth);
    graph.add_compute_pass("test_dof_depth_view", move |b| {
        let depth_id = b.read("depth");
        b.write_color("dof_sink", TextureFormat::Rgba16Float);
        b.set_compute_execute(move |_ctx, res| {
            found_in_pass.store(crate::dof::gpu::depth_view(res, depth_id).is_some(), Ordering::SeqCst);
        });
    });
    graph.set_output("dof_sink");

    let world = World::new();
    ctx.execute(&gpu, &mut graph, &world);
    assert!(found.load(Ordering::SeqCst), "depth_view must resolve imported depth");
}

#[test]
fn luminance_meter_reserves_exact_histogram_bytes_and_caps_slots() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let meter = LuminanceMeter::default();
    let expected_bytes = (LUMINANCE_HISTOGRAM_BINS * std::mem::size_of::<u32>()) as u64;

    for expected_slot in 0..LUMINANCE_READBACK_FRAMES {
        let (slot, buffer) = meter
            .reserve(&gpu, 1.0)
            .expect("reserve luminance slot")
            .expect("slot available before cap");
        assert_eq!(slot, expected_slot);
        assert_eq!(
            buffer.size(),
            expected_bytes,
            "histogram buffer must be LUMINANCE_HISTOGRAM_BINS * 4 bytes"
        );
    }

    let overflow = meter.reserve(&gpu, 1.0).expect("reserve past cap");
    assert!(
        overflow.is_none(),
        "meter must stop allocating once LUMINANCE_READBACK_FRAMES slots exist"
    );
}

#[test]
fn fullscreen_pipeline_provides_rgba8_unorm_composite_pipeline() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = post_shader_library();
    let pipelines = FullscreenPipelineRes::new(&gpu, &shaders).expect("build fullscreen pipelines");
    assert!(
        pipelines.composite_pipeline_for(TextureFormat::Rgba8Unorm).is_some(),
        "composite_pipeline_for must return the Rgba8Unorm pipeline"
    );
}

#[test]
fn persistent_texture_has_all_required_usages() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let texture =
        crate::temporal::create_persistent_texture(&gpu, "post.gpu_test.persistent", 8, 8, TextureFormat::Rgba16Float)
            .expect("create persistent texture");
    let required = TextureUsages::TEXTURE_BINDING
        | TextureUsages::STORAGE_BINDING
        | TextureUsages::COPY_DST
        | TextureUsages::COPY_SRC;
    assert!(
        texture.usage().contains(required),
        "persistent texture must support texture binding, storage binding, copy dst and copy src"
    );
}
