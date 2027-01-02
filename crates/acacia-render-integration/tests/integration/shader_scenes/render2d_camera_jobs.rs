use acacia_app::{App, FrameExecution};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Rect, Vector2};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, Phase, RenderLayers};
use acacia_gpu::{
    BufferPool, BufferStore, GpuDevice, GpuTextureId, RuntimeRenderTextureRegistry, TextureFormat as GpuTextureFormat,
    TexturePool, TextureStore,
};
use acacia_render::{CameraClearMode, FrameTarget, FrameTargetKind, RenderTargetSettings, engine::RhiRenderGraph};
use acacia_render2d::{Camera2D, Camera2DJobsPlugin};
use acacia_rhi::TextureFormat;
use acacia_tilemap::Tilemap2D;
use glam::Vec2;

use acacia_shader_test_support::{SIZE, texture};

use super::render2d_frame::tilemap_app;

#[cfg(all(feature = "acacia-lighting2d", feature = "acacia-post"))]
mod lighting;
pub(super) mod output_stage;
#[cfg(feature = "acacia-post")]
mod post_chain;
#[cfg(feature = "acacia-lighting2d")]
mod shadows;
#[cfg(feature = "acacia-lighting2d")]
mod sort_layers;
#[cfg(feature = "acacia-lighting2d")]
mod spot_lights;
#[cfg(all(feature = "acacia-particles2d", feature = "acacia-particles3d"))]
mod vfx;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const TEAL: acacia_core::Color = acacia_core::Color::new(0.0, 0.5, 1.0, 1.0);

fn camera_app(gpu: &GpuDevice) -> (App, GpuTextureId) {
    camera_app_with_format(gpu, TextureFormat::Rgba8UnormSrgb)
}

fn camera_app_with_format(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    camera_app_from(gpu, tilemap_app(gpu), format)
}

/// `app` rendering each `Camera2D` as its own job into a 64x64 window of
/// `format`.
fn camera_app_from(gpu: &GpuDevice, app: App, format: TextureFormat) -> (App, GpuTextureId) {
    let (mut app, output) = window_app(gpu, app, format);
    app.add_plugin(Camera2DJobsPlugin);
    app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_renderers(&mut app.world, &acacia_loader::RendererManifest::default()).unwrap();
    (app, output)
}

/// `app` with the render graph and a 64x64 window of `format` to draw into,
/// and no system rendering it. It keeps the buffers `app` already created.
fn window_app(gpu: &GpuDevice, mut app: App, format: TextureFormat) -> (App, GpuTextureId) {
    let output = texture(gpu, &mut app.world.resource_mut::<TextureStore>(), format);
    app.add_resource(RhiRenderGraph::new(SIZE, SIZE));
    if app.world.get_resource::<BufferStore>().is_none() {
        app.add_resource(BufferStore::new());
    }
    app.add_resource(BufferPool::new());
    app.add_resource(TexturePool::new());
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        format,
    ));
    (app, output)
}

fn spawn_camera(app: &mut App, camera: Camera2D, position: Vec2) {
    let entity = app.world.spawn();
    app.world.add_component(entity, camera);
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(position.to_script())
            .to_world(),
    );
}

fn camera(priority: i32, viewport: [f32; 4], mode: CameraClearMode, background: [f32; 4]) -> Camera2D {
    Camera2D::default()
        .with_priority(priority)
        .with_viewport(acacia_render::CameraViewport {
            x: viewport[0],
            y: viewport[1],
            width: viewport[2],
            height: viewport[3],
        })
        .expect("valid viewport")
        .with_clear_mode(mode)
        .with_clear_color(acacia_core::Color::new(
            background[0],
            background[1],
            background[2],
            background[3],
        ))
}

