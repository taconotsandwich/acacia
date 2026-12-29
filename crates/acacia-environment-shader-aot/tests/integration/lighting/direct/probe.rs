//! What the direct-light tests read back from a frame: the resolved `hdr`
//! before tone mapping, and the light clusters the frame built.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;
use acacia_gpu::GpuDevice;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding, ComputePipeline,
    ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, ShaderModuleDescriptor,
};
use acacia_render::camera::CurrentRenderCameraOutput;
use acacia_render::{AcaciaRenderFeature, PipelineSlot, RenderPassEvent};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor};
use acacia_rhi::{BufferUsages, ShaderStages, TextureSampleType, TextureViewDimension};
use acacia_shader::{ShaderLibrary, ShaderVariantSet, VariantKey};
use glam::Vec4;

use super::scene::SIZE;

mod instance;
pub(in crate::lighting) use instance::{InstanceProbe, InstanceProbeFeature};

/// The pixel probe's buffer: the size of `hdr`, then up to [`SIZE`] squared
/// pixels.
const PIXEL_BYTES: u64 = (1 + SIZE as u64 * SIZE as u64) * 16;
/// The most clusters the cluster probe copies.
const MAX_CLUSTERS: u32 = 1024;
/// The words of the light clusters' params.
const PARAM_WORDS: u32 = 12;
/// The cluster probe's buffer: the clusters' params, then the number of
/// lights each cluster lists.
const CLUSTER_BYTES: u64 = (PARAM_WORDS + MAX_CLUSTERS) as u64 * 4;

/// Copies the resolved `hdr` into a buffer the test reads: its size first,
/// then its pixels row by row from the top.
const PIXEL_PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "lighting_direct_probe",
    root_path: "tests/lighting_direct_probe.wgsl",
    root_source: "
@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(hdr);
    if id.x == 0u && id.y == 0u {
        pixels[0] = vec4<f32>(f32(size.x), f32(size.y), 0.0, 0.0);
    }
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    pixels[1u + id.y * size.x + id.x] = textureLoad(hdr, vec2<i32>(id.xy), 0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Copies the light clusters' params and each cluster's light count into a
/// buffer the test reads.
const CLUSTER_PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "lighting_direct_cluster_probe",
    root_path: "tests/lighting_direct_cluster_probe.wgsl",
    root_source: "
struct LightCluster {
    offset: u32,
    count: u32,
    pad0: u32,
    pad1: u32,
};

@group(0) @binding(0) var<storage, read> params: array<u32, 12>;
@group(0) @binding(1) var<storage, read> clusters: array<LightCluster>;
@group(0) @binding(2) var<storage, read_write> counts: array<u32>;

@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x < 12u {
        counts[id.x] = params[id.x];
    }
    let total = params[1] * params[2] * params[3];
    if id.x < total && 12u + id.x < arrayLength(&counts) {
        counts[12u + id.x] = clusters[id.x].count;
    }
}
",
    includes: &[],
    define_sets: &[&[]],
};

pub(in crate::lighting) const PROBE_SHADERS: &[ShaderVariantSet] =
    &[PIXEL_PROBE, CLUSTER_PROBE, instance::INSTANCE_PROBE_SHADER];

/// A probe's pipeline and the buffer it fills.
#[derive(Clone)]
struct Readback {
    pipeline: Arc<ComputePipeline>,
    layout: Arc<BindGroupLayout>,
    buffer: Arc<Buffer>,
}

