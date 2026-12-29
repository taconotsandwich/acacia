//! Actual packed resolve separates averaged fields from exact GI and UV metadata.
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::CompareFunction;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindingResource, FragmentState, PipelineLayoutDescriptor,
    RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, PipelineCache, SamplerCache, TexturePool, TextureStore,
};
use acacia_render::{RenderCorePlugin, engine::RhiRenderGraph};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, Color, ColorTargetState, ColorWrites,
    DepthStencilState, Extent3d, MultisampleState, PrimitiveState, ShaderStages, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet, VariantKey};

const SIZE: u32 = 8;
const SOURCE: &str = r#"
#import "../shaders/common/gbuffer_codec.wgsl"
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(index & 1u) * 4 - 1), f32(i32(index & 2u) * 2 - 1), 0.0, 1.0);
}
fn row(sample: u32) -> u32 {
    return array<u32, 4>(0xffffffffu, 0x12345678u, 0x00010000u, 0u)[sample];
}
fn vector(sample: u32) -> vec3<f32> {
    return array<vec3<f32>, 4>(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.25, 0.0), vec3<f32>(0.0, 0.0, 0.5), vec3<f32>(0.0))[sample];
}
#ifdef PROBE
@group(0) @binding(0) var albedo: texture_2d<u32>;
@group(0) @binding(1) var normal: texture_2d<u32>;
@group(0) @binding(2) var mr: texture_2d<u32>;
@group(0) @binding(3) var samples: texture_multisampled_2d<f32>;
@group(0) @binding(4) var raw_normal: texture_multisampled_2d<u32>;
@fragment fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let a = textureLoad(albedo, pixel, 0);
    let n = textureLoad(normal, pixel, 0);
    let m = gbuffer_mr(textureLoad(mr, pixel, 0));
#ifdef NONBLACK
    let background = vec3<f32>(0.25, 0.5, 0.75);
    let clear_albedo = vec4<f32>(64.0, 128.0, 191.0, 128.0) / 255.0;
    let clear_mr = vec3<f32>(64.0 / 255.0, 128.0 / 255.0, 0.5);
    let mixed_albedo = vec4<f32>(40.0, 56.0, 96.0, 70.0) / 255.0;
    let mixed_mr = vec3<f32>(40.0 / 255.0, 80.0 / 255.0, 0.875);
#else
    let background = vec3<f32>(0.0);
    let clear_albedo = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let clear_mr = vec3<f32>(0.0, 0.0, 1.0);
    let mixed_albedo = vec4<f32>(24.0, 24.0, 48.0, 102.0) / 255.0;
    let mixed_mr = vec3<f32>(24.0 / 255.0, 48.0 / 255.0, 1.0);
#endif
    let empty = pixel.y >= 6;
    var metadata_bad = false;
    var continuous_bad = false;
    if empty {
        metadata_bad = gbuffer_gi(a) != 0u || any(gbuffer_lightmap_uv(n) != vec2<f32>(0.0));
        continuous_bad = any(abs(gbuffer_albedo(a) - clear_albedo) > vec4<f32>(0.00001))
            || any(abs(m - clear_mr) > vec3<f32>(0.00002));
        if dot(background, background) == 0.0 { continuous_bad = continuous_bad || any(gbuffer_normal(n) != vec3<f32>(0.0)); }
        else { continuous_bad = continuous_bad || dot(gbuffer_normal(n), normalize(background)) < 0.999999; }
    } else {
        let nearest = select(0u, 1u, u32(pixel.x) % 3u == 0u);
        metadata_bad = gbuffer_gi(a) != row(nearest) || any(abs(gbuffer_lightmap_uv(n) - vec2<f32>(f32(nearest) * 0.25, 0.5)) > vec2<f32>(0.5 / 65535.0 + 0.0000001));
        continuous_bad = any(abs(gbuffer_albedo(a) - mixed_albedo) > vec4<f32>(0.00001))
            || any(abs(m - mixed_mr) > vec3<f32>(0.00002))
            || dot(gbuffer_normal(n), normalize(vec3<f32>(1.0, 0.25, 0.5) + background)) < 0.999999;
    }
    var raw_bad = false;
    for (var i = 0u; i < 4u; i++) {
        var expected = vector(i);
        if empty || i == 3u { expected = background; }
        raw_bad = raw_bad || any(textureLoad(samples, pixel, i).xyz != expected);
        var direction = expected;
        if !empty && i != 3u { direction = normalize(expected); }
        let raw = textureLoad(raw_normal, pixel, i);
        raw_bad = raw_bad || any(abs(gbuffer_normal(raw) - direction) > vec3<f32>(0.00005));
        if empty || i == 3u { raw_bad = raw_bad || any(gbuffer_lightmap_uv(raw) != vec2<f32>(0.0)); }
    }
    let sentinel_bad = any(gbuffer_pack_direction(vec3<f32>(0.0)) != vec2<u32>(0u)) || any(gbuffer_normal(vec4<u32>(0u)) != vec3<f32>(0.0));
    return vec4<f32>(f32(metadata_bad), f32(continuous_bad), f32(raw_bad || sentinel_bad), 1.0);
}
#else
struct Outputs {
    @location(0) albedo: vec4<u32>,
    @location(1) normal: vec4<u32>,
    @location(2) mr: vec2<u32>,
    @location(3) float_normal: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};