fn render(app: &mut App, gpu: &GpuDevice, output: GpuTextureId) -> Vec<u8> {
    app.run_frame(FrameExecution::RenderOnly);
    let textures = app.world.resource::<TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

fn assert_pixels(pixels: &[u8], expected: &[(u32, u32, [u8; 4])]) {
    assert_pixels_in(pixels, SIZE, expected);
}

fn assert_pixels_in(pixels: &[u8], width: u32, expected: &[(u32, u32, [u8; 4])]) {
    for &(x, y, want) in expected {
        let start = ((y * width + x) * 4) as usize;
        let got = &pixels[start..start + 4];
        assert!(
            got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
            "pixel ({x}, {y}): got {got:?}, want {want:?}"
        );
    }
}

#[test]
fn each_camera2d_clears_its_own_viewport_and_draws_what_it_sees() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = camera_app(&gpu);
    // Sees world x in [-56, -24]; the tile's left edge lands at pixel 24.
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, RED),
        Vec2::new(-40.0, 0.0),
    );
    // The active camera sees nothing, so the tile above proves the first
    // camera's draws were prepared for its own view.
    spawn_camera(
        &mut app,
        camera(1, [0.5, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, TEAL),
        Vec2::splat(1000.0),
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(
        &pixels,
        &[
            (4, 32, [255, 0, 0, 255]),
            (20, 32, [255, 0, 0, 255]),
            (28, 32, [255; 4]),
            (36, 32, [0, 128, 255, 255]),
            (60, 32, [0, 128, 255, 255]),
        ],
    );
}

#[test]
fn a_dont_clear_camera2d_draws_over_the_previous_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = camera_app(&gpu);
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, RED),
        Vec2::new(1000.0, 0.0),
    );
    // Sees world x in [16, 48]; the tile ends at x = 32, pixel 48.
    spawn_camera(
        &mut app,
        camera(1, [0.5, 0.0, 0.5, 1.0], CameraClearMode::DontClear, TEAL),
        Vec2::new(32.0, 0.0),
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(
        &pixels,
        &[
            (16, 32, [255, 0, 0, 255]),
            (40, 32, [255; 4]),
            (56, 32, [255, 0, 0, 255]),
        ],
    );
}

#[test]
fn the_higher_priority_camera2d_renders_last() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = camera_app(&gpu);
    // Spawned first but drawn last: the tile covers its left half.
    spawn_camera(
        &mut app,
        camera(1, [0.0, 0.0, 1.0, 1.0], CameraClearMode::DontClear, TEAL),
        Vec2::new(32.0, 0.0),
    );
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, RED),
        Vec2::splat(1000.0),
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(&pixels, &[(16, 32, [255; 4]), (48, 32, [255, 0, 0, 255])]);
}

#[test]
fn each_camera2d_draws_only_the_layers_in_its_culling_mask() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = camera_app(&gpu);
    let mut tilemaps = Vec::new();
    app.world
        .query_each::<(Entity, &Tilemap2D), Active, ()>(|(entity, _)| tilemaps.push(entity));
    app.world.register_component::<RenderLayers>("RenderLayers");
    for tilemap in tilemaps {
        app.world.add_component(tilemap, RenderLayers(1 << 2));
    }
    // Both cameras see the whole tile; only the first draws its layer.
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, RED)
            .with_culling_mask(acacia_app::RenderLayerMask::new(1 << 2)),
        Vec2::ZERO,
    );
    spawn_camera(
        &mut app,
        camera(1, [0.5, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, TEAL)
            .with_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0)),
        Vec2::ZERO,
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(&pixels, &[(16, 32, [255; 4]), (48, 32, [0, 128, 255, 255])]);
}

