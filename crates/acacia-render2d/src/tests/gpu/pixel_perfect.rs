use super::*;
use crate::engine::sprite_renderer_from_handle;
use acacia_core::Vector2Int;
use acacia_core::engine::ToScript;

fn block_on_gpu<F: std::future::Future>(gpu: &GpuDevice, future: F) -> F::Output {
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(output) => return output,
            std::task::Poll::Pending => {
                gpu.poll().expect("poll GPU device");
                std::thread::yield_now();
            }
        }
    }
}

fn upload_solid_white_sprite(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    width: u32,
    height: u32,
    pivot: Vec2,
    ppu: f32,
) -> Handle<Sprite> {
    let texels = vec![255u8; (width * height * 4) as usize];
    let handle = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("render2d.gpu_test.pixel_perfect_atlas"),
    );
    textures
        .write(
            gpu,
            handle,
            &texels,
            acacia_rhi::BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .expect("write solid white atlas");
    let atlas = loaded(
        AssetId::new(),
        TextureAtlas {
            gpu_texture: Some(handle),
            width,
            height,
            filter_mode: acacia_core::FilterMode::Nearest,
            alpha_mode: SpriteAlphaEncoding::Straight,
            ..Default::default()
        },
    );
    loaded(
        AssetId::new(),
        crate::engine::sprite_from_atlas(atlas, Rect::new(0.0, 0.0, width as f32, height as f32), pivot, ppu),
    )
}

#[test]
fn odd_width_sprite_preserves_seventeen_pixel_width_across_neighbouring_positions() {
    use crate::camera2d::{Camera2D, PixelSnapMode, ScreenSize};
    use crate::units::PixelsPerUnit;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    for ppu in [16.0_f32, 100.0_f32] {
        // Test both raw whole-texel positions (0.0) and the exact half-texel tie point
        // (+8.5 / 65535.0 texels, offsetting unorm16 0.5-pivot quantization).
        for sub_offset in [0.0_f32, 8.5_f32 / 65535.0_f32] {
            let mut first_columns = Vec::new();
            for step_idx in [0, 1, 2] {
                let mut textures = TextureStore::new();
                let mut world = sprite_world();
                world.register_component::<Camera2D>("Camera2D");
                world.insert_resource(gpu.clone());
                world.insert_resource(ScreenSize::new(64, 16));
                world.insert_resource(PixelsPerUnit::new(ppu));
                world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
                world.insert_resource(RenderTargetSettings::default());
                let resources =
                    SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
                        .expect("build sprite render resources");
                world.insert_resource(resources);

                let target_handle = textures.create(
                    &gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width: 64,
                            height: 16,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        TextureFormat::Rgba8UnormSrgb,
                        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
                    )
                    .with_label("render2d.gpu_test.snap_odd_width_target"),
                );
                world.insert_resource(FrameTarget::imported(
                    FrameTargetKind::Swapchain,
                    target_handle,
                    64,
                    16,
                    TextureFormat::Rgba8UnormSrgb,
                ));

                let cam = world.spawn();
                let camera = Camera2D::default().with_pixel_snap_mode(Some(PixelSnapMode::Vertex));
                world.add_component(cam, camera);
                world.add_component(cam, WorldTransform2D::default());

                let sprite = upload_solid_white_sprite(&gpu, &mut textures, 17, 8, Vec2::splat(0.5), ppu);
                let sprite_x = (step_idx as f32 + sub_offset) / ppu;
                spawn_sprite(&mut world, sprite, Vec2::new(sprite_x, 0.0));

                crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
                crate::frame_prep::prepare_sprite_frame_system(&mut world);

                let mut graph = RhiRenderGraph::new(64, 16);
                graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target_handle);
                acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, &world);
                graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

                let mut pool = TexturePool::new();
                let mut buffer_pool = BufferPool::new();
                let mut buffers = BufferStore::new();
                let pipeline_cache = PipelineCache::new();
                let bind_groups = BindGroupStore::new();
                let samplers = SamplerCache::new();
                graph
                    .execute_with_world(
                        &gpu,
                        &mut pool,
                        &mut buffer_pool,
                        &mut textures,
                        &mut buffers,
                        &pipeline_cache,
                        &bind_groups,
                        &samplers,
                        &world,
                    )
                    .expect("execute odd-width sprite snap pass");

                let pixels = block_on_gpu(
                    &gpu,
                    acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), 64, 16),
                );
                let lit_xs: Vec<u32> = (0..64).filter(|&x| pixels[((8 * 64 + x) * 4) as usize] > 200).collect();
                assert_eq!(
                    lit_xs.len(),
                    17,
                    "ppu={ppu}, offset={sub_offset}, step={step_idx}: 17 px sprite must stay 17 px wide, got {}",
                    lit_xs.len()
                );
                let first = lit_xs[0];
                let last = *lit_xs.last().expect("non-empty lit columns");
                assert_eq!(
                    last - first + 1,
                    17,
                    "ppu={ppu}, offset={sub_offset}, step={step_idx}: lit columns must be contiguous: {lit_xs:?}"
                );
                first_columns.push(first);
            }
            assert_eq!(
                first_columns,
                vec![first_columns[0], first_columns[0] + 1, first_columns[0] + 2],
                "ppu={ppu}, offset={sub_offset}: 17 px sprite must advance by 1 pixel per whole-texel step"
            );
        }
    }
}

