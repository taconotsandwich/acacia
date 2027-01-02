use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use acacia_app::App;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, CommandEncoderDescriptor, FragmentState,
    PipelineLayoutDescriptor, RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, Texture, VertexState,
};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_material::CameraUniformBuffer;
use acacia_render::AcaciaRenderer as FeaturePipeline;
use acacia_render::RenderPassEvent;
use acacia_render::feature::AcaciaRenderFeature;
use acacia_rhi::{
    AttachmentOps, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, Color,
    ColorTargetState, ColorWrites, Extent3d, LoadOp, MultisampleState, PrimitiveState, ShaderStages, StoreOp,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureSampleType, TextureUsages,
    TextureViewDescriptor, TextureViewDimension,
};
use acacia_shader::{ShaderVariantSet, VariantKey};

pub(super) const SIZE: u32 = 32;
pub(super) const RECORDS: u32 = 34;
const SOURCE: &str = "
#import \"../public/render/camera.wgsl\"
#import \"../common/screen_uv.wgsl\"
#import \"../common/gbuffer_codec.wgsl\"
@group(0) @binding(0) var sharp: texture_2d<f32>;
@group(0) @binding(1) var irradiance: texture_2d<f32>;
@group(0) @binding(2) var albedo: texture_2d<u32>;
@group(0) @binding(3) var normal: texture_2d<u32>;
@group(0) @binding(4) var published: texture_2d<f32>;
@group(0) @binding(5) var depth: texture_depth_2d;
@group(0) @binding(6) var model: texture_2d<u32>;
@group(0) @binding(7) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(8) var mr: texture_2d<u32>;
@vertex fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(index & 1u) * 4 - 1), f32(i32(index & 2u) * 2 - 1), 0.0, 1.0);
}
fn bytes(value: f32) -> vec4<u32> {
    let bits = bitcast<u32>(value);
    return vec4<u32>(bits, bits >> 8u, bits >> 16u, bits >> 24u) & vec4<u32>(255u);
}
@fragment fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let x = u32(pos.x);
    let record = x % 34u;
    let pixel = vec2<i32>(i32(x / 34u), i32(pos.y));
    let size = textureDimensions(sharp);
    if record == 25u { return bytes(camera.proj[0][0]); }
    if record == 26u { return bytes(camera.proj[1][1]); }
    if record == 27u { return bytes(camera.proj[2][3]); }
    if record == 28u { return bytes(camera.proj[3][3]); }
    if record == 29u { return bytes(camera.jitter.x); }
    if record == 30u { return bytes(camera.jitter.y); }
    if record == 31u { return bytes(camera.pre_exposure); }
    if record == 32u { return bytes(f32(size.x)); }
    if record == 33u { return bytes(f32(size.y)); }
    if any(vec2<u32>(pixel) >= size) { return vec4<u32>(0u); }
    if record < 20u {
        var value: vec4<f32>;
        switch record / 4u {
            case 0u: { value = textureLoad(sharp, pixel, 0); }
            case 1u: { value = textureLoad(irradiance, pixel, 0); }
            case 2u: { value = gbuffer_albedo(textureLoad(albedo, pixel, 0)); }
            case 3u: { value = vec4<f32>(gbuffer_normal(textureLoad(normal, pixel, 0)), gbuffer_mr(textureLoad(mr, pixel, 0)).z); }
            default: { value = textureLoad(published, pixel, 0); }
        }
        return bytes(value[record % 4u]);
    }
    let z = textureLoad(depth, pixel, 0);
    if record == 20u { return bytes(z); }
    if record == 21u { return textureLoad(model, pixel, 0); }
    let uv = (vec2<f32>(pixel) + 0.5) / vec2<f32>(size);
    let point = camera.inv_view_proj * vec4<f32>(uv_to_ndc(uv), z, 1.0);
    return bytes((point.xyz / point.w)[record - 22u]);
}
@fragment fn fs_normal(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(gbuffer_normal(textureLoad(normal, vec2<i32>(pos.xy), 0)), 1.0);
}
";

pub(crate) const SHADERS: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "subsurface_physical_probe",
    root_path: "shaders/tests/subsurface_physical_probe.wgsl",
    root_source: SOURCE,
    includes: acacia_material::shader_registry::PBR_DEFERRED_LIGHTING.includes,
    define_sets: &[&[]],
}];

