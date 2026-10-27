use std::collections::BTreeSet;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::{Phase, Resource, World};
use acacia_gpu::api::{
    BufferDescriptor, ColorTargetState, CommandEncoderDescriptor, DepthStencilState, FragmentState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline as GpuPipeline,
    RenderPipelineDescriptor, ShaderModuleDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo,
    VertexState,
};
use acacia_gpu::{
    BufferUsages, Color, ColorWrites, CompareFunction, Extent3d, GpuDevice, Handle,
    MultisampleState, Origin3d, PrimitiveState, RenderTexture, RenderTextureFormat,
    RenderTextureRegistry, StencilState, TexelCopyBufferLayout, TextureAspect, TextureFormat,
    TextureHandle, TexturePool, TextureStore, COPY_BYTES_PER_ROW_ALIGNMENT,
};
use acacia_render::{
    drive_render_pipeline, CameraViewport, FrameTarget, FrameTargetDescriptor, FrameTargetKind,
    PipelineSlot, RenderCorePlugin, RenderFeature, RenderGraph, RenderOutputDescriptor,
    RenderPipeline, RenderTargetSettings, SCENE_COLOR_GRAPH_TEXTURE,
};
use acacia_shader::{ShaderLibrary, ShaderVariantCache, ShaderVariantSet, VariantKey};
use acacia_shader_aot::build_shader_library;

use super::render2d_frame::shader_backend;

const SIZE: u32 = 64;
const CAPTURE_WIDTH: u32 = 32;
const CAPTURE_HEIGHT: u32 = 24;
const SCENE_CLEAR: Color = Color {
    r: 2.0,
    g: 1.0,
    b: 0.5,
    a: 1.0,
};
const SCENE: ShaderVariantSet = ShaderVariantSet {
    name: "capture_outputs_scene",
    root_path: "tests/capture_outputs_scene.wgsl",
    root_source: "
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let x = f32(i32(index & 1u) * 4 - 1);
    let y = f32(i32(index & 2u) * 2 - 1);
    return vec4<f32>(x, y, 0.0, 1.0);
}
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(2.0, 1.0, 0.5, 1.0);
}
",
    includes: &[],
    define_sets: &[&[]],
};
const TEST_SHADERS: &[ShaderVariantSet] = &[SCENE];

struct ScenePipeline(Arc<GpuPipeline>);
impl Resource for ScenePipeline {}

struct CaptureTarget {
    handle: Handle<RenderTexture>,
    texture: TextureHandle,
    viewport: CameraViewport,
}
impl Resource for CaptureTarget {}

struct SceneFeature;
impl RenderFeature for SceneFeature {
    fn id(&self) -> &'static str {
        "test::capture_scene"
    }
    fn name(&self) -> &str {
        "Capture scene"
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(SCENE_COLOR_GRAPH_TEXTURE.into())]
    }
    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let pipeline = world.resource::<ScenePipeline>().0.clone();
        let (width, height) = (graph.viewport_width(), graph.viewport_height());
        graph.add_pass("capture_scene", |builder| {
            builder.write_color(SCENE_COLOR_GRAPH_TEXTURE, TextureFormat::Rgba16Float);
            builder.write_depth("depth", TextureFormat::Depth32Float);
            builder.set_execute(move |context, _| {
                let pass = context.pass();
                pass.set_pipeline(pipeline.as_ref());
                pass.set_scissor_rect(0, 0, (width / 2).max(1), height);
                pass.draw(0..3, 0..1);
            });
        });
    }
}

fn render_outputs(world: &mut World) {
    let target = world.resource::<CaptureTarget>().handle.to_bits();
    let viewport = world.resource::<CaptureTarget>().viewport;
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(
                world,
                RenderOutputDescriptor {
                    color_clear: Some(SCENE_CLEAR),
                    ..Default::default()
                },
            );
            frame.render_output(
                world,
                RenderOutputDescriptor {
                    capture: true,
                    color_clear: Some(SCENE_CLEAR),
                    target_texture: Some(target),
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
    sample_count: u32,
    render_scale: f32,
    viewport: CameraViewport,
) -> App {
    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders.clone()));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_plugin(RenderCorePlugin);
    app.add_resource(RenderTargetSettings {
        sample_count,
        render_scale,
        ..Default::default()
    });
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.add_resource(ScenePipeline(Arc::new(scene_pipeline(
        gpu,
        shaders,
        sample_count,
    ))));
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(SceneFeature));
    pipeline.add_feature(Box::new(acacia_post::TonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::CompositeFeature));
    app.add_resource(pipeline);
    let frame = FrameTargetDescriptor::new(
        FrameTargetKind::GameView,
        "capture_outputs_frame",
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    )
    .with_debug_readback()
    .create(gpu, app.world.resource_mut::<TextureStore>());
    app.add_resource(frame);
    let capture = app
        .world
        .resource_mut::<RenderTextureRegistry>()
        .create(
            CAPTURE_WIDTH,
            CAPTURE_HEIGHT,
            RenderTextureFormat::RGBA16Float,
        )
        .unwrap();
    let texture = initialize_capture(&mut app.world, gpu, capture);
    app.add_resource(CaptureTarget {
        handle: capture,
        texture,
        viewport,
    });
    app.add_exclusive_system(Phase::Render, render_outputs);
    app
}

