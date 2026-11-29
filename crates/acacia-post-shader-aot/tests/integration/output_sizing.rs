use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::{Phase, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, ColorTargetState, FragmentState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline as GpuPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, TexelCopyTextureInfo, VertexState,
};
use acacia_gpu::{
    Color, ColorWrites, Extent3d, GpuDevice, MultisampleState, Origin3d, PrimitiveState,
    ShaderStages, TexelCopyBufferLayout, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureHandle, TexturePool, TextureSampleType, TextureStore, TextureUsages,
    TextureViewDimension,
};
use acacia_render::{
    CameraViewport, FrameTarget, FrameTargetDescriptor, FrameTargetKind, PipelineSlot,
    RenderCorePlugin, RenderFeature, RenderGraph, RenderOutputDescriptor, RenderPipeline,
    RenderResources, RenderTargetSettings, ResourceSizing, drive_render_pipeline,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use acacia_shader_test_support::shader_backend;

const SIZE: u32 = 64;
const NATIVE: ShaderVariantSet = ShaderVariantSet {
    name: "output_sizing_native",
    root_path: "tests/output_sizing_native.wgsl",
    root_source: "
@group(0) @binding(0) var scene: texture_2d<f32>;
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let base = textureLoad(scene, vec2<i32>(0), 0).r;
    let checker = (u32(position.x) / 4u + u32(position.y) / 4u) % 2u;
    return vec4<f32>(vec3<f32>(base + f32(checker)), 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};
const TEST_SHADERS: &[ShaderVariantSet] = &[NATIVE];

#[derive(Clone)]
struct NativePipeline {
    pipeline: Arc<GpuPipeline>,
    layout: Arc<BindGroupLayout>,
    reference: TextureHandle,
    viewport: CameraViewport,
}
impl Resource for NativePipeline {}

struct NativeFeature;
impl RenderFeature for NativeFeature {
    fn id(&self) -> &'static str {
        "test::native_scene"
    }
    fn name(&self) -> &str {
        "Native scene"
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let pipeline = world.resource::<NativePipeline>().clone();
        let (_, _, native_width, native_height) = graph.native_output_rect();
        let render_width = graph.viewport_width();
        let render_height = graph.viewport_height();
        graph.add_pass("scene", |builder| {
            builder.write_color_with_clear(
                "scene",
                TextureFormat::Rgba16Float,
                Color {
                    r: 0.25,
                    g: 0.25,
                    b: 0.25,
                    a: 1.0,
                },
            );
            builder.write_depth("depth", TextureFormat::Depth32Float);
        });
        graph.add_pass("native_scene", |builder| {
            builder.read("scene");
            builder.read("depth");
            builder.write_color_sized(
                "hdr",
                TextureFormat::Rgba16Float,
                ResourceSizing::OutputRelative(1.0),
            );
            builder.set_execute(move |context, resources| {
                assert_size(resources, "scene", (render_width, render_height));
                assert_size(resources, "depth", (render_width, render_height));
                assert_size(resources, "hdr", (native_width, native_height));
                let scene = resources
                    .allocations
                    .texture_handle(resources.resource_names["scene"])
                    .unwrap();
                let group = resources
                    .gpu
                    .create_bind_group(&BindGroupDescriptor {
                        label: Some("output_sizing_native"),
                        layout: &pipeline.layout,
                        entries: &[BindGroupEntry {
                            binding: 0,
                            resource: BindingResource::TextureView(
                                resources.textures.view(scene).unwrap(),
                            ),
                        }],
                    })
                    .unwrap();
                let pass = context.pass();
                pass.set_pipeline(&pipeline.pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            });
        });
        graph.import_texture("reference", world.resource::<NativePipeline>().reference);
        graph.add_compute_pass("matching_import", |builder| {
            builder.write_color_matching("matched_import", TextureFormat::Rgba8Unorm, "reference");
            builder.keep();
            builder.set_compute_execute(|_, resources| {
                assert_size(resources, "matched_import", (9, 7))
            });
        });
    }
}

struct CheckPost;
impl RenderFeature for CheckPost {
    fn id(&self) -> &'static str {
        "test::check_native_post"
    }
    fn name(&self) -> &str {
        "Check native post"
    }
    fn build(&self, graph: &mut RenderGraph, _: &World) {
        let (_, _, width, height) = graph.native_output_rect();
        graph.add_compute_pass("check_post_sizes", |builder| {
            builder.keep();
            for name in [
                "bloom_prefilter",
                "bloom_result",
                "bloomed_hdr",
                "color_graded_hdr",
                "ldr",
                "anti_aliased_ldr",
            ] {
                builder.read(name);
            }
            builder.set_compute_execute(move |_, resources| {
                for name in ["bloomed_hdr", "color_graded_hdr", "ldr", "anti_aliased_ldr"] {
                    assert_size(resources, name, (width, height));
                }
                for name in ["bloom_prefilter", "bloom_result"] {
                    assert_size(resources, name, ((width / 2).max(1), (height / 2).max(1)));
                }
            });
        });
    }
}

fn assert_size(resources: &RenderResources, name: &str, expected: (u32, u32)) {
    let handle = resources
        .allocations
        .texture_handle(resources.resource_names[name])
        .unwrap();
    let texture = resources.textures.texture(handle).unwrap();
    assert_eq!(
        (texture.width(), texture.height()),
        expected,
        "native post resource dimensions: {name}"
    );
}

fn render(world: &mut World) {
    let viewport = world.resource::<NativePipeline>().viewport;
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(
                world,
                RenderOutputDescriptor {
                    viewport,
                    ..Default::default()
                },
            );
        },
    );
}