fn storage(binding: u32, read_only: bool) -> BindGroupLayoutEntry {
    BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::COMPUTE,
        ty: BindingType::Buffer {
            ty: BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn whole(binding: u32, buffer: &Buffer) -> BindGroupEntry<'_> {
    BindGroupEntry {
        binding,
        resource: BindingResource::Buffer(BufferBinding {
            buffer,
            offset: 0,
            size: None,
        }),
    }
}

impl Readback {
    fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        name: &'static str,
        entries: &[BindGroupLayoutEntry],
        size: u64,
    ) -> Self {
        let layout = gpu
            .create_bind_group_layout(&BindGroupLayoutDescriptor::new(entries.to_vec()).with_label(name))
            .unwrap();
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some(name),
                package: shaders.package(&VariantKey::new(name, BTreeSet::new())).unwrap(),
            })
            .unwrap();
        let pipeline = gpu
            .create_compute_pipeline(&ComputePipelineDescriptor {
                label: Some(name),
                layout: Some(
                    &gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                        label: Some(name),
                        bind_group_layouts: &[Some(&layout)],
                        immediate_size: 0,
                    })
                    .unwrap(),
                ),
                module: &module,
                entry_point: Some("cs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                cache: None,
            })
            .unwrap();
        let buffer = gpu
            .create_buffer(&BufferDescriptor::labeled(
                name,
                size,
                BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            ))
            .unwrap();
        Self {
            pipeline: Arc::new(pipeline),
            layout: Arc::new(layout),
            buffer: Arc::new(buffer),
        }
    }

    fn read(&self, gpu: &GpuDevice, size: u64) -> Vec<u8> {
        pollster::block_on(gpu.read_buffer(&self.buffer, 0..size, None)).unwrap()
    }
}

/// The probes' pipelines and buffers, and the pre-exposure of the frame
/// they read.
#[derive(Clone)]
pub(in crate::lighting) struct Probe {
    pixels: Readback,
    clusters: Readback,
    pre_exposure: Arc<Mutex<f32>>,
}

impl Resource for Probe {}

impl Probe {
    pub(in crate::lighting) fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Self {
        let hdr = BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::Texture {
                sample_type: TextureSampleType::Float { filterable: false },
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        Self {
            pixels: Readback::new(gpu, shaders, PIXEL_PROBE.name, &[hdr, storage(1, false)], PIXEL_BYTES),
            clusters: Readback::new(
                gpu,
                shaders,
                CLUSTER_PROBE.name,
                &[storage(0, true), storage(1, true), storage(2, false)],
                CLUSTER_BYTES,
            ),
            pre_exposure: Arc::new(Mutex::new(0.0)),
        }
    }

    /// The frame the probes last read; its clusters when `clustered`.
    pub(in crate::lighting) fn frame(&self, gpu: &GpuDevice, clustered: bool) -> Frame {
        let texels = self
            .pixels
            .read(gpu, PIXEL_BYTES)
            .as_chunks::<16>()
            .0
            .iter()
            .map(|texel| Vec4::from_array(bytemuck::cast::<[u8; 16], [f32; 4]>(*texel)))
            .collect::<Vec<_>>();
        let clusters = clustered.then(|| {
            let words = self
                .clusters
                .read(gpu, CLUSTER_BYTES)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|word| u32::from_le_bytes(*word))
                .collect::<Vec<_>>();
            ClusterGrid::new(&words)
        });
        Frame {
            width: texels[0].x as u32,
            height: texels[0].y as u32,
            pre_exposure: *self.pre_exposure.lock().unwrap(),
            pixels: texels[1..].to_vec(),
            clusters,
        }
    }
}

/// The light clusters a frame built: the grid, as `LightClusterParamsGpu`
/// lays it out, and how many lights each cluster lists.
pub(in crate::lighting) struct ClusterGrid {
    pub(in crate::lighting) tile_size: u32,
    pub(in crate::lighting) tiles: [u32; 2],
    pub(in crate::lighting) slices: u32,
    pub(in crate::lighting) viewport: [u32; 2],
    pub(in crate::lighting) near: f32,
    pub(in crate::lighting) far: f32,
    counts: Vec<u32>,
}

impl ClusterGrid {
    fn new(words: &[u32]) -> Self {
        let grid = Self {
            tile_size: words[0],
            tiles: [words[1], words[2]],
            slices: words[3],
            viewport: [words[6], words[7]],
            near: f32::from_bits(words[8]),
            far: f32::from_bits(words[9]),
            counts: words[PARAM_WORDS as usize..].to_vec(),
        };
        assert!(
            grid.tiles[0] * grid.tiles[1] * grid.slices <= MAX_CLUSTERS,
            "the probe copies every cluster"
        );
        grid
    }

    /// How many lights the cluster over tile (`x`, `y`) in depth `slice`
    /// lists.
    pub(in crate::lighting) fn count(&self, x: u32, y: u32, slice: u32) -> u32 {
        self.counts[((slice * self.tiles[1] + y) * self.tiles[0] + x) as usize]
    }
}