#[test]
fn pixel_perfect_viewport_without_post_chain_upscales_texels_and_clears_letterbox_bars() {
    use crate::camera2d::{Camera2D, PixelFramingMode, PixelScalingMode, ScreenSize};
    use crate::units::PixelsPerUnit;
    use acacia_app::{App, SortOrder};
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{AcaciaRenderer, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    let render_at_offset = |sub_texel_x: f32| -> Vec<u8> {
        let mut textures = TextureStore::new();
        let target_handle = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 64,
                    height: 48,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("render2d.gpu_test.pure2d_virtual_target"),
        );
        let backdrop_sprite = upload_solid_white_sprite(&gpu, &mut textures, 16, 8, Vec2::splat(0.5), 1.0);
        let single_texel_sprite = upload_solid_white_sprite(&gpu, &mut textures, 1, 1, Vec2::ZERO, 1.0);

        let mut app = App::new();
        app.world.insert_resource(gpu.clone());
        app.world.insert_resource(textures);
        app.world.insert_resource(BufferStore::new());
        app.world.insert_resource(TexturePool::new());
        app.world.insert_resource(BufferPool::new());
        app.world.insert_resource(PipelineCache::new());
        app.world.insert_resource(BindGroupStore::new());
        app.world.insert_resource(SamplerCache::new());
        app.world.insert_resource(RhiRenderGraph::new(64, 48));
        app.world.insert_resource(AcaciaRenderer::new());
        app.world.insert_resource(RenderTargetSettings::default());
        app.world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        app.world.insert_resource(ScreenSize::new(64, 48));
        app.world.insert_resource(PixelsPerUnit::new(1.0));

        app.add_plugin(crate::SpritePlugin)
            .add_plugin(crate::RenderPlugin2D)
            .add_plugin(crate::Camera2DJobsPlugin);
        app.world.register_component::<RenderLayers>("RenderLayers");
        let _ = acacia_render::config::assemble_default_renderers(&mut app.world);

        app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            target_handle,
            64,
            48,
            TextureFormat::Rgba8UnormSrgb,
        ));

        // 16x8 reference resolution inside 64x48 letterboxes to 4x scale (64x32 at y=8..40),
        // leaving 8 px red bars at top (y=0..8) and bottom (y=40..48).
        let cam = app.world.spawn();
        app.world.add_component(
            cam,
            Camera2D::default()
                .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
                .with_reference_resolution(Vector2Int::new(16, 8))
                .with_framing_mode(PixelFramingMode::Letterbox)
                .with_clear_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
        );
        app.world.add_component(cam, WorldTransform2D::default());

        let bg_entity = app.world.spawn();
        app.world.add_component(
            bg_entity,
            sprite_renderer_from_handle(backdrop_sprite)
                .with_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0))
                .with_sort_order(SortOrder::new(-1)),
        );
        app.world.add_component(bg_entity, WorldTransform2D::default());

        // A 1x1 virtual-texel white dot with bottom-left pivot (0, 0) at (sub_texel_x, 0.0)
        // covers virtual pixel center (0.5, 0.5) for both sub_texel_x = 0.0 and 0.3, while
        // missing adjacent virtual pixel centers (-0.5 and 1.5).
        let dot_entity = app.world.spawn();
        app.world
            .add_component(dot_entity, sprite_renderer_from_handle(single_texel_sprite));
        app.world.add_component(
            dot_entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(sub_texel_x, 0.0))
                .to_world(),
        );

        app.run_frame(acacia_app::FrameExecution::UpdateOnly);
        app.run_frame(acacia_app::FrameExecution::RenderOnly);
        acacia_render::render_pipeline_system(&mut app.world);

        let textures = app.world.resource::<TextureStore>();
        block_on_gpu(
            &gpu,
            acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), 64, 48),
        )
    };

    let aligned = render_at_offset(0.0);
    let sub_texel = render_at_offset(0.3);
    let pixel = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 64 + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // Top and bottom letterbox bars (y=0..8 and y=40..48) must hold the camera's red clear color.
    assert_eq!(
        pixel(&aligned, 32, 3),
        [255, 0, 0, 255],
        "top letterbox bar clear color"
    );
    assert_eq!(
        pixel(&aligned, 32, 44),
        [255, 0, 0, 255],
        "bottom letterbox bar clear color"
    );
    // Active 64x32 viewport away from the white texel holds the blue backdrop.
    assert_eq!(pixel(&aligned, 4, 12), [0, 0, 255, 255], "active canvas blue backdrop");

    // Virtual texel (8, 3) (world [0, 1] x [0, 1]) upscales 4x into screen x=32..36, y=20..24:
    // its >50% linear-light FWHM footprint (sRGB(0.5) = 188) spans 4 screen pixels on each axis.
    let drawn_w = (0..64).filter(|&x| pixel(&aligned, x, 22)[0] > 188).count();
    let drawn_h = (8..40).filter(|&y| pixel(&aligned, 34, y)[0] > 188).count();
    assert_eq!(drawn_w, 4, "1 virtual texel at 4x scale must span 4 screen columns");
    assert_eq!(drawn_h, 4, "1 virtual texel at 4x scale must span 4 screen rows");

    // Sub-virtual-texel shift (+0.3 virtual texels) does not cross any 16x8 virtual pixel center,
    // so rendering through a 16x8 intermediate target produces the exact same 64x48 output;
    // drawing straight to 64x48 at 4x zoom shifts the white dot by 1 screen pixel instead.
    let aligned_row: Vec<u8> = (28..40).map(|x| pixel(&aligned, x, 22)[0]).collect();
    let sub_texel_row: Vec<u8> = (28..40).map(|x| pixel(&sub_texel, x, 22)[0]).collect();
    assert_eq!(
        aligned_row, sub_texel_row,
        "PixelPerfectViewport without post chain must rasterize into its 16x8 virtual target"
    );
}