fn app(
    gpu: &GpuDevice,
    shaders: &Arc<ShaderLibrary>,
    samples: u32,
    scale: f32,
    viewport: CameraViewport,
) -> App {
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders.clone()));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);
    app.add_resource(RenderTargetSettings {
        sample_count: samples,
        render_scale: scale,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    let reference = app.world.resource_mut::<TextureStore>().create(
        gpu,
        &TextureDescriptor {
            label: "output_sizing_reference",
            size: Extent3d {
                width: 9,
                height: 7,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            sample_count: 1,
            mip_level_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    app.add_resource(pipeline(gpu, shaders, reference, viewport));
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(NativeFeature));
    pipeline.add_feature(Box::new(acacia_post::BloomFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::ColorGradingFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::TonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::AntiAliasingFeature::new()));
    pipeline.add_feature(Box::new(CheckPost));
    pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
    app.add_resource(pipeline);
    let frame = FrameTargetDescriptor::new(
        FrameTargetKind::GameView,
        "output_sizing_frame",
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    )
    .with_debug_readback()
    .with_usage(TextureUsages::COPY_DST)
    .create(gpu, app.world.resource_mut::<TextureStore>());
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: app
                .world
                .resource::<TextureStore>()
                .texture(frame.texture)
                .unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &vec![0; (SIZE * SIZE * 4) as usize],
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    app.add_resource(frame);
    app.add_exclusive_system(Phase::Render, render);
    app
}

fn pixels(app: &App, gpu: &GpuDevice) -> Vec<u8> {
    let target = app.world.resource::<FrameTarget>();
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(target.texture).unwrap(),
        SIZE,
        SIZE,
    ))
}

#[test]
fn post_keeps_native_input_dimensions_while_scene_and_depth_stay_scaled() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = Arc::new(
        build_shader_library(
            &[
                (
                    "acacia-render",
                    acacia_render::shader_registry::VARIANT_SETS,
                ),
                ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
                ("output-sizing-test", TEST_SHADERS),
            ],
            &[shader_backend(&gpu)],
        )
        .unwrap(),
    );
    for samples in [1, 4] {
        for viewport in [
            CameraViewport::FULL,
            CameraViewport {
                x: 0.5,
                width: 0.5,
                ..CameraViewport::FULL
            },
        ] {
            let mut reference = app(&gpu, &shaders, samples, 1.0, viewport);
            reference.run_frame(FrameExecution::RenderOnly);
            let expected = pixels(&reference, &gpu);
            let rect = viewport.pixel_rect(SIZE, SIZE);
            let at = |x: u32| expected[((rect.y * SIZE + rect.x + x) * 4) as usize];
            assert_ne!(at(1), at(5), "native checker survives post processing");
            for scale in [1.0, 0.5] {
                let mut app = app(&gpu, &shaders, samples, scale, viewport);
                for _ in 0..3 {
                    app.run_frame(FrameExecution::RenderOnly);
                    let actual = pixels(&app, &gpu);
                    assert_eq!(actual.len(), expected.len());
                    assert!(
                        actual
                            .iter()
                            .zip(&expected)
                            .all(|(a, b)| a.abs_diff(*b) <= 1),
                        "native post pixels are independent of render scale {scale}, samples {samples}"
                    );
                    assert_eq!(app.world.resource::<TexturePool>().in_use_count(), 0);
                }
            }
        }
    }
}

fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    reference: TextureHandle,
    viewport: CameraViewport,
) -> NativePipeline {
    let layout = gpu
        .create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("output_sizing_native"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        })
        .unwrap();
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("output_sizing_native"),
            package: shaders
                .package(&VariantKey::new("output_sizing_native", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("output_sizing_native"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("output_sizing_native"),
            layout: Some(&pipeline_layout),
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
                    format: TextureFormat::Rgba16Float,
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
    NativePipeline {
        pipeline: Arc::new(pipeline),
        layout: Arc::new(layout),
        reference,
        viewport,
    }
}
