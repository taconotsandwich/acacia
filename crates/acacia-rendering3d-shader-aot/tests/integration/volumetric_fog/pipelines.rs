//! The test scene's draw and the probe that reads `hdr` back.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, Buffer,
    BufferBindingType, BufferDescriptor, ColorTargetState, ComputePipeline,
    ComputePipelineDescriptor, DepthStencilState, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline as GpuPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{
    BufferUsages, ColorWrites, CompareFunction, GpuDevice, MultisampleState, PrimitiveState,
    ShaderStages, StencilState, TextureSampleType, TextureViewDimension,
};
use acacia_render::RenderTargetSettings;
use acacia_shader::{ShaderLibrary, ShaderVariantSet, VariantKey};

use super::PIXEL_BYTES;

/// Fills the view with one pre-exposed colour, the left half at one depth
/// and the right half at another.
const SCENE: ShaderVariantSet = ShaderVariantSet {
    name: "volumetric_fog_scene",
    root_path: "tests/volumetric_fog_scene.wgsl",
    root_source: "
struct Scene {
    color: vec4<f32>,
    left_depth: f32,
    right_depth: f32,
    split: f32,
    _padding: f32,
};

@group(0) @binding(0) var<uniform> scene: Scene;

struct Surface {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> Surface {
    var surface: Surface;
    surface.color = scene.color;
    surface.depth = select(scene.right_depth, scene.left_depth, position.x < scene.split);
    return surface;
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Copies each pixel of the resolved `hdr` into a buffer the test reads.
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "volumetric_fog_probe",
    root_path: "tests/volumetric_fog_probe.wgsl",
    root_source: "
@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> pixels: array<vec4<f32>>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(hdr);
    if id.x >= size.x || id.y >= size.y {
        return;
    }
    pixels[id.y * size.x + id.x] = textureLoad(hdr, vec2<i32>(id.xy), 0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

pub(super) const TEST_SHADERS: &[ShaderVariantSet] = &[SCENE, PROBE];

#[derive(Clone)]
pub(super) struct FogPipelines {
    pub(super) scene: Arc<GpuPipeline>,
    pub(super) scene_layout: Arc<BindGroupLayout>,
    pub(super) probe: Arc<ComputePipeline>,
    pub(super) probe_layout: Arc<BindGroupLayout>,
    pub(super) pixels: Arc<Buffer>,
}

impl Resource for FogPipelines {}

pub(super) fn fog_pipelines(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    settings: RenderTargetSettings,
) -> FogPipelines {
    let module = |name: &str| {
        gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some(name),
            package: shaders
                .package(&VariantKey::new(name, BTreeSet::new()))
                .unwrap(),
        })
        .unwrap()
    };
    let scene_layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("volumetric_fog_scene"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
        .unwrap();
    let scene_module = module("volumetric_fog_scene");
    let scene = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("volumetric_fog_scene"),
            layout: Some(
                &gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                    label: Some("volumetric_fog_scene"),
                    bind_group_layouts: &[Some(&scene_layout)],
                    immediate_size: 0,
                })
                .unwrap(),
            ),
            vertex: VertexState {
                module: &scene_module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &scene_module,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: settings.hdr_format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: settings.depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Always),
                stencil: StencilState::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: settings.sample_count,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
        .unwrap();
    let probe_layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("volumetric_fog_probe"),
            entries: &[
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
            ],
        })
        .unwrap();
    let probe_module = module("volumetric_fog_probe");
    let probe = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("volumetric_fog_probe"),
            layout: Some(
                &gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
                    label: Some("volumetric_fog_probe"),
                    bind_group_layouts: &[Some(&probe_layout)],
                    immediate_size: 0,
                })
                .unwrap(),
            ),
            module: &probe_module,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })
        .unwrap();
    let pixels = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("volumetric_fog_pixels"),
            size: PIXEL_BYTES,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
        })
        .unwrap();
    FogPipelines {
        scene: Arc::new(scene),
        scene_layout: Arc::new(scene_layout),
        probe: Arc::new(probe),
        probe_layout: Arc::new(probe_layout),
        pixels: Arc::new(pixels),
    }
}
