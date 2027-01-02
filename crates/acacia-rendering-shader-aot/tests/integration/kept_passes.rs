//! A graph runs the passes whose only result leaves it: a kept pass that
//! writes a buffer the graph does not know, and the pass writing a texture
//! the graph keeps for the view's next frame, which nothing in the graph
//! reads.

use acacia_core::engine::EntityBits;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::{Entity, Phase, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferBinding, ComputePipeline,
    ComputePipelineDescriptor, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    RenderPipeline as GpuPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, CameraSourceKind, CameraViewport, CurrentViewHistory,
    FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetDescriptor, FrameTargetKind, PipelineSlot, RenderCorePlugin,
    RenderOutputDescriptor, RenderTargetSettings, drive_render_pipeline,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BufferBindingType, BufferDescriptor, ColorTargetState,
};
use acacia_rhi::{
    BufferUsages, Color, ColorWrites, MultisampleState, PrimitiveState, ShaderStages, TextureFormat, TextureSampleType,
    TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use acacia_shader_test_support::shader_backend;

/// What the history pass draws, in an rgba8 channel.
const STEP: u8 = 16;
const HISTORY: &str = "history";
const PREVIOUS: &str = "history_previous";
const SIZE: u32 = 64;

/// Counts the runs of the kept pass in a buffer the graph does not know.
const COUNT: ShaderVariantSet = ShaderVariantSet {
    name: "kept_passes_count",
    root_path: "tests/kept_passes_count.wgsl",
    root_source: "
@group(0) @binding(0) var<storage, read_write> runs: atomic<u32>;

@compute @workgroup_size(1)
fn cs_main() {
    atomicAdd(&runs, 1u);
}
",
    includes: &[],
    define_sets: &[&[]],
};

/// Draws one step into the history.
const DRAW: ShaderVariantSet = ShaderVariantSet {
    name: "kept_passes_draw",
    root_path: "tests/kept_passes_draw.wgsl",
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

/// Shows the middle of the history the view kept last frame.
const SHOW: ShaderVariantSet = ShaderVariantSet {
    name: "kept_passes_show",
    root_path: "tests/kept_passes_show.wgsl",
    root_source: "
@group(0) @binding(0) var history: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let middle = vec2<i32>(textureDimensions(history) / 2u);
    return vec4<f32>(textureLoad(history, middle, 0).r, 0.0, 0.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[COUNT, DRAW, SHOW];

/// The buffer the kept pass counts its runs in, and the pipelines.
#[derive(Clone)]
struct Kept {
    runs: Arc<Buffer>,
    runs_bind_group: Arc<acacia_gpu::api::BindGroup>,
    count: Arc<ComputePipeline>,
    draw: Arc<GpuPipeline>,
    show: Arc<GpuPipeline>,
    texture_layout: Arc<BindGroupLayout>,
}

impl Resource for Kept {}

/// Counts its runs in a kept pass, draws a history texture nothing in the
/// graph reads and keeps it, and shows the history kept last frame.
struct KeptFeature;

impl AcaciaRenderFeature for KeptFeature {
    fn id(&self) -> &'static str {
        "test::kept_passes"
    }

    fn name(&self) -> &str {
        "Kept passes"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let kept = world.resource::<Kept>().clone();
            let count = kept.clone();
            graph.add_compute_pass("count_runs", |builder| {
                builder.keep();
                builder.set_compute_execute(move |context, _| {
                    let pass = context.pass();
                    pass.set_pipeline(&count.count);
                    pass.set_bind_group(0, count.runs_bind_group.as_ref(), &[]);
                    pass.dispatch_workgroups(1, 1, 1);
                });
            });

            let draw = kept.clone();
            graph.add_pass("draw_history", |builder| {
                builder.write_color_with_clear(HISTORY, TextureFormat::Rgba8Unorm, Color::TRANSPARENT);
                builder.set_execute(move |context, _| {
                    let pass = context.pass();
                    pass.set_pipeline(&draw.draw);
                    pass.draw(0..3, 0..1);
                });
            });
            graph.keep_texture(HISTORY);

            let previous = world
                .get_resource::<CurrentViewHistory>()
                .and_then(|history| history.texture(HISTORY));
            if let Some(previous) = previous {
                graph.import_texture(PREVIOUS, previous);
            }
            graph.add_pass("show_previous", |builder| {
                if previous.is_some() {
                    builder.read(PREVIOUS);
                }
                builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute(move |context, resources| {
                    let Some(previous) = previous else {
                        return;
                    };
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("kept_passes_previous"),
                            layout: &kept.texture_layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(resources.textures.view(previous).unwrap()),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_pipeline(&kept.show);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for KeptFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

fn render_camera(world: &mut World) {
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(
                world,
                RenderOutputDescriptor::new(Some(Entity::new(1, 1)), None)
                    .with_viewport(CameraViewport::FULL)
                    .with_kind(Some(CameraSourceKind::Camera3D)),
            );
        },
    );
}

struct KeptApp {
    app: App,
    gpu: GpuDevice,
}

impl KeptApp {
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
        app.add_resource(kept(gpu, shaders));
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(KeptFeature));
        app.add_resource(pipeline);
        acacia_render::config::RenderFeatureConstructorRegistry::ensure_in(&mut app.world);
        let empty =
            acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new())).unwrap();
        acacia_render::config::apply_authored_config(&mut app.world, &empty).unwrap();
        app.add_exclusive_system(Phase::Render, render_camera);
        let target = FrameTargetDescriptor::new(
            FrameTargetKind::GameView,
            "kept_passes_frame_target",
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
        )
        .with_debug_readback()
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target);
        Self { app, gpu: gpu.clone() }
    }

    /// How many times the kept pass ran.
    fn runs(&self) -> u32 {
        let runs = &self.app.world.resource::<Kept>().runs;
        let bytes = pollster::block_on(self.gpu.read_buffer(runs, 0..4, None)).unwrap();
        u32::from_le_bytes(bytes.try_into().unwrap())
    }

    /// The steps the pixels of the frame target show.
    fn shown(&self) -> BTreeSet<u32> {
        let target = self.app.world.resource::<FrameTarget>().clone();
        let textures = self.app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &self.gpu,
            textures.texture(target.texture).unwrap(),
            target.width,
            target.height,
        ));
        pixels.as_chunks::<4>().0.iter().map(|pixel| steps(pixel[0])).collect()
    }
}

