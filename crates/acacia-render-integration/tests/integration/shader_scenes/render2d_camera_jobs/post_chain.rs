//! A 2D-only composition with post effects draws its 2D layer into the `hdr`
//! its tone map reads, so the layer must write linear light there.

use acacia_app::App;
use acacia_core::{Rect, Vector2, Vector2Int};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Phase, World};
use acacia_gpu::GpuDevice;
use acacia_render::{AcaciaRenderer, CameraClearMode, RenderOutputDescriptor, drive_render_pipeline};
use acacia_render2d::SpriteRenderer;
use acacia_rhi::TextureFormat;
use acacia_shader_groups::CrateRegistry;
use glam::Vec2;

use acacia_shader_test_support::{SIZE, loaded};

use super::super::render2d_frame::{RENDER2D_REGISTRIES, atlas, render2d_app, spawn_tile};
use super::{assert_pixels, camera, camera_app_from, render, spawn_camera, window_app};

/// An sRGB grey, as an atlas texel and as an authored colour.
const GREY: u8 = 128;
const GREY_COLOR: [f32; 4] = [GREY as f32 / 255.0, GREY as f32 / 255.0, GREY as f32 / 255.0, 1.0];

/// The pre-exposure of an output that is not a `Camera2D`'s, such as an
/// editor camera's.
const EXPOSURE: f32 = 4.0;

/// A 2D-only app with post effects and nothing to draw: the 2D layer writes
/// `hdr`, the tone map resolves it into `ldr`, and composite writes the frame.
fn post_chain_app(gpu: &GpuDevice) -> App {
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS)])
        .collect();
    // The 2D-only runtime installs the chain before the 2D plugins, which
    // place the layer ahead of the tone map.
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
    let mut app = render2d_app(gpu, &registries, pipeline);
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app
}

pub(super) fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn linear_to_srgb(value: f32) -> f32 {
    if value <= 0.0031308 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    }
}

/// The byte an sRGB window stores for `display`, an sRGB channel the 2D layer
/// draws, after the default tone map: ACES filmic on its linear light.
fn tone_mapped(display: f32) -> u8 {
    let x = srgb_to_linear(display);
    let mapped = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
    (linear_to_srgb(mapped) * 255.0).round() as u8
}

fn grey(display: f32) -> [u8; 4] {
    let value = tone_mapped(display);
    [value, value, value, 255]
}

#[test]
fn a_2d_post_chain_tone_maps_the_linear_light_of_its_tiles_and_background() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = post_chain_app(&gpu);
    spawn_tile(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    let (mut app, output) = camera_app_from(&gpu, app, TextureFormat::Rgba8UnormSrgb);
    // Sees world x in [0, 64]; the tile ends at x = 32, pixel 32.
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, GREY_COLOR),
        Vec2::new(32.0, 0.0),
    );

    let pixels = render(&mut app, &gpu, output);

    let tone_mapped_grey = grey(GREY as f32 / 255.0);
    assert_pixels(&pixels, &[(16, 32, tone_mapped_grey), (48, 32, tone_mapped_grey)]);
}

#[test]
fn a_2d_post_chain_tone_maps_the_linear_light_of_its_sprites() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = post_chain_app(&gpu);
    let atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    app.world.add_component(entity, WorldTransform2D::default());
    let (mut app, output) = camera_app_from(&gpu, app, TextureFormat::Rgba8UnormSrgb);
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, [0.0; 4]),
        Vec2::ZERO,
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(&pixels, &[(32, 32, grey(GREY as f32 / 255.0))]);
}

/// Renders the frame once through an output pre-exposed by [`EXPOSURE`] that
/// draws the active `Camera2D`'s layer.
fn render_at_exposure(world: &mut World) {
    drive_render_pipeline(
        world,
        |_| Ok(()),
        |world, frame, ()| {
            frame.render_output(world, RenderOutputDescriptor::default().with_pre_exposure(EXPOSURE));
        },
    );
}

#[test]
fn a_2d_layer_drawn_into_hdr_keeps_its_colours_at_the_outputs_exposure() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = post_chain_app(&gpu);
    spawn_tile(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    let (mut app, output) = window_app(&gpu, app, TextureFormat::Rgba8UnormSrgb);
    app.add_exclusive_system(Phase::Render, render_at_exposure);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    // The tile covers the whole view.
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::DontClear, [0.0; 4]),
        Vec2::ZERO,
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(&pixels, &[(32, 32, grey(GREY as f32 / 255.0))]);
}

