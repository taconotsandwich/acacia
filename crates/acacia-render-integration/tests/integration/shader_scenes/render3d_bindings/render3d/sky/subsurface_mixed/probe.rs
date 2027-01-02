use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineLayoutDescriptor,
    RenderPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_render::AcaciaRenderer as FeaturePipeline;
use acacia_render::RenderPassEvent;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ColorTargetState, ColorWrites, Extent3d,
    MultisampleState, PrimitiveState, ShaderStages, TextureAspect, TextureDimension, TextureFormat, TextureSampleType,
    TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderVariantSet, VariantKey};

pub(in super::super) const SIZE: u32 = 32;
pub(in super::super) const RECORDS: u32 = 14;
const SOURCE: &str = "
@group(0) @binding(0) var models: texture_multisampled_2d<u32>;
@group(0) @binding(1) var emissives: texture_multisampled_2d<f32>;
@group(0) @binding(2) var depths: texture_depth_multisampled_2d;
@group(0) @binding(3) var model: texture_2d<u32>;
@group(0) @binding(4) var emissive: texture_2d<f32>;
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(index & 1u) * 4 - 1), f32(i32(index & 2u) * 2 - 1), 0.0, 1.0);
}
fn bytes(bits: u32) -> vec4<u32> {
    return vec4<u32>(bits, bits >> 8u, bits >> 16u, bits >> 24u) & vec4<u32>(255u);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let x = u32(pos.x);
    let record = x % 14u;
    let pixel = vec2<i32>(i32(x / 14u), i32(pos.y));
    if record < 4u { return textureLoad(models, pixel, i32(record)); }
    if record < 8u {
        let sample = i32(record - 4u);
        let t = pack2x16float(vec2<f32>(textureLoad(emissives, pixel, sample).a, 0.0));
        return vec4<u32>(t & 255u, (t >> 8u) & 255u,
            u32(textureLoad(depths, pixel, sample) < 1.0), 0u);
    }
    if record < 12u { return bytes(bitcast<u32>(textureLoad(depths, pixel, i32(record - 8u)))); }
    if record == 12u { return textureLoad(model, pixel, 0); }
    let t = pack2x16float(vec2<f32>(textureLoad(emissive, pixel, 0).a, 0.0));
    return vec4<u32>(t & 255u, (t >> 8u) & 255u, 0u, 0u);
}
";
pub(crate) const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "subsurface_mixed_probe",
    root_path: "tests/subsurface_mixed_probe.wgsl",
    root_source: SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

pub(in super::super) struct Probe {
    layout: BindGroupLayout,
    pipeline: RenderPipeline,
}

impl Probe {
    pub(in super::super) fn new(gpu: &GpuDevice) -> Arc<Self> {
        let registry = crate::shader_scenes::shader_registry(vec![("subsurface-mixed-probe", SHADERS)]);
        let shaders =
            acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu));
        let layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(
                    (0..5)
                        .map(|binding| BindGroupLayoutEntry {
                            binding,
                            visibility: ShaderStages::FRAGMENT,
                            ty: BindingType::Texture {
                                sample_type: match binding {
                                    0 | 3 => TextureSampleType::Uint,
                                    2 => TextureSampleType::Depth,
                                    _ => TextureSampleType::Float { filterable: false },
                                },
                                view_dimension: TextureViewDimension::D2,
                                multisampled: binding < 3,
                            },
                            count: None,
                        })
                        .collect::<Vec<_>>(),
                )
                .with_label("subsurface_mixed_probe"),
            )
            .unwrap();
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("subsurface_mixed_probe"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            })
            .unwrap();
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("subsurface_mixed_probe"),
                package: shaders
                    .package(&VariantKey::new("subsurface_mixed_probe", BTreeSet::new()))
                    .unwrap(),
            })
            .unwrap();
        let pipeline = gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("subsurface_mixed_probe"),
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
                    targets: &[Some(ColorTargetState {
                        format: TextureFormat::Rgba8Uint,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
            .unwrap();
        Arc::new(Self { layout, pipeline })
    }

    pub(in super::super) fn install(self: &Arc<Self>, app: &mut App, gpu: &GpuDevice) -> Capture {
        let target = app.world.resource_mut::<TextureStore>().create(
            gpu,
            &acacia_rhi::TextureDescriptor::new(
                Extent3d {
                    width: SIZE * RECORDS,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Uint,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("subsurface_mixed_probe"),
        );
        let source = Arc::new(Mutex::new(String::new()));
        let feature = Diagnostic {
            probe: Arc::clone(self),
            target,
            source: Arc::clone(&source),
        };
        app.world
            .resource_mut::<FeaturePipeline>()
            .add_feature(Box::new(feature));
        Capture { target, source }
    }
}

pub(in super::super) struct Capture {
    target: GpuTextureId,
    source: Arc<Mutex<String>>,
}

impl Capture {
    pub(in super::super) fn read(self, app: &App, gpu: &GpuDevice) -> (Vec<u8>, String) {
        let textures = app.world.resource::<TextureStore>();
        let bytes = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(self.target).unwrap(),
            SIZE * RECORDS,
            SIZE,
        ));
        assert_eq!(
            bytes.len(),
            (SIZE * RECORDS * SIZE * 4) as usize,
            "diagnostic readback extent"
        );
        let source = self.source.lock().unwrap().clone();
        assert!(
            !source.is_empty(),
            "diagnostic feature must execute in the scene output"
        );
        (bytes, source)
    }
}

struct Diagnostic {
    probe: Arc<Probe>,
    target: GpuTextureId,
    source: Arc<Mutex<String>>,
}

impl AcaciaRenderFeature for Diagnostic {
    fn id(&self) -> &'static str {
        "test::subsurface_mixed_probe"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        -100
    }
    fn name(&self) -> &str {
        "Subsurface mixed-sample diagnostic"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            assert_eq!(graph.sample_count(), 4);
            *self.source.lock().unwrap() = graph.scene_color().to_owned();
            graph.import_texture("subsurface_mixed_probe", self.target);
            let probe = Arc::clone(&self.probe);
            graph.add_pass("subsurface_mixed_probe", |builder| {
                let model_msaa = builder.read_multisampled("model");
                let emissive_msaa = builder.read_multisampled("emissive");
                let depth_msaa = builder.read_multisampled("depth");
                let model = builder.read("model");
                let emissive = builder.read("emissive");
                builder.write_to("subsurface_mixed_probe");
                builder.set_side_effect();
                builder.set_execute(move |context, resources| {
                    let ids = [model_msaa, emissive_msaa, depth_msaa, model, emissive];
                    let views: Vec<_> = ids
                        .iter()
                        .enumerate()
                        .map(|(binding, &id)| {
                            let handle = if binding < 3 {
                                resources.allocations.attachment_handle(id)
                            } else {
                                resources.allocations.texture_handle(id)
                            }
                            .unwrap();
                            resources
                                .textures
                                .texture(handle)
                                .unwrap()
                                .create_view(&TextureViewDescriptor {
                                    aspect: if binding == 2 {
                                        TextureAspect::DepthOnly
                                    } else {
                                        TextureAspect::All
                                    },
                                    ..Default::default()
                                })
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
                            label: Some("subsurface_mixed_probe"),
                            layout: &probe.layout,
                            entries: &entries,
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_viewport(0.0, 0.0, (SIZE * RECORDS) as f32, SIZE as f32, 0.0, 1.0)
                        .expect("valid viewport");
                    pass.set_scissor_rect(0, 0, SIZE * RECORDS, SIZE);
                    pass.set_pipeline(&probe.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for Diagnostic {}