@fragment fn fs_main(@builtin(position) position: vec4<f32>, @builtin(sample_index) sample: u32) -> Outputs {
    if position.y >= 6.0 { discard; }
    var depths = array<f32, 4>(0.75, 0.25, 0.5, 1.0);
    if u32(position.x) % 3u == 1u { depths = array<f32, 4>(0.25, 0.75, 0.5, 1.0); }
    if u32(position.x) % 3u == 2u { depths = array<f32, 4>(0.25, 0.25, 0.5, 1.0); }
    let value = f32(16u * (sample + 1u)) / 255.0;
    return Outputs(gbuffer_pack_albedo(vec4<f32>(value, 32.0 / 255.0, 64.0 / 255.0, 0.2), row(sample)),
        gbuffer_pack_normal(vector(sample), vec2<f32>(f32(sample) * 0.25, 0.5)),
        gbuffer_pack_mr(vec2<f32>(value, 64.0 / 255.0), 1.0), vec4<f32>(vector(sample), 1.0), depths[sample]);
}
#endif
"#;
pub(crate) const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "packed_carrier_test",
    root_path: "tests/packed_carrier_test.wgsl",
    root_source: SOURCE,
    includes: acacia_material::shader_registry::PBR_GBUFFER.includes,
    define_sets: &[&[], &["PROBE"], &["NONBLACK", "PROBE"]],
}];

pub fn qualify(gpu: &GpuDevice) {
    for nonblack in [false, true] {
        run(gpu, nonblack);
    }
}

