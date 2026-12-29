//! Each view of an Automatic camera measures the luminance it sees: the
//! exposure meter counts the resolved, pre-exposed `hdr` colour of each view
//! in a histogram that reaches the CPU a frame or more later, with the
//! pre-exposure taken back out, and the camera adapts its EV100 to it.

use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_core::CompareFunction;
use acacia_ecs::{Entity, Phase, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BufferInitDescriptor, FragmentState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline as GpuPipeline, RenderPipelineDescriptor,
    ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_post::exposure::{luminance_bin, luminance_grid};
use acacia_post::{
    AcaciaExposureMeterFeature, LuminanceHistogram, adapt_camera_exposure, install_exposure_meter,
    read_back_view_luminance, view_luminance,
};
use acacia_render::camera::{CurrentRenderCameraOutput, ExposureMode};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind, CameraViewport, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget,
    FrameTargetDescriptor, FrameTargetKind, PipelineSlot, RenderCorePlugin, RenderOutputDescriptor,
    RenderTargetSettings, ViewKey, ViewTarget, drive_render_pipeline,
};
use acacia_render3d::{AutomaticExposure, Camera3D, ExposureMetering, ExposureSettings};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, ColorTargetState,
    DepthStencilState,
};
use acacia_rhi::{
    BufferUsages, ColorWrites, MultisampleState, PrimitiveState, ShaderStages, StencilState, TextureFormat,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use acacia_shader_test_support::shader_backend;

/// The scene luminance, in cd/m², of the left and right halves of each view.
const DIM: f32 = 0.25;
const BRIGHT: f32 = 4.0;
const FRAME_SIZE: (u32, u32) = (64, 64);
const RESIZED: (u32, u32) = (48, 64);

/// Fills the left of the view with one colour and the rest with another.
const SCENE: ShaderVariantSet = ShaderVariantSet {
    name: "exposure_meter_scene",
    root_path: "tests/exposure_meter_scene.wgsl",
    root_source: "
struct Scene {
    left: f32,
    right: f32,
    split: f32,
    _padding: f32,
};

@group(0) @binding(0) var<uniform> scene: Scene;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let luminance = select(scene.right, scene.left, position.x < scene.split);
    return vec4<f32>(vec3<f32>(luminance), 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[SCENE];

#[derive(Clone)]
struct ScenePipeline {
    pipeline: Arc<GpuPipeline>,
    layout: Arc<BindGroupLayout>,
}

impl Resource for ScenePipeline {}

/// Draws [`DIM`] over the left half of each view and [`BRIGHT`] over the
/// right, pre-exposed by the view's camera as the renderer pre-exposes
/// light, into `hdr`, with depth, so at more than one sample `hdr` is a
/// resolved multisampled target.
struct SceneFeature;

impl AcaciaRenderFeature for SceneFeature {
    fn id(&self) -> &'static str {
        "test::exposure_scene"
    }

    fn name(&self) -> &str {
        "Exposure scene"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let scene = world
                .get_resource::<ScenePipeline>()
                .map(|scene| scene.clone())
                .expect("the scene pipeline");
            let pre_exposure = world
                .get_resource::<CurrentRenderCameraOutput>()
                .map_or(1.0, |output| output.pre_exposure);
            let split = (graph.viewport_width() / 2) as f32;
            let uniform: Vec<u8> = [DIM * pre_exposure, BRIGHT * pre_exposure, split, 0.0]
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect();
            graph.add_pass("scene", |builder| {
                builder.write_color("hdr", TextureFormat::Rgba16Float);
                builder.write_depth("depth", TextureFormat::Depth32Float);
                builder.set_execute(move |context, resources| {
                    let buffer = resources
                        .gpu
                        .create_buffer_init(&BufferInitDescriptor {
                            label: Some("exposure_meter_scene"),
                            contents: &uniform,
                            usage: BufferUsages::UNIFORM,
                        })
                        .unwrap();
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("exposure_meter_scene"),
                            layout: &scene.layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: buffer.as_entire_binding(),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&scene.pipeline);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
            // The frame target needs a writer; what the view shows there is not
            // what this test reads.
            graph.add_pass("present", |builder| {
                builder.read("hdr");
                builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute(|_, _| {});
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for SceneFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("hdr".into()),
            PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into()),
        ]
    }
}

/// The outputs the next frame renders, in order.
#[derive(Default)]
struct FrameOutputs(Vec<RenderOutputDescriptor>);

impl Resource for FrameOutputs {}

fn render_frame_outputs(world: &mut World) {
    let outputs = std::mem::take(&mut world.resource_mut::<FrameOutputs>().0);
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            for output in outputs {
                frame.render_output(world, output);
            }
        },
    );
}

const LEFT: CameraViewport = CameraViewport {
    x: 0.0,
    y: 0.0,
    width: 0.5,
    height: 1.0,
};
const RIGHT: CameraViewport = CameraViewport { x: 0.5, ..LEFT };

fn automatic(metering: ExposureMetering) -> ExposureSettings {
    ExposureSettings {
        mode: Some(ExposureMode::Automatic),
        metering,
        ..ExposureSettings::default()
    }
}

fn view(output: &RenderOutputDescriptor) -> ViewKey {
    ViewKey {
        camera: output.camera_entity(),
        kind: output.kind(),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    }
}

struct MeterApp {
    app: App,
    gpu: GpuDevice,
}

impl MeterApp {
    fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, sample_count: u32) -> Self {
        let mut app = App::new();
        app.add_resource(ShaderVariantCache::new(shaders.clone()));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(RenderCorePlugin);
        app.world.register_component::<Camera3D>("Camera3D");
        app.add_resource(RenderTargetSettings {
            sample_count,
            ..RenderTargetSettings::default()
        });
        app.add_resource(scene_pipeline(gpu, shaders, sample_count));
        install_exposure_meter(&mut app.world);
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(SceneFeature));
        pipeline.add_feature(Box::new(AcaciaExposureMeterFeature));
        app.add_resource(pipeline);
        acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
        app.add_resource(FrameOutputs::default());
        app.add_exclusive_system(Phase::Render, render_frame_outputs);
        app.schedule.add_frame_end_system(read_back_view_luminance);
        app.schedule.add_frame_end_system(adapt_camera_exposure);
        let mut meter = Self { app, gpu: gpu.clone() };
        meter.resize(FRAME_SIZE);
        meter
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        if let Some(old) = self.app.world.remove_resource::<FrameTarget>() {
            old.destroy(&mut self.app.world.resource_mut::<TextureStore>()).unwrap();
        }
        let target = FrameTargetDescriptor::new(
            FrameTargetKind::GameView,
            "exposure_meter_frame_target",
            width,
            height,
            TextureFormat::Rgba8UnormSrgb,
        )
        .create(&self.gpu, &mut self.app.world.resource_mut::<TextureStore>());
        self.app.world.insert_resource(target);
    }

    /// A new camera exposing as `exposure` says, and its output into
    /// `viewport` of the frame target, pre-exposing light by `pre_exposure`.
    fn camera(
        &mut self,
        viewport: CameraViewport,
        pre_exposure: f32,
        exposure: ExposureSettings,
    ) -> RenderOutputDescriptor {
        let entity: Entity = self.app.world.spawn();
        self.app
            .world
            .add_component(entity, Camera3D::default().with_exposure(exposure));
        RenderOutputDescriptor::new(Some(entity), None)
            .with_viewport(viewport)
            .with_kind(Some(CameraSourceKind::Camera3D))
            .with_pre_exposure(pre_exposure)
    }

    /// Render one frame of `outputs`.
    fn render(&mut self, outputs: &[RenderOutputDescriptor]) {
        self.app.world.resource_mut::<FrameOutputs>().0 = outputs.to_vec();
        self.app.run_frame(FrameExecution::RenderOnly);
    }

    /// Render one frame of `outputs` once the GPU has finished every frame
    /// before, so the luminance they measured reaches the CPU in it.
    fn render_after_the_gpu(&mut self, outputs: &[RenderOutputDescriptor]) {
        self.gpu.poll_wait().unwrap();
        self.render(outputs);
    }

    fn luminance(&self, output: &RenderOutputDescriptor) -> Option<LuminanceHistogram> {
        view_luminance(&self.app.world, &view(output))
    }

    /// The EV100 the camera of `output` adapted to.
    fn adapted(&self, output: &RenderOutputDescriptor) -> Option<f32> {
        let automatic = self.app.world.get_resource::<AutomaticExposure>()?;
        automatic.ev100(output.camera_entity()?)
    }
}

/// The bins a histogram counts any points in, with their counts.
fn counted(histogram: &LuminanceHistogram) -> BTreeSet<(usize, u32)> {
    (histogram.bins.iter().copied().enumerate())
        .filter(|&(_, count)| count > 0)
        .collect()
}

/// What a view `width` by `height` render pixels sees through a camera
/// pre-exposing light by `pre_exposure`: half its points in the bin of the
/// dim half and half in that of the bright one.
fn seen(width: u32, height: u32, pre_exposure: f32) -> BTreeSet<(usize, u32)> {
    let (across, down) = luminance_grid(width, height);
    let half = across / 2 * down;
    BTreeSet::from([
        (luminance_bin(DIM * pre_exposure), half),
        (luminance_bin(BRIGHT * pre_exposure), across * down - half),
    ])
}

#[test]
fn each_automatic_camera_view_measures_the_scene_luminance_it_sees() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
        ("exposure-meter-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    for sample_count in [1, 4] {
        let config = format!("{sample_count}x");
        let mut meter = MeterApp::new(&gpu, &shaders, sample_count);
        let a = meter.camera(LEFT, 1.0, automatic(ExposureMetering::Average));
        let b = meter.camera(RIGHT, 0.5, automatic(ExposureMetering::Average));

        meter.render(&[a.clone(), b.clone()]);
        meter.render_after_the_gpu(&[a.clone(), b.clone()]);
        let (width, height) = (FRAME_SIZE.0 / 2, FRAME_SIZE.1);
        for (output, pre_exposure) in [(&a, 1.0), (&b, 0.5)] {
            let histogram = meter.luminance(output).expect(&config);
            assert_eq!(histogram.pre_exposure, pre_exposure, "{config}");
            assert_eq!(counted(&histogram), seen(width, height, pre_exposure), "{config}");
            // With the pre-exposure taken back out, both cameras see the
            // same scene.
            let [dim, bright] = [DIM, BRIGHT].map(|luminance| {
                let bin = luminance_bin(luminance * pre_exposure);
                histogram.bin_log2_luminance(bin).unwrap()
            });
            assert!((dim - DIM.log2()).abs() < 0.07, "{config}: {dim}");
            assert!((bright - BRIGHT.log2()).abs() < 0.07, "{config}: {bright}");
            // With no clock the camera exposes for what it saw at once: the
            // two halves average to 1 cd/m2, which meters at EV100 3.
            let ev100 = meter.adapted(output).expect(&config);
            assert!((ev100 - 3.0).abs() < 0.07, "{config}: {ev100}");
        }

        // A view keeps its meter through a change of shape and measures at
        // its new size.
        meter.resize(RESIZED);
        meter.render(&[a.clone(), b.clone()]);
        meter.render_after_the_gpu(&[a.clone(), b.clone()]);
        let (width, height) = (RESIZED.0 / 2, RESIZED.1);
        let histogram = meter.luminance(&a).expect(&config);
        assert_eq!(counted(&histogram), seen(width, height, 1.0), "{config}");

        // A view that stops rendering forgets what it measured.
        meter.render(std::slice::from_ref(&a));
        assert!(meter.luminance(&a).is_some(), "{config}");
        assert_eq!(meter.luminance(&b), None, "{config}");

        // A Fixed camera's view measures nothing, and a spot-metering one
        // counts only the points around the centre of its view.
        let fixed = ExposureSettings {
            mode: Some(ExposureMode::Fixed),
            ..ExposureSettings::default()
        };
        let fixed = meter.camera(LEFT, 1.0, fixed);
        let spot = meter.camera(RIGHT, 1.0, automatic(ExposureMetering::Spot));
        meter.render(&[fixed.clone(), spot.clone()]);
        meter.render_after_the_gpu(&[fixed.clone(), spot.clone()]);
        assert_eq!(meter.luminance(&fixed), None, "{config}");
        assert_eq!(meter.adapted(&fixed), None, "{config}");
        let histogram = meter.luminance(&spot).expect(&config);
        let whole_view: u64 = seen(width, height, 1.0)
            .iter()
            .map(|&(_, count)| u64::from(count))
            .sum();
        let points = histogram.count();
        assert!(points > 0 && points * 4 < whole_view, "{config}: {points}");
        let halves = [luminance_bin(DIM), luminance_bin(BRIGHT)];
        assert!(
            counted(&histogram).iter().all(|(bin, _)| halves.contains(bin)),
            "{config}"
        );
        assert!(meter.adapted(&spot).is_some(), "{config}");
    }
}

fn scene_pipeline(gpu: &GpuDevice, shaders: &ShaderLibrary, sample_count: u32) -> ScenePipeline {
    let layout = gpu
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
            .with_label("exposure_meter_scene"),
        )
        .unwrap();
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("exposure_meter_scene"),
            package: shaders
                .package(&VariantKey::new("exposure_meter_scene", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let pipeline_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("exposure_meter_scene"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        })
        .unwrap();
    let pipeline = gpu
        .create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("exposure_meter_scene"),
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
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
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
        .unwrap();
    ScenePipeline {
        pipeline: Arc::new(pipeline),
        layout: Arc::new(layout),
    }
}
