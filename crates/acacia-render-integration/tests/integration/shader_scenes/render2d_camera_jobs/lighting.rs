//! 2D lighting lights the sprites in linear light and stores the result as
//! its target's format does, so a lit sprite shows the same colour in every
//! window.

use acacia_app::App;
use acacia_core::engine::ToScript;
use acacia_core::{Color, Rect, Vector2, Vector2Int};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{BindGroupStore, BufferStore, GpuDevice, GpuTextureId};
use acacia_light2d::{AmbientLight, DirectionalLight2D, LightPlugin2D, PointLight2D};
use acacia_render::{AcaciaRenderer, CameraClearMode, Graphics};
use acacia_render2d::SpriteRenderer;
use acacia_rhi::TextureFormat;
use acacia_shader_groups::CrateRegistry;
use glam::Vec2;

use acacia_shader_test_support::{SIZE, loaded, texture};

use super::super::render2d_frame::{RENDER2D_REGISTRIES, add_render2d_plugins, atlas, render2d_resources, spawn_tile};
use super::output_stage::shown;
use super::post_chain::{linear_to_srgb, srgb_to_linear};
use super::{assert_pixels, camera, camera_app_from, render, spawn_camera};

/// An sRGB grey, as an atlas texel.
const GREY: u8 = 128;

/// The windows a lit sprite draws into: one that encodes to sRGB on store and
/// one that stores what it is given.
const WINDOW_FORMATS: [TextureFormat; 2] = [TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm];

/// A 2D app with 2D lighting and a sprite of [`GREY`] covering the view of
/// its one `Camera2D`, rendering into a 64x64 window of `format`.
fn lit_app(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    let (mut app, output) = lit_app_without_camera(gpu, format);
    spawn_full_camera(&mut app);
    (app, output)
}

/// A `Camera2D` that sees world [-32, 32] on both axes in all of the window.
fn spawn_full_camera(app: &mut App) {
    spawn_camera(
        app,
        camera(
            0,
            [0.0, 0.0, 1.0, 1.0],
            CameraClearMode::SolidColor,
            [0.0, 0.0, 0.0, 1.0],
        ),
        Vec2::ZERO,
    );
}

/// [`lit_app`] with no camera yet.
fn lit_app_without_camera(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    let (mut app, output) = lit_scene(gpu, format);
    let atlas = atlas(&mut app, gpu, [GREY, GREY, GREY, 255]);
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
    (app, output)
}

/// A 2D app with 2D lighting, nothing to draw and no camera, rendering into a
/// 64x64 window of `format`, with the shaders of the output stage.
fn lit_scene(gpu: &GpuDevice, format: TextureFormat) -> (App, GpuTextureId) {
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ])
        .collect();
    let mut app = render2d_resources(gpu, &registries, AcaciaRenderer::new());
    // The lighting plugin creates its light buffer in these stores, and goes
    // before the 2D plugins so they feed it the sprites.
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(LightPlugin2D);
    add_render2d_plugins(&mut app);
    camera_app_from(gpu, app, format)
}

/// The byte a window stores for [`GREY`] lit by `light`, a linear factor.
fn lit_grey(light: f32) -> [u8; 4] {
    let lit = srgb_to_linear(GREY as f32 / 255.0) * light;
    let value = (linear_to_srgb(lit) * 255.0).round() as u8;
    [value, value, value, 255]
}

/// Check the middle pixel of `pixels`, from a window of `format`.
fn assert_middle(pixels: &[u8], format: TextureFormat, want: [u8; 4]) {
    let start = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
    let got = &pixels[start..start + 4];
    assert!(
        got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
        "{format:?} window: got {got:?}, want {want:?}"
    );
}

#[test]
fn a_lit_sprite_with_no_light_keeps_its_colour_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_app(&gpu, format);

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(1.0));
    }
}