#[test]
fn overlay_camera_without_post_chain_preserves_underlying_picture_in_viewport_and_scaled_free_modes() {
    use crate::camera2d::{Camera2D, PixelFramingMode, PixelScalingMode, ScreenSize};
    use crate::units::PixelsPerUnit;
    use acacia_app::{App, RenderLayerMask};
    use acacia_render::camera::CameraClearMode;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{AcaciaRenderer, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    let run_case = |overlay_mode: PixelScalingMode,
                    render_scale: f32,
                    overlay_size: u32,
                    half_overlay_x: f32,
                    opaque_overlay_x: f32|
     -> Vec<u8> {
        let mut textures = TextureStore::new();
        let target_handle = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 64,
                    height: 48,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("render2d.gpu_test.overlay_virtual_target"),
        );
        let base_sprite = upload_solid_white_sprite(&gpu, &mut textures, 16, 16, Vec2::splat(0.5), 1.0);
        let overlay_sprite =
            upload_solid_white_sprite(&gpu, &mut textures, overlay_size, overlay_size, Vec2::splat(0.5), 1.0);

        let mut app = App::new();
        app.world.insert_resource(gpu.clone());
        app.world.insert_resource(textures);
        app.world.insert_resource(BufferStore::new());
        app.world.insert_resource(TexturePool::new());
        app.world.insert_resource(BufferPool::new());
        app.world.insert_resource(PipelineCache::new());
        app.world.insert_resource(BindGroupStore::new());
        app.world.insert_resource(SamplerCache::new());
        app.world.insert_resource(RhiRenderGraph::new(64, 48));
        app.world.insert_resource(AcaciaRenderer::new());
        app.world.insert_resource(RenderTargetSettings {
            render_scale,
            ..RenderTargetSettings::default()
        });
        app.world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        app.world.insert_resource(ScreenSize::new(64, 48));
        app.world.insert_resource(PixelsPerUnit::new(1.0));

        app.add_plugin(crate::SpritePlugin)
            .add_plugin(crate::RenderPlugin2D)
            .add_plugin(crate::Camera2DJobsPlugin);
        app.world.register_component::<RenderLayers>("RenderLayers");
        let _ = acacia_render::config::assemble_default_renderers(&mut app.world);

        app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            target_handle,
            64,
            48,
            TextureFormat::Rgba8UnormSrgb,
        ));

        let base_cam = app.world.spawn();
        app.world.add_component(
            base_cam,
            Camera2D::default()
                .with_priority(0)
                .with_clear_color(acacia_core::Color::new(0.0, 1.0, 0.0, 1.0))
                .with_culling_mask(RenderLayerMask::new(1 << 0)),
        );
        app.world.add_component(base_cam, WorldTransform2D::default());

        let overlay_cam = app.world.spawn();
        app.world.add_component(
            overlay_cam,
            Camera2D::default()
                .with_priority(1)
                .with_clear_mode(CameraClearMode::DontClear)
                .with_scaling_mode(overlay_mode)
                .with_reference_resolution(Vector2Int::new(16, 8))
                .with_framing_mode(PixelFramingMode::Letterbox)
                .with_culling_mask(RenderLayerMask::new(1 << 1)),
        );
        app.world.add_component(overlay_cam, WorldTransform2D::default());

        let base_entity = app.world.spawn();
        app.world.add_component(
            base_entity,
            sprite_renderer_from_handle(base_sprite).with_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0)),
        );
        app.world.add_component(base_entity, RenderLayers(1 << 0));
        app.world.add_component(
            base_entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-16.0, 0.0))
                .to_world(),
        );

        let half_overlay_entity = app.world.spawn();
        app.world.add_component(
            half_overlay_entity,
            sprite_renderer_from_handle(overlay_sprite.clone()).with_color(acacia_core::Color::new(
                1.0,
                0.0,
                0.0,
                128.0 / 255.0,
            )),
        );
        app.world.add_component(half_overlay_entity, RenderLayers(1 << 1));
        app.world.add_component(
            half_overlay_entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(half_overlay_x, 0.0))
                .to_world(),
        );

        let overlay_entity = app.world.spawn();
        app.world.add_component(
            overlay_entity,
            sprite_renderer_from_handle(overlay_sprite).with_color(acacia_core::Color::new(1.0, 0.0, 0.0, 1.0)),
        );
        app.world.add_component(overlay_entity, RenderLayers(1 << 1));
        app.world.add_component(
            overlay_entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(opaque_overlay_x, 0.0))
                .to_world(),
        );

        app.run_frame(acacia_app::FrameExecution::UpdateOnly);
        app.run_frame(acacia_app::FrameExecution::RenderOnly);
        acacia_render::render_pipeline_system(&mut app.world);

        let textures = app.world.resource::<TextureStore>();
        block_on_gpu(
            &gpu,
            acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), 64, 48),
        )
    };

    let pixel = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = ((y * 64 + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // Reference: Free scaling at render_scale 1.0 draws straight to the output with no virtual target.
    let direct_free_pixels = run_case(PixelScalingMode::Free, 1.0, 16, 8.0, 24.0);
    let expected_half_blend = pixel(&direct_free_pixels, 40, 24);

    // Case 1: DontClear overlay camera with PixelPerfectViewport (16x8 letterboxed into 64x32).
    let viewport_pixels = run_case(PixelScalingMode::PixelPerfectViewport, 1.0, 4, 2.0, 6.0);
    assert_eq!(
        pixel(&viewport_pixels, 16, 24),
        [0, 0, 255, 255],
        "PixelPerfectViewport DontClear overlay must preserve base camera blue sprite where overlay draws nothing"
    );
    assert_eq!(
        pixel(&viewport_pixels, 28, 24),
        [0, 255, 0, 255],
        "PixelPerfectViewport DontClear overlay must preserve base camera green clear where overlay draws nothing"
    );
    assert_eq!(
        pixel(&viewport_pixels, 32, 3),
        [0, 255, 0, 255],
        "PixelPerfectViewport DontClear overlay must preserve base camera outside letterbox region"
    );
    assert_eq!(
        pixel(&viewport_pixels, 40, 24),
        expected_half_blend,
        "PixelPerfectViewport DontClear half-transparent overlay sprite must match direct Free render_scale 1.0 blend"
    );
    assert_eq!(
        pixel(&viewport_pixels, 56, 24),
        [255, 0, 0, 255],
        "PixelPerfectViewport DontClear overlay must draw its own opaque red sprite over the base camera"
    );

    // Case 2: DontClear overlay camera with Free scaling at render_scale 0.5.
    let scaled_free_pixels = run_case(PixelScalingMode::Free, 0.5, 16, 8.0, 24.0);
    assert_eq!(
        pixel(&scaled_free_pixels, 16, 24),
        [0, 0, 255, 255],
        "Free DontClear overlay at render_scale 0.5 must preserve base camera blue sprite where overlay draws nothing"
    );
    assert_eq!(
        pixel(&scaled_free_pixels, 28, 24),
        [0, 255, 0, 255],
        "Free DontClear overlay at render_scale 0.5 must preserve base camera green clear where overlay draws nothing"
    );
    assert_eq!(
        pixel(&scaled_free_pixels, 40, 24),
        expected_half_blend,
        "Free DontClear half-transparent overlay at render_scale 0.5 must match direct Free 1.0 blend"
    );
    assert_eq!(
        pixel(&scaled_free_pixels, 56, 24),
        [255, 0, 0, 255],
        "Free DontClear overlay at render_scale 0.5 must draw its own opaque red sprite over the base camera"
    );
}

#[test]
fn sub_half_texel_thin_sprite_stays_one_pixel_wide_under_vertex_snapping() {
    use crate::camera2d::{Camera2D, PixelSnapMode, ScreenSize};
    use crate::units::PixelsPerUnit;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let mut textures = TextureStore::new();
    let mut world = sprite_world();
    world.register_component::<Camera2D>("Camera2D");
    world.insert_resource(gpu.clone());
    world.insert_resource(ScreenSize::new(64, 16));
    world.insert_resource(PixelsPerUnit::new(1.0));
    world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
    world.insert_resource(RenderTargetSettings::default());
    let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("build sprite render resources");
    world.insert_resource(resources);

    let target_handle = textures.create(
        &gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: 64,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("render2d.gpu_test.thin_sprite_snap_target"),
    );
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        target_handle,
        64,
        16,
        TextureFormat::Rgba8UnormSrgb,
    ));

    let cam = world.spawn();
    let camera = Camera2D::default().with_pixel_snap_mode(Some(PixelSnapMode::Vertex));
    world.add_component(cam, camera);
    world.add_component(cam, WorldTransform2D::default());

    let sprite = upload_solid_white_sprite(&gpu, &mut textures, 1, 8, Vec2::splat(0.5), 1.0);
    let entity = world.spawn();
    world.add_component(entity, sprite_renderer_from_handle(sprite));
    world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_scale(Vector2::new(0.25, 1.0))
            .to_world(),
    );

    crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
    crate::frame_prep::prepare_sprite_frame_system(&mut world);

    let mut graph = RhiRenderGraph::new(64, 16);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target_handle);
    acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, &world);
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);

    let mut pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut buffers = BufferStore::new();
    let pipeline_cache = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();
    graph
        .execute_with_world(
            &gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipeline_cache,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("execute thin sprite snap pass");

    let pixels = block_on_gpu(
        &gpu,
        acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), 64, 16),
    );
    let lit_xs: Vec<u32> = (0..64).filter(|&x| pixels[((8 * 64 + x) * 4) as usize] > 200).collect();
    assert_eq!(
        lit_xs.len(),
        1,
        "0.25-texel thin sprite under PixelSnapMode::Vertex must stay 1 px wide rather than vanishing"
    );
}

