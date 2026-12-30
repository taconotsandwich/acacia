use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::App;
use acacia_core::Entity;
use acacia_core::{CompareFunction, ShaderBackend};
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, Buffer, FragmentState, PipelineLayout, PipelineLayoutDescriptor,
    RenderPipeline, RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, TexturePool, TextureStore};
use acacia_material::{AcaciaSkyFeature, CloudQuality};
use acacia_render::{RenderTargetSettings, engine::RhiRenderGraph};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, BufferUsages,
    ColorTargetState, ColorWrites, DepthStencilState, Extent3d, MultisampleState, PrimitiveState, ShaderStages,
};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;
use glam::{Vec3, Vec4};

use crate::{VolumetricClouds, cloud_render};

const WIDTH: u32 = 12;
const HEIGHT: u32 = 4;
const QUALITIES: [(CloudQuality, (u32, u32)); 4] = [
    (CloudQuality::Reference, (12, 4)),
    (CloudQuality::Low, (3, 1)),
    (CloudQuality::Medium, (6, 2)),
    (CloudQuality::High, (6, 2)),
];
const SOURCE: &str = r#"
struct V { @builtin(position) position: vec4<f32> };
struct F { @location(0) color: vec4<f32>, @builtin(frag_depth) depth: f32 };
struct SceneDepth { depths: vec2<f32>, split: f32, mode: u32 };
@group(0) @binding(0) var<uniform> scene: SceneDepth;
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> V {
    return V(vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i & 2u) * 2 - 1), 0.5, 1.0));
}
@fragment fn fs_main(in: V, @builtin(sample_index) sample: u32) -> F {
    let foreground = in.position.x < 4.0 || (in.position.x < 8.0 && sample < 2u);
    var depth = select(scene.depths.y, scene.depths.x, foreground);
    if scene.mode == 1u {
        depth = select(scene.depths.y, scene.depths.x, in.position.x < scene.split);
    }
    return F(vec4<f32>(8.0, 12.0, 16.0, 0.375), depth);
}
"#;
const SET: &[ShaderVariantSet] = &[ShaderVariantSet {
    name: "cloud_depth_scene",
    root_path: "cloud_depth_scene.wgsl",
    root_source: SOURCE,
    includes: &[],
    define_sets: &[&[]],
}];

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct SceneDepth {
    pub(super) depths: [f32; 2],
    pub(super) split: f32,
    pub(super) mode: u32,
}
const _: () = assert!(std::mem::size_of::<SceneDepth>() == 16);

pub(super) fn device_depth(distance: f32) -> f32 {
    (distance - 0.1) / 99_999.9
}

pub(super) struct Fixture {
    pub(super) app: App,
    pub(super) camera: Entity,
    pub(super) cloud: Entity,
    module: ShaderModule,
    layout: PipelineLayout,
    pub(super) group: BindGroup,
    pub(super) params: Buffer,
}

impl Fixture {
    fn new(gpu: &GpuDevice) -> Self {
        let (app, camera, cloud, _) = super::clouds::fixture(gpu);
        Self::with_app(gpu, app, camera, cloud)
    }

    pub(super) fn with_app(gpu: &GpuDevice, mut app: App, camera: Entity, cloud: Entity) -> Self {
        let registries = [
            ("acacia-environment", crate::shader_registry::variant_sets()),
            ("light", acacia_light3d::shader_registry::VARIANT_SETS),
            ("render", acacia_render::shader_registry::VARIANT_SETS),
            ("fixture", SET),
        ];
        let library = build_shader_library(
            &registries,
            &ShaderBackend::tool_backends_for_target_os(std::env::consts::OS),
        )
        .unwrap();
        let module = gpu
            .create_shader_module(&ShaderModuleDescriptor {
                label: Some("cloud depth fixture"),
                package: library
                    .package(&VariantKey::new("cloud_depth_scene", BTreeSet::new()))
                    .unwrap(),
            })
            .unwrap();
        app.add_resource(
            acacia_render::DepthResolveGpu::new(
                gpu,
                library
                    .package(&VariantKey::new("depth_resolve", BTreeSet::new()))
                    .unwrap(),
                library
                    .package(&VariantKey::new("depth_resolve", BTreeSet::from(["MOTION".into()])))
                    .unwrap(),
                library
                    .package(&VariantKey::new(
                        "depth_resolve",
                        BTreeSet::from(["NEAREST_ALPHA".into()]),
                    ))
                    .unwrap(),
            )
            .unwrap(),
        );
        app.add_resource(ShaderVariantCache::new(Arc::new(library)));
        let group_layout = gpu
            .create_bind_group_layout(
                &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }])
                .with_label("cloud fixture depth"),
            )
            .unwrap();
        let params = gpu
            .create_buffer(&BufferDescriptor::labeled(
                "cloud fixture depth",
                16,
                BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            ))
            .unwrap();
        let group = gpu
            .create_bind_group(&BindGroupDescriptor {
                lifetime: acacia_rhi::BindGroupLifetime::Persistent,
                label: Some("cloud fixture depth"),
                layout: &group_layout,
                entries: &[BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                }],
            })
            .unwrap();
        let layout = gpu
            .create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("cloud depth fixture"),
                bind_group_layouts: &[Some(&group_layout)],
                immediate_size: 0,
            })
            .unwrap();
        Self {
            app,
            camera,
            cloud,
            module,
            layout,
            group,
            params,
        }
    }

    pub(super) fn scene(&self, gpu: &GpuDevice, samples: u32) -> RenderPipeline {
        let settings = RenderTargetSettings::default();
        gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("cloud depth fixture"),
            layout: Some(&self.layout),
            vertex: VertexState {
                module: &self.module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &self.module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: settings.hdr_format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
            }),
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: settings.depth_format,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
        .unwrap()
    }

    fn render(
        &mut self,
        gpu: &GpuDevice,
        samples: u32,
        quality: CloudQuality,
        params: SceneDepth,
        scene: &RenderPipeline,
    ) -> (Vec<Vec4>, (u32, u32)) {
        gpu.write_buffer(&self.params, 0, bytemuck::bytes_of(&params)).unwrap();
        let settings = RenderTargetSettings {
            sample_count: samples,
            ..Default::default()
        };
        self.app.add_resource(settings);
        cloud_render::prepare(&mut self.app.world);
        let mut graph = RhiRenderGraph::frame_scoped(WIDTH, HEIGHT);
        graph.set_sample_count(samples);
        graph.set_color_load();
        graph.set_depth_clear(true);
        let scene = scene.clone();
        let group = self.group.clone();
        graph.add_pass("scene", |builder| {
            builder.write_color("hdr", settings.hdr_format);
            builder.write_depth("depth", settings.depth_format);
            builder.set_execute(move |context, _| {
                context.pass().set_pipeline(&scene);
                context.pass().set_bind_group(0, &group, &[]);
                context.pass().draw(0..3, 0..1);
            });
        });
        acacia_render::engine::run_feature_passes(
            &AcaciaSkyFeature {
                clouds_quality: quality,
                ..Default::default()
            },
            &mut graph,
            &self.app.world,
        );
        graph.set_output("hdr");
        graph.keep_texture("hdr");
        graph.keep_texture("cloud_transport");
        super::execute(&mut self.app, gpu, &mut graph, &mut TexturePool::new());
        let kept = graph.take_kept_textures();
        let hdr = kept.iter().find(|(name, _)| name == "hdr").unwrap().1;
        let clouds = kept.iter().find(|(name, _)| name == "cloud_transport").unwrap().1;
        let textures = self.app.world.resource::<TextureStore>();
        let size = textures.texture(clouds).unwrap().size();
        let pixels = super::read_texture_rgba(
            gpu,
            textures.texture(hdr).unwrap(),
            0,
            Extent3d {
                width: WIDTH,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
        );
        drop(textures);
        let mut textures = self.app.world.resource_mut::<TextureStore>();
        for (_, handle) in kept {
            textures.release(handle).unwrap();
        }
        (pixels, (size.width, size.height))
    }
}