pub(super) struct CompositeLdrInput(pub(super) acacia_gpu::GpuTextureId);

impl acacia_render::AcaciaRenderFeature for CompositeLdrInput {
    fn id(&self) -> &'static str {
        "fixture::composite_ldr_input"
    }
    fn name(&self) -> &str {
        "Composite LDR input"
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            graph.import_texture("ldr", self.0);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for CompositeLdrInput {
    fn requires(&self) -> Vec<acacia_render::PipelineSlot> {
        Vec::new()
    }
    fn produces(&self) -> Vec<acacia_render::PipelineSlot> {
        vec![acacia_render::PipelineSlot::Color("ldr".into())]
    }
}

#[test]
fn composite_keeps_the_ldr_colour_in_every_frame_output_format() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS)])
        .collect();
    for format in [
        TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Bgra8UnormSrgb,
        TextureFormat::Rgba8Unorm,
        TextureFormat::Bgra8Unorm,
    ] {
        let mut app = super::super::render2d_frame::render2d_resources(&gpu, &registries, AcaciaRenderer::new());
        let image = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let ldr = acacia_render2d::engine::atlas_gpu_texture(&image.get().unwrap()).unwrap();
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(CompositeLdrInput(ldr)));
        pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
        app.add_resource(pipeline);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        let (mut app, output) = window_app(&gpu, app, format);
        app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
        acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
        let pixels = render(&mut app, &gpu, output);
        let got = &pixels[((32 * SIZE + 32) * 4) as usize..][..4];
        assert!(
            got.iter()
                .zip([GREY, GREY, GREY, 255])
                .all(|(got, want)| got.abs_diff(want) <= 1),
            "{format:?}: got {got:?}, want the LDR colour encoded once for the frame output"
        );
    }
}

fn read_rgba16(gpu: &GpuDevice, texture: &acacia_gpu::api::Texture) -> Vec<[u16; 4]> {
    use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo};
    use acacia_rhi::{
        BufferDataLayout, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, Origin3d,
        TextureAspect,
    };
    let row_bytes = SIZE * 8;
    let padded = row_bytes.div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "smooth_capture_readback",
            u64::from(padded) * u64::from(SIZE),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("smooth_capture_readback"),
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
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(SIZE),
            },
        },
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    );
    let sub = gpu.submit(encoder.finish()).unwrap();
    let mut out = Vec::new();
    pollster::block_on(gpu.map_buffer(&buffer, 0..buffer.size(), Some(sub), |bytes: &[u8]| {
        for row in bytes.chunks_exact(padded as usize) {
            for px in row[..row_bytes as usize].as_chunks::<8>().0 {
                out.push(std::array::from_fn(|c| u16::from_le_bytes([px[c * 2], px[c * 2 + 1]])));
            }
        }
    }))
    .unwrap();
    out
}

