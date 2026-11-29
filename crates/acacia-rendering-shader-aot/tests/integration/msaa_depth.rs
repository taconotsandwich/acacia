//! A pass that samples the depth a multisampled pass drew reads that depth.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::App;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, ColorTargetState, DepthStencilState,
    FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, ColorWrites, CompareFunction, Extent3d, GpuDevice,
    MultisampleState, PipelineCache, PrimitiveState, SamplerCache, ShaderStages, StencilState,
    TextureDescriptor, TextureDimension, TextureFormat, TexturePool, TextureSampleType,
    TextureStore, TextureUsages, TextureViewDimension,
};
use acacia_render::{RenderCorePlugin, RenderGraph};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use acacia_shader_test_support::shader_backend;

mod nearest_sample;

const SIZE: u32 = 32;
/// The depth the triangle draws at, in the green of the probe's output.
const NEAR: u8 = 64;
/// The depth the frame clears to.
const FAR: u8 = 255;

/// A white triangle over the lower left of the target at depth 0.25, its
/// slanted edge crossing pixels at every fraction.
const DRAW: ShaderVariantSet = ShaderVariantSet {
    name: "msaa_depth_draw",
    root_path: "tests/msaa_depth_draw.wgsl",
    root_source: "
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 0.6),
    );
    return vec4<f32>(corners[index], 0.25, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Writes each pixel's resolved coverage to red and its sampled depth to
/// green.
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "msaa_depth_probe",
    root_path: "tests/msaa_depth_probe.wgsl",
    root_source: "
@group(0) @binding(0) var scene_depth: texture_depth_2d;
@group(0) @binding(1) var coverage: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let covered = textureLoad(coverage, pixel, 0).r;
    return vec4<f32>(covered, textureLoad(scene_depth, pixel, 0), 0.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[DRAW, PROBE];

#[test]
fn a_pass_sampling_multisampled_depth_reads_each_pixels_nearest_sample() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        (
            "acacia-render",
            acacia_render::shader_registry::VARIANT_SETS,
        ),
        ("msaa-depth-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders.clone()));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);

    for sample_count in [1, 4] {
        let pixels = probe(&gpu, &app, &shaders, sample_count);
        let mut partly_covered = 0;
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (covered, depth) = (pixel[0], pixel[1]);
            if covered > 0 && covered < 255 {
                partly_covered += 1;
            }
            // Any sample the triangle covers is nearer than the clear.
            let nearest = if covered > 0 { NEAR } else { FAR };
            assert!(
                depth.abs_diff(nearest) <= 1,
                "at {sample_count}x, pixel {index} with coverage {covered} sampled depth \
                 {depth}, not {nearest}"
            );
        }
        if sample_count > 1 {
            assert!(partly_covered > 0, "the slanted edge splits some pixels");
        }
    }
}

/// Draws the triangle at `sample_count` samples per pixel and returns what
/// a single-sampled pass after it reads, as rgba8 pixels.
fn probe(gpu: &GpuDevice, app: &App, shaders: &ShaderLibrary, sample_count: u32) -> Vec<u8> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let output = textures.create(
        gpu,
        &TextureDescriptor {
            label: "msaa_depth_output",
            size: Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );

    let draw = Arc::new(draw_pipeline(gpu, shaders, sample_count));
    let (probe_layout, probe) = probe_pipeline(gpu, shaders);
    let (probe_layout, probe) = (Arc::new(probe_layout), Arc::new(probe));

    let mut graph = RenderGraph::new(SIZE, SIZE);
    graph.set_sample_count(sample_count);
    graph.add_pass("draw", |builder| {
        builder.write_color("coverage", TextureFormat::Rgba8Unorm);
        builder.write_depth("depth", TextureFormat::Depth32Float);
        builder.set_execute(move |context, _| {
            context.pass().set_pipeline(&draw);
            context.pass().draw(0..3, 0..1);
        });
    });
    graph.import_texture("output", output);
    graph.add_pass("probe", |builder| {
        builder.read("depth");
        builder.read("coverage");
        builder.write_to("output");
        builder.set_execute(move |context, resources| {
            let view = |name: &str| {
                let handle = resources
                    .allocations
                    .texture_handle(resources.resource_names[name])
                    .unwrap();
                resources.textures.view(handle).unwrap()
            };
            let bind_group = resources
                .gpu
                .create_bind_group(&BindGroupDescriptor {
                    label: Some("msaa_depth_probe"),
                    layout: &probe_layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(view("depth")),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(view("coverage")),
                        },
                    ],
                })
                .unwrap();
            context.pass().set_pipeline(&probe);
            context.pass().set_bind_group(0, &bind_group, &[]);
            context.pass().draw(0..3, 0..1);
        });
    });
    graph.set_output("output");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            &app.world,
        )
        .unwrap();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn draw_pipeline(gpu: &GpuDevice, shaders: &ShaderLibrary, sample_count: u32) -> RenderPipeline {
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("msaa_depth_draw"),
            package: shaders
                .package(&VariantKey::new("msaa_depth_draw", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("msaa_depth_draw"),
            bind_group_layouts: &[],
            immediate_size: 0,
        })
        .unwrap();
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("msaa_depth_draw"),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format: TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState::default(),
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::Less),
            stencil: StencilState::default(),
            bias: Default::default(),
        }),
        multisample: MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
    .unwrap()
}

fn probe_pipeline(gpu: &GpuDevice, shaders: &ShaderLibrary) -> (BindGroupLayout, RenderPipeline) {
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("msaa_depth_probe"),
            package: shaders
                .package(&VariantKey::new("msaa_depth_probe", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let texture = |binding, sample_type| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty: BindingType::Texture {
            sample_type,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let bind_group_layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("msaa_depth_probe"),
            entries: &[
                texture(0, TextureSampleType::Depth),
                texture(1, TextureSampleType::Float { filterable: false }),
            ],
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("msaa_depth_probe"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("msaa_depth_probe"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: PipelineCompilationOptions::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: PipelineCompilationOptions::default(),
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: None,
            multisample: MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        })
        .unwrap();
    (bind_group_layout, pipeline)
}
