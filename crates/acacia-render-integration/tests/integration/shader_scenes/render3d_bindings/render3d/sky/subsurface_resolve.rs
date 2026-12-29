//! Actual nearest-alpha resolve retains native RGB and source MSAA samples.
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
const SOURCE: &str = "
#import \"../shaders/pbr/gbuffer_encode.wgsl\"
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
fn payload_for(sample: u32) -> f32 {
    return encode_subsurface_payload(f32(64u * (sample + 1u)) / 255.0, f32(sample) / 127.0);
}
#ifdef PROBE
@group(0) @binding(0) var emissive: texture_2d<f32>;
@group(0) @binding(1) var ordinary: texture_2d<f32>;
@group(0) @binding(2) var model: texture_2d<u32>;
@group(0) @binding(3) var samples: texture_multisampled_2d<f32>;
@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(pos.xy);
    let sharp = textureLoad(emissive, pixel, 0);
    let rgb = textureLoad(ordinary, pixel, 0).rgb;
    let nearest = select(0u, 1u, u32(pixel.x) % 3u == 0u);
    let rgb_bad = any(sharp.rgb != rgb) || any(rgb != vec3<f32>(0.1875, 0.1875, 0.375));
    // x4 is wholly ordinary. x6 selects ordinary sample1 beside packed
    // sample0/sample2; only that ordinary coefficient contributes to alpha.
    var expected_alpha = payload_for(nearest);
    if pixel.x == 4 { expected_alpha = textureLoad(ordinary, pixel, 0).a; }
    if pixel.x == 6 { expected_alpha = unpack2x16float(pack2x16float(vec2<f32>(payload_for(1u) * 0.25, 0.0))).x; }
    let expected_model = select((nearest + 1u) << 4u, 0u, pixel.x == 4 || pixel.x == 6);
    let payload_bad = sharp.a != expected_alpha || textureLoad(model, pixel, 0).r != expected_model;
    var samples_bad = false;
    for (var s = 0u; s < 4u; s += 1u) {
        var expected = vec4<f32>(0.0);
        if s < 3u { expected = vec4<f32>(f32(s + 1u) * 0.125, 0.25, 0.5, payload_for(s)); }
        samples_bad = samples_bad || any(textureLoad(samples, pixel, i32(s)) != expected);
    }
    return vec4<f32>(f32(rgb_bad), f32(payload_bad), f32(samples_bad), 1.0);
}
#else
struct Outputs {
    @location(0) emissive: vec4<f32>,
    @location(1) ordinary: vec4<f32>,
    @location(2) model: vec4<u32>,
    @builtin(frag_depth) depth: f32,
};
@fragment
fn fs_main(@builtin(position) pos: vec4<f32>, @builtin(sample_index) sample: u32) -> Outputs {
    var depth = array<f32, 4>(0.75, 0.25, 0.5, 1.0);
    if u32(pos.x) % 3u == 1u { depth = array<f32, 4>(0.25, 0.75, 0.5, 1.0); }
    if u32(pos.x) % 3u == 2u { depth = array<f32, 4>(0.25, 0.25, 0.5, 1.0); }
    var result: Outputs;
    result.emissive = vec4<f32>(f32(sample + 1u) * 0.125, 0.25, 0.5, payload_for(sample));
    result.ordinary = result.emissive;
    let ordinary_sample = u32(pos.x) == 4u || ((u32(pos.x) == 5u || u32(pos.x) == 6u) && sample == 1u)
        || (u32(pos.x) == 7u && sample == 2u);
    result.model = vec4<u32>(select((sample + 1u) << 4u, 0u, ordinary_sample), 0u, 0u, 0u);
    result.depth = depth[sample];
    return result;
}
#endif
";
pub(crate) const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "subsurface_resolve_test",
    root_path: "tests/subsurface_resolve_test.wgsl",
    root_source: SOURCE,
    includes: acacia_material::shader_registry::PBR_GBUFFER.includes,
    define_sets: &[&[], &["PROBE"]],
}];

pub fn qualify(gpu: &GpuDevice) {
    let registry = crate::shader_scenes::shader_registry(vec![
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("subsurface-resolve-test", SHADERS),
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
                (0..4)
                    .map(|binding| BindGroupLayoutEntry {
                        binding,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: if binding == 2 {
                                TextureSampleType::Uint
                            } else {
                                TextureSampleType::Float { filterable: false }
                            },
                            view_dimension: TextureViewDimension::D2,
                            multisampled: binding == 3,
                        },
                        count: None,
                    })
                    .collect::<Vec<_>>(),
            )
            .with_label("subsurface_resolve_test"),
        )
        .unwrap();
    let mut pipelines = Vec::new();
    for probe in [false, true] {
        let defines = if probe {
            BTreeSet::from(["PROBE".to_owned()])
        } else {
            BTreeSet::new()
        };
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("subsurface_resolve_test"),
                package: shaders
                    .package(&VariantKey::new("subsurface_resolve_test", defines))
                    .unwrap(),
            })
            .unwrap();
        let group_layouts = [Some(&layout)];
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("subsurface_resolve_test"),
                bind_group_layouts: if probe { &group_layouts } else { &[] },
                immediate_size: 0,
            })
            .unwrap();
        let formats = if probe {
            vec![TextureFormat::Rgba8Unorm]
        } else {
            vec![
                TextureFormat::Rgba16Float,
                TextureFormat::Rgba16Float,
                TextureFormat::Rgba8Uint,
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
                label: Some("subsurface_resolve_test"),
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
        .with_label("subsurface_resolve_test"),
    );
    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.set_sample_count(4);
    let draw = Arc::clone(&pipelines[0]);
    graph.add_pass("subsurface_resolve_draw", |builder| {
        builder.write_color_with_clear("emissive", TextureFormat::Rgba16Float, Color::TRANSPARENT);
        builder.write_color_with_clear("ordinary", TextureFormat::Rgba16Float, Color::TRANSPARENT);
        builder.write_color_with_clear("model", TextureFormat::Rgba8Uint, Color::TRANSPARENT);
        builder.write_depth("depth", TextureFormat::Depth32Float);
        builder.set_packed_alpha("emissive", "model", "depth");
        builder.set_execute(move |context, _| {
            context.pass().set_pipeline(&draw);
            context.pass().draw(0..3, 0..1);
        });
    });
    graph.import_texture("output", output);
    let probe = Arc::clone(&pipelines[1]);
    graph.add_pass("subsurface_resolve_probe", |builder| {
        let emissive = builder.read("emissive");
        let ordinary = builder.read("ordinary");
        let model = builder.read("model");
        let emissive_msaa = builder.read_multisampled("emissive");
        builder.write_to("output");
        builder.set_execute(move |context, resources| {
            let ids = [emissive, ordinary, model, emissive_msaa];
            let views: Vec<_> = ids
                .iter()
                .enumerate()
                .map(|(binding, &id)| {
                    let handle = if binding == 3 {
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
                    label: Some("subsurface_resolve_test"),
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
            "pixel{pixel}: nativeRGB, nearestalpha/model, retainedMSAAsamples errors"
        );
    }
    eprintln!(
        "nativeRGB exact; nearestalpha/model select same strictmin/firsttie sample in both depth orders; all4 source samples retained, including uncovered sample"
    );
}