#[test]
fn a_camera2d_renders_into_its_target_texture_at_the_targets_size() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // The window and the render texture differ in format, so the cameras
    // drawing into the texture need pipelines for another format.
    let (mut app, output) = camera_app_with_format(&gpu, TextureFormat::Bgra8UnormSrgb);
    let mut tilemaps = Vec::new();
    app.world
        .query_each::<(Entity, &Tilemap2D), Active, ()>(|(entity, _)| tilemaps.push(entity));
    app.world.register_component::<RenderLayers>("RenderLayers");
    for tilemap in tilemaps {
        app.world.add_component(tilemap, RenderLayers(1 << 2));
    }
    let mut targets = RuntimeRenderTextureRegistry::new();
    let target = targets
        .create_with_gpu(
            32,
            32,
            GpuTextureFormat::Rgba8UnormSrgb,
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
        )
        .expect("a render texture");
    app.world.insert_resource(targets);
    let target_ref = acacia_core::engine::texture_ref_from_parts(
        acacia_core::engine::TextureRefParts::RuntimeRenderTexture(target.value()),
    );
    // Sees world x in [24, 56] at the texture's 32 pixels; the tile ends at
    // x = 32, texture pixel 8.
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, RED)
            .with_culling_mask(acacia_app::RenderLayerMask::new(1 << 2))
            .with_target_texture(target_ref)
            .unwrap(),
        Vec2::new(40.0, 0.0),
    );
    // Second on the texture, so it fills its own viewport there.
    spawn_camera(
        &mut app,
        camera(1, [0.75, 0.0, 0.25, 1.0], CameraClearMode::SolidColor, TEAL)
            .with_target_texture(target_ref)
            .unwrap(),
        Vec2::splat(1000.0),
    );
    // First on the window, so it clears all of it; it does not see the tile's
    // layer.
    spawn_camera(
        &mut app,
        camera(2, [0.5, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, TEAL)
            .with_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0)),
        Vec2::ZERO,
    );

    let window = render(&mut app, &gpu, output);

    // The window is BGRA.
    assert_pixels(&window, &[(16, 32, [255, 128, 0, 255]), (48, 32, [255, 128, 0, 255])]);
    let texture = app
        .world
        .resource::<RuntimeRenderTextureRegistry>()
        .get(target)
        .and_then(|target| acacia_gpu::engine::RuntimeRenderTextureState::of(target).color_texture)
        .expect("the render texture's colour target");
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(texture).unwrap(),
        32,
        32,
    ));
    assert_pixels_in(
        &pixels,
        32,
        &[
            (4, 16, [255; 4]),
            (10, 16, [255, 0, 0, 255]),
            (20, 16, [255, 0, 0, 255]),
            (28, 16, [0, 128, 255, 255]),
        ],
    );
}

#[test]
fn camera2d_jobs_draw_into_their_single_sampled_targets_under_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = camera_app(&gpu);
    // A 2D frame tests no depth, so its targets stay single-sampled.
    app.world.resource_mut::<RenderTargetSettings>().sample_count = 4;
    // The second camera fills its viewport and the first draws the tile.
    spawn_camera(
        &mut app,
        camera(0, [0.0, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, RED),
        Vec2::new(-40.0, 0.0),
    );
    spawn_camera(
        &mut app,
        camera(1, [0.5, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, TEAL),
        Vec2::splat(1000.0),
    );

    let pixels = render(&mut app, &gpu, output);

    assert_pixels(
        &pixels,
        &[
            (20, 32, [255, 0, 0, 255]),
            (28, 32, [255; 4]),
            (60, 32, [0, 128, 255, 255]),
        ],
    );
}

#[test]
fn each_camera2d_sees_its_own_parallax_offset() {
    use acacia_shader_test_support::loaded;

    use super::render2d_frame::{RENDER2D_REGISTRIES, render2d_app, white_atlas};
    use acacia_render2d::{ParallaxLayer, SpriteRenderer};
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for priorities in [[0, 1], [1, 0]] {
        let app = render2d_app(&gpu, RENDER2D_REGISTRIES, acacia_render::AcaciaRenderer::new());
        let (mut app, output) = camera_app_from(&gpu, app, TextureFormat::Rgba8UnormSrgb);
        for (index, position) in [Vec2::new(-32.0, 0.0), Vec2::new(32.0, 0.0)].into_iter().enumerate() {
            spawn_camera(
                &mut app,
                camera(
                    priorities[index],
                    [index as f32 * 0.5, 0.0, 0.5, 1.0],
                    CameraClearMode::SolidColor,
                    RED,
                ),
                position,
            );
        }
        let atlas = white_atlas(&mut app, &gpu);
        let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
            Vec2::splat(0.5),
            1.0,
        ));
        let entity = app.world.spawn();
        app.world
            .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
        app.world.add_component(entity, WorldTransform2D::default());
        app.world.add_component(
            entity,
            ParallaxLayer::default()
                .with_scroll_factor(Vector2::splat(0.5))
                .unwrap(),
        );
        acacia_render2d::parallax_offset_system(&mut app.world);
        let pixels = render(&mut app, &gpu, output);
        assert_pixels(&pixels, &[(16, 32, [255; 4]), (48, 32, [255; 4])]);
    }
}