#[test]
fn a_lit_sprite_is_shown_once_at_the_brightness_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_app(&gpu, format);
        let pixels = render(&mut app, &gpu, output);
        assert_middle(&pixels, format, lit_grey(1.0));
        let middle = ((SIZE / 2 * SIZE + SIZE / 2) * 4) as usize;
        let drawn: [u8; 4] = pixels[middle..middle + 4].try_into().unwrap();

        let mut graphics = Graphics::default();
        graphics.set_brightness(2.0).expect("a brightness above zero");
        app.world.insert_resource(graphics);
        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, shown(drawn, None, 2.0));
    }
}

#[test]
fn a_2d_light_scales_the_linear_light_of_a_sprite_in_every_window() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_app(&gpu, format);
        let light = app.world.spawn();
        app.world
            .add_component(light, AmbientLight::default().with_intensity(0.5).unwrap());

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(0.5));
    }
}

/// The frame of a flat sprite under each kind of 2D light of `color`, with the
/// share of the light that reaches the sprite at the middle of the view.
fn middle_of_each_light(gpu: &GpuDevice, format: TextureFormat, color: Color) -> [(&'static str, f32, Vec<u8>); 3] {
    let render_lit_by = |add_light: &dyn Fn(&mut App, acacia_ecs::Entity)| {
        let (mut app, output) = lit_app(gpu, format);
        let light = app.world.spawn();
        app.world.add_component(light, WorldTransform2D::default());
        add_light(&mut app, light);
        render(&mut app, gpu, output)
    };
    let ambient = render_lit_by(&|app, light| {
        app.world
            .add_component(light, AmbientLight::default().with_color(color).unwrap());
    });
    let directional = render_lit_by(&|app, light| {
        app.world.add_component(
            light,
            DirectionalLight2D::default()
                .with_direction(Vector2::UNIT_X)
                .and_then(|light| light.with_color(color))
                .unwrap(),
        );
    });
    // Far wider than the distance of a pixel's middle from the light, which
    // hangs one unit over the sprite and half a pixel off that middle.
    let point = render_lit_by(&|app, light| {
        app.world.add_component(
            light,
            PointLight2D::default()
                .with_radius(1.0e4)
                .and_then(|light| light.with_color(color))
                .unwrap(),
        );
    });
    [
        ("ambient", 1.0, ambient),
        ("directional", std::f32::consts::FRAC_1_SQRT_2, directional),
        ("point", 1.0 / 1.5_f32.sqrt(), point),
    ]
}

#[test]
fn a_tinted_2d_light_shines_in_the_linear_light_of_its_color() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let channels = [1.0, 0.5, 0.25];
    let color = Color::new(channels[0], channels[1], channels[2], 1.0);
    for format in WINDOW_FORMATS {
        for (kind, factor, pixels) in middle_of_each_light(&gpu, format, color) {
            let [red, green, blue] = channels.map(|channel| lit_grey(factor * srgb_to_linear(channel))[0]);
            eprintln!("{kind}: want {:?}", [red, green, blue]);
            assert_middle(&pixels, format, [red, green, blue, 255]);
        }
    }
}

#[test]
fn a_white_2d_light_shines_with_its_intensity_alone() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        for (kind, factor, pixels) in middle_of_each_light(&gpu, format, Color::WHITE) {
            eprintln!("{kind}: want {:?}", lit_grey(factor));
            assert_middle(&pixels, format, lit_grey(factor));
        }
    }
}

/// The column of the brightest pixel in row `y` of `pixels`, from `start` on.
fn brightest_column(pixels: &[u8], y: u32, start: u32) -> u32 {
    (start..SIZE)
        .max_by_key(|&x| {
            let red = pixels[((y * SIZE + x) * 4) as usize];
            // The first of equally bright pixels.
            (red, std::cmp::Reverse(x))
        })
        .unwrap()
}