pub(crate) fn initialize_capture(
    world: &mut World,
    gpu: &GpuDevice,
    handle: Handle<RenderTexture>,
) -> TextureHandle {
    let mut textures = world.remove_resource::<TextureStore>().unwrap();
    let mut targets = world.remove_resource::<RenderTextureRegistry>().unwrap();
    let target = targets
        .ensure_gpu_target(handle, gpu, &mut textures)
        .unwrap();
    gpu.write_texture(
        TexelCopyTextureInfo {
            texture: textures.texture(target.color_texture).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &vec![0; (CAPTURE_WIDTH * CAPTURE_HEIGHT * 8) as usize],
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(CAPTURE_WIDTH * 8),
            rows_per_image: Some(CAPTURE_HEIGHT),
        },
        Extent3d {
            width: CAPTURE_WIDTH,
            height: CAPTURE_HEIGHT,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    world.insert_resource(textures);
    world.insert_resource(targets);
    target.color_texture
}

#[test]
fn captures_keep_raw_scene_color_at_their_own_size_without_retaining_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries = [
        (
            "acacia-render",
            acacia_render::shader_registry::VARIANT_SETS,
        ),
        ("acacia-post", acacia_post::shader_registry::VARIANT_SETS),
        ("capture-outputs-test", TEST_SHADERS),
    ];
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());
    for sample_count in [1, 4] {
        for render_scale in [1.0, 0.5] {
            for viewport in [
                CameraViewport::FULL,
                CameraViewport {
                    x: 0.5,
                    width: 0.5,
                    ..CameraViewport::FULL
                },
            ] {
                let config = format!("{sample_count}x at scale {render_scale}");
                let mut app = app(&gpu, &shaders, sample_count, render_scale, viewport);
                for _ in 0..3 {
                    app.run_frame(FrameExecution::RenderOnly);
                    assert_eq!(
                        app.world.resource::<RenderGraph>().pass_count(),
                        1,
                        "capture omits the built-in post passes: {config}"
                    );
                    let frame = app.world.resource::<FrameTarget>().clone();
                    let capture = app.world.resource::<CaptureTarget>().texture;
                    let textures = app.world.resource::<TextureStore>();
                    let ordinary = pollster::block_on(acacia_gpu::read_texture_rgba8(
                        &gpu,
                        textures.texture(frame.texture).unwrap(),
                        SIZE,
                        SIZE,
                    ));
                    assert!(
                        ordinary
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|pixel| (200..255).contains(&pixel[0]) && pixel[3] == 255),
                        "ordinary camera is tonemapped: {config}"
                    );
                    let pixels = read_hdr(
                        &gpu,
                        textures.texture(capture).unwrap(),
                        CAPTURE_WIDTH,
                        CAPTURE_HEIGHT,
                    );
                    assert_eq!(pixels.len(), (CAPTURE_WIDTH * CAPTURE_HEIGHT) as usize);
                    let left = viewport.pixel_rect(CAPTURE_WIDTH, CAPTURE_HEIGHT).x;
                    assert!(
                        pixels.iter().enumerate().all(|(index, pixel)| {
                            let expected = if index as u32 % CAPTURE_WIDTH < left {
                                [0; 4]
                            } else {
                                [0x4000, 0x3c00, 0x3800, 0x3c00]
                            };
                            *pixel == expected
                        }),
                        "every capture pixel preserves raw HDR scene color: {config}"
                    );
                    assert_eq!(
                        app.world.resource::<TexturePool>().in_use_count(),
                        0,
                        "capture releases scene color after copying: {config}"
                    );
                }
            }
        }
    }
}

pub(crate) fn read_hdr(
    gpu: &GpuDevice,
    texture: &acacia_gpu::api::Texture,
    width: u32,
    height: u32,
) -> Vec<[u16; 4]> {
    let row_bytes = width * 8;
    let padded = row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu
        .create_buffer(&BufferDescriptor {
            label: Some("capture_hdr_readback"),
            size: u64::from(padded) * u64::from(height),
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        })
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("capture_hdr_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut pixels = Vec::new();
    pollster::block_on(gpu.map_buffer(
        &buffer,
        0..buffer.size(),
        Some(submission),
        |bytes: &[u8]| {
            for row in bytes.chunks_exact(padded as usize) {
                for pixel in row[..row_bytes as usize].as_chunks::<8>().0 {
                    pixels.push(std::array::from_fn(|channel| {
                        u16::from_le_bytes([pixel[channel * 2], pixel[channel * 2 + 1]])
                    }));
                }
            }
        },
    ))
    .unwrap();
    pixels
}

fn scene_pipeline(gpu: &GpuDevice, shaders: &ShaderLibrary, sample_count: u32) -> GpuPipeline {
    let shader = gpu
        .create_shader_module(&ShaderModuleDescriptor {
            label: Some("capture_outputs_scene"),
            package: shaders
                .package(&VariantKey::new("capture_outputs_scene", BTreeSet::new()))
                .unwrap(),
        })
        .unwrap();
    let layout = gpu
        .create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("capture_outputs_scene"),
            bind_group_layouts: &[],
            immediate_size: 0,
        })
        .unwrap();
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("capture_outputs_scene"),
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
                format: TextureFormat::Rgba16Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState::default(),
        depth_stencil: Some(DepthStencilState {
            format: TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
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
    .unwrap()
}