pub(super) fn qualify(gpu: &GpuDevice) {
    let mut fixture = Fixture::new(gpu);
    super::clouds::aim(
        &mut fixture.app,
        gpu,
        fixture.camera,
        Vec3::new(2500.0, 1500.0, 0.0),
        Vec3::X,
    );
    let mut worst = 0.0_f32;
    for samples in [1, 4] {
        let scene = fixture.scene(gpu, samples);
        for (quality, expected_size) in QUALITIES {
            let (pixels, size) = fixture.render(
                gpu,
                samples,
                quality,
                SceneDepth {
                    depths: [device_depth(20_000.0), 1.0],
                    split: 8.0,
                    mode: 0,
                },
                &scene,
            );
            assert_eq!(size, expected_size, "quality must reduce the actual marched texture");
            let color = Vec3::new(8.0, 12.0, 16.0);
            let foreground = color * (-0.2_f32).exp();
            let background = color * (-1.0_f32).exp();
            for (index, actual) in pixels.iter().enumerate() {
                let x = index as u32 % WIDTH;
                let expected = if x < 4 || (x < 8 && samples == 1) {
                    foreground
                } else if x < 8 {
                    foreground.lerp(background, 0.5)
                } else {
                    background
                };
                worst = worst.max((*actual - expected.extend(0.375)).abs().max_element());
            }
            eprintln!("cloud depth samples={samples} quality={quality:?}: error={worst}");
            assert!(worst < 0.04, "cloud transport must stop at each surface: {worst}");
        }
    }
}

pub(super) fn qualify_silhouette(gpu: &GpuDevice) {
    let mut fixture = Fixture::new(gpu);
    super::clouds::aim(
        &mut fixture.app,
        gpu,
        fixture.camera,
        Vec3::new(2500.0, 0.0, 0.0),
        Vec3::Y,
    );
    *fixture
        .app
        .world
        .get_component_mut::<VolumetricClouds>(fixture.cloud)
        .unwrap() = VolumetricClouds {
        bottom_altitude: 1005.0,
        thickness: 10.0,
        coverage: 1.0,
        cloud_type: 1.0,
        extinction: 1.0,
        scattering_albedo: 0.0,
        ..Default::default()
    };
    for samples in [1, 4] {
        let scene = fixture.scene(gpu, samples);
        for (quality, expected_size) in QUALITIES {
            let (pixels, size) = fixture.render(
                gpu,
                samples,
                quality,
                SceneDepth {
                    depths: [device_depth(1000.0), device_depth(1010.0)],
                    split: 8.0,
                    mode: 1,
                },
                &scene,
            );
            assert_eq!(size, expected_size, "quality must reduce the actual marched texture");
            let source = Vec4::new(8.0, 12.0, 16.0, 0.375);
            let mut near_error = 0.0_f32;
            let mut far_change = 0.0_f32;
            for (index, actual) in pixels.iter().enumerate() {
                if index as u32 % WIDTH < 8 {
                    near_error = near_error.max((*actual - source).abs().max_element());
                } else {
                    far_change = far_change.max((actual.truncate() - source.truncate()).abs().max_element());
                }
            }
            eprintln!(
                "cloud silhouette samples={samples} quality={quality:?}: near_error={near_error} far_change={far_change}"
            );
            assert!(
                far_change > 1.0,
                "the farther surface must include the test cloud interval"
            );
            assert_eq!(
                near_error, 0.0,
                "transport behind foreground must never participate in reconstruction"
            );
        }
    }
}