#[test]
fn a_lit_camera2d_lights_only_its_viewport_and_places_its_lights_there() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    // The lit camera clears the whole window when it renders first, and
    // only its viewport after a camera that drew the rest.
    for camera_before in [false, true] {
        let (mut app, output) = lit_app_without_camera(&gpu, TextureFormat::Rgba8UnormSrgb);
        if camera_before {
            // Sees nothing of the sprite.
            spawn_camera(
                &mut app,
                camera(0, [0.0, 0.0, 1.0, 1.0], CameraClearMode::SolidColor, BLUE),
                Vec2::splat(1000.0),
            );
        }
        // The right half of the window, seeing world x in [-16, 16].
        spawn_camera(
            &mut app,
            camera(1, [0.5, 0.0, 0.5, 1.0], CameraClearMode::SolidColor, RED),
            Vec2::ZERO,
        );
        // Lights world x in [-16, 0], centred on the window column 40.
        let light = app.world.spawn();
        app.world
            .add_component(light, PointLight2D::default().with_radius(8.0).unwrap());
        app.world.add_component(
            light,
            acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(-8.0, 0.0))
                .to_world(),
        );

        let pixels = render(&mut app, &gpu, output);

        let left = if camera_before {
            [0, 0, 255, 255]
        } else {
            [255, 0, 0, 255]
        };
        // The light reaches no sprite at world x = 8.
        assert_pixels(&pixels, &[(16, 32, left), (56, 32, [0, 0, 0, 255])]);
        let brightest = brightest_column(&pixels, 32, SIZE / 2);
        assert!(
            (39..=40).contains(&brightest),
            "camera before: {camera_before}: the light is brightest at column {brightest}"
        );
    }
}

#[test]
fn a_lit_camera2d_lights_its_tiles_as_its_sprites() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        let (mut app, output) = lit_scene(&gpu, format);
        spawn_tile(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        spawn_full_camera(&mut app);
        let ambient = app.world.spawn();
        app.world
            .add_component(ambient, AmbientLight::default().with_intensity(0.5).unwrap());
        // Lights a flat surface by the cosine of its 45 degrees to it.
        let directional = app.world.spawn();
        app.world.add_component(
            directional,
            DirectionalLight2D::default()
                .with_direction(Vector2::UNIT_X)
                .and_then(|light| light.with_intensity(0.5))
                .unwrap(),
        );
        app.world.add_component(directional, WorldTransform2D::default());

        let pixels = render(&mut app, &gpu, output);

        assert_middle(&pixels, format, lit_grey(0.5 + 0.5 * std::f32::consts::FRAC_1_SQRT_2));
    }
}

#[test]
fn each_camera2d_lights_its_own_view_with_the_lights_it_sees() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for priorities in [[0, 1], [1, 0]] {
        let (mut app, output) = lit_scene(&gpu, TextureFormat::Rgba8UnormSrgb);
        let atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
        let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
            atlas,
            Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
            Vec2::splat(0.5),
            1.0,
        ));
        for (index, x, color) in [(0, -64.0, Color::RED), (1, 64.0, Color::BLUE)] {
            spawn_camera(
                &mut app,
                camera(
                    priorities[index],
                    [index as f32 * 0.5, 0.0, 0.5, 1.0],
                    CameraClearMode::SolidColor,
                    [0.0, 0.0, 0.0, 1.0],
                ),
                Vec2::new(x, 0.0),
            );
            let transform = acacia_ecs::Transform2D::identity()
                .with_local_position(Vector2::new(x, 0.0))
                .to_world();
            let entity = app.world.spawn();
            app.world.add_component(
                entity,
                acacia_render2d::engine::sprite_renderer_from_handle(sprite.clone()),
            );
            app.world.add_component(entity, transform);
            let light = app.world.spawn();
            app.world.add_component(
                light,
                PointLight2D::default()
                    .with_color(color)
                    .and_then(|light| light.with_radius(8.0))
                    .unwrap(),
            );
            app.world.add_component(light, transform);
        }
        let pixels = render(&mut app, &gpu, output);
        for (x, channel) in [(16, 0), (48, 2)] {
            let offset = ((32 * SIZE + x) * 4) as usize;
            let got = &pixels[offset..offset + 4];
            assert!(
                got[channel] > 90 && got[2 - channel] < 2 && got[1] < 2 && got[3] == 255,
                "priorities {priorities:?}, column {x}: got {got:?}, want the camera's own point light"
            );
        }
    }
}

