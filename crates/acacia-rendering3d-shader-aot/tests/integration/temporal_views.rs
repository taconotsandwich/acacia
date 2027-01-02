//! Each camera view keeps what its graph keeps from one frame to the next:
//! a texture a frame keeps reaches only the next frame of the same camera
//! on the same target, and a view that skips a frame or changes size starts
//! over.

use acacia_core::engine::EntityBits;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_core::CompareFunction;
use acacia_ecs::{Entity, Phase, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline as GpuPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor,
    VertexState,
};
use acacia_gpu::{
    GpuDevice, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry, TextureFormat as GpuTextureFormat, TexturePool,
    TextureStore,
};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind, CameraViewport, CurrentViewHistory,
    FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetDescriptor, FrameTargetKind, PipelineSlot, RenderCorePlugin,
    RenderOutputDescriptor, RenderTargetSettings, drive_render_pipeline,
};
use acacia_rhi::{BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, ColorTargetState, DepthStencilState};
use acacia_rhi::{
    Color, ColorWrites, Handle, MultisampleState, PrimitiveState, ShaderStages, StencilState, TextureFormat,
    TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use acacia_shader_test_support::shader_backend;

/// What each frame adds to a view's counter, in an rgba8 channel.
const STEP: u8 = 16;
const COUNTER: &str = "counter";
const PREVIOUS: &str = "counter_previous";
const FRAME_SIZE: (u32, u32) = (64, 64);
const RESIZED: (u32, u32) = (48, 64);
const TEXTURE_SIZE: u32 = 32;

/// Starts a view's counter at one step.
const FIRST: ShaderVariantSet = ShaderVariantSet {
    name: "temporal_views_first",
    root_path: "tests/temporal_views_first.wgsl",
    root_source: "
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(16.0 / 255.0, 0.0, 0.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Adds one step to the counter the view kept in its previous frame.
const NEXT: ShaderVariantSet = ShaderVariantSet {
    name: "temporal_views_next",
    root_path: "tests/temporal_views_next.wgsl",
    root_source: "
@group(0) @binding(0) var previous: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let before = textureLoad(previous, vec2<i32>(position.xy), 0).r;
    return vec4<f32>(before + 16.0 / 255.0, 0.0, 0.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Shows the middle of the view's counter over all of its viewport.
const SHOW: ShaderVariantSet = ShaderVariantSet {
    name: "temporal_views_show",
    root_path: "tests/temporal_views_show.wgsl",
    root_source: "
@group(0) @binding(0) var counter: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let middle = vec2<i32>(textureDimensions(counter) / 2u);
    return vec4<f32>(textureLoad(counter, middle, 0).r, 0.0, 0.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[FIRST, NEXT, SHOW];

/// The pipelines of [`CounterFeature`] at one sample count.
#[derive(Clone)]
struct CounterPipelines {
    first: Arc<GpuPipeline>,
    next: Arc<GpuPipeline>,
    show: Arc<GpuPipeline>,
    texture_layout: Arc<BindGroupLayout>,
}

impl Resource for CounterPipelines {}

/// Counts the frames in a row each view renders: a pass adds a step to the
/// counter the view kept last frame and keeps the sum, and a second pass
/// shows it in the view's viewport. The counting pass draws with depth, so
/// at more than one sample its counter is a resolved multisampled target.
struct CounterFeature;

impl AcaciaRenderFeature for CounterFeature {
    fn id(&self) -> &'static str {
        "test::temporal_counter"
    }

    fn name(&self) -> &str {
        "Temporal counter"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let pipelines = world
                .get_resource::<CounterPipelines>()
                .map(|pipelines| pipelines.clone())
                .expect("the counter pipelines");
            let previous = world
                .get_resource::<CurrentViewHistory>()
                .and_then(|history| history.texture(COUNTER));
            if let Some(previous) = previous {
                graph.import_texture(PREVIOUS, previous);
            }
            let count = pipelines.clone();
            graph.add_pass("count", |builder| {
                builder.write_color_with_clear(COUNTER, TextureFormat::Rgba8Unorm, Color::TRANSPARENT);
                builder.write_depth("depth", TextureFormat::Depth32Float);
                if previous.is_some() {
                    builder.read(PREVIOUS);
                }
                builder.set_execute(move |context, resources| {
                    let pass = context.pass();
                    match previous {
                        Some(previous) => {
                            let bind_group =
                                texture_bind_group(resources.gpu, &count.texture_layout, resources.textures, previous);
                            pass.set_pipeline(&count.next);
                            pass.set_bind_group(0, &bind_group, &[]);
                        }
                        None => pass.set_pipeline(&count.first),
                    }
                    pass.draw(0..3, 0..1);
                });
            });
            graph.keep_texture(COUNTER);
            let (x, y, width, height) = graph.native_output_rect();
            graph.add_pass("show", |builder| {
                let counter_id = builder.read(COUNTER);
                builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute(move |context, resources| {
                    let counter = resources.allocations.texture_handle(counter_id).expect("the counter");
                    let bind_group =
                        texture_bind_group(resources.gpu, &pipelines.texture_layout, resources.textures, counter);
                    let pass = context.pass();
                    pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, width, height);
                    pass.set_pipeline(&pipelines.show);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for CounterFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

fn texture_bind_group(
    gpu: &GpuDevice,
    layout: &BindGroupLayout,
    textures: &TextureStore,
    texture: acacia_gpu::GpuTextureId,
) -> acacia_gpu::api::BindGroup {
    gpu.create_bind_group(&BindGroupDescriptor {
        lifetime: acacia_rhi::BindGroupLifetime::Transient,
        label: Some("temporal_views"),
        layout,
        entries: &[BindGroupEntry {
            binding: 0,
            resource: BindingResource::TextureView(textures.view(texture).unwrap()),
        }],
    })
    .unwrap()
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

/// Camera `id`'s output into `viewport` of the frame target, or of the
/// render texture `texture`.
fn camera(id: u32, viewport: CameraViewport, texture: Option<u64>) -> RenderOutputDescriptor {
    camera_seen_from(id, viewport, texture, None)
}

/// [`camera`]'s output, seen from `view`.
fn camera_seen_from(
    id: u32,
    viewport: CameraViewport,
    texture: Option<u64>,
    view: Option<acacia_render::CurrentRenderView>,
) -> RenderOutputDescriptor {
    RenderOutputDescriptor::new(Some(Entity::new(id, 1)), view)
        .with_viewport(viewport)
        .with_target_texture(texture)
        .with_kind(Some(CameraSourceKind::Camera3D))
}

struct TemporalApp {
    app: App,
    gpu: GpuDevice,
    render_texture: Handle<RuntimeRenderTextureEntry>,
}

impl TemporalApp {
    fn new(gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>, sample_count: u32, render_scale: f32) -> Self {
        let mut app = App::new();
        app.add_resource(ShaderVariantCache::new(shaders.clone()));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(RenderCorePlugin);
        // The plugin applies the default graphics settings, so these follow it.
        app.add_resource(RenderTargetSettings {
            sample_count,
            render_scale,
            ..RenderTargetSettings::default()
        });
        app.add_resource(counter_pipelines(gpu, shaders, sample_count));
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(CounterFeature));
        app.add_resource(pipeline);
        acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
        app.add_resource(FrameOutputs::default());
        app.add_exclusive_system(Phase::Render, render_frame_outputs);
        let render_texture = app
            .world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(TEXTURE_SIZE, TEXTURE_SIZE, GpuTextureFormat::Rgba8UnormSrgb)
            .expect("a render texture");
        let mut temporal = Self {
            app,
            gpu: gpu.clone(),
            render_texture,
        };
        temporal.resize(FRAME_SIZE);
        temporal
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        if let Some(old) = self.app.world.remove_resource::<FrameTarget>() {
            old.destroy(&mut self.app.world.resource_mut::<TextureStore>()).unwrap();
        }
        let target = FrameTargetDescriptor::new(
            FrameTargetKind::GameView,
            "temporal_views_frame_target",
            width,
            height,
            TextureFormat::Rgba8UnormSrgb,
        )
        .with_debug_readback()
        .create(&self.gpu, &mut self.app.world.resource_mut::<TextureStore>());
        self.app.world.insert_resource(target);
    }

    fn texture_bits(&self) -> u64 {
        self.render_texture.value()
    }

    /// Render one frame of `outputs`.
    fn render(&mut self, outputs: &[RenderOutputDescriptor]) {
        self.app.world.resource_mut::<FrameOutputs>().0 = outputs.to_vec();
        self.app.run_frame(FrameExecution::RenderOnly);
    }

    /// The counts the left and right halves of the frame target show.
    fn frame_counts(&self) -> [Counts; 2] {
        let target = self.app.world.resource::<FrameTarget>().clone();
        halves(&self.read(target.texture, target.width, target.height))
    }

    /// The counts the left and right halves of the render texture show.
    fn texture_counts(&self) -> [Counts; 2] {
        let texture = self
            .app
            .world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(self.render_texture)
            .and_then(|texture| acacia_gpu::engine::RuntimeRenderTextureState::of(texture).color_texture)
            .expect("the render texture was drawn");
        halves(&self.read(texture, TEXTURE_SIZE, TEXTURE_SIZE))
    }

    fn read(&self, texture: acacia_gpu::GpuTextureId, width: u32, height: u32) -> Image {
        let textures = self.app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &self.gpu,
            textures.texture(texture).unwrap(),
            width,
            height,
        ));
        Image { width, height, pixels }
    }

    fn pooled_textures_in_use(&self) -> usize {
        self.app.world.resource::<TexturePool>().in_use_count()
    }
}

struct Image {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

/// The counts the pixels of a half of an image show.
type Counts = BTreeSet<u32>;

/// The counts each half of `image` shows.
fn halves(image: &Image) -> [Counts; 2] {
    let half = image.width / 2;
    [0, 1].map(|side| {
        let mut counts = Counts::new();
        for y in 0..image.height {
            for x in side * half..(side + 1) * half {
                let index = ((y * image.width + x) * 4) as usize;
                counts.insert(count(image.pixels[index]));
            }
        }
        counts
    })
}

/// Halves showing one count each, `left` and `right`.
fn showing([left, right]: [u32; 2]) -> [Counts; 2] {
    [Counts::from([left]), Counts::from([right])]
}

/// The frame count an sRGB-encoded red channel shows.
fn count(red: u8) -> u32 {
    let encoded = f32::from(red) / 255.0;
    let linear = if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    };
    (linear * 255.0 / f32::from(STEP)).round() as u32
}

#[test]
fn each_camera_view_carries_its_kept_texture_to_its_next_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("temporal-views-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    for sample_count in [1, 4] {
        for render_scale in [1.0, 0.5] {
            let config = format!("{sample_count}x at render scale {render_scale}");
            let mut temporal = TemporalApp::new(&gpu, &shaders, sample_count, render_scale);
            let texture = Some(temporal.texture_bits());
            let a = camera(1, LEFT, None);
            let b = camera(2, RIGHT, None);
            let c = camera(3, CameraViewport::FULL, texture);
            let d = camera(4, RIGHT, texture);

            for frame in 1..=3 {
                temporal.render(&[a.clone(), b.clone(), c.clone()]);
                assert_eq!(temporal.frame_counts(), showing([frame; 2]), "{config}");
                assert_eq!(temporal.texture_counts(), showing([frame; 2]), "{config}");
            }

            // B skips a frame and starts over when it comes back; A and C
            // go on.
            temporal.render(&[a.clone(), c.clone()]);
            assert_eq!(temporal.frame_counts()[0], Counts::from([4]), "{config}");
            assert_eq!(temporal.texture_counts(), showing([4; 2]), "{config}");
            temporal.render(&[a.clone(), b.clone(), c.clone()]);
            assert_eq!(temporal.frame_counts(), showing([5, 1]), "{config}");
            assert_eq!(temporal.texture_counts(), showing([5; 2]), "{config}");

            // Resizing the frame target starts its views over; the render
            // texture's goes on beside a camera added there.
            temporal.resize(RESIZED);
            temporal.render(&[a.clone(), b.clone(), c.clone(), d.clone()]);
            assert_eq!(temporal.frame_counts(), showing([1, 1]), "{config}");
            assert_eq!(temporal.texture_counts(), showing([6, 1]), "{config}");
            temporal.render(&[a, b, c, d]);
            assert_eq!(temporal.frame_counts(), showing([2, 2]), "{config}");
            assert_eq!(temporal.texture_counts(), showing([7, 2]), "{config}");

            // Each view holds one counter between frames, and gives it back
            // when it stops rendering.
            assert_eq!(temporal.pooled_textures_in_use(), 4, "{config}");
            temporal.render(&[]);
            assert_eq!(temporal.pooled_textures_in_use(), 0, "{config}");
        }
    }
}

fn counter_pipelines(gpu: &GpuDevice, shaders: &ShaderLibrary, sample_count: u32) -> CounterPipelines {
    let texture_layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }])
            .with_label("temporal_views_texture"),
        )
        .unwrap();
    let counter_depth = DepthStencilState {
        format: TextureFormat::Depth32Float,
        depth_write_enabled: Some(false),
        depth_compare: Some(CompareFunction::Always),
        stencil: StencilState::default(),
        bias: Default::default(),
    };
    let counting = |name, layout: Option<&BindGroupLayout>| {
        pipeline(
            gpu,
            shaders,
            name,
            layout,
            TextureFormat::Rgba8Unorm,
            Some(counter_depth),
            sample_count,
        )
    };
    CounterPipelines {
        first: Arc::new(counting("temporal_views_first", None)),
        next: Arc::new(counting("temporal_views_next", Some(&texture_layout))),
        show: Arc::new(pipeline(
            gpu,
            shaders,
            "temporal_views_show",
            Some(&texture_layout),
            TextureFormat::Rgba8UnormSrgb,
            None,
            1,
        )),
        texture_layout: Arc::new(texture_layout),
    }
}

fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
    texture_layout: Option<&BindGroupLayout>,
    format: TextureFormat,
    depth_stencil: Option<DepthStencilState>,
    sample_count: u32,
) -> GpuPipeline {
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some(name),
            package: shaders.package(&VariantKey::new(name, BTreeSet::new())).unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some(name),
            bind_group_layouts: &texture_layout.map(|layout| vec![Some(layout)]).unwrap_or_default(),
            immediate_size: 0,
        })
        .unwrap();
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(name),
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
                format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState::default(),
        depth_stencil,
        multisample: MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
    .unwrap()
}

#[path = "temporal_views/cut.rs"]
mod cut;