#[test]
fn parallax_sprite_and_repeated_layer_land_on_whole_art_pixels_without_gaps() {
    use crate::camera2d::{Camera2D, PixelScalingMode, PixelSnapMode, ScreenSize};
    use crate::sort::ParallaxLayer;
    use crate::units::PixelsPerUnit;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{FRAME_TARGET_GRAPH_OUTPUT, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();
    let ppu = 16.0_f32;
    let tie_texel = (0.5_f32 - (1.0_f32 / 64.0_f32)) / 0.7_f32;
    let mut cam_steps_texels: Vec<f32> = (0..40).map(|i| i as f32 * 0.13_f32).collect();
    for delta in [-1e-4_f32, -1e-6_f32, 0.0_f32, 1e-6_f32, 1e-4_f32] {
        cam_steps_texels.push(tie_texel + delta);
        cam_steps_texels.push(-tie_texel + delta);
    }

    // Sub-case 1: PixelPerfectDirect at 2x art-pixel scale (128x32 output for 64x16 reference
    // resolution) with a single 8x8 sprite at scroll_factor 0.3. Every whole art pixel spans 2x2
    // output pixels, so landing on whole art pixels requires an even start column and exact 16-px
    // width at every fractional camera position.
    {
        let mut textures = TextureStore::new();
        let mut world = sprite_world();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        world.insert_resource(gpu.clone());
        world.insert_resource(ScreenSize::new(128, 32));
        world.insert_resource(PixelsPerUnit::new(ppu));
        world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        world.insert_resource(RenderTargetSettings::default());
        let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
            .expect("build sprite render resources");
        world.insert_resource(resources);

        let target_handle = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 128,
                    height: 32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("render2d.gpu_test.parallax_snap_single_target"),
        );
        world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            target_handle,
            128,
            32,
            TextureFormat::Rgba8UnormSrgb,
        ));

        let cam = world.spawn();
        world.add_component(
            cam,
            Camera2D::default()
                .with_scaling_mode(PixelScalingMode::PixelPerfectDirect)
                .with_reference_resolution(Vector2Int::new(64, 16))
                .with_pixel_snap_mode(Some(PixelSnapMode::Vertex)),
        );
        world.add_component(cam, WorldTransform2D::default());

        let sprite = upload_solid_white_sprite(&gpu, &mut textures, 8, 8, Vec2::splat(0.5), ppu);
        let entity = world.spawn();
        world.add_component(entity, sprite_renderer_from_handle(sprite));
        world.add_component(entity, WorldTransform2D::default());
        world.add_component(
            entity,
            ParallaxLayer::default()
                .with_scroll_factor(Vector2::splat(0.3))
                .unwrap(),
        );

        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();
        let mut buffers = BufferStore::new();
        let pipeline_cache = PipelineCache::new();
        let bind_groups = BindGroupStore::new();
        let samplers = SamplerCache::new();

        for &cam_texels in &cam_steps_texels {
            let cam_pos = Vec2::new(cam_texels / ppu, (cam_texels * 0.5) / ppu);
            world.add_component(
                cam,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(cam_pos.to_script())
                    .to_world(),
            );
            crate::parallax::parallax_offset_system(&mut world);
            crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
            crate::frame_prep::prepare_sprite_frame_system(&mut world);

            let mut graph = RhiRenderGraph::new(128, 32);
            graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target_handle);
            acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, &world);
            graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
            graph
                .execute_with_world(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipeline_cache,
                    &bind_groups,
                    &samplers,
                    &world,
                )
                .expect("execute single parallax snap pass");

            let pixels = block_on_gpu(
                &gpu,
                acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), 128, 32),
            );
            let lit_xs: Vec<u32> = (0..128)
                .filter(|&x| pixels[((16 * 128 + x) * 4) as usize] == 255)
                .collect();
            assert_eq!(
                lit_xs.len(),
                16,
                "8-art-px parallax sprite at 2x PixelPerfectDirect must span 16 output px at cam_texels={cam_texels}"
            );
            assert_eq!(
                lit_xs.last().unwrap() - lit_xs[0] + 1,
                16,
                "lit pixels must be contiguous at cam_texels={cam_texels}"
            );
            assert_eq!(
                lit_xs[0] % 2,
                0,
                "parallax sprite left edge must land on an even 2x column at cam_texels={cam_texels}, got {}",
                lit_xs[0]
            );
        }
    }

    // Sub-case 2: Repeated parallax layer (16-art-px wide sprite with repeat_size = 16 art px,
    // scroll_factor = 0.3) under PixelPerfectViewport (64x16) and PixelPerfectDirect (128x32 for
    // 64x16 reference). Every column across the viewport must stay covered with zero gap.
    for (mode, out_w, out_h) in [
        (PixelScalingMode::PixelPerfectViewport, 64_u32, 16_u32),
        (PixelScalingMode::PixelPerfectDirect, 128_u32, 32_u32),
    ] {
        let mut textures = TextureStore::new();
        let mut world = sprite_world();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        world.insert_resource(gpu.clone());
        world.insert_resource(ScreenSize::new(out_w, out_h));
        world.insert_resource(PixelsPerUnit::new(ppu));
        world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        world.insert_resource(RenderTargetSettings::default());
        let resources = SpriteRenderResources::new(&gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
            .expect("build sprite render resources");
        world.insert_resource(resources);

        let target_handle = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: out_w,
                    height: out_h,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("render2d.gpu_test.parallax_snap_repeat_target"),
        );
        world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            target_handle,
            out_w,
            out_h,
            TextureFormat::Rgba8UnormSrgb,
        ));

        let cam = world.spawn();
        world.add_component(
            cam,
            Camera2D::default()
                .with_scaling_mode(mode)
                .with_reference_resolution(Vector2Int::new(64, 16))
                .with_pixel_snap_mode(Some(PixelSnapMode::Vertex)),
        );
        world.add_component(cam, WorldTransform2D::default());

        let sprite = upload_solid_white_sprite(&gpu, &mut textures, 16, 8, Vec2::splat(0.5), ppu);
        let entity = world.spawn();
        world.add_component(entity, sprite_renderer_from_handle(sprite));
        world.add_component(entity, WorldTransform2D::default());
        world.add_component(
            entity,
            ParallaxLayer::default()
                .with_scroll_factor(Vector2::new(0.3, 1.0))
                .unwrap()
                .with_repeat_size(Vector2::new(16.0 / ppu, 0.0))
                .unwrap(),
        );

        let mut pool = TexturePool::new();
        let mut buffer_pool = BufferPool::new();
        let mut buffers = BufferStore::new();
        let pipeline_cache = PipelineCache::new();
        let bind_groups = BindGroupStore::new();
        let samplers = SamplerCache::new();

        let mid_y = out_h / 2;
        for &cam_texels in &cam_steps_texels {
            let cam_pos = Vec2::new(cam_texels / ppu, 0.0);
            world.add_component(
                cam,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(cam_pos.to_script())
                    .to_world(),
            );
            crate::parallax::parallax_offset_system(&mut world);
            crate::view_uniform::prepare_sprite_view_uniform_system(&mut world);
            crate::frame_prep::prepare_sprite_frame_system(&mut world);

            let mut graph = RhiRenderGraph::new(out_w, out_h);
            graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, target_handle);
            acacia_render::engine::run_feature_passes(&crate::AcaciaSpritesFeature::default(), &mut graph, &world);
            graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
            graph
                .execute_with_world(
                    &gpu,
                    &mut pool,
                    &mut buffer_pool,
                    &mut textures,
                    &mut buffers,
                    &pipeline_cache,
                    &bind_groups,
                    &samplers,
                    &world,
                )
                .expect("execute repeated parallax snap pass");

            let pixels = block_on_gpu(
                &gpu,
                acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), out_w, out_h),
            );
            let gap_xs: Vec<u32> = (0..out_w)
                .filter(|&x| pixels[((mid_y * out_w + x) * 4) as usize] != 255)
                .collect();
            assert!(
                gap_xs.is_empty(),
                "repeated parallax layer under {mode:?} showed gap columns {gap_xs:?} at cam_texels={cam_texels}"
            );
        }
    }
}