/// The steps an sRGB-encoded red channel shows.
fn steps(red: u8) -> u32 {
    let encoded = f32::from(red) / 255.0;
    let linear = if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    };
    (linear * 255.0 / f32::from(STEP)).round() as u32
}

#[test]
fn a_graph_runs_the_passes_whose_only_result_leaves_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("kept-passes-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    for sample_count in [1, 4] {
        for render_scale in [1.0, 0.5] {
            let config = format!("{sample_count}x at render scale {render_scale}");
            let mut kept = KeptApp::new(&gpu, &shaders, sample_count, render_scale);
            for frame in 1..=3 {
                kept.app.run_frame(FrameExecution::RenderOnly);
                assert_eq!(kept.runs(), frame, "{config}, frame {frame}");
                // The first frame has no history to show.
                let shown = u32::from(frame > 1);
                assert_eq!(kept.shown(), BTreeSet::from([shown]), "{config}, frame {frame}");
            }
        }
    }
}

/// The run counter, starting at zero, and its pipeline, and the pipelines
/// that draw and show the history.
fn kept(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Kept {
    let runs = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "kept_passes_runs",
            4,
            BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
        ))
        .unwrap();
    // A new buffer holds whatever its memory held; the kept pass adds to it.
    gpu.write_buffer(&runs, 0, &0u32.to_le_bytes()).unwrap();
    let runs_layout = gpu
        .create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::COMPUTE,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }])
            .with_label("kept_passes_runs"),
        )
        .unwrap();
    let runs_bind_group = gpu
        .create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("kept_passes_runs"),
            layout: &runs_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: BindingResource::Buffer(BufferBinding {
                    buffer: &runs,
                    offset: 0,
                    size: None,
                }),
            }],
        })
        .unwrap();
    let count_shader = module(gpu, shaders, "kept_passes_count");
    let count_layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("kept_passes_count"),
            bind_group_layouts: &[Some(&runs_layout)],
            immediate_size: 0,
        })
        .unwrap();
    let count = gpu
        .create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("kept_passes_count"),
            layout: Some(&count_layout),
            module: &count_shader,
            entry_point: Some("cs_main"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })
        .unwrap();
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
            .with_label("kept_passes_history"),
        )
        .unwrap();
    Kept {
        runs: Arc::new(runs),
        runs_bind_group: Arc::new(runs_bind_group),
        count: Arc::new(count),
        draw: Arc::new(pipeline(
            gpu,
            shaders,
            "kept_passes_draw",
            None,
            TextureFormat::Rgba8Unorm,
        )),
        show: Arc::new(pipeline(
            gpu,
            shaders,
            "kept_passes_show",
            Some(&texture_layout),
            TextureFormat::Rgba8UnormSrgb,
        )),
        texture_layout: Arc::new(texture_layout),
    }
}

fn module(gpu: &GpuDevice, shaders: &ShaderLibrary, name: &str) -> acacia_gpu::api::ShaderModule {
    gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some(name),
        package: shaders.package(&VariantKey::new(name, BTreeSet::new())).unwrap(),
    })
    .unwrap()
}

fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
    texture_layout: Option<&BindGroupLayout>,
    format: TextureFormat,
) -> GpuPipeline {
    let shader = module(gpu, shaders, name);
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
        depth_stencil: None,
        multisample: MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
    .unwrap()
}
