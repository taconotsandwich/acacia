//! A pass that samples an integer target a multisampled pass drew reads,
//! at each pixel, the value of the pixel's nearest depth sample.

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

const SIZE: u32 = 32;
/// The value the near triangle writes.
const NEAR: u8 = 5;
/// The value the far triangle writes, above the near one's so that the
/// largest of a pixel's samples is not its nearest.
const FAR: u8 = 9;

/// A near triangle over the lower left at depth 0.25 and a far one over the
/// lower right at depth 0.75, their slanted edges crossing pixels at every
/// fraction. Each writes its coverage, near in red and far in green, and
/// its value to the integer target.
const DRAW: ShaderVariantSet = ShaderVariantSet {
    name: "msaa_nearest_sample_draw",
    root_path: "tests/msaa_nearest_sample_draw.wgsl",
    root_source: "
struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) value: u32,
}

struct Targets {
    @location(0) coverage: vec4<f32>,
    @location(1) value: vec4<u32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(-1.0, 0.6),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 0.6),
    );
    let near = index < 3u;
    var vertex: Vertex;
    vertex.position = vec4<f32>(corners[index], select(0.75, 0.25, near), 1.0);
    vertex.value = select(9u, 5u, near);
    return vertex;
}

@fragment
fn fs_main(vertex: Vertex) -> Targets {
    var targets: Targets;
    targets.coverage = select(
        vec4<f32>(0.0, 1.0, 0.0, 1.0),
        vec4<f32>(1.0, 0.0, 0.0, 1.0),
        vertex.value == 5u,
    );
    targets.value = vec4<u32>(vertex.value, 0u, 0u, 0u);
    return targets;
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Writes each pixel's resolved coverage to red and green and its sampled
/// integer value to blue.
const PROBE: ShaderVariantSet = ShaderVariantSet {
    name: "msaa_nearest_sample_probe",
    root_path: "tests/msaa_nearest_sample_probe.wgsl",
    root_source: "
@group(0) @binding(0) var coverage: texture_2d<f32>;
@group(0) @binding(1) var value: texture_2d<u32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let covered = textureLoad(coverage, pixel, 0);
    let sampled = textureLoad(value, pixel, 0).r;
    return vec4<f32>(covered.r, covered.g, f32(sampled) / 255.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[DRAW, PROBE];

#[test]
fn a_pass_sampling_a_multisampled_integer_target_reads_its_nearest_samples_value() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        (
            "acacia-render",
            acacia_render::shader_registry::VARIANT_SETS,
        ),
        ("msaa-nearest-sample-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders.clone()));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);

    for sample_count in [1, 4] {
        let pixels = probe(&gpu, &app, &shaders, sample_count);
        let (mut near_and_far, mut far_and_clear) = (0, 0);
        for (index, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (near, far, value) = (pixel[0], pixel[1], pixel[2]);
            if near > 0 && near < 255 && far > 0 {
                near_and_far += 1;
            }
            if near == 0 && far > 0 && far < 255 {
                far_and_clear += 1;
            }
            // A sample of the near triangle is nearer than one of the far
            // triangle, which is nearer than the clear.
            let nearest = if near > 0 {
                NEAR
            } else if far > 0 {
                FAR
            } else {
                0
            };
            assert_eq!(
                value, nearest,
                "at {sample_count}x, pixel {index} with near coverage {near} and far \
                 coverage {far} sampled {value}, not {nearest}"
            );
        }
        if sample_count > 1 {
            assert!(near_and_far > 0, "the near edge splits some pixels");
            assert!(far_and_clear > 0, "the far edge splits some pixels");
        }
    }
}

/// Draws the triangles at `sample_count` samples per pixel and returns what
/// a single-sampled pass after them reads, as rgba8 pixels.
fn probe(gpu: &GpuDevice, app: &App, shaders: &ShaderLibrary, sample_count: u32) -> Vec<u8> {
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let output = textures.create(
        gpu,
        &TextureDescriptor {
            label: "msaa_nearest_sample_output",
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
        builder.write_color("value", TextureFormat::Rgba8Uint);
        builder.write_depth("depth", TextureFormat::Depth32Float);
        builder.set_execute(move |context, _| {
            context.pass().set_pipeline(&draw);
            context.pass().draw(0..6, 0..1);
        });
    });
    graph.import_texture("output", output);
    graph.add_pass("probe", |builder| {
        builder.read("coverage");
        builder.read("value");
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
                    label: Some("msaa_nearest_sample_probe"),
                    layout: &probe_layout,
                    entries: &[
                        BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(view("coverage")),
                        },
                        BindGroupEntry {
                            binding: 1,
                            resource: BindingResource::TextureView(view("value")),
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
            label: Some("msaa_nearest_sample_draw"),
            package: shaders
                .package(&VariantKey::new(
                    "msaa_nearest_sample_draw",
                    BTreeSet::new(),
                ))
                .unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("msaa_nearest_sample_draw"),
            bind_group_layouts: &[],
            immediate_size: 0,
        })
        .unwrap();
    let target = |format| {
        Some(ColorTargetState {
            format,
            blend: None,
            write_mask: ColorWrites::ALL,
        })
    };
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("msaa_nearest_sample_draw"),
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
            targets: &[
                target(TextureFormat::Rgba8Unorm),
                target(TextureFormat::Rgba8Uint),
            ],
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
            label: Some("msaa_nearest_sample_probe"),
            package: shaders
                .package(&VariantKey::new(
                    "msaa_nearest_sample_probe",
                    BTreeSet::new(),
                ))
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
            label: Some("msaa_nearest_sample_probe"),
            entries: &[
                texture(0, TextureSampleType::Float { filterable: false }),
                texture(1, TextureSampleType::Uint),
            ],
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("msaa_nearest_sample_probe"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("msaa_nearest_sample_probe"),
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