#[test]
fn upscale_filters_and_smooth_camera_pan_subpixel_without_texel_shimmer() {
    use crate::camera2d::{Camera2D, PixelFramingMode, PixelScalingMode, PixelUpscaleFilter, ScreenSize};
    use crate::units::PixelsPerUnit;
    use acacia_app::App;
    use acacia_render::target_settings::RenderTargetSettings;
    use acacia_render::{AcaciaRenderer, FrameTarget};

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let shaders = render2d_shader_library();

    let render_case = |filter: PixelUpscaleFilter, smooth_camera: bool, cam_x: f32| -> Vec<u8> {
        let mut textures = TextureStore::new();
        let target_handle = textures.create(
            &gpu,
            &TextureDescriptor::new(
                Extent3d {
                    width: 64,
                    height: 48,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8UnormSrgb,
                TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            )
            .with_label("render2d.gpu_test.upscale_smooth_target"),
        );
        let dot = upload_solid_white_sprite(&gpu, &mut textures, 1, 1, Vec2::ZERO, 1.0);
        let mut app = App::new();
        app.world.insert_resource(gpu.clone());
        app.world.insert_resource(textures);
        app.world.insert_resource(BufferStore::new());
        app.world.insert_resource(TexturePool::new());
        app.world.insert_resource(BufferPool::new());
        app.world.insert_resource(PipelineCache::new());
        app.world.insert_resource(BindGroupStore::new());
        app.world.insert_resource(SamplerCache::new());
        app.world.insert_resource(RhiRenderGraph::new(64, 48));
        app.world.insert_resource(AcaciaRenderer::new());
        app.world.insert_resource(RenderTargetSettings::default());
        app.world.insert_resource(ShaderVariantCache::new(Arc::clone(&shaders)));
        app.world.insert_resource(ScreenSize::new(64, 48));
        app.world.insert_resource(PixelsPerUnit::new(1.0));
        app.add_plugin(crate::SpritePlugin)
            .add_plugin(crate::RenderPlugin2D)
            .add_plugin(crate::Camera2DJobsPlugin);
        app.world.register_component::<RenderLayers>("RenderLayers");
        let _ = acacia_render::config::assemble_default_renderers(&mut app.world);
        app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            target_handle,
            64,
            48,
            TextureFormat::Rgba8UnormSrgb,
        ));
        let cam = app.world.spawn();
        app.world.add_component(
            cam,
            Camera2D::default()
                .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
                .with_reference_resolution(Vector2Int::new(16, 8))
                .with_framing_mode(PixelFramingMode::Letterbox)
                .with_upscale_filter(Some(filter))
                .with_smooth_camera(smooth_camera)
                .with_clear_color(acacia_core::Color::BLACK),
        );
        app.world.add_component(
            cam,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(cam_x, 0.0))
                .to_world(),
        );
        let entity = app.world.spawn();
        app.world.add_component(entity, sprite_renderer_from_handle(dot));
        app.world.add_component(entity, WorldTransform2D::default());
        app.run_frame(acacia_app::FrameExecution::UpdateOnly);
        app.run_frame(acacia_app::FrameExecution::RenderOnly);
        acacia_render::render_pipeline_system(&mut app.world);
        let textures = app.world.resource::<TextureStore>();
        block_on_gpu(
            &gpu,
            acacia_gpu::read_texture_rgba8(&gpu, textures.texture(target_handle).expect("target"), 64, 48),
        )
    };
    let red_at = |buf: &[u8], x: u32, y: u32| buf[((y * 64 + x) * 4) as usize];

    for crisp in [PixelUpscaleFilter::Nearest, PixelUpscaleFilter::SharpBilinear] {
        let img = render_case(crisp, false, 0.0);
        let lit: Vec<u32> = (0..64).filter(|&x| red_at(&img, x, 22) > 0).collect();
        assert_eq!(lit, vec![32, 33, 34, 35], "{crisp:?} at 4x must stay crisp");
    }
    let linear_img = render_case(PixelUpscaleFilter::Linear, false, 0.0);
    assert!(red_at(&linear_img, 31, 22) > 0 && red_at(&linear_img, 36, 22) > 0);

    let unsmoothed_quarter = render_case(PixelUpscaleFilter::Nearest, false, 0.25);
    let unsmoothed_xs: Vec<u32> = (0..64).filter(|&x| red_at(&unsmoothed_quarter, x, 22) == 255).collect();
    assert_eq!(unsmoothed_xs, vec![32, 33, 34, 35]);

    for step in 0..=4_u32 {
        let img = render_case(PixelUpscaleFilter::Nearest, true, step as f32 * 0.25);
        let xs: Vec<u32> = (0..64).filter(|&x| red_at(&img, x, 22) == 255).collect();
        let start = 32 - step;
        assert_eq!(xs, vec![start, start + 1, start + 2, start + 3], "smooth step {step}");
    }
}