#[test]
fn a_lit_camera2d_keeps_its_clear_unlit_and_replaces_the_view_it_clears() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        for alpha in [1.0, 0.5] {
            for camera_before in [false, true] {
                let (mut app, output) = lit_scene(&gpu, format);
                if camera_before {
                    spawn_camera(
                        &mut app,
                        camera(
                            0,
                            [0.0, 0.0, 1.0, 1.0],
                            CameraClearMode::SolidColor,
                            [0.0, 0.0, 1.0, 1.0],
                        ),
                        Vec2::splat(1000.0),
                    );
                }
                let grey = GREY as f32 / 255.0;
                spawn_camera(
                    &mut app,
                    camera(
                        1,
                        [0.5, 0.0, 0.5, 1.0],
                        CameraClearMode::SolidColor,
                        [grey, grey, grey, alpha],
                    ),
                    Vec2::ZERO,
                );
                let light = app.world.spawn();
                app.world
                    .add_component(light, AmbientLight::default().with_intensity(0.25).unwrap());
                let pixels = render(&mut app, &gpu, output);
                let clear = [GREY, GREY, GREY, (alpha * 255.0_f32).round() as u8];
                let left = if camera_before { [0, 0, 255, 255] } else { clear };
                for (x, want) in [(16, left), (48, clear)] {
                    let offset = ((32 * SIZE + x) * 4) as usize;
                    let got = &pixels[offset..offset + 4];
                    assert!(
                        got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
                        "{format:?}, alpha {alpha}, earlier camera {camera_before}, column {x}: got {got:?}, want the unlit camera clear {want:?}"
                    );
                }
            }
        }
    }
}
#[test]
fn a_lit_camera2d_clears_in_the_format_of_the_ldr_it_lights() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for format in WINDOW_FORMATS {
        for ldr_format in WINDOW_FORMATS {
            let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
                .iter()
                .copied()
                .chain([
                    ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
                    ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
                ])
                .collect();
            let mut pipeline = AcaciaRenderer::new();
            pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
            let mut app = render2d_resources(&gpu, &registries, pipeline);
            app.world
                .resource_mut::<acacia_render::RenderTargetSettings>()
                .ldr_format = ldr_format;
            app.add_resource(BufferStore::new());
            app.add_resource(BindGroupStore::new());
            app.add_plugin(LightPlugin2D);
            add_render2d_plugins(&mut app);
            acacia_post::install_fullscreen_pipelines(&mut app.world);
            let (mut app, output) = camera_app_from(&gpu, app, format);
            let ldr = texture(
                &gpu,
                &mut app.world.resource_mut::<acacia_gpu::TextureStore>(),
                ldr_format,
            );
            let mut chain = AcaciaRenderer::new();
            chain.add_feature(Box::new(super::post_chain::CompositeLdrInput(ldr)));
            chain.add_feature(Box::new(acacia_render2d::AcaciaSpritesFeature::camera_2d_layer(
                "sprite_color",
            )));
            chain.add_feature(Box::new(acacia_light2d::AcaciaLightRenderFeature2D::with_target("ldr")));
            chain.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
            app.world
                .resource_mut::<acacia_render::CameraRenderers>()
                .insert_kind(acacia_render::CameraSourceKind::Camera2D, chain);
            let grey = GREY as f32 / 255.0;
            spawn_camera(
                &mut app,
                camera(
                    0,
                    [0.0, 0.0, 1.0, 1.0],
                    CameraClearMode::SolidColor,
                    [grey, grey, grey, 1.0],
                ),
                Vec2::ZERO,
            );
            let image = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
            let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
                image,
                Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
                Vec2::splat(0.5),
                1.0,
            ));
            let entity = app.world.spawn();
            app.world
                .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
            app.world.add_component(
                entity,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(-32.0, 0.0))
                    .to_world(),
            );
            let light = app.world.spawn();
            app.world
                .add_component(light, AmbientLight::default().with_intensity(0.25).unwrap());
            let pixels = render(&mut app, &gpu, output);
            assert!(
                app.world
                    .resource::<acacia_render::engine::RhiRenderGraph>()
                    .has_resource("ldr"),
                "the probe must select the LDR camera chain"
            );
            let textures = app.world.resource::<acacia_gpu::TextureStore>();
            let ldr_pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
                &gpu,
                textures.texture(ldr).unwrap(),
                SIZE,
                SIZE,
            ));
            for (x, want) in [(48, [GREY, GREY, GREY, 255]), (16, lit_grey(0.25))] {
                let offset = ((32 * SIZE + x) * 4) as usize;
                let raw = if ldr_format.is_srgb() {
                    want
                } else {
                    let channel = (srgb_to_linear(want[0] as f32 / 255.0) * 255.0).round() as u8;
                    [channel, channel, channel, want[3]]
                };
                let got = &ldr_pixels[offset..offset + 4];
                assert!(
                    got.iter().zip(raw).all(|(got, want)| got.abs_diff(want) <= 1),
                    "{format:?} frame, {ldr_format:?} LDR, column {x}: got {got:?}, want linear light in the LDR attachment {raw:?}"
                );
                let got = &pixels[offset..offset + 4];
                assert!(
                    got.iter().zip(want).all(|(got, want)| got.abs_diff(want) <= 1),
                    "{format:?} frame, {ldr_format:?} LDR, column {x}: got {got:?}, want sprites and their unlit clear encoded once {want:?}"
                );
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum SmoothSceneItem {
    InterleavedWorldTextProbe,
    UnlitSprite,
    GizmoLine,
    SeparateWorldText,
    LitSprite,
}

fn measure_pixel_glyph_bar(gpu: &GpuDevice) -> (f32, f32, f32, u32) {
    let pixels = render_smooth_scene_image(
        gpu,
        SmoothSceneItem::InterleavedWorldTextProbe,
        false,
        false,
        0.0,
        (0.0, 1.0, 0.0, SIZE / 2),
    );
    let mut candidate_rows = Vec::new();
    for ty in 0..16_u32 {
        let row_y = ty * 4 + 2;
        let cols: Vec<u32> = (0..SIZE)
            .filter(|&x| pixels[((row_y * SIZE + x) * 4) as usize] >= 128)
            .collect();
        if !cols.is_empty() && cols.last().unwrap() + 1 - cols[0] == cols.len() as u32 {
            candidate_rows.push((ty, row_y, cols));
        }
    }
    assert!(
        !candidate_rows.is_empty(),
        "pixel-mode 'I' must light at least one contiguous stem row"
    );
    let &(ty, row_y, ref cols) = &candidate_rows[candidate_rows.len() / 2];
    let c0 = cols[0];
    let c1 = *cols.last().unwrap() + 1;
    assert_eq!(c0 % 4, 0, "4x nearest glyph edge must align to 4 px: {cols:?}");
    assert_eq!(c1 % 4, 0, "4x nearest glyph edge must align to 4 px: {cols:?}");
    let world_x0 = -8.0 + (c0 / 4) as f32;
    let world_x1 = -8.0 + (c1 / 4) as f32;
    let world_y_bot = 8.0 - (ty + 1) as f32;
    (world_x0, world_x1, world_y_bot, row_y)
}

fn render_smooth_scene_columns(
    gpu: &GpuDevice,
    item: SmoothSceneItem,
    with_post: bool,
    smooth_camera: bool,
    cam_x: f32,
    bar: (f32, f32, f32, u32),
) -> Vec<u32> {
    let pixels = render_smooth_scene_image(gpu, item, with_post, smooth_camera, cam_x, bar);
    let row_y = bar.3;
    (0..SIZE)
        .filter(|&x| pixels[((row_y * SIZE + x) * 4) as usize] >= 128)
        .collect()
}

fn render_smooth_scene_image(
    gpu: &GpuDevice,
    item: SmoothSceneItem,
    with_post: bool,
    smooth_camera: bool,
    cam_x: f32,
    bar: (f32, f32, f32, u32),
) -> Vec<u8> {
    use acacia_app::FrameExecution;
    use acacia_ecs::Phase;
    use acacia_render::{
        AcaciaImmediateOverlayFeature, AcaciaWorldTextFeature, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind,
        RenderCorePlugin, engine::RhiRenderGraph,
    };
    use acacia_render2d::{
        Camera2DJobsPlugin, PixelFramingMode, PixelScalingMode, PixelUpscaleFilter, PixelsPerUnit, RenderPlugin2D,
        SpritePlugin,
    };
    use acacia_shader::ShaderVariantCache;
    use acacia_shader_aot::build_shader_library;
    use acacia_shader_test_support::shader_backend;

    use std::sync::Arc;

    let (world_x0, world_x1, world_y_bot, _row_y) = bar;
    let bar_w = (world_x1 - world_x0).round() as u32;
    let pixel_mode = acacia_render::engine::text_renderer_raster_mode_from_raw(2).expect("pixel raster mode");
    let uses_light2d = matches!(item, SmoothSceneItem::LitSprite | SmoothSceneItem::SeparateWorldText);

    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
        ])
        .collect();
    let shaders = Arc::new(build_shader_library(&registries, &[shader_backend(gpu)]).unwrap());

    let mut app = App::new();
    app.add_resource(ShaderVariantCache::new(shaders));
    acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(RenderCorePlugin);
    app.world.insert_resource(acacia_render::ScreenSize::new(SIZE, SIZE));
    app.world.insert_resource(PixelsPerUnit::new(1.0));

    let mut pipeline = AcaciaRenderer::new();
    if with_post {
        if !uses_light2d {
            pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
        }
        pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
    }
    if matches!(item, SmoothSceneItem::GizmoLine) {
        pipeline.add_feature(Box::new(AcaciaImmediateOverlayFeature));
    }
    if matches!(item, SmoothSceneItem::SeparateWorldText) {
        pipeline.add_feature(Box::new(AcaciaWorldTextFeature::new(FRAME_TARGET_GRAPH_OUTPUT, false)));
    }
    app.add_resource(pipeline);

    if uses_light2d {
        app.add_plugin(LightPlugin2D);
    }
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    if with_post {
        acacia_post::install_fullscreen_pipelines(&mut app.world);
    }

    let output = texture(
        gpu,
        &mut app.world.resource_mut::<acacia_gpu::TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );
    app.world.insert_resource(RhiRenderGraph::new(SIZE, SIZE));
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));
    app.add_plugin(Camera2DJobsPlugin);
    app.add_exclusive_system(Phase::Render, acacia_render::render_pipeline_system);
    acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();

    spawn_camera(
        &mut app,
        camera(
            0,
            [0.0, 0.0, 1.0, 1.0],
            CameraClearMode::SolidColor,
            [0.0, 0.0, 0.0, 1.0],
        )
        .with_scaling_mode(PixelScalingMode::PixelPerfectViewport)
        .with_reference_resolution(Vector2Int::new(16, 16))
        .with_framing_mode(PixelFramingMode::Letterbox)
        .with_upscale_filter(Some(PixelUpscaleFilter::Nearest))
        .with_smooth_camera(smooth_camera),
        Vec2::new(cam_x, 0.0),
    );

    match item {
        SmoothSceneItem::UnlitSprite | SmoothSceneItem::LitSprite => {
            let white = atlas(&mut app, gpu, [255, 255, 255, 255]);
            let sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
                white,
                Rect::from_min_max(Vector2::ZERO, Vector2::new(bar_w as f32, 2.0)),
                Vec2::ZERO,
                1.0,
            ));
            let entity = app.world.spawn();
            app.world
                .add_component(entity, acacia_render2d::engine::sprite_renderer_from_handle(sprite));
            app.world.add_component(
                entity,
                acacia_ecs::Transform2D::identity()
                    .with_local_position(Vector2::new(world_x0, world_y_bot))
                    .to_world(),
            );
            if matches!(item, SmoothSceneItem::LitSprite) {
                let light = app.world.spawn();
                app.world
                    .add_component(light, AmbientLight::default().with_intensity(1.0).unwrap());
            }
        }
        SmoothSceneItem::GizmoLine => {
            let center_x = 0.5 * (world_x0 + world_x1);
            let mut gizmos = app.world.resource_mut::<acacia_gizmos::Gizmos2D>();
            let mut scoped = gizmos.with_line_width(4.0 * bar_w as f32);
            scoped.line(
                Vector2::new(center_x, world_y_bot - 2.0),
                Vector2::new(center_x, world_y_bot + 4.0),
                Color::WHITE,
            );
        }
        SmoothSceneItem::InterleavedWorldTextProbe | SmoothSceneItem::SeparateWorldText => {
            let entity = app.world.spawn();
            app.world.add_component(entity, WorldTransform2D::default());
            app.world.add_component(
                entity,
                acacia_render::TextRenderer::default()
                    .with_text("I")
                    .with_font_size(10.0)
                    .unwrap()
                    .with_pixels_per_unit(1.0)
                    .unwrap()
                    .with_color(Color::WHITE)
                    .with_raster_mode(pixel_mode),
            );
        }
    }

    app.run_frame(FrameExecution::UpdateAndRender);
    app.world
        .resource::<FrameTarget>()
        .render_result()
        .expect("smooth camera test frame must render without pipeline failure");
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ))
}