pub(super) struct Probe {
    layout: BindGroupLayout,
    pipeline: RenderPipeline,
}
impl Probe {
    pub(super) fn new(gpu: &GpuDevice) -> Arc<Self> {
        let registry = crate::shader_scenes::shader_registry(vec![("subsurface-physical-probe", SHADERS)]);
        let shaders =
            acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu));
        let mut entries: Vec<_> = [0, 1, 2, 3, 4, 5, 6, 8]
            .into_iter()
            .map(|binding| BindGroupLayoutEntry {
                binding,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: match binding {
                        5 => TextureSampleType::Depth,
                        2 | 3 | 6 | 8 => TextureSampleType::Uint,
                        _ => TextureSampleType::Float { filterable: false },
                    },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            })
            .collect();
        entries.push(BindGroupLayoutEntry {
            binding: 7,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
        let layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(entries.to_vec()).with_label("subsurface_physical_probe"),
            )
            .unwrap();
        let pipeline_layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("subsurface_physical_probe"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            })
            .unwrap();
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("subsurface_physical_probe"),
                package: shaders
                    .package(&VariantKey::new("subsurface_physical_probe", BTreeSet::new()))
                    .unwrap(),
            })
            .unwrap();
        let pipeline = gpu
            .create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("subsurface_physical_probe"),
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
    pub(super) fn install(self: &Arc<Self>, app: &mut App, gpu: &GpuDevice, size: u32) -> Capture {
        assert!(size > 0 && size * RECORDS <= 4096);
        let target = app.world.resource_mut::<TextureStore>().create(
            gpu,
            &acacia_rhi::TextureDescriptor::new(
                Extent3d {
                    width: size * RECORDS,
                    height: size,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Uint,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("subsurface_physical_probe"),
        );
        let source = Arc::new(Mutex::new(String::new()));
        let feature = Diagnostic {
            probe: Arc::clone(self),
            target,
            size,
            source: Arc::clone(&source),
        };
        app.world
            .resource_mut::<FeaturePipeline>()
            .add_feature(Box::new(feature));
        Capture { target, size, source }
    }
}

pub(super) struct Capture {
    target: GpuTextureId,
    size: u32,
    source: Arc<Mutex<String>>,
}
impl Capture {
    pub(super) fn read(&self, app: &App, gpu: &GpuDevice) -> Vec<u8> {
        let textures = app.world.resource::<TextureStore>();
        let bytes = pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(self.target).unwrap(),
            self.size * RECORDS,
            self.size,
        ));
        assert_eq!(
            bytes.len(),
            (self.size * RECORDS * self.size * 4) as usize,
            "physical diagnostic readback extent"
        );
        assert_eq!(
            &*self.source.lock().unwrap(),
            "sss_hdr",
            "actual published diffusion output"
        );
        bytes
    }
}
struct Diagnostic {
    probe: Arc<Probe>,
    target: GpuTextureId,
    size: u32,
    source: Arc<Mutex<String>>,
}
impl AcaciaRenderFeature for Diagnostic {
    fn id(&self) -> &'static str {
        "test::subsurface_physical_probe"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn order(&self) -> i32 {
        -100
    }
    fn name(&self) -> &str {
        "Subsurface physical diagnostic"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            if !graph.has_resource("sss_irradiance") {
                return;
            }
            let source = graph.scene_color().to_owned();
            *self.source.lock().unwrap() = source.clone();
            graph.import_texture("subsurface_physical_probe", self.target);
            let probe = Arc::clone(&self.probe);
            let size = self.size;
            graph.add_pass("subsurface_physical_probe", |b| {
                let ids = [
                    "hdr",
                    "sss_irradiance",
                    "albedo",
                    "normal",
                    &source,
                    "depth",
                    "model",
                    "metallic_roughness",
                ]
                .map(|name| b.read(name));
                b.write_to("subsurface_physical_probe");
                b.set_side_effect();
                b.set_execute_with_world(move |context, world, resources| {
                    let views: Vec<_> = ids
                        .iter()
                        .enumerate()
                        .map(|(binding, &id)| {
                            let handle = resources.allocations.texture_handle(id).unwrap();
                            resources
                                .textures
                                .texture(handle)
                                .unwrap()
                                .create_view(&TextureViewDescriptor {
                                    aspect: if binding == 5 {
                                        TextureAspect::DepthOnly
                                    } else {
                                        TextureAspect::All
                                    },
                                    ..Default::default()
                                })
                        })
                        .collect();
                    let mut entries: Vec<_> = views
                        .iter()
                        .enumerate()
                        .map(|(binding, view)| BindGroupEntry {
                            binding: if binding == 7 { 8 } else { binding as u32 },
                            resource: BindingResource::TextureView(view),
                        })
                        .collect();
                    let camera = world.resource::<CameraUniformBuffer>();
                    let buffer = resources.buffers.get(camera.buffer).unwrap();
                    entries.push(BindGroupEntry {
                        binding: 7,
                        resource: buffer.as_entire_binding(),
                    });
                    let group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("subsurface_physical_probe"),
                            layout: &probe.layout,
                            entries: &entries,
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_viewport(0.0, 0.0, (size * RECORDS) as f32, size as f32, 0.0, 1.0)
                        .expect("valid viewport");
                    pass.set_scissor_rect(0, 0, size * RECORDS, size);
                    pass.set_pipeline(&probe.pipeline);
                    pass.set_bind_group(0, &group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for Diagnostic {}

pub(crate) fn read_normals(gpu: &GpuDevice, normal: &Texture, width: u32, height: u32) -> Vec<[u16; 4]> {
    let registry = crate::shader_scenes::shader_registry(vec![("subsurface-physical-probe", SHADERS)]);
    let shaders =
        acacia_shader_test_support::shared_library(&registry, acacia_shader_test_support::shader_backend(gpu));
    let module = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("subsurface_normal_readback"),
            package: shaders
                .package(&VariantKey::new("subsurface_physical_probe", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 3,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Uint,
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }])
            .with_label("subsurface_normal_readback"),
        )
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("subsurface_normal_readback"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("subsurface_normal_readback"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_normal"),
                targets: &[Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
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
    let source = normal.create_view(&TextureViewDescriptor::default());
    let group = gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("subsurface_normal_readback"),
            layout: &layout,
            entries: &[BindGroupEntry {
                binding: 3,
                resource: BindingResource::TextureView(&source),
            }],
        })
        .unwrap();
    let target = gpu
        .create_texture(
            &TextureDescriptor::new(
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba16Float,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("subsurface_normal_readback"),
        )
        .unwrap();
    let view = target.create_view(&TextureViewDescriptor::default());
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("subsurface_normal_readback"),
    });
    {
        let attachments = [Some(RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: AttachmentOps {
                load: LoadOp::Clear(Color::BLACK),
                store: StoreOp::Store,
            },
        })];
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &attachments,
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    gpu.submit(encoder.finish()).unwrap();
    crate::hdr_readback::read_hdr(gpu, &target, width, height)
}