#[test]
fn smooth_camera_capture_matches_visible_window_at_whole_texel_position() {
    use acacia_app::FrameExecution;
    use acacia_gpu::{RuntimeRenderTextureRegistry, TextureFormat as GpuTextureFormat, TextureStore};
    use acacia_render::{
        CameraSourceKind, CurrentRenderView, FrameTarget, FrameTargetKind, RenderCorePlugin, RenderViewSpace,
        engine::RhiRenderGraph,
    };
    use acacia_render2d::{
        PixelFramingMode, PixelScalingMode, PixelUpscaleFilter, PixelsPerUnit, RenderPlugin2D, ScreenSize,
        SpritePlugin, build_view_projection,
    };
    use acacia_rhi::{Extent3d, TextureDescriptor, TextureDimension, TextureUsages};
    use acacia_shader::ShaderVariantCache;
    use acacia_shader_aot::build_shader_library;
    use acacia_shader_test_support::{shader_backend, texture};
    use glam::Quat;
    use std::sync::Arc;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
        ])
        .collect();
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(&gpu)]).unwrap());

    let capture_pixels = |smooth_camera: bool| -> Vec<[u16; 4]> {
        let mut app = App::new();
        app.add_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(RenderCorePlugin);
        app.world.insert_resource(ScreenSize::new(SIZE, SIZE));
        app.world.insert_resource(PixelsPerUnit::new(1.0));

        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
        pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
        app.add_resource(pipeline);
        app.add_plugin(SpritePlugin);
        app.add_plugin(RenderPlugin2D);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

        let window = texture(
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
            TextureFormat::Rgba8UnormSrgb,
        );
        app.world.insert_resource(RhiRenderGraph::new(SIZE, SIZE));
        app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::GameView,
            window,
            SIZE,
            SIZE,
            TextureFormat::Rgba8UnormSrgb,
        ));

        let capture_handle = app
            .world
            .resource_mut::<RuntimeRenderTextureRegistry>()
            .create(SIZE, SIZE, GpuTextureFormat::Rgba16Float)
            .unwrap();
        let capture_tex = app.world.resource_mut::<TextureStore>().create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba16Float,
                TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING
                    | TextureUsages::COPY_DST
                    | TextureUsages::COPY_SRC,
            )
            .with_label("smooth_camera_capture_target"),
        );
        {
            let mut registry = app.world.resource_mut::<RuntimeRenderTextureRegistry>();
            let entry = registry.get_mut(capture_handle).unwrap();
            acacia_gpu::engine::RuntimeRenderTextureState::of_mut(entry).color_texture = Some(capture_tex);
        }

        let cam_comp = camera(
            0,
            [0.0, 0.0, 1.0, 1.0],
            CameraClearMode::SolidColor,
            [0.0, 0.0, 0.0, 1.0],
        )
        .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(16, 16))
        .expect("valid reference resolution")
        .with_framing_mode(PixelFramingMode::Letterbox)
        .with_upscale_filter(Some(PixelUpscaleFilter::Nearest))
        .with_smooth_camera(smooth_camera);
        let cam_entity = app.world.spawn();
        app.world.add_component(cam_entity, cam_comp);
        app.world.add_component(cam_entity, WorldTransform2D::default());

        let fill_atlas = atlas(&mut app, &gpu, [200, 200, 200, 255]);
        let fill_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            fill_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(16.0)),
            Vec2::splat(0.5),
            1.0,
        ));
        let fill_entity = app.world.spawn();
        app.world.add_component(
            fill_entity,
            acacia_render2d::engine::sprite_renderer_from_handle(fill_sprite),
        );
        app.world.add_component(fill_entity, WorldTransform2D::default());

        let bar_atlas = atlas(&mut app, &gpu, [255, 0, 0, 255]);
        let bar_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            bar_atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::new(2.0, 16.0)),
            Vec2::new(0.0, 0.5),
            1.0,
        ));
        let bar_entity = app.world.spawn();
        app.world.add_component(
            bar_entity,
            acacia_render2d::engine::sprite_renderer_from_handle(bar_sprite)
                .with_sort_order(acacia_app::SortOrder::new(1)),
        );
        app.world.add_component(bar_entity, WorldTransform2D::default());

        let target_bits = capture_handle.value();
        let vp = build_view_projection(
            &cam_comp,
            Vec2::ZERO,
            &ScreenSize::new(SIZE, SIZE),
            &acacia_render2d::Render2DSettings::from_ppu(PixelsPerUnit::new(1.0)),
        );
        let upscale_uv = if smooth_camera {
            [1.0 / 18.0, 1.0 / 18.0, 17.0 / 18.0, 17.0 / 18.0]
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        let render_ext = Some(if smooth_camera { (18, 18) } else { (16, 16) });
        app.add_exclusive_system(Phase::Render, move |world: &mut World| {
            let view = CurrentRenderView::new(
                Some(cam_entity),
                RenderViewSpace::World2D,
                vp,
                Quat::IDENTITY,
                Some(target_bits),
            );
            let desc = RenderOutputDescriptor::new(Some(cam_entity), Some(view))
                .with_kind(Some(CameraSourceKind::Camera2D))
                .with_target_texture(Some(target_bits))
                .with_render_extent(render_ext)
                .with_upscale_source_uv(upscale_uv)
                .with_capture(true);
            drive_render_pipeline(
                world,
                |_| Ok(()),
                |world, frame, ()| {
                    frame.render_output(world, desc);
                },
            );
        });

        app.run_frame(FrameExecution::UpdateAndRender);

        let textures = app.world.resource::<TextureStore>();
        read_rgba16(&gpu, textures.texture(capture_tex).unwrap())
    };

    let visible_window = capture_pixels(false);
    let smooth_capture = capture_pixels(true);
    let border_black_smooth = smooth_capture[0][3] == 0 || smooth_capture[0][0] == 0;
    let border_filled_visible = visible_window[0][0] > 0;
    assert!(
        smooth_capture == visible_window,
        "capture of a smooth camera at (0, 0) must match visible window \
         (smooth[0]={:?} border_black={border_black_smooth}, \
         visible[0]={:?} border_filled={border_filled_visible})",
        smooth_capture[0],
        visible_window[0]
    );
}