#[test]
fn smooth_camera_aligns_gizmo_line_world_text_and_lit_sprite_with_unlit_sprite() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let bar = measure_pixel_glyph_bar(&gpu);
    let expected_width = ((bar.1 - bar.0).round() as usize) * 4;

    let unsmoothed_zero = render_smooth_scene_columns(&gpu, SmoothSceneItem::UnlitSprite, false, false, 0.0, bar);
    let unsmoothed_quarter = render_smooth_scene_columns(&gpu, SmoothSceneItem::UnlitSprite, false, false, 0.25, bar);
    assert_eq!(
        unsmoothed_zero, unsmoothed_quarter,
        "smooth_camera = false must stay snapped across sub-texel offsets"
    );

    let mut mismatches = Vec::new();
    for with_post in [false, true] {
        let mut base_first = None;
        for step in 0..=4_u32 {
            let cam_x = step as f32 * 0.25;
            let unlit = render_smooth_scene_columns(&gpu, SmoothSceneItem::UnlitSprite, with_post, true, cam_x, bar);
            assert_eq!(
                unlit.len(),
                expected_width,
                "with_post={with_post}, step={step}: unlit sprite width must stay {expected_width} px, got {unlit:?}"
            );
            let first = *base_first.get_or_insert(unlit[0]);
            let expected_cols: Vec<u32> = (0..expected_width as u32).map(|i| first - step + i).collect();
            assert_eq!(
                unlit, expected_cols,
                "with_post={with_post}, step={step}: unlit sprite must advance by 1 output pixel per quarter-texel"
            );

            for item in [
                SmoothSceneItem::GizmoLine,
                SmoothSceneItem::SeparateWorldText,
                SmoothSceneItem::LitSprite,
            ] {
                let cols = render_smooth_scene_columns(&gpu, item, with_post, true, cam_x, bar);
                if cols != unlit {
                    mismatches.push(format!(
                        "with_post={with_post}, step={step} (cam_x={cam_x}): {item:?} got {cols:?}, want {unlit:?}"
                    ));
                }
            }
        }
    }
    assert!(
        mismatches.is_empty(),
        "smooth camera elements diverged from unlit sprite:\n{}",
        mismatches.join("\n")
    );
}