fn run(gpu: &GpuDevice, nonblack: bool) {
    let registry = crate::shader_scenes::shader_registry(vec![
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("packed-carrier-test", SHADERS),
    ]);
    let shaders = Arc::new(acacia_shader_test_support::shared_library(
        &registry,
        acacia_shader_test_support::shader_backend(gpu),
    ));
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);
    let layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(
                (0..5)
                    .map(|binding| BindGroupLayoutEntry {
                        binding,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: if binding != 3 {
                                TextureSampleType::Uint
                            } else {
                                TextureSampleType::Float { filterable: false }
                            },
                            view_dimension: TextureViewDimension::D2,
                            multisampled: binding >= 3,
                        },
                        count: None,
                    })
                    .collect::<Vec<_>>(),
            )
            .with_label("packed_carrier_test"),
        )
        .unwrap();
    let mut pipelines = Vec::new();
    for probe in [false, true] {
        let defines = if probe {
            if nonblack {
                BTreeSet::from(["NONBLACK".to_owned(), "PROBE".to_owned()])
            } else {
                BTreeSet::from(["PROBE".to_owned()])
            }
        } else {
            BTreeSet::new()
        };
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("packed_carrier_test"),
                package: shaders
                    .package(&VariantKey::new("packed_carrier_test", defines))
                    .unwrap(),
            })
            .unwrap();
        let group_layouts = [Some(&layout)];
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("packed_carrier_test"),
                bind_group_layouts: if probe { &group_layouts } else { &[] },
                immediate_size: 0,
            })
            .unwrap();
        let formats = if probe {
            vec![TextureFormat::Rgba8Unorm]
        } else {
            vec![
                TextureFormat::Rgba16Uint,
                TextureFormat::Rgba16Uint,
                TextureFormat::Rg16Uint,
                TextureFormat::Rgba16Float,
            ]
        };
        let targets: Vec<_> = formats
            .into_iter()
            .map(|format| {
                Some(ColorTargetState {
                    format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })
            })
            .collect();
        pipelines.push(Arc::new(
            gpu.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("packed_carrier_test"),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    targets: &targets,
                    compilation_options: Default::default(),
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: (!probe).then_some(DepthStencilState {
                    format: TextureFormat::Depth32Float,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: MultisampleState {
                    count: if probe { 1 } else { 4 },
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
            .unwrap(),
        ));
    }
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let mut texture_pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let output = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("packed_carrier_test"),
    );
    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.set_sample_count(4);
    if nonblack {
        graph.set_clear_color(Color {
            r: 0.25,
            g: 0.5,
            b: 0.75,
            a: 0.5,
        });
    }
    let draw = Arc::clone(&pipelines[0]);
    graph.add_pass("packed_carrier_draw", |builder| {
        builder.write_color("albedo", TextureFormat::Rgba16Uint);
        builder.write_color("normal", TextureFormat::Rgba16Uint);
        builder.write_color("metallic_roughness", TextureFormat::Rg16Uint);
        builder.write_color("float_normal", TextureFormat::Rgba16Float);
        builder.write_depth("depth", TextureFormat::Depth32Float);
        builder.set_packed_color("albedo", "depth", acacia_render::resource::PackedColorKind::Albedo);
        builder.set_packed_color("normal", "depth", acacia_render::resource::PackedColorKind::Normal);
        builder.set_packed_color(
            "metallic_roughness",
            "depth",
            acacia_render::resource::PackedColorKind::MetallicRoughness,
        );
        builder.set_packed_normal_source("normal", "float_normal");
        builder.set_execute(move |context, _| {
            context.pass().set_pipeline(&draw);
            context.pass().draw(0..3, 0..1);
        });
    });
    graph.import_texture("output", output);
    let probe = Arc::clone(&pipelines[1]);
    graph.add_pass("packed_carrier_probe", |builder| {
        let albedo = builder.read("albedo");
        let normal = builder.read("normal");
        let metallic_roughness = builder.read("metallic_roughness");
        let float_normal_msaa = builder.read_multisampled("float_normal");
        let normal_msaa = builder.read_multisampled("normal");
        builder.write_to("output");
        builder.set_execute(move |context, resources| {
            let ids = [albedo, normal, metallic_roughness, float_normal_msaa, normal_msaa];
            let views: Vec<_> = ids
                .iter()
                .enumerate()
                .map(|(binding, &id)| {
                    let handle = if binding >= 3 {
                        resources.allocations.attachment_handle(id)
                    } else {
                        resources.allocations.texture_handle(id)
                    }
                    .unwrap();
                    resources.textures.view(handle).unwrap()
                })
                .collect();
            let entries: Vec<_> = views
                .iter()
                .enumerate()
                .map(|(binding, view)| BindGroupEntry {
                    binding: binding as u32,
                    resource: BindingResource::TextureView(view),
                })
                .collect();
            let group = resources
                .gpu
                .create_bind_group(&BindGroupDescriptor {
                    lifetime: acacia_rhi::BindGroupLifetime::Transient,
                    label: Some("packed_carrier_test"),
                    layout: &layout,
                    entries: &entries,
                })
                .unwrap();
            context.pass().set_pipeline(&probe);
            context.pass().set_bind_group(0, &group, &[]);
            context.pass().draw(0..3, 0..1);
        });
    });
    graph.set_output("output");
    graph
        .execute_with_world(
            gpu,
            &mut texture_pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &PipelineCache::new(),
            &BindGroupStore::new(),
            &SamplerCache::new(),
            &app.world,
        )
        .unwrap();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    assert_eq!(pixels.len(), (SIZE * SIZE * 4) as usize);
    for (pixel, value) in pixels.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(
            value,
            &[0, 0, 0, 255],
            "pixel{pixel}: GI/UV metadata, continuous fields, raw normal/sentinel errors"
        );
    }
}