/// One frame's resolved `hdr`, before tone mapping, and its clusters.
pub(in crate::lighting) struct Frame {
    pub(in crate::lighting) width: u32,
    pub(in crate::lighting) height: u32,
    pub(in crate::lighting) pre_exposure: f32,
    pixels: Vec<Vec4>,
    pub(in crate::lighting) clusters: Option<ClusterGrid>,
}

impl Frame {
    pub(in crate::lighting) fn pixel(&self, x: u32, y: u32) -> glam::Vec3 {
        self.rgba(x, y).truncate()
    }

    pub(in crate::lighting) fn rgba(&self, x: u32, y: u32) -> Vec4 {
        self.pixels[(y * self.width + x) as usize]
    }
}

/// Reads back the latest `hdr` at `order` among the post effects.
pub(in crate::lighting) struct PixelProbe {
    order: i32,
}

impl PixelProbe {
    /// Reads back the resolved `hdr` before it is tone mapped.
    pub(in crate::lighting) const RESOLVED: Self = Self { order: 450 };
    /// Reads back the `hdr` before the temporal resolve mixes in earlier
    /// frames.
    pub(in crate::lighting) const UNRESOLVED: Self = Self { order: -100 };
}

impl AcaciaRenderFeature for PixelProbe {
    fn id(&self) -> &'static str {
        "test::lighting_direct_probe"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        self.order
    }

    fn name(&self) -> &str {
        "Direct lighting probe"
    }

    fn in_capture(&self) -> bool {
        false
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let probe = world.resource::<Probe>().clone();
            let pre_exposure = world
                .get_resource::<CurrentRenderCameraOutput>()
                .expect("a camera output")
                .pre_exposure;
            *probe.pre_exposure.lock().unwrap() = pre_exposure;
            let readback = probe.pixels;
            graph.add_compute_pass("lighting_direct_probe", |builder| {
                // What the tone map reads.
                let input = builder.read_scene_color();
                // The pixels leave the graph for the CPU.
                builder.keep();
                builder.set_compute_execute(move |context, resources| {
                    let handle = resources.allocations.texture_handle(input).unwrap();
                    let hdr = resources.textures.view(handle).unwrap();
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("lighting_direct_probe"),
                            layout: &readback.layout,
                            entries: &[
                                BindGroupEntry {
                                    binding: 0,
                                    resource: BindingResource::TextureView(hdr),
                                },
                                whole(1, &readback.buffer),
                            ],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&readback.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(SIZE / 8, SIZE / 8, 1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for PixelProbe {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}

/// Reads back the light clusters the frame built.
pub(in crate::lighting) struct ClusterProbe;

impl AcaciaRenderFeature for ClusterProbe {
    fn id(&self) -> &'static str {
        "test::lighting_direct_cluster_probe"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::PostProcessing)
    }

    fn order(&self) -> i32 {
        450
    }

    fn name(&self) -> &str {
        "Direct lighting cluster probe"
    }

    fn in_capture(&self) -> bool {
        false
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let readback = world.resource::<Probe>().clusters.clone();
            graph.add_compute_pass("lighting_direct_cluster_probe", |builder| {
                let params_id = builder.read_buffer("light_cluster_params");
                let clusters_id = builder.read_buffer("light_clusters");
                // The counts leave the graph for the CPU.
                builder.keep();
                builder.set_compute_execute(move |context, resources| {
                    let params = resources.allocations.buffer(params_id, resources.buffers).unwrap();
                    let clusters = resources.allocations.buffer_handle(clusters_id).unwrap();
                    let clusters = resources.buffers.get(clusters).unwrap();
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("lighting_direct_cluster_probe"),
                            layout: &readback.layout,
                            entries: &[whole(0, params), whole(1, clusters), whole(2, &readback.buffer)],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&readback.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.dispatch_workgroups(MAX_CLUSTERS / 64, 1, 1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ClusterProbe {
    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Buffer("light_cluster_params".into()),
            PipelineSlot::Buffer("light_clusters".into()),
        ]
    }
}