#[test]
fn moving_2d_point_light_updates_its_rendered_shadow_on_the_same_frame() {
    use acacia_app::{DefaultPlugins, FrameExecution};
    use acacia_ecs::Transform2D;
    use acacia_light2d::ShadowCaster;
    use acacia_node::NodePlugin;
    use acacia_render2d::{RenderPlugin2D, SpritePlugin};

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let registries: Vec<CrateRegistry> = RENDER2D_REGISTRIES
        .iter()
        .copied()
        .chain([
            ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
        ])
        .collect();
    let mut app = render2d_resources(&gpu, &registries, AcaciaRenderer::new());
    app.add_plugins(DefaultPlugins);
    app.add_resource(BufferStore::new());
    app.add_resource(BindGroupStore::new());
    app.add_plugin(NodePlugin);
    app.add_plugin(LightPlugin2D);
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    let (mut app, output) = camera_app_from(&gpu, app, TextureFormat::Rgba8UnormSrgb);

    spawn_full_camera(&mut app);
    let bg_atlas = atlas(&mut app, &gpu, [GREY, GREY, GREY, 255]);
    let bg_sprite = loaded(acacia_render2d::engine::sprite_from_atlas(
        bg_atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SIZE as f32)),
        Vec2::splat(0.5),
        1.0,
    ));
    let bg = app.world.spawn();
    app.world
        .add_component(bg, acacia_render2d::engine::sprite_renderer_from_handle(bg_sprite));
    app.world.add_component(bg, WorldTransform2D::default());

    let caster = app.world.spawn();
    let caster_tf = Transform2D::identity();
    app.world.add_component(caster, caster_tf);
    app.world.add_component(caster, caster_tf.to_world());
    app.world.add_component(
        caster,
        ShadowCaster::default()
            .with_shape(vec![
                Vector2::new(-2.0, -16.0),
                Vector2::new(2.0, -16.0),
                Vector2::new(2.0, 16.0),
                Vector2::new(-2.0, 16.0),
            ])
            .unwrap(),
    );

    let light = app.world.spawn();
    let left_pos = Vec2::new(-6.0, 0.0);
    let right_pos = Vec2::new(6.0, 0.0);
    let light_tf = Transform2D::identity().with_local_position(left_pos.to_script());
    app.world.add_component(light, light_tf);
    app.world.add_component(light, light_tf.to_world());
    app.world.add_component(
        light,
        PointLight2D::default()
            .with_radius(64.0)
            .and_then(|l| l.with_intensity(4.0))
            .unwrap(),
    );

    let render_frame = |app: &mut App| -> Vec<u8> {
        app.run_frame(FrameExecution::UpdateAndRender);
        app.world
            .resource::<acacia_render::FrameTarget>()
            .render_result()
            .expect("2D shadow order test frame must render");
        let textures = app.world.resource::<acacia_gpu::TextureStore>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(output).unwrap(),
            SIZE,
            SIZE,
        ))
    };
    let pixel = |pixels: &[u8], x: u32, y: u32| -> [u8; 4] {
        let start = ((y * SIZE + x) * 4) as usize;
        pixels[start..start + 4].try_into().unwrap()
    };

    // Frame 1: light on the left (-6, 0); left probe (20, 32) is lit and right probe (44, 32) is shadowed.
    let frame1 = render_frame(&mut app);
    let f1_left = pixel(&frame1, 20, 32);
    let f1_right = pixel(&frame1, 44, 32);
    assert!(
        f1_left[0] > 60 && f1_right[0] <= 1,
        "frame 1 (light left): expected left probe lit and right probe shadowed; left={f1_left:?}, right={f1_right:?}"
    );

    // Frame 2: move light to the right (+6, 0) via Transform2D; shadow must flip on the very same frame.
    app.world
        .get_component_mut::<Transform2D>(light)
        .unwrap()
        .set_local_position(right_pos.to_script());
    let frame2 = render_frame(&mut app);
    let f2_left = pixel(&frame2, 20, 32);
    let f2_right = pixel(&frame2, 44, 32);

    // Frame 3: steady-state reference at (+6, 0).
    let frame3 = render_frame(&mut app);
    let f3_left = pixel(&frame3, 20, 32);
    let f3_right = pixel(&frame3, 44, 32);
    assert!(
        f3_left[0] <= 1 && f3_right[0] > 60,
        "frame 3 (steady right): expected left probe shadowed and right probe lit; left={f3_left:?}, right={f3_right:?}"
    );
    assert!(
        f2_left[0] <= 1 && f2_right[0] > 60,
        "frame 2 (same frame as move to right): shadow lagged by a frame; \
         left={f2_left:?}, right={f2_right:?} (steady state: left={f3_left:?}, right={f3_right:?})"
    );
    assert_eq!(
        frame2, frame3,
        "frame 2 rendered image must match steady-state frame 3 at the new light position"
    );
}