#[test]
fn a_camera2d_recomputes_parallax_when_it_moves_in_a_render_only_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, output) = camera_app(&gpu);
    let view = camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, RED);
    let camera = app.world.spawn();
    app.world.add_component(camera, view);
    app.world.add_component(camera, WorldTransform2D::default());
    let atlas = super::render2d_frame::white_atlas(&mut app, &gpu);
    let sprite = acacia_shader_test_support::loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        acacia_core::Rect::from_min_max(Vector2::ZERO, Vector2::splat(64.0)),
        Vec2::splat(0.5),
        1.0,
    ));
    let entity = app.world.spawn();
    app.world
        .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
    app.world.add_component(entity, WorldTransform2D::default());
    app.world.add_component(
        entity,
        acacia_render2d::ParallaxLayer::default()
            .with_scroll_factor(Vector2::splat(0.5))
            .unwrap(),
    );
    app.run_frame(FrameExecution::UpdateAndRender);
    let mut wt = app.world.get_component_mut::<WorldTransform2D>(camera).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(Vec2::new(32.0, 0.0), wt.rotation(), wt.scale().to_glam());
    app.run_frame(FrameExecution::RenderOnly);
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    assert_pixels(&pixels, &[(40, 32, [255; 4]), (60, 32, [255, 0, 0, 255])]);
}

#[test]
fn sprite_preparation_skips_outputs_that_do_not_draw_the_sprite_feature() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for mode in ["absent", "disabled", "missing renderer"] {
        let (mut app, output) = camera_app(&gpu);
        let atlas = super::render2d_frame::atlas(&mut app, &gpu, [255; 4]);
        let sprite = acacia_shader_test_support::loaded(acacia_render2d::engine::sprite_from_atlas(
            atlas,
            acacia_core::Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        let entity = app.world.spawn();
        app.world
            .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
        app.world.add_component(entity, WorldTransform2D::default());
        let id = acacia_core::AssetId::new();
        if mode != "missing renderer" {
            let mut pipeline = acacia_render::AcaciaRenderer::new();
            if mode == "disabled" {
                pipeline.add_feature_enabled(Box::new(acacia_render2d::AcaciaSpritesFeature::new()), false);
            }
            assert!(pipeline.validate().is_ok());
            app.world
                .resource_mut::<acacia_render::CameraRenderers>()
                .insert(id, pipeline);
        }
        for priority in [0, 1] {
            let mut view = camera(
                priority,
                [0.0, 0.0, 1.0, 1.0],
                CameraClearMode::SolidColor,
                [0.0, 0.0, 0.0, 1.0],
            );
            if priority == 1 {
                view.set_clear_mode(CameraClearMode::DontClear);
                view.set_renderer(acacia_core::AssetRef::new(id));
            }
            spawn_camera(&mut app, view, Vec2::ZERO);
        }
        let pixels = render(&mut app, &gpu, output);
        assert_pixels(&pixels, &[(32, 32, [255; 4])]);
        let prepared = app
            .world
            .resource::<acacia_render2d::SpritePreparedFrame>()
            .frame_sprites;
        let expected = if mode == "missing renderer" { 2 } else { 1 };
        assert_eq!(
            prepared, expected,
            "{mode}: only outputs that draw the sprite feature should prepare and count sprites"
        );
    }
}
