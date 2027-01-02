//! The frame passes of every pipeline run once each frame, before any of
//! the frame's outputs, at one sample whatever the outputs draw at.

use acacia_core::engine::EntityBits;
use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_core::{AssetId, CompareFunction};
use acacia_ecs::{Entity, Phase, Resource, World};
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineCompilationOptions,
    PipelineLayoutDescriptor, RenderPipeline as GpuPipeline, RenderPipelineDescriptor, ShaderModuleDescriptor,
    TexelCopyTextureInfo, VertexState,
};
use acacia_gpu::{
    GpuDevice, GpuTextureId, RuntimeRenderTextureEntry, RuntimeRenderTextureRegistry,
    TextureFormat as GpuTextureFormat, TextureStore,
};
use acacia_render::{
    AcaciaRenderFeature, AcaciaRenderer, CameraRenderers, CameraSourceKind, CameraViewport, FRAME_TARGET_GRAPH_OUTPUT,
    FrameTarget, FrameTargetDescriptor, FrameTargetKind, PipelineSlot, RenderCorePlugin, RenderOutputDescriptor,
    RenderTargetSettings, drive_render_pipeline,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferDataLayout, ColorTargetState, DepthStencilState, Origin3d, TextureAspect,
};
use acacia_rhi::{
    ColorWrites, Extent3d, Handle, MultisampleState, PrimitiveState, ShaderStages, StencilState, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

mod filters;
mod keyed_sort;
mod selection_outline;
mod world_text;

use acacia_shader_test_support::shader_backend;

/// What each frame pass adds to the tally, in an rgba8 channel.
const STEP: u8 = 16;
const TALLY: &str = "tally";
const SIZE: u32 = 32;
const FRAME_SIZE: u32 = 64;

/// Adds one step to the tally, blended over what it holds.
const ADD: ShaderVariantSet = ShaderVariantSet {
    name: "frame_passes_add",
    root_path: "tests/frame_passes_add.wgsl",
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

/// Shows the middle of the tally over all of the output's viewport.
const SHOW: ShaderVariantSet = ShaderVariantSet {
    name: "frame_passes_show",
    root_path: "tests/frame_passes_show.wgsl",
    root_source: "
@group(0) @binding(0) var tally: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    let middle = vec2<i32>(textureDimensions(tally) / 2u);
    return vec4<f32>(textureLoad(tally, middle, 0).r, 0.0, 0.0, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};

const TEST_SHADERS: &[ShaderVariantSet] = &[ADD, SHOW];

/// The texture the frame passes tally into, and the pipelines that add to
/// it and show it.
#[derive(Clone)]
struct Tally {
    texture: GpuTextureId,
    add: Arc<GpuPipeline>,
    show: Arc<GpuPipeline>,
    texture_layout: Arc<BindGroupLayout>,
}

impl Resource for Tally {}

/// Adds a step to the tally in a frame pass, and shows the tally in each
/// output. The frame pass draws with a depth named like the scene's, and
/// its pipeline at one sample, so it runs only in a graph at one sample.
struct TallyFeature;

impl AcaciaRenderFeature for TallyFeature {
    fn id(&self) -> &'static str {
        "test::frame_tally"
    }

    fn name(&self) -> &str {
        "Frame tally"
    }

    fn add_frame_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let tally = world.resource::<Tally>().clone();
            graph.import_texture(TALLY, tally.texture);
            graph.add_pass("add_to_tally", |builder| {
                builder.write_to(TALLY);
                builder.write_depth_region(
                    "depth",
                    TextureFormat::Depth32Float,
                    Extent3d {
                        width: SIZE,
                        height: SIZE,
                        depth_or_array_layers: 1,
                    },
                );
                builder.set_execute(move |context, _| {
                    let pass = context.pass();
                    pass.set_pipeline(&tally.add);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let tally = world.resource::<Tally>().clone();
            graph.import_texture(TALLY, tally.texture);
            let (x, y, width, height) = graph.native_output_rect();
            graph.add_pass("show_tally", |builder| {
                builder.read(TALLY);
                builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
                builder.set_execute(move |context, resources| {
                    let bind_group = resources
                        .gpu
                        .create_bind_group(&BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("frame_passes_tally"),
                            layout: &tally.texture_layout,
                            entries: &[BindGroupEntry {
                                binding: 0,
                                resource: BindingResource::TextureView(resources.textures.view(tally.texture).unwrap()),
                            }],
                        })
                        .unwrap();
                    let pass = context.pass();
                    pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0.0, 1.0);
                    pass.set_scissor_rect(x, y, width, height);
                    pass.set_pipeline(&tally.show);
                    pass.set_bind_group(0, &bind_group, &[]);
                    pass.draw(0..3, 0..1);
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for TallyFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(FRAME_TARGET_GRAPH_OUTPUT.into())]
    }
}

/// The outputs each frame renders, in order.
struct FrameOutputs(Vec<RenderOutputDescriptor>);

impl Resource for FrameOutputs {}

fn render_frame_outputs(world: &mut World) {
    let outputs = world.resource::<FrameOutputs>().0.clone();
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

fn renderer() -> AssetId {
    AssetId::from_stable_name("frame_passes.renderer")
}

/// A split screen, its right half drawn with another renderer whose
/// pipeline has the tally feature too, and a camera into a render texture.
fn outputs(texture: Handle<RuntimeRenderTextureEntry>) -> Vec<RenderOutputDescriptor> {
    let camera = |id: u32, viewport: CameraViewport| {
        RenderOutputDescriptor::new(Some(Entity::new(id, 1)), None)
            .with_viewport(viewport)
            .with_kind(Some(CameraSourceKind::Camera3D))
    };
    let half = CameraViewport {
        width: 0.5,
        ..CameraViewport::FULL
    };
    vec![
        camera(1, half),
        camera(2, CameraViewport { x: 0.5, ..half }).with_renderer(Some(renderer())),
        camera(3, CameraViewport::FULL).with_target_texture(Some(texture.value())),
    ]
}

struct FrameApp {
    app: App,
    gpu: GpuDevice,
    render_texture: Handle<RuntimeRenderTextureEntry>,
}

impl FrameApp {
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
        let tally = tally(gpu, shaders, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(tally);
        let mut live = AcaciaRenderer::new();
        live.add_feature(Box::new(TallyFeature));
        app.add_resource(live);
        acacia_render::config::RenderFeatureConstructorRegistry::ensure_in(&mut app.world);
        let empty =
            acacia_binary::binary_value::encode(&acacia_binary::Value::Table(acacia_binary::Table::new())).unwrap();
        acacia_render::config::apply_authored_config(&mut app.world, &empty).unwrap();
        let mut other = AcaciaRenderer::new();
        other.add_feature(Box::new(TallyFeature));
        app.world.resource_mut::<CameraRenderers>().insert(renderer(), other);
        let render_texture = app
            .world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(SIZE, SIZE, GpuTextureFormat::Rgba8UnormSrgb)
            .expect("a render texture");
        app.add_resource(FrameOutputs(outputs(render_texture)));
        app.add_exclusive_system(Phase::Render, render_frame_outputs);
        let target = FrameTargetDescriptor::new(
            FrameTargetKind::GameView,
            "frame_passes_frame_target",
            FRAME_SIZE,
            FRAME_SIZE,
            TextureFormat::Rgba8UnormSrgb,
        )
        .with_debug_readback()
        .create(gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target);
        Self {
            app,
            gpu: gpu.clone(),
            render_texture,
        }
    }

    /// The tallies the halves of the frame target and of the render
    /// texture show.
    fn shown(&self) -> [Tallies; 4] {
        let target = self.app.world.resource::<FrameTarget>().clone();
        let texture = self
            .app
            .world
            .resource::<RuntimeRenderTextureRegistry>()
            .get(self.render_texture)
            .and_then(|texture| acacia_gpu::engine::RuntimeRenderTextureState::of(texture).color_texture)
            .expect("the render texture was drawn");
        let [left, right] = self.halves(target.texture, target.width, target.height);
        let [texture_left, texture_right] = self.halves(texture, SIZE, SIZE);
        [left, right, texture_left, texture_right]
    }

    /// The tallies the pixels of each half of `texture` show.
    fn halves(&self, texture: GpuTextureId, width: u32, height: u32) -> [Tallies; 2] {
        let textures = self.app.world.resource::<TextureStore>();
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &self.gpu,
            textures.texture(texture).unwrap(),
            width,
            height,
        ));
        let half = width / 2;
        [0, 1].map(|side| {
            let mut tallies = Tallies::new();
            for y in 0..height {
                for x in side * half..(side + 1) * half {
                    tallies.insert(tally_of(pixels[((y * width + x) * 4) as usize]));
                }
            }
            tallies
        })
    }
}

/// The tallies the pixels of a half of a texture show.
type Tallies = BTreeSet<u32>;

/// The steps an sRGB-encoded red channel shows.
fn tally_of(red: u8) -> u32 {
    let encoded = f32::from(red) / 255.0;
    let linear = if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    };
    (linear * 255.0 / f32::from(STEP)).round() as u32
}

#[test]
fn each_frame_runs_its_frame_passes_once_before_its_outputs() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ("frame-passes-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    for sample_count in [1, 4] {
        for render_scale in [1.0, 0.5] {
            let config = format!("{sample_count}x at render scale {render_scale}");
            let mut frames = FrameApp::new(&gpu, &shaders, sample_count, render_scale);
            for frame in 1..=3 {
                frames.app.run_frame(FrameExecution::RenderOnly);
                assert_eq!(
                    frames.shown(),
                    [frame; 4].map(|tally| Tallies::from([tally])),
                    "{config}, frame {frame}"
                );
            }
        }
    }
}

/// The tally texture, starting at zero, and its pipelines: adding draws at
/// one sample with depth, showing draws into the sRGB outputs.
fn tally(gpu: &GpuDevice, shaders: &ShaderLibrary, textures: &mut TextureStore) -> Tally {
    let texture = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8Unorm,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("frame_passes_tally"),
    );
    // A new texture holds whatever its memory held; the frame passes load it.
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(texture).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &vec![0; (SIZE * SIZE * 4) as usize],
        BufferDataLayout {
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
            .with_label("frame_passes_tally"),
        )
        .unwrap();
    let add_one = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::One,
        operation: BlendOperation::Add,
    };
    let add = pipeline(
        gpu,
        shaders,
        "frame_passes_add",
        None,
        ColorTargetState {
            format: TextureFormat::Rgba8Unorm,
            blend: Some(BlendState {
                color: add_one,
                alpha: BlendComponent::REPLACE,
            }),
            write_mask: ColorWrites::ALL,
        },
        Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(CompareFunction::Always),
            stencil: StencilState::default(),
            bias: Default::default(),
        }),
    );
    let show = pipeline(
        gpu,
        shaders,
        "frame_passes_show",
        Some(&texture_layout),
        ColorTargetState {
            format: TextureFormat::Rgba8UnormSrgb,
            blend: None,
            write_mask: ColorWrites::ALL,
        },
        None,
    );
    Tally {
        texture,
        add: Arc::new(add),
        show: Arc::new(show),
        texture_layout: Arc::new(texture_layout),
    }
}

fn pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    name: &str,
    texture_layout: Option<&BindGroupLayout>,
    target: ColorTargetState,
    depth_stencil: Option<DepthStencilState>,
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
            targets: &[Some(target)],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState::default(),
        depth_stencil,
        multisample: MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
    .unwrap()
}
